pub mod shared;
pub mod sticky;

use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::dock::Plan;
use crate::map::data::Since;
use crate::places;
use crate::view::layout::{check, Memory, Own};
use crate::yours::shared::{Boxes, new_id, Shared};
use crate::yours::sticky::Note;

// Your Strata project: everything you make yourself, and what Strata remembers for you. Only this part can change it, so nothing
// gets past undo, or past the file. It knows nothing about a window: it says what happened, and somebody else shows that
//
// Your notes are in the project itself, once you save them (shared.rs). Everything else is yours alone, in Strata's own folder: where
// you put boxes, where you were, and what you didn't save yet

const STEPS: usize = 60; // that many times you can undo
const PLACES: usize = 8; // where you were
const READ: usize = 20_000; // changes you've read. The oldest are forgotten
const SOON: f64 = 1500.0; // milliseconds until it's in the file, so not each letter is written down
const LATER: f64 = 8000.0; // it couldn't, so it tries again

// All of what's in the file
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    code: Memory,
    tests: Memory,
    places: Vec<(String, Option<usize>)>,
    pins: Vec<String>,
    windows: Option<Plan>, // which tabs are open, and where
    since: Since,
    read: Vec<u64>,
    notes: Vec<Note>,
    folds: HashMap<String, bool>,
    follows: bool, // your boxes are where the project has them
    met: bool, // you've seen where the project has them. So the next time it doesn't decide that for you
    inside: bool, // `notes` is how they were in the project, the last time we looked. No: they were never in there
    #[serde(skip_serializing_if = "Option::is_none")]
    draft: Option<Made>,
}

// What you made yourself. It's only in the file for good when you save. Until then it's in there as a draft, so a crash
// never costs you a note
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Made { code: HashMap<String, Own>, tests: HashMap<String, Own>, notes: Vec<Note>, follows: bool }

// how all of it was. `shown`: were you looking at the map with the tests
#[derive(Clone, PartialEq)]
struct Step { shown: bool, made: Made, when: f64 }

// what came in from the project
#[derive(Default, PartialEq, Debug)]
pub struct Came { pub notes: bool, pub boxes: bool }

#[derive(Default)]
pub struct Yours {
    pub now: f64, // whoever has this says what time it is
    kept: Kept,
    saved: Made, // how you saved it the last time
    pending: bool, // you made something since then
    file: Option<PathBuf>, // none: nothing is kept
    root: Option<PathBuf>, // of the project. None: nothing is written in there
    there: Shared, // what's in the project
    due: Option<f64>, // when it goes in the file. None: it's all in there
    locked: Option<String>, // why that file can't be touched
    said: Option<(String, bool)>, // about opening it, and is it bad
    steps: Vec<Step>,
    undone: Vec<Step>,
}

impl Yours {
    pub fn open(file: Option<PathBuf>, root: Option<PathBuf>) -> Self {
        let mut it = Self::default();
        match file.as_deref().map(read) {
            None | Some(Found::Nothing) => {}
            Some(Found::All(kept)) => it.kept = *kept,
            Some(Found::Broken(copy)) => it.said = Some((format!("Strata couldn’t read your notes and boxes. That file is still there, as {}", copy.display()), true)),
            Some(Found::Locked(why)) => {
                it.said = Some((format!("Strata can’t read your notes and boxes: {why}. It leaves that file alone, so what you make now isn’t kept"), true));
                it.locked = Some(why);
            }
        }
        (it.file, it.root) = (file, root);
        it.kept.code.check();
        it.kept.tests.check();
        named(&mut it.kept.notes);
        it.saved = it.made();
        // you didn't save it, and didn't throw it away either
        if let Some(mut draft) = it.kept.draft.take() {
            check(&mut draft.code);
            check(&mut draft.tests);
            named(&mut draft.notes);
            if draft != it.saved {
                it.put_back(draft);
                it.pending = true;
                it.said.get_or_insert(("What you didn’t save the last time is still here".into(), false));
            }
        }
        let new = it.root.is_some() && !it.kept.inside && !it.saved.notes.is_empty();
        match it.look() {
            Err(why) => { it.said.get_or_insert((format!("Strata can’t read the notes in this project. {why}"), true)); }
            Ok(_) if new => { it.said.get_or_insert(("Notes live in the project now. Save, and yours are in there too".into(), false)); }
            Ok(_) => {}
        }
        it
    }

