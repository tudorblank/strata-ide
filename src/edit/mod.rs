pub mod buffer;
pub mod code;
pub mod find;
pub mod merge;
pub mod pen;

use std::ops::Range;

use crate::edit::buffer::{Buffer, Change};

// Writing in a text: cursors, what each key does to it, and the way back. It knows nothing about a window, a disk or a map: a text goes
// in, and a changed text comes out. So all of it can be tried without any of those

const PAUSE: f64 = 1200.0; // milliseconds. What you type after that is another step to undo
const STEPS: usize = 5000;
pub const MOST: usize = 10_000; // cursors

// `from`: where you began to select, `to`: where the cursor is. The same place? Then nothing is selected
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cursor { pub from: usize, pub to: usize, want: Option<usize> } // `want`: the column it goes back to, past a short line

impl Cursor {
    pub fn at(at: usize) -> Self { Self { from: at, to: at, want: None } }
    pub fn over(from: usize, to: usize) -> Self { Self { from, to, want: None } }
    pub fn range(&self) -> Range<usize> { self.from.min(self.to)..self.from.max(self.to) }
    pub fn empty(&self) -> bool { self.from == self.to }
}

// Never none, from the first to the last, and never on top of each other
#[derive(Clone, PartialEq, Debug)]
pub struct Cursors {
    pub list: Vec<Cursor>,
    pub main: usize, // the last one you made: that one you keep seeing
    pub within: Option<Range<usize>>, // you write in this piece, and the rest of the text stays as it is
    closers: Vec<usize>, // brackets that came by themselves. Type them, and you only go past them
    whole: bool, // it began with a word, so the next one is a whole word too
    grown: Vec<Vec<Cursor>>, // how it was, before you selected more and more around it
}

impl Default for Cursors { fn default() -> Self { Self::one(Cursor::at(0)) } }

impl Cursors {
    pub fn one(cursor: Cursor) -> Self { Self { list: vec![cursor], main: 0, within: None, closers: Vec::new(), whole: false, grown: Vec::new() } }
    pub fn main(&self) -> Cursor { self.list[self.main.min(self.list.len() - 1)] }
    pub fn many(&self) -> bool { self.list.len() > 1 }
    pub fn selects(&self) -> bool { self.list.iter().any(|c| !c.empty()) }

    // `main`: which of these is the last one you made
    pub fn set(&mut self, mut list: Vec<Cursor>, main: usize) {
        if list.is_empty() { return }
        if let Some(r) = &self.within { for c in &mut list { (c.from, c.to) = (c.from.clamp(r.start, r.end), c.to.clamp(r.start, r.end)); } }
        let last = list[main.min(list.len() - 1)];
        list.sort_by_key(|c| (c.range().start, c.range().end));
        let mut out: Vec<Cursor> = Vec::with_capacity(list.len());
        for c in list {
            if let Some(before) = out.last_mut() {
                let (a, b) = (before.range(), c.range());
                if b.start < a.end || b.start == a.end && (a.is_empty() || b.is_empty()) {
                    let (start, end) = (a.start, a.end.max(b.end));
                    // it still goes the way it went
                    let forward = if a.is_empty() { c.from <= c.to } else { before.from <= before.to };
                    *before = if start == end { Cursor { want: before.want.or(c.want), ..Cursor::at(start) } } else if forward { Cursor::over(start, end) } else { Cursor::over(end, start) };
                    continue
                }
            }
            out.push(c);
        }
        self.main = out.iter().position(|c| { let r = c.range(); r.start <= last.to && last.to <= r.end }).unwrap_or(0);
        if out.len() > MOST { out.truncate(MOST); self.main = self.main.min(MOST - 1); }
        self.list = out;
    }
    // the piece gets longer or shorter along with what's in it
    fn stretch(&mut self, change: &Change) { if let Some(r) = &mut self.within { let start = change.follow_start(r.start); *r = start..change.follow(r.end, true).max(start); } }
    // somebody else changed the text: they stay at the same letters
    pub fn follow(&mut self, change: &Change) {
        self.stretch(change);
        let list = self.list.iter().map(|c| { let r = c.range(); let (a, b) = (change.follow(r.start, !c.empty()), change.follow(r.end, false)); let b = b.max(a); if c.from <= c.to { Cursor::over(a, b) } else { Cursor::over(b, a) } }).collect();
        self.closers = self.closers.iter().map(|&at| change.follow(at, true)).collect();
        self.grown.clear();
        self.set(list, self.main);
    }
    // they were in another text, so they can be anywhere in this one
    pub fn fit(&mut self, text: &Buffer) {
        if let Some(r) = &mut self.within { let start = text.safe(r.start); *r = start..text.safe(r.end).max(start); }
        let list = self.list.iter().map(|c| Cursor::over(text.safe(c.from), text.safe(c.to))).collect();
        self.closers.clear();
        self.grown.clear();
        self.set(list, self.main);
    }
}

// what you did, so it can say so when you undo it
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum How { Typed, Erased, Line, Pasted, Cut, Indented, Moved, Copied, Comment, Replaced, Formatted, Taken, Also, Outside, Together }

struct Step { parts: Vec<Change>, before: Cursors, after: Cursors, how: How, when: f64, began: f64 }

