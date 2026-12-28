use std::collections::hash_map::DefaultHasher;
use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::changes::compare;
use crate::git::{self, Changes, Past};
use crate::changes::looked::Looked;
use crate::map::data::{Choices, Map, Since, Texts};
use crate::map::meaning::Meaning;
use crate::map::world::World;
use crate::offers::{Edit, Offer, Question};
use crate::places;
use crate::problems::compiler::{Compiler, Heard};
use crate::problems::said::Checked;
use crate::read::build;
use crate::read::files::SETUP;
use crate::read::links::Reader;
use crate::read::notes::Notes;
use crate::read::offers;
use crate::read::shelf::Shelf;

// Reads a project when it's opened, and keeps up with it after that

const LOOK: Duration = Duration::from_millis(250); // how often we look for saved files. That takes 2 ms with 800 of them
const LOOK_AWAY: Duration = Duration::from_secs(1); // in a project you don't see
const QUIET: Duration = Duration::from_millis(60); // nothing is saved for so long: then it's done
const PATIENCE: Duration = Duration::from_secs(5); // it never stops? Then we don't wait for it
const REST: Duration = Duration::from_secs(300); // nobody looked at it for so long: rust-analyzer can close
const TYPING: Duration = Duration::from_secs(2); // you just typed something: then what's not urgent waits, or the next answer would be late
const MANY: usize = 1000; // files

pub enum News {
    Reading(String),
    Updating, // something was saved
    Ready(Box<World>),
    Sure, // that map was right
    Compared(Box<World>), // the same code, compared with something else
    Problem(String),
    Changed(bool), // you don't look at it, and the files aren't what we read anymore. Or they are again
    Story((String, usize, usize), Vec<(u64, String)>),
    Past(Vec<Past>),
    Checking, // the compiler looks at it
    Checked(Box<Checked>),
    Explained(String, String), // an error, and the compiler's page about it
    Formatted { path: String, was: String, now: Result<String, String> }, // rustfmt did this one
    Offers(Arc<Question>, Vec<Offer>), // this fits there
    More(Arc<Question>, Option<Vec<Edit>>), // and this has to change too for the one you took. None: nobody knows
    Meaning(Arc<Question>, Option<Meaning>), // that name is this
    Docs(String, Option<Meaning>), // and this suggestion
    Notes, // something is different in the project's `.strata`. That's not code, so nothing is read again
}

// what the window wants from it
pub enum Order { Read, Front(bool), Since(Since), Looked, NotLooked, Story(String, usize, usize), Offers(Arc<Question>), More(Arc<Question>, serde_json::Value), Meaning(Arc<Question>), Docs(Arc<Question>, String, serde_json::Value) }

// the project, as it was read the last time. Comparing it with something else doesn't read it again: that takes seconds
pub struct Project { root: PathBuf, shelf: Shelf, reader: Reader, looked: Looked, since: Since, last: Option<(Map, Arc<Texts>)>,
    wrong: bool, // something on that map isn't right, and we know what is
}

impl Project {
    #[cfg(feature = "check")]
    pub fn wrong(&self) -> bool { self.wrong }
    #[cfg(feature = "check")]
    pub fn map(&self) -> Option<&Map> { self.last.as_ref().map(|l| &l.0) }
    pub fn new(root: PathBuf, reader: Reader, looked: Looked, since: Since) -> Self { Self { root, shelf: Shelf::default(), reader, looked, since, last: None, wrong: false } }
    // everything we know about its code
    pub fn forget(&mut self) { self.shelf = Shelf::default(); self.wrong = false; self.reader.forget(); }

    pub fn read(&mut self) -> Result<World, String> {
        let (root, shelf, reader) = (self.root.as_path(), &mut self.shelf, &mut self.reader);
        if !root.is_dir() { return Err(format!("{} isn’t there anymore", root.display())) }
        let (map, texts) = alone(|| build::build(root, shelf, reader)).unwrap_or_else(|| Err("Strata made a mistake here. That's a bug, and it's not your code".into()))?;
        (self.last, self.wrong) = (Some((map, Arc::new(texts))), false);
        self.compare()
    }