    // What's in the project now? Somebody else can have changed it, or git did. What you both changed is put together, also in the
    // steps you can undo: or else going back would throw away what others made. Err: it can't be read, and then nothing changes
    pub fn look(&mut self) -> Result<Came, String> {
        let Some(root) = &self.root else { return Ok(Came::default()) };
        let there = shared::read(root)?;
        let base = if self.kept.inside { self.saved.notes.clone() } else { Vec::new() };
        for step in self.steps.iter_mut().chain(&mut self.undone) { step.made.notes = shared::merge(&base, &step.made.notes, &there).0; }
        let (notes, clash) = shared::merge(&base, &self.kept.notes, &there);
        if clash { self.said = Some(("Somebody else wrote in the same note. Both are there now".into(), false)); }
        let mut came = Came { notes: notes != self.kept.notes, boxes: false };
        let met = !std::mem::replace(&mut self.kept.inside, true) || came.notes || there.notes.iter().any(|n| !base.contains(n)) || there.notes.len() != base.len();
        self.kept.notes = notes;
        // in your order, so we can see if it's the same
        self.saved.notes = there.notes.clone();
        self.saved.notes.sort_by_key(|n| self.kept.notes.iter().position(|k| k.id == n.id).unwrap_or(usize::MAX));
        if there.boxes != self.there.boxes {
            // the first time, and you didn't arrange anything yourself? Then it's how they have it
            if there.boxes.is_some() && !std::mem::replace(&mut self.kept.met, true) && self.kept.code.own.is_empty() && self.kept.tests.own.is_empty() { (self.kept.follows, self.saved.follows) = (true, true); }
            came.boxes = self.kept.follows && there.boxes.is_some();
            let put = |follows: &mut bool, code: &mut HashMap<String, Own>, tests: &mut HashMap<String, Own>| match &there.boxes {
                Some(boxes) if *follows => (*code, *tests) = boxes.clone(),
                Some(_) => {}
                None => *follows = false, // nobody shares it anymore. It stays how you have it
            };
            put(&mut self.kept.follows, &mut self.kept.code.own, &mut self.kept.tests.own);
            for made in self.steps.iter_mut().chain(&mut self.undone).map(|s| &mut s.made).chain([&mut self.saved]) { put(&mut made.follows, &mut made.code, &mut made.tests); }
        }
        let boxes = there.boxes != self.there.boxes;
        self.there = there;
        self.pending = self.differs();
        if met || boxes { self.keep(); }
        Ok(came)
    }

    // something you should know about how it was opened, once
    pub fn said(&mut self) -> Option<(String, bool)> { self.said.take() }

    // --- what you make. All of it can be undone

    pub fn notes(&self) -> &[Note] { &self.kept.notes }
    pub fn pending(&self) -> bool { self.pending }
    pub fn can_undo(&self) -> bool { !self.steps.is_empty() }

    // Before you change something. Undo comes back to here
    pub fn step(&mut self, shown: bool) {
        self.steps.push(Step { shown, made: self.all(), when: self.now });
        if self.steps.len() > STEPS { self.steps.remove(0); }
        self.undone.clear();
    }
    // it came to nothing after all
    fn unstep(&mut self) { if self.steps.last().is_some_and(|s| s.made == self.all()) { self.steps.pop(); } }

    pub fn add_note(&mut self, mut note: Note) -> usize {
        note.id = new_id();
        note.shorten();
        self.kept.notes.push(note);
        self.changed();
        self.kept.notes.len() - 1
    }
    // While you type, drag or resize, this is called again and again. That's one step together, so whoever begins calls `step`
    pub fn change_note(&mut self, number: usize, change: impl FnOnce(&mut Note)) {
        let Some(note) = self.kept.notes.get_mut(number) else { return };
        let before = note.clone();
        change(note);
        note.shorten();
        if *note != before { self.changed(); }
    }
    pub fn remove_note(&mut self, number: usize) {
        if number >= self.kept.notes.len() { return }
        self.kept.notes.remove(number);
        self.changed();
    }
    // you're done writing in it. Nothing in there? Then it goes
    pub fn wrote(&mut self, number: usize) {
        if self.kept.notes.get(number).is_some_and(is_empty) { self.kept.notes.remove(number); }
        self.unstep();
        self.changed();
    }

