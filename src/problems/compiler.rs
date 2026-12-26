use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Instant;

use serde_json::Value;

use crate::places;
use crate::problems::said::{Checked, Listener};

// Asks the compiler what it thinks of the code, with `cargo check`. It only reads what's saved. Everything it writes goes into
// Strata's own folder, so it's never in the way of your own build. Saving again stops it: what it would say is old by then

const LAST: usize = 40; // lines of what cargo says itself

// what you hear from it. Always in this order
pub enum Heard { Begins, Done(Box<Checked>) }

pub struct Compiler { careful: bool, run: Option<Arc<Run>>, said: bool }

#[derive(Default)]
struct Run(Mutex<Now>);
#[derive(Default)]
struct Now { process: Option<Child>, stopped: bool }
impl Run { fn now(&self) -> MutexGuard<'_, Now> { self.0.lock().unwrap_or_else(PoisonError::into_inner) } }

impl Compiler {
    pub fn new(careful: bool) -> Self { Self { careful, run: None, said: false } }

    pub fn stop(&mut self) {
        let Some(run) = self.run.take() else { return };
        let mut now = run.now();
        now.stopped = true;
        if let Some(process) = &mut now.process { places::end(process); }
    }

    // `lock`: where the project's Cargo.lock is, or would be. That's also the folder all the compiler's paths begin at
    pub fn start(&mut self, name: &str, root: &Path, lock: &Path, tell: impl Fn(Heard) -> bool + Send + 'static) {
        self.stop();
        let Some(base) = lock.parent().filter(|b| b.is_dir()).map(Path::to_path_buf) else { return }; // it was never read
        if self.careful {
            // checking runs the project's build.rs and its macros
            let left = vec!["You opened this with --careful, so nothing of this project may run. The compiler would run its build.rs and its macros, so it doesn’t look at the code.".into()];
            if !std::mem::replace(&mut self.said, true) { tell(Heard::Done(Box::new(Checked { left, ..Checked::default() }))); }
            return;
        }
        if !tell(Heard::Begins) { return }
        let (start, name, root, whole) = (Instant::now(), name.to_string(), root.to_path_buf(), base == root);
        let mut process = match begin(&root, lock, whole) {
            Ok(process) => process,
            Err(trouble) => { tell(Heard::Done(Box::new(Checked { trouble, ..Checked::default() }))); return }
        };
        let (output, errors) = (process.stdout.take(), process.stderr.take());
        let run = Arc::new(Run(Mutex::new(Now { process: Some(process), stopped: false })));
        self.run = Some(run.clone());
        thread::spawn(move || {
            // both at the same time: a full pipe would stop it
            let cargo = thread::spawn(move || {
                let mut last = VecDeque::new();
                for line in errors.into_iter().flat_map(|e| BufReader::new(e).split(b'\n')).map_while(Result::ok) {
                    if last.len() == LAST { last.pop_front(); }
                    last.push_back(String::from_utf8_lossy(&line).into_owned());
                }
                Vec::from(last)
            });
            let mut listener = Listener::default();
            for line in output.into_iter().flat_map(|o| BufReader::new(o).split(b'\n')).map_while(Result::ok) { listener.hear(&String::from_utf8_lossy(&line), &root, &base); }
            let cargo = cargo.join().unwrap_or_default();
            let all = if whole && listener.wrong() { packages(&root) } else { Vec::new() };
            let found = listener.end(&cargo, &all);
            let mut now = run.now();
            if let Some(mut process) = now.process.take() { let _ = process.wait(); }
            if now.stopped { return }
            println!("{name}: checked in {:.2} s", start.elapsed().as_secs_f32());
            tell(Heard::Done(Box::new(found)));
        });
    }
}

impl Drop for Compiler { fn drop(&mut self) { self.stop(); } }

fn begin(root: &Path, lock: &Path, whole: bool) -> Result<Child, String> {
    let mut command = cargo();
    let half = thread::available_parallelism().map_or(1, |n| n.get().div_ceil(2)); // the rest of your computer is yours
    command.arg("check");
    if whole { command.arg("--workspace"); } // a part of something bigger: only that part
    command.args(["--all-targets", "--keep-going", "--offline", "--message-format=json", "--color=never", "--jobs"]).arg(half.to_string())
        .current_dir(root).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    // not together with rust-analyzer: they'd wait for each other
    places::work_folder(root).and_then(|work| places::for_cargo(&mut command, &work.join("check"), lock)).map_err(|e| format!("can't make a folder for cargo: {e}"))?;
    command.spawn().map_err(|e| format!("can't start cargo: {e}. Is Rust installed?"))
}
fn cargo() -> Command { Command::new(places::program("cargo").unwrap_or_else(|| "cargo".into())) }

// the packages of the project, by the name cargo has for them, and by yours
fn packages(root: &Path) -> Vec<(String, String)> {
    let said = cargo().args(["metadata", "--no-deps", "--offline", "--format-version=1"]).current_dir(root).env("PATH", places::path()).stdin(Stdio::null()).output();
    let about: Value = said.ok().and_then(|o| serde_json::from_slice(&o.stdout).ok()).unwrap_or_default();
    about["packages"].as_array().into_iter().flatten().filter_map(|p| Some((p["id"].as_str()?.to_string(), p["name"].as_str()?.to_string()))).collect()
}

// the page the compiler has about an error
pub fn explain(root: &Path, code: &str) -> String {
    let said = Command::new(places::program("rustc").unwrap_or_else(|| "rustc".into())).args(["--explain", code]).current_dir(root).env("PATH", places::path()).stdin(Stdio::null()).output();
    said.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}