impl Step {
    // "typed `let`"
    fn name(&self) -> String {
        let first = || self.parts.first().and_then(|c| c.0.first());
        let many = self.parts.last().map_or(0, |c| c.0.len());
        let short = |text: String| {
            let line = text.split('\n').map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
            let cut: String = line.chars().take(32).collect();
            if cut.is_empty() { None } else if cut.len() < text.trim().len() { Some(format!("“{cut}…”")) } else { Some(format!("“{cut}”")) }
        };
        let places = if many > 1 { format!(", in {many} places") } else { String::new() };
        match self.how {
            // many cursors? Then what the first one did
            How::Typed => { let words: String = self.parts.iter().filter_map(|c| c.0.first()).map(|s| s.new.as_str()).collect(); short(words).map_or("typed a space".into(), |w| format!("typed {w}{places}")) }
            // the last letter went first
            How::Erased => { let words: String = self.parts.iter().rev().filter_map(|c| c.0.first()).map(|s| s.old.as_str()).collect(); short(words).map_or("deleted a space".into(), |w| format!("deleted {w}{places}")) }
            How::Pasted => short(first().map(|s| s.new.clone()).unwrap_or_default()).map_or("pasted".into(), |w| format!("pasted {w}")),
            How::Cut => short(first().map(|s| s.old.clone()).unwrap_or_default()).map_or("cut".into(), |w| format!("cut {w}")),
            How::Line => "a new line".into(),
            How::Indented => "moved lines left or right".into(),
            How::Moved => "moved lines up or down".into(),
            How::Copied => "made a copy of lines".into(),
            How::Comment => "a comment".into(),
            How::Replaced => if many == 1 { "replaced it once".into() } else { format!("replaced it {many} times") },
            How::Formatted => "formatted the file".into(),
            How::Taken => short(first().map(|s| s.new.clone()).unwrap_or_default()).map_or("a suggestion".into(), |w| format!("the suggestion {w}{places}")),
            How::Also => "a `use` line".into(),
            How::Outside => "a change from outside Strata".into(),
            How::Together => "put your changes and those from outside together".into(),
        }
    }
}

// a text, and everything that happened to it
#[derive(Default)]
pub struct Doc {
    pub text: Buffer,
    done: Vec<Step>,
    undone: Vec<Step>,
    news: Vec<Change>, // for whoever shows it
    split: bool, // the next letter begins a new step
    pub version: u64, // another number is another text
}

impl Doc {
    pub fn new(text: Buffer) -> Self { Self { text, ..Self::default() } }

    pub fn change(&mut self, change: Change, before: Cursors, after: &Cursors, how: How, now: f64) {
        if change.0.iter().all(|s| s.old == s.new) { return }
        self.text.apply(&change);
        self.version += 1;
        self.news.push(change.clone());
        self.undone.clear();
        let first = |c: &Change| c.0.first().map(|s| (s.old.clone(), s.new.clone())).unwrap_or_default();
        let more = (!std::mem::take(&mut self.split) && matches!(how, How::Typed | How::Erased) || how == How::Also) && self.done.last().is_some_and(|last| {
            // a new word is a new step
            let space = |text: &str, end: bool| if end { text.ends_with(char::is_whitespace) } else { text.starts_with(char::is_whitespace) };
            let (was, is) = (last.parts.last().map(first).unwrap_or_default(), first(&change));
            let word = how == How::Typed && space(&was.1, true) && !space(&is.1, false);
            // what a suggestion needs somewhere else belongs to it. That comes a moment later
            if how == How::Also { return last.how == How::Taken }
            last.how == how && now - last.when < PAUSE && last.after.list == before.list && !word
        });
        match self.done.last_mut().filter(|_| more) {
            Some(last) => { last.parts.push(change); last.after = after.clone(); last.when = now; }
            None => self.done.push(Step { parts: vec![change], before, after: after.clone(), how, when: now, began: now }),
        }
        if self.done.len() > STEPS { self.done.remove(0); }
    }
    // what you type next is another step
    pub fn pause(&mut self) { self.split = true; }

    // `back`: or not after all. Gives back where the cursors were, and what it was
    pub fn undo(&mut self, back: bool) -> Option<(Cursors, String)> {
        let step = if back { self.done.pop() } else { self.undone.pop() }?;
        let parts: Vec<Change> = if back { step.parts.iter().rev().map(Change::back).collect() } else { step.parts.clone() };
        for part in parts { self.text.apply(&part); self.news.push(part); }
        (self.split, self.version) = (true, self.version + 1);
        let (cursors, name) = (if back { step.before.clone() } else { step.after.clone() }, step.name());
        if back { self.undone.push(step); } else { self.done.push(step); }
        Some((cursors, name))
    }
    // when you did what's undone next, or done again next. Not what came from outside: that wasn't you
    pub fn when(&self, back: bool) -> Option<f64> { if back { self.done.last() } else { self.undone.last() }.filter(|s| !matches!(s.how, How::Outside | How::Together)).map(|s| s.began) }

    // what happened since somebody asked for its news
    pub fn fresh(&self) -> &[Change] { &self.news }
    // the same, and now they know
    pub fn news(&mut self) -> Vec<Change> { std::mem::take(&mut self.news) }
}