    // you moved a box, or let go of one
    pub fn move_boxes(&mut self, shown: bool, change: impl FnOnce(&mut Memory)) {
        self.step(shown);
        self.kept.follows = false;
        change(self.memory(shown));
        self.changed();
    }
    // all of them back in Strata's order, on both maps
    pub fn tidy(&mut self, shown: bool) {
        self.step(shown);
        (self.kept.code, self.kept.tests, self.kept.follows) = Default::default();
        self.changed();
    }

    // Where your boxes are is yours alone, until you share it. Then it's in the project, for everybody who didn't move any themselves

    pub fn shares(&self) -> bool { self.there.boxes.is_some() }
    pub fn follows(&self) -> bool { self.kept.follows }
    pub fn moved_any(&self) -> bool { !self.kept.code.own.is_empty() || !self.kept.tests.own.is_empty() }
    // `share`: yours go in the project. Or else nobody's are in there anymore. That's a file, so undo doesn't change it back
    pub fn share(&mut self, share: bool) -> Result<(), String> {
        let Some(root) = self.root.clone() else { return Err("Nothing is written in this project".into()) };
        self.commit()?;
        let boxes: Option<Boxes> = share.then(|| (self.kept.code.own.clone(), self.kept.tests.own.clone()));
        shared::write_boxes(&root, boxes.as_ref()).map_err(|why| format!("Can’t save: {why}"))?;
        (self.there.boxes, self.kept.met) = (shared::read(&root)?.boxes, true);
        (self.kept.follows, self.saved.follows) = (share, share);
        if !share { for step in self.steps.iter_mut().chain(&mut self.undone) { step.made.follows = false; } }
        self.changed();
        Ok(())
    }
    // yours go where the project has them
    pub fn follow(&mut self, shown: bool) {
        let Some(boxes) = self.there.boxes.clone() else { return };
        self.step(shown);
        (self.kept.code.own, self.kept.tests.own) = boxes;
        self.kept.follows = true;
        self.changed();
    }
    // Strata puts everything in its place. New code needs one too, and you didn't do that: so there's nothing to undo, and nothing to save
    pub fn lay_out<T>(&mut self, shown: bool, lay_out: impl FnOnce(&mut Memory) -> T) -> T {
        let (memory, saved) = if shown { (&mut self.kept.tests, &mut self.saved.tests) } else { (&mut self.kept.code, &mut self.saved.code) };
        let same = memory.own == *saved;
        let done = lay_out(memory);
        if same { saved.clone_from(&memory.own); }
        if self.pending { self.pending = self.differs(); }
        self.keep();
        done
    }

    // the map you were looking at when you did what's undone next
    pub fn next_undo(&self, back: bool) -> Option<bool> { if back { self.steps.last() } else { self.undone.last() }.map(|s| s.shown) }
    // and when that was
    pub fn when(&self, back: bool) -> Option<f64> { if back { self.steps.last() } else { self.undone.last() }.map(|s| s.when) }
    // `back`: or not after all. true: boxes moved
    pub fn undo(&mut self, back: bool) -> bool {
        let Some(to) = (if back { self.steps.pop() } else { self.undone.pop() }) else { return false };
        let now = Step { shown: to.shown, made: self.all(), when: to.when };
        let moved = now.made.code != to.made.code || now.made.tests != to.made.tests;
        if back { self.undone.push(now); } else { self.steps.push(now); }
        self.put_back(to.made);
        self.changed();
        moved
    }

    fn memory(&mut self, shown: bool) -> &mut Memory { if shown { &mut self.kept.tests } else { &mut self.kept.code } }
    fn all(&self) -> Made { Made { code: self.kept.code.own.clone(), tests: self.kept.tests.own.clone(), notes: self.kept.notes.clone(), follows: self.kept.follows } }
    // the same, without a note you haven't written anything in yet
    fn made(&self) -> Made { let mut all = self.all(); all.notes.retain(|n| !is_empty(n)); all }
    fn put_back(&mut self, made: Made) { (self.kept.code.own, self.kept.tests.own, self.kept.notes, self.kept.follows) = (made.code, made.tests, made.notes, made.follows); }
    // is it still what you saved? Undo it all, and it is
    fn differs(&self) -> bool { self.kept.follows != self.saved.follows || self.kept.code.own != self.saved.code || self.kept.tests.own != self.saved.tests || !self.kept.notes.iter().filter(|n| !is_empty(n)).eq(&self.saved.notes) }
    fn changed(&mut self) { self.pending = self.differs(); self.keep(); }

