use std::ffi::OsString;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::Duration;

// Files and folders are written differently on every system. In Strata a path of the project always has `/`, and only
// this file knows about the rest

// where Strata keeps its own things: notes/, memory/, bin/ and target/read/. The folder it was built in, or, when the
// program was copied to another computer, the place where programs keep things for you
pub fn home() -> PathBuf {
    let built = Path::new(env!("CARGO_MANIFEST_DIR"));
    if built.join("Cargo.toml").is_file() { return built.to_path_buf() }
    let from = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let own = if cfg!(windows) { from("APPDATA") } else if cfg!(target_os = "macos") { from("HOME").map(|h| h.join("Library/Application Support")) } else { from("XDG_DATA_HOME").or_else(|| from("HOME").map(|h| h.join(".local/share"))) };
    own.unwrap_or_else(std::env::temp_dir).join("strata")
}

// Where cargo and rust-analyzer write what they work out about a project: one folder for each, and never in the project itself.
// Often half a GB, and it can always be made again
pub fn work_folder(root: &Path) -> std::io::Result<PathBuf> {
    // two projects can have the same name
    let mut hash = DefaultHasher::new();
    root.hash(&mut hash);
    let folder = work().join(format!("{}-{:x}", root.file_name().unwrap_or_default().display(), hash.finish()));
    std::fs::create_dir_all(&folder)?;
    std::fs::write(folder.join(USED), root.as_os_str().as_encoded_bytes())?;
    Ok(folder)
}
fn work() -> PathBuf { home().join("target/read") }
const USED: &str = "used"; // written each time somebody needs that folder

// Away with those nobody needed for so long. Call it before a project opens: they get another name right away, so nobody begins to use
// one that's half gone. Removing them takes longer, and gives back what does that
pub fn clean_work(unused: Duration) -> impl FnOnce() + Send + 'static {
    let old = set_aside(&work(), unused);
    move || for folder in old { if let Err(why) = std::fs::remove_dir_all(&folder) { eprintln!("can't remove {}: {why}", folder.display()); } }
}
const ASIDE: &str = ".old";

fn set_aside(work: &Path, unused: Duration) -> Vec<PathBuf> {
    let mut old = Vec::new();
    for folder in std::fs::read_dir(work).into_iter().flatten().flatten() {
        // only what's ours: a real folder, with a name like shop-1f3a. Or shop-1f3a.old, when it stopped halfway the last time
        let (path, name) = (folder.path(), folder.file_name());
        let Some(name) = name.to_str().filter(|_| folder.file_type().is_ok_and(|t| t.is_dir())) else { continue };
        let first = name.strip_suffix(ASIDE);
        if !first.unwrap_or(name).rsplit_once('-').is_some_and(|(_, end)| u64::from_str_radix(end, 16).is_ok()) { continue }
        if first.is_some() { old.push(path); continue }
        let used = path.join(USED).metadata().or_else(|_| folder.metadata()).and_then(|about| about.modified());
        if !used.is_ok_and(|when| when.elapsed().is_ok_and(|ago| ago > unused)) { continue }
        let aside = work.join(format!("{name}{ASIDE}"));
        if std::fs::rename(&path, &aside).is_ok() { old.push(aside); } // it can't? Then it's in use, or the next time
    }
    old
}

#[cfg_attr(not(feature = "check"), allow(dead_code))]
pub const MAY: &str = ".strata-may-write-here"; // in a copy of a project that's only there to be changed

// What you make in a project, and others can see. All that Strata ever writes in there: see yours/shared.rs
pub fn shared(root: &Path) -> PathBuf { root.join(".strata") }

// Writes a file of Strata's own. Next to it first, so it's never half a file. And it's really on the disk before it takes the
// place of the old one: or else a computer that stops right then leaves an empty file, without your notes
pub fn keep(file: &Path, text: &str) -> std::io::Result<()> { keep_bytes(file, text.as_bytes()) }
pub fn keep_bytes(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(folder) = file.parent() { std::fs::create_dir_all(folder)?; }
    let mut new = file.as_os_str().to_owned();
    new.push(".new");
    let mut to = std::fs::File::create(&new)?;
    to.write_all(bytes)?;
    to.sync_all()?;
    drop(to); // Windows doesn't rename a file that's open
    std::fs::rename(&new, file)
}