    pub fn offers(&mut self, question: &Question) -> Vec<Offer> { self.reader.typing(&self.root, &question.texts, |it| offers::ask(it, question)).unwrap_or_default() }
    pub fn more(&mut self, question: &Question, item: serde_json::Value) -> Option<Vec<Edit>> { self.reader.typing(&self.root, &question.texts, |it| offers::more(it, question, item)) }
    pub fn meaning(&mut self, question: &Question) -> Option<Meaning> { self.reader.typing(&self.root, &question.texts, |it| offers::meaning(it, question)).flatten() }
    pub fn docs(&mut self, question: &Question, item: serde_json::Value) -> Option<Meaning> { self.reader.typing(&self.root, &question.texts, |it| offers::docs(it, question, item)).flatten() }

    // Is every name checked? After a change others can see, the map comes first, and then this
    pub fn sure(&self) -> bool { self.reader.sure() }
    pub fn settle(&mut self, go_on: impl Fn() -> bool) -> Result<(), String> { self.wrong |= self.reader.settle(&self.root, go_on)?; Ok(()) }

    pub fn compare(&mut self) -> Result<World, String> {
        let Some((map, texts)) = &self.last else { return Err("it isn't read yet".into()) };
        let (root, since, looked) = (self.root.as_path(), &self.since, &mut self.looked);
        alone(|| {
            let mut map = map.clone();
            let uses = compare::uses(&map);
            if looked.last().is_none() { looked.look(texts, &uses); } // the first time: from here on we know
            if let Some(commit) = git::clean(root, texts) { looked.at(commit, &uses); }
            let last = looked.last().filter(|_| *since == Since::Looked);
            let found = match last { Some(last) => Changes::from(root, &last.files, texts), None => Changes::read(root, since, texts) };
            compare::compare(&mut map, &found, texts);
            if !found.files.is_empty() { map.paths = compare::paths(&map, last.map(|l| &l.uses).or_else(|| found.commit.as_ref().and_then(|c| looked.uses(c)))); }
            map.choices = Choices {
                since: if found.trouble.is_empty() { since.clone() } else { Since::Commit }, git: found.commit.is_some() || git::diary(root).is_some(),
                main: git::main(root).map(|m| m.0), looked: looked.last().map(|l| l.when), undo: looked.before().map(|l| l.when), trouble: found.trouble, hidden: found.hidden,
            };
            World::new(map.with_saved_lines().checked(), texts.clone())
        }).ok_or("Strata made a mistake while it compared the two versions. That's a bug, and it's not your code".into())
    }

    pub fn order(&mut self, order: Order) {
        match (order, &self.last) {
            (Order::Since(since), _) => self.since = since,
            (Order::Looked, Some((map, texts))) => self.looked.look(texts, &compare::uses(map)),
            (Order::NotLooked, _) => self.looked.undo(),
            _ => {}
        }
    }
}

// On a thread of its own. What reads code for us never forgets a text it saw, until its thread ends: after a day of
// saving that's gigabytes. And if it ever stops halfway, only this stops. None: it did
fn alone<T: Send>(work: impl FnOnce() -> T + Send) -> Option<T> { thread::scope(|all| thread::Builder::new().stack_size(64 << 20).spawn_scoped(all, work).ok()?.join().ok()) }

// Reads it, and then keeps up with it by itself. A project you don't look at only says that it's behind, and catches up when you
// come back. `tell`: false when nobody listens anymore
pub fn watch(project: Project, orders: &Receiver<Order>, tell: impl Fn(News) -> bool + Clone + Send + 'static) {
    let mut it = Watch { seen: Seen::of(&project.root), compiler: Compiler::new(project.reader.careful()), project, tell, front: true, since: Instant::now(), behind: false, unchecked: true, notes: (0, 0), typed: None };
    let mut next = Some(Order::Read);
    loop {
        it.check();
        let news = match next.take() {
            Some(order) => { let order = newest(order, orders, &mut next); it.obey(order) }
            None => match orders.recv_timeout(it.pause()) {
                Ok(order) => { next = Some(order); continue }
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => if it.noted() { Some(News::Notes) } else if it.seen.touched(&it.project.root) { it.saved() } else { it.nothing_new(orders, &mut next) },
            },
        };
        let Some(news) = news else { continue };
        if !(it.tell)(news) || !it.project.sure() && !(it.tell)(News::Updating) { return }
    }
}

// You type faster than it can answer: only the last question counts
fn newest(mut order: Order, orders: &Receiver<Order>, next: &mut Option<Order>) -> Order {
    let quick = |o: &Order| matches!(o, Order::Offers(_) | Order::Meaning(_) | Order::Docs(..));
    while quick(&order) && let Ok(other) = orders.try_recv() {
        if std::mem::discriminant(&other) == std::mem::discriminant(&order) { order = other; } else { *next = Some(other); break }
    }
    order
}