    // --- what Strata remembers for you. There's nothing to save or undo about it

    pub fn since(&self) -> Since { self.kept.since.clone() }
    pub fn compare_with(&mut self, since: Since) { self.kept.since = since; self.keep(); }

    pub fn places(&self) -> &[(String, Option<usize>)] { &self.kept.places }
    pub fn been(&mut self, key: String, line: Option<usize>) {
        self.kept.places.retain(|p| p.0 != key);
        self.kept.places.insert(0, (key, line));
        self.kept.places.truncate(PLACES);
        self.keep();
    }

    pub fn pins(&self) -> &[String] { &self.kept.pins }
    pub fn pin(&mut self, keys: Vec<String>) { self.kept.pins = keys; self.keep(); }

    pub fn windows(&self) -> Option<&Plan> { self.kept.windows.as_ref() }
    pub fn put_windows(&mut self, plan: Plan) { if self.kept.windows.as_ref() != Some(&plan) { self.kept.windows = Some(plan); self.keep(); } }

    // is this section open? None: you never touched it
    pub fn fold(&self, name: &str) -> Option<bool> { self.kept.folds.get(name).copied() }
    pub fn set_fold(&mut self, name: String, open: bool) { self.kept.folds.insert(name, open); self.keep(); }

    // the changes you understand
    pub fn read(&self) -> &[u64] { &self.kept.read }
    // gives back the ones it had to forget
    pub fn set_read(&mut self, mark: u64, read: bool) -> Vec<u64> {
        self.kept.read.retain(|m| *m != mark);
        if read { self.kept.read.push(mark); }
        self.keep();
        let many = self.kept.read.len().saturating_sub(READ);
        self.kept.read.drain(..many).collect()
    }

    // --- the file

    pub fn place(&self) -> String { self.file.as_ref().map_or(String::new(), |f| f.display().to_string()) }
    // where your notes are for everybody
    pub fn home(&self) -> Option<PathBuf> { self.root.as_ref().map(|r| places::shared(r)) }
    // notes in the project that this Strata can't read
    pub fn odd(&self) -> usize { self.there.odd.len() }
    fn keep(&mut self) { self.due.get_or_insert(self.now + SOON); }
    // when it wants to go in the file by itself
    pub fn due(&self) -> Option<f64> { self.due }

    // You saved your project: now your notes are in there. Err: it couldn't, and then it still waits. What's in the project is safe then,
    // and only the rest isn't. true: it's the first time there's something of Strata in this project
    pub fn commit(&mut self) -> Result<bool, String> {
        let trouble = |why: String| format!("Can’t save: {why}");
        self.look().map_err(trouble)?;
        let made = self.made();
        let mut first = false;
        if let Some(root) = &self.root {
            let done = shared::write(root, &self.there, &made.notes);
            // also when it stopped halfway
            if let Ok(there) = shared::read(root) { self.there.notes = there.notes; }
            first = done.map_err(trouble)?;
        }
        let before = std::mem::replace(&mut self.saved, made);
        self.pending = false;
        self.keep();
        let done = self.write();
        if done.is_err() { self.saved = if self.root.is_some() { Made { notes: self.saved.notes.clone(), ..before } } else { before }; self.changed(); }
        done.map(|()| first)
    }
    // back to how you saved it
    pub fn forget(&mut self) {
        self.put_back(self.saved.clone());
        self.changed();
    }
    // Writes down how everything is, and what you didn't save yet as a draft. Err: it couldn't. It tries again later, if that can help
    pub fn write(&mut self) -> Result<(), String> {
        if self.due.take().is_none() { return Ok(()) }
        let Some(file) = &self.file else { return Ok(()) };
        let mut out = self.kept.clone();
        if self.pending { out.draft = Some(self.made()); }
        (out.code.own, out.tests.own, out.notes, out.follows) = (self.saved.code.clone(), self.saved.tests.clone(), self.saved.notes.clone(), self.saved.follows);
        let done = match &self.locked {
            Some(why) => Err(why.clone()),
            None => serde_json::to_string(&out).map_err(|e| e.to_string()).and_then(|text| places::keep(file, &text).map_err(|e| e.to_string())),
        };
        // a locked file stays locked: saying so once for each change is enough
        done.map_err(|why| { if self.locked.is_none() { self.due = Some(self.now + LATER); } format!("Can’t save: {why}") })
    }
}