// Writes a file of the project: your code. It's either the old one or the new one, never half of it, and it stays the same file: a link
// stays a link, and who may read it stays too
pub fn save_code(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let full = match file.canonicalize() { Ok(full) => full, Err(why) if why.kind() == std::io::ErrorKind::NotFound => file.to_path_buf(), Err(why) => return Err(why) };
    let about = std::fs::metadata(&full).ok();
    if about.as_ref().is_some_and(|a| a.permissions().readonly()) { return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "it may only be read")) }
    if let Some(folder) = full.parent() { std::fs::create_dir_all(folder)?; }
    let over = || { let mut to = std::fs::OpenOptions::new().write(true).create(true).truncate(true).open(&full)?; to.write_all(bytes)?; to.sync_all() };
    // two names for the same file? A new file would only get one of them
    if about.as_ref().is_some_and(names_more) { return over() }
    let new = full.with_file_name(format!(".{}.strata-{}", full.file_name().unwrap_or_default().to_string_lossy(), std::process::id()));
    let mut to = match std::fs::OpenOptions::new().write(true).create_new(true).open(&new) { Ok(to) => to, Err(why) if why.kind() == std::io::ErrorKind::PermissionDenied => return over(), Err(why) => return Err(why) };
    let done = to.write_all(bytes).and_then(|()| match &about { Some(about) => to.set_permissions(about.permissions()), None => Ok(()) }).and_then(|()| to.sync_all());
    let other = about.as_ref().is_some_and(|a| to.metadata().is_ok_and(|n| !same_owner(a, &n)));
    drop(to);
    let done = if done.is_ok() && !other { std::fs::rename(&new, &full) } else { done };
    if done.is_err() || other { let _ = std::fs::remove_file(&new); }
    if other { over() } else { done }
}
#[cfg(unix)]
fn names_more(about: &std::fs::Metadata) -> bool { std::os::unix::fs::MetadataExt::nlink(about) > 1 }
#[cfg(not(unix))]
fn names_more(_: &std::fs::Metadata) -> bool { false }
#[cfg(unix)]
fn same_owner(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool { use std::os::unix::fs::MetadataExt; (a.uid(), a.gid()) == (b.uid(), b.gid()) }
#[cfg(not(unix))]
fn same_owner(_: &std::fs::Metadata, _: &std::fs::Metadata) -> bool { true }

// src/shop/cart.rs. None: it's not in this folder
pub fn within(root: &Path, path: &Path) -> Option<String> {
    let parts: Option<Vec<&str>> = path.strip_prefix(root).ok()?.iter().map(|part| part.to_str()).collect();
    Some(parts?.join("/"))
}

// the whole path, without links in it. Windows writes \\?\C:\shop then, and cargo writes C:\shop
pub fn real(path: &Path) -> std::io::Result<PathBuf> {
    let full = path.canonicalize()?;
    if !cfg!(windows) { return Ok(full) }
    let short = full.to_str().and_then(|p| p.strip_prefix(r"\\?\")).filter(|p| p.as_bytes().get(1) == Some(&b':'));
    Ok(short.map_or(full.clone(), PathBuf::from))
}

// file:///home/me/my%20shop or file:///C:/my%20shop
pub fn address(path: &Path) -> String {
    let text = path.as_os_str().as_encoded_bytes();
    let mut out = String::from(if cfg!(windows) { "file:///" } else { "file://" });
    for &byte in text {
        match byte {
            b'\\' if cfg!(windows) => out.push('/'),
            b':' if cfg!(windows) => out.push(':'),
            _ if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) => out.push(byte as char),
            _ => out += &format!("%{byte:02X}"),
        }
    }
    out
}

// and back
pub fn from_address(address: &str) -> Option<PathBuf> {
    let path = plain(address.strip_prefix("file://")?);
    Some(PathBuf::from(if cfg!(windows) { path.trim_start_matches('/') } else { &path }))
}

// %20 is a space
fn plain(address: &str) -> String {
    let mut out = Vec::new();
    let mut rest = address.as_bytes();
    while let [first, others @ ..] = rest {
        let code = others.get(..2).filter(|_| *first == b'%').and_then(|c| std::str::from_utf8(c).ok()).and_then(|c| u8::from_str_radix(c, 16).ok());
        out.push(code.unwrap_or(*first));
        rest = if code.is_some() { &others[2..] } else { others };
    }
    String::from_utf8_lossy(&out).into_owned()
}

// The same thing has other keys on other systems
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum System { Linux, Mac, Windows }
pub const SYSTEM: System = if cfg!(target_os = "macos") { System::Mac } else if cfg!(windows) { System::Windows } else { System::Linux };

// Where programs are. Started from a menu, a program often doesn't get what your terminal adds: cargo's own folder is one of those
pub fn path() -> OsString {
    let old = std::env::var_os("PATH").unwrap_or_default();
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    let cargo = std::env::var_os("CARGO_HOME").map(PathBuf::from).or_else(|| home.map(|h| h.join(".cargo"))).map(|c| c.join("bin"));
    let brew = ["/opt/homebrew/bin", "/usr/local/bin"].iter().filter(|_| cfg!(target_os = "macos")).map(PathBuf::from);
    let mut all: Vec<PathBuf> = std::env::split_paths(&old).collect();
    for folder in cargo.into_iter().chain(brew) { if !all.contains(&folder) { all.push(folder); } }
    std::env::join_paths(all).unwrap_or(old)
}

// an installed program. On Windows it has an ending, and VS Code's is `code.cmd`
pub fn program(name: &str) -> Option<PathBuf> {
    let endings: &[&str] = if cfg!(windows) { &[".exe", ".cmd", ".bat", ""] } else { &[""] };
    std::env::split_paths(&path()).find_map(|folder| endings.iter().map(|e| folder.join(format!("{name}{e}"))).find(|p| p.is_file()))
}

// For a program that is cargo, or starts it. It finds what it needs, and writes only in `folder`. `lock`: the project's Cargo.lock, if it has one.
// Cargo gets a copy, or else it makes one in the project, or changes it when you just wrote a new library in Cargo.toml
pub fn for_cargo(command: &mut Command, folder: &Path, lock: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let (copy, target) = (folder.join("Cargo.lock"), folder.join("target"));
    // the project has none? Then cargo's own stays: choosing all versions again takes time
    if lock.is_file() { std::fs::copy(lock, &copy)?; }
    command.env("PATH", path()).env("CARGO_TARGET_DIR", &target).env("CARGO_BUILD_BUILD_DIR", &target).env("CARGO_RESOLVER_LOCKFILE_PATH", &copy);
    own_group(command);
    Ok(())
}

// It starts other programs. This way they can all be stopped together. Windows does that by itself: cargo asks for it
fn own_group(_command: &mut Command) {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(_command, 0);
}
// stops it, and what it started. Only for something that began with `for_cargo`
pub fn end(process: &mut Child) {
    #[cfg(unix)]
    let _ = rustix::process::kill_process_group(rustix::process::Pid::from_child(process), rustix::process::Signal::KILL);
    let _ = process.kill();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_go_both_ways() {
        let path = Path::new(if cfg!(windows) { r"C:\my code\é+(1)%.rs" } else { "/home/me/my code/é+(1)%.rs" });
        let there = address(path);
        assert!(there.is_ascii() && !there.contains(' ') && there.starts_with("file:///"));
        assert_eq!(from_address(&there).as_deref(), Some(path));
        assert_eq!(plain("50%"), "50%");
        assert_eq!(from_address("https://a"), None);
    }

    #[test]
    fn paths_always_have_the_same_line() {
        let root = Path::new("shop");
        assert_eq!(within(root, &root.join("src").join("cart.rs")).as_deref(), Some("src/cart.rs"));
        assert_eq!(within(root, root).as_deref(), Some(""));
        assert_eq!(within(root, Path::new("other/a.rs")), None);
    }

    #[test]
    fn cleans_up_only_what_is_old_and_ours() {
        let work = std::env::temp_dir().join(format!("strata-work-{}", std::process::id()));
        for name in ["shop-1f3a", "new-shop-2b", "notes", "my-stuff"] { std::fs::create_dir_all(work.join(name).join("target")).unwrap(); }
        std::fs::write(work.join("a-1f"), "a file").unwrap();
        std::thread::sleep(Duration::from_millis(400));
        std::fs::write(work.join("new-shop-2b").join(USED), "/new/shop").unwrap();
        std::fs::create_dir(work.join("half-3c.old")).unwrap();
        let mut old: Vec<_> = set_aside(&work, Duration::from_millis(300)).into_iter().map(|f| f.file_name().unwrap().to_str().unwrap().to_string()).collect();
        old.sort();
        assert_eq!(old, ["half-3c.old", "shop-1f3a.old"]);
        assert!(!work.join("shop-1f3a").exists() && ["new-shop-2b", "notes", "my-stuff", "a-1f"].iter().all(|n| work.join(n).exists()));
        std::fs::remove_dir_all(&work).unwrap();
    }

    // on Windows the letter of a disk can be written small, and what rust-analyzer says still has to fit
    #[cfg(windows)]
    #[test]
    fn disks_have_letters() {
        assert_eq!(from_address("file:///c%3A/shop/src/a.rs").and_then(|p| within(Path::new(r"C:\shop"), &p)).as_deref(), Some("src/a.rs"));
        assert!(!real(Path::new(".")).unwrap().to_str().unwrap().starts_with(r"\\?\"));
    }
}