// Each step gives back what there is to say. None: nothing, or nobody listens anymore, and then the orders stop too
struct Watch<T> {
    project: Project,
    tell: T,
    seen: Seen, // the files, as they were just before we read them
    front: bool, // you're looking at it
    since: Instant, // that's so since then
    behind: bool, // the files are newer than the map
    compiler: Compiler, // it works next to all this, and nothing here waits for it
    unchecked: bool, // it hasn't looked at this code yet
    typed: Option<Instant>, // the last time you wanted to know what fits
    notes: (u64, u64), // how `.strata` looks from outside: the last time, and when we said so
}

impl<T: Fn(News) -> bool + Clone + Send + 'static> Watch<T> {
    fn pause(&self) -> Duration { if !self.front { LOOK_AWAY } else if self.project.sure() || self.types() { LOOK } else { Duration::ZERO } }

    fn types(&self) -> bool { self.typed.is_some_and(|t| t.elapsed() < TYPING) }

    fn check(&mut self) {
        if !self.unchecked || !self.front { return }
        let Some((map, _)) = &self.project.last else { return };
        self.unchecked = false;
        let tell = self.tell.clone();
        self.compiler.start(&map.name, &self.project.root, self.project.reader.lock(), move |heard| tell(match heard { Heard::Begins => News::Checking, Heard::Done(found) => News::Checked(found) }));
    }

    fn obey(&mut self, order: Order) -> Option<News> {
        match order {
            // from the beginning, as if you had just opened it
            Order::Read => {
                self.project.forget();
                self.compiler.stop();
                self.unchecked = true;
                self.look();
                let words = if self.seen.files > MANY { format!("Reading {} files. This can take minutes. One part of the project is faster", self.seen.files) } else { "Reading the code…".into() };
                (self.tell)(News::Reading(words)).then(|| read(&mut self.project, "read"))
            }
            Order::Front(yes) => {
                (self.front, self.since) = (yes, Instant::now());
                if !yes || !self.behind { return None }
                self.seen.wait(&self.project.root);
                self.look();
                self.update()
            }
            Order::Story(file, first, last) => { self.story(file, first, last); None }
            Order::Offers(question) => { self.typed = Some(Instant::now()); let list = self.project.offers(&question); Some(News::Offers(question, list)) }
            Order::More(question, item) => { let edits = self.project.more(&question, item); Some(News::More(question, edits)) }
            Order::Meaning(question) => { let meaning = self.project.meaning(&question); Some(News::Meaning(question, meaning)) }
            Order::Docs(question, name, item) => { let meaning = self.project.docs(&question, item); Some(News::Docs(name, meaning)) }
            // not read yet? Then it counts when it is
            Order::Since(_) | Order::Looked | Order::NotLooked => { self.project.order(order); self.compare() }
        }
    }

    // which commits wrote these lines. Git needs a moment
    fn story(&self, file: String, first: usize, last: usize) {
        let Some((map, texts)) = &self.project.last else { return };
        // the lines you see are those of the file. What we have can be a bit older
        let late = map.files.iter().find(|f| f.path == file).and_then(|f| f.late.as_ref());
        let shown = |line: usize| late.map_or(line, |l| l.shown(line.saturating_sub(1)) + 1);
        let (root, texts, tell, from, to) = (self.project.root.clone(), texts.clone(), self.tell.clone(), shown(first), shown(last));
        thread::spawn(move || { let list = git::story(&root, &file, texts.get(&file).map_or("", String::as_str), from, to); tell(News::Story((file, first, last), list)) });
    }

    // The files are as we read them. Then there's time for the names we weren't sure about, until something else is more important
    fn nothing_new(&mut self, orders: &Receiver<Order>, next: &mut Option<Order>) -> Option<News> {
        if !self.front && self.since.elapsed() > REST { self.project.reader.rest(); }
        if !self.front || self.project.sure() || self.types() { return None }
        let (root, asked) = (self.project.root.clone(), RefCell::new(None));
        let done = self.project.settle(|| {
            if let Ok(order) = orders.try_recv() { *asked.borrow_mut() = Some(order); }
            asked.borrow().is_none() && !self.seen.touched(&root)
        });
        *next = asked.into_inner();
        match done {
            Ok(()) if !self.project.sure() => None,
            Ok(()) if self.project.wrong => Some(read(&mut self.project, "checked")),
            Ok(()) => Some(News::Sure),
            Err(why) => { self.project.forget(); Some(News::Problem(why)) } // the next time from the beginning
        }
    }

    // Somebody else's notes. Git writes one file after the other, so only when it's the same twice
    fn noted(&mut self) -> bool {
        let mut hash = DefaultHasher::new();
        let home = places::shared(&self.project.root);
        for folder in [home.join("notes"), home] {
            let mut list: Vec<PathBuf> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "txt")).collect();
            list.sort();
            for file in list { stamp(&file, &mut hash); }
        }
        let now = hash.finish();
        let (last, told) = self.notes;
        self.notes = (now, if now == last { now } else { told });
        now == last && now != told
    }

    // something looks different from outside
    fn saved(&mut self) -> Option<News> {
        self.seen.wait(&self.project.root);
        let now = Seen::of(&self.project.root);
        let (code, commit) = (now.code != self.seen.code, now.head != self.seen.head);
        if !self.front {
            // `seen` stays what we read: you can also change it back
            self.seen.outside = now.outside;
            if self.behind == (code || commit) { return None }
            self.behind = !self.behind;
            return Some(News::Changed(self.behind))
        }
        self.seen = now;
        if code { return self.update() }
        if commit { self.compare() } else { None } // only saved again, or changed back
    }

    // all of it is new for us, from here on
    fn look(&mut self) { (self.seen, self.behind) = (Seen::of(&self.project.root), false); }
    fn compare(&mut self) -> Option<News> { self.project.compare().ok().map(|world| News::Compared(Box::new(world))) }
    fn update(&mut self) -> Option<News> {
        if !(self.tell)(News::Updating) { return None }
        self.compiler.stop(); // it's looking at the old code
        self.unchecked = true;
        Some(read(&mut self.project, "updated"))
    }
}