fn is_empty(note: &Note) -> bool { note.text.trim().is_empty() }
// from a file. The first ones didn't have a name yet
fn named(notes: &mut [Note]) { for note in notes { note.repair(); if note.id.is_empty() { note.id = new_id(); } } }

enum Found { Nothing, All(Box<Kept>), Broken(PathBuf), Locked(String) }

// Your notes are in there. So a file that can't be read is never written over: either there's a copy of it first, or it's left alone
fn read(file: &Path) -> Found {
    let bytes = match std::fs::read(file) {
        Ok(bytes) => bytes,
        Err(why) if why.kind() == ErrorKind::NotFound => return Found::Nothing,
        Err(why) => return Found::Locked(why.to_string()),
    };
    if let Ok(kept) = serde_json::from_slice(&bytes) { return Found::All(kept) }
    // an older copy can have other notes in it
    let copies = std::iter::once("broken.json".to_string()).chain((2..1000).map(|n| format!("broken-{n}.json"))).map(|end| file.with_extension(end));
    for copy in copies {
        match std::fs::read(&copy) {
            Ok(old) if old == bytes => return Found::Broken(copy),
            Ok(_) => {}
            Err(_) => return match places::keep_bytes(&copy, &bytes) { Ok(()) => Found::Broken(copy), Err(why) => Found::Locked(why.to_string()) },
        }
    }
    Found::Locked("there are too many broken copies of it".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dock::Kept as Tab;

    fn place(name: &str) -> PathBuf { std::env::temp_dir().join(format!("strata-{name}-{}", std::process::id())).join("shop.json") }
    fn note(text: &str) -> Note { Note { text: text.into(), wide: sticky::WIDE, k: 1.0, ..Note::default() } }
    fn gone(file: &Path) { let _ = std::fs::remove_dir_all(file.parent().unwrap()); }

    #[test]
    fn what_you_made_comes_back() {
        let file = place("kept");
        let open = || Yours::open(Some(file.clone()), None);
        let mut it = open();
        assert!(it.said().is_none());
        it.add_note(note("ask about the cart\nă"));
        it.set_fold("Calls".into(), false);
        let plan = Plan::Split(false, vec![(0.6, Plan::Place(vec![Tab::Graph], 0)), (0.4, Plan::Place(vec![Tab::File("src/cart.rs".into(), 12)], 0))]);
        it.put_windows(plan.clone());
        assert!(it.pending() && it.write().is_ok());
        // you didn't save, and it stopped: it's back, and still not saved
        let mut again = open();
        assert!(again.pending() && again.notes() == it.notes() && again.fold("Calls") == Some(false));
        assert_eq!(again.windows(), Some(&plan));
        assert!(again.said().is_some_and(|s| !s.1));
        assert!(again.commit().is_ok() && !again.pending());
        let mut saved = open();
        assert!(!saved.pending() && saved.notes() == it.notes());
        // something else, and not that after all
        saved.change_note(0, |n| n.text = "never mind".into());
        assert!(saved.pending() && saved.write().is_ok());
        saved.forget();
        assert!(!saved.pending() && saved.write().is_ok());
        let last = open();
        assert!(!last.pending() && last.notes() == it.notes());
        // an older file has no notes in it
        std::fs::write(&file, r#"{"read":[5]}"#).unwrap();
        assert!(open().notes().is_empty() && open().read() == [5]);
        gone(&file);
    }

    #[test]
    fn a_file_it_cant_read_isnt_lost() {
        let file = place("broken");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        // also when that happens again, and when it isn't even text
        for (n, bytes) in [b"{\"notes\": my hand slipped".as_slice(), b"{\"notes\": \xFF\xFE", b""].into_iter().enumerate() {
            std::fs::write(&file, bytes).unwrap();
            let mut it = Yours::open(Some(file.clone()), None);
            assert!(it.said().is_some_and(|s| s.1));
            it.add_note(note("new"));
            assert!(it.write().is_ok());
            let copy = file.with_extension(if n == 0 { "broken.json".into() } else { format!("broken-{}.json", n + 1) });
            assert_eq!(std::fs::read(copy).unwrap(), bytes);
        }
        gone(&file);
    }

    // it's there, but it can't be opened. A folder is the way to get that on every system
    #[test]
    fn a_file_it_cant_open_is_left_alone() {
        let file = place("locked");
        std::fs::create_dir_all(&file).unwrap();
        let mut it = Yours::open(Some(file.clone()), None);
        assert!(it.said().is_some_and(|s| s.1));
        it.add_note(note("x"));
        assert!(it.write().is_err() && it.commit().is_err());
        assert!(it.write().is_err() && it.due().is_none()); // it doesn't go on about it
        assert!(it.pending() && file.is_dir());
        gone(&file);
    }

    #[test]
    fn no_room_to_save_and_it_says_so() {
        let file = place("full");
        let folder = file.parent().unwrap().to_path_buf();
        let mut it = Yours::open(Some(file), None);
        std::fs::write(&folder, "a file, where the folder has to be").unwrap();
        it.add_note(note("x"));
        assert!(it.commit().is_err());
        assert!(it.due().is_some() && it.pending()); // it tries again, and it still isn't saved
        std::fs::remove_file(folder).unwrap();
    }

    #[test]
    fn undo_brings_back_both_maps() {
        let mut it = Yours::open(None, None);
        let own = || HashMap::from([("shop".to_string(), Own::default())]);
        for shown in [false, true] { it.move_boxes(shown, |m| m.own = own()); }
        it.tidy(false);
        assert!(it.kept.code.own.is_empty() && it.kept.tests.own.is_empty() && !it.pending());
        assert_eq!(it.next_undo(true), Some(false));
        assert!(it.undo(true) && it.kept.code.own == own() && it.kept.tests.own == own());
        assert!(it.undo(false) && it.kept.tests.own.is_empty());
        while it.next_undo(true).is_some() { it.undo(true); }
        assert!(!it.pending() && !it.can_undo() && !it.undo(true));
    }

    #[test]
    fn a_note_you_didnt_write_is_nothing() {
        let mut it = Yours::open(None, None);
        it.step(false);
        let n = it.add_note(note(" \n"));
        assert!(!it.pending());
        it.wrote(n);
        assert!(it.notes().is_empty() && !it.can_undo());
        for number in [0, 9] { it.remove_note(number); it.wrote(number); it.change_note(number, |_| unreachable!()); }
    }

    #[test]
    fn strata_makes_room_and_thats_not_your_work() {
        let mut it = Yours::open(None, None);
        it.lay_out(false, |m| { m.own.insert("new".into(), Own::default()); });
        assert!(!it.pending() && !it.can_undo());
    }

    // --- in the project

    fn project(name: &str) -> PathBuf { let p = std::env::temp_dir().join(format!("strata-inside-{name}-{}", std::process::id())); let _ = std::fs::remove_dir_all(&p); std::fs::create_dir_all(&p).unwrap(); p }
    fn texts(it: &Yours) -> Vec<&str> { let mut all: Vec<&str> = it.notes().iter().map(|n| n.text.as_str()).collect(); all.sort(); all }
    fn moved(shop: f64) -> impl FnOnce(&mut Memory) { move |m| { let mut own = Own::default(); own.set("shop", [shop, 0.0, 9.0, 9.0, 1.0]); m.own = HashMap::from([(String::new(), own)]); } }

    #[test]
    fn somebody_else_sees_your_notes() {
        let root = project("two");
        let (mine, other) = (place("mine"), place("other"));
        let open = |file: &PathBuf| Yours::open(Some(file.clone()), Some(root.clone()));
        let mut me = open(&mine);
        me.add_note(note("ask about the cart"));
        assert!(me.write().is_ok() && !places::shared(&root).exists()); // not before you save
        assert_eq!(me.commit(), Ok(true));
        let mut you = open(&other);
        assert!(texts(&you) == ["ask about the cart"] && !you.pending() && you.said().is_none());
        // we both do something, and nobody closes Strata
        you.step(false);
        you.add_note(note("it's fine"));
        assert_eq!(you.commit(), Ok(false));
        me.step(false);
        me.change_note(0, |n| n.text = "ask about the till".into());
        assert_eq!(me.look(), Ok(Came { notes: true, boxes: false }));
        assert!(me.pending() && texts(&me) == ["ask about the till", "it's fine"]);
        // undo takes back what I did, and not what you did
        me.undo(true);
        assert!(texts(&me) == ["ask about the cart", "it's fine"] && !me.pending());
        me.undo(false);
        assert!(me.commit().is_ok() && you.look().is_ok() && texts(&you) == ["ask about the till", "it's fine"] && !you.pending());
        you.undo(true);
        assert_eq!(texts(&you), ["ask about the till"]);
        // both in the same one
        you.undo(false);
        for (it, text) in [(&mut me, "me"), (&mut you, "you")] { let n = it.notes().iter().position(|n| n.text.contains("till")).unwrap(); it.change_note(n, |n| n.text = text.into()); }
        assert!(me.commit().is_ok() && you.commit().is_ok() && you.said().is_some() && me.look().is_ok());
        assert!(texts(&me) == ["it's fine", "me", "you"] && texts(&you) == texts(&me));
        // looking again and again changes nothing
        for it in [&mut me, &mut you] { for _ in 0..3 { assert_eq!(it.look(), Ok(Came::default())); } assert!(!it.pending()); }
        for file in [mine, other] { gone(&file); }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn older_notes_go_in_when_you_save() {
        let (root, file) = (project("old"), place("old"));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, r#"{"notes":[{"text":"from before","on":["shop"],"x":1.0,"y":2.0,"k":1.0,"wide":230.0,"high":0.0,"ink":1}]}"#).unwrap();
        let mut it = Yours::open(Some(file.clone()), Some(root.clone()));
        assert!(it.pending() && it.said().is_some() && !places::shared(&root).exists());
        assert!(it.write().is_ok());
        let mut it = Yours::open(Some(file.clone()), Some(root.clone())); // not saved, and still there
        assert!(it.pending() && texts(&it) == ["from before"]);
        assert!(it.commit().is_ok());
        let it = Yours::open(None, Some(root.clone()));
        assert!(!it.pending() && texts(&it) == ["from before"]);
        gone(&file);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_project_you_cant_write_in() {
        let (root, file) = (project("shut"), place("shut"));
        let mut it = Yours::open(Some(file.clone()), Some(root.clone()));
        it.add_note(note("x"));
        std::fs::write(places::shared(&root), "a file, where the folder has to be").unwrap();
        assert!(it.look().is_err() && it.commit().is_err() && it.pending() && it.write().is_ok());
        // it's kept, and goes in later
        let mut it = Yours::open(Some(file.clone()), Some(root.clone()));
        assert!(it.said().is_some_and(|s| !s.0.is_empty()) && texts(&it) == ["x"]);
        std::fs::remove_file(places::shared(&root)).unwrap();
        assert!(it.commit() == Ok(true) && !it.pending());
        // the whole project is gone for a moment: that's not the same as nobody having notes
        let away = root.with_extension("away");
        std::fs::rename(&root, &away).unwrap();
        assert!(it.look().is_err() && texts(&it) == ["x"]);
        std::fs::rename(&away, &root).unwrap();
        assert!(it.look() == Ok(Came::default()) && texts(&it) == ["x"]);
        gone(&file);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn boxes_are_yours_until_you_share_them() {
        let root = project("boxes");
        let open = || Yours::open(None, Some(root.clone()));
        let (mut me, mut you) = (open(), open());
        me.move_boxes(false, moved(1.0));
        assert!(me.commit().is_ok() && !places::shared(&root).exists());
        assert!(me.share(true).is_ok() && me.follows() && !me.pending());
        // you have none of your own: then you get mine. And you keep getting them
        assert_eq!(you.look(), Ok(Came { notes: false, boxes: true }));
        assert!(you.follows() && you.kept.code.own == me.kept.code.own && !you.pending());
        me.move_boxes(false, moved(2.0));
        assert!(!me.follows() && me.share(true).is_ok() && you.look().is_ok_and(|c| c.boxes) && you.kept.code.own == me.kept.code.own);
        // from here on you do it your way, and mine don't change that
        you.move_boxes(false, moved(5.0));
        me.move_boxes(false, moved(3.0));
        assert!(me.share(true).is_ok() && you.look() == Ok(Came::default()) && you.kept.code.own != me.kept.code.own);
        // not after all: then it's how the project has it now, not how it was
        you.undo(true);
        assert!(you.follows() && you.kept.code.own == me.kept.code.own);
        you.undo(false);
        you.follow(false);
        assert!(you.follows() && you.kept.code.own == me.kept.code.own);
        // nobody shares it anymore, and nothing on your map moves
        assert!(me.share(false).is_ok() && !me.follows() && !me.shares() && !places::shared(&root).exists());
        assert!(you.look() == Ok(Came::default()) && !you.follows() && you.kept.code.own == me.kept.code.own);
        std::fs::remove_dir_all(root).unwrap();
    }
}