fn read(project: &mut Project, how: &str) -> News {
    let start = Instant::now();
    match project.read() {
        Ok(world) => { println!("{}: {how} in {:.2} s", world.map.name, start.elapsed().as_secs_f32()); News::Ready(Box::new(world)) }
        Err(problem) => { eprintln!("{problem}"); News::Problem(problem) }
    }
}

// everything of the project that's on the map: how the files look from outside, and what's in them
struct Seen { outside: u64, code: u64, head: Option<String>, files: usize, diary: Option<PathBuf>, lock: Option<PathBuf> }

impl Seen {
    fn of(root: &Path) -> Self {
        let (files, diary) = (files(root), git::diary(root));
        // from outside first: whatever is saved from here on, we see the next time
        let outside = outside(&files, &diary);
        let mut code = DefaultHasher::new();
        for file in &files { (file, std::fs::read(file).ok()).hash(&mut code); }
        Self { outside, code: code.finish(), head: git::head(root), files: files.len(), diary, lock: git::lock(root) }
    }
    // Looking inside takes longer, so only when it looks different from outside
    fn touched(&self, root: &Path) -> bool { outside(&files(root), &self.diary) != self.outside }
    // An editor that saves all, or git that goes to another version, writes many files. All of them belong together
    fn wait(&self, root: &Path) {
        let (start, mut last) = (Instant::now(), outside(&files(root), &self.diary));
        while start.elapsed() < PATIENCE {
            thread::sleep(QUIET);
            let now = outside(&files(root), &self.diary);
            if now == last && !self.lock.as_ref().is_some_and(|l| l.exists()) { break }
            last = now;
        }
    }
}

// what Strata reads of it: the code, what cargo wants to know, the introduction and your notes
fn files(root: &Path) -> Vec<PathBuf> {
    let mut found = vec![Notes::file(root)];
    found.extend(SETUP.iter().map(|name| root.join(name)));
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let (name, path) = (entry.file_name(), entry.path());
            let name = name.to_string_lossy();
            if entry.file_type().is_ok_and(|t| t.is_dir()) { if name != "target" && !name.starts_with('.') { folders.push(path); } }
            else if name.ends_with(".rs") || name == "Cargo.toml" || (folder == root && name.eq_ignore_ascii_case("readme.md")) { found.push(path); }
        }
    }
    found.sort();
    found
}

// and what git writes down for each commit
fn outside(files: &[PathBuf], diary: &Option<PathBuf>) -> u64 {
    let mut hash = DefaultHasher::new();
    for file in files.iter().chain(diary) { stamp(file, &mut hash); }
    hash.finish()
}

fn stamp(path: &Path, hash: &mut DefaultHasher) {
    path.hash(hash);
    if let Ok(about) = path.metadata() { (about.len(), about.modified().ok()).hash(hash); }
}
