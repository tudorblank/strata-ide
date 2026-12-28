use std::sync::Arc;

use super::*;
use crate::map::meaning::Meaning;
use crate::side::file_view::Word;

// What a name is, when the mouse rests on it: in a file, on the map, and in the Block View. Names of the project show their code, that
// comes from the map. This is for all the others: what's from a library, and your variables. rust-analyzer knows those, and says it a
// moment later. By then the mouse can be somewhere else

const REST: f64 = 300.0; // milliseconds

#[derive(Default)]
pub(super) struct Hover {
    word: Option<Word>, // the mouse is on it
    due: Option<f64>,
    number: u64, // of the last question
    waits: bool, // for its answer
    stopped: bool, // you did something else in between
}

impl Hover {
    pub(super) fn due(&self) -> Option<f64> { self.due }
    // you do something else. It only comes back when the mouse moves again
    pub(super) fn stop(&mut self) { (self.due, self.waits, self.stopped) = (None, false, true); }
    pub(super) fn leave(&mut self) { *self = Self { number: self.number, ..Self::default() }; }
}

impl App {
    fn word_here(&self) -> Option<Word> {
        let (x, y) = self.mouse.filter(|_| self.ready && self.down.is_none() && !self.search.open && self.writing.is_none())?;
        let world = &self.view.world;
        if let Some((x, y)) = self.on_map(x, y) {
            let hit = self.view.hover;
            let id = hit.at.filter(|&id| self.view.plan.is_tile(id) && self.view.openness(id) > 0.5 && !self.moving && hit == Hit { at: hit.at, member: hit.member, ..Hit::default() })?;
            return self.files.word_on_map(world, self.view.plan.boxes[id].tile, self.view.cell(id, x, y))
        }
        match self.zones.at(x, y) {
            Some(zone) if zone.point != Point::None => None,
            Some(zone) if let Act::Write(id) = zone.act => self.files.word(&self.view, id, x, y),
            Some(zone) if zone.act == Act::None && self.dock.at(x, y).is_some_and(|p| p.front() == Pane::Blocks) => { let (tile, cell) = self.blocks.cell(&self.view, x, y)?; self.files.word_on_map(world, tile, cell) }
            _ => None,
        }
    }
    // `moved`: only then something new begins. What comes under the mouse by itself says nothing
    pub(super) fn rest_on_word(&mut self, moved: bool) {
        if !moved && self.hover.word.is_none() { return }
        let word = self.word_here();
        if word == self.hover.word {
            if moved && word.is_some() && std::mem::take(&mut self.hover.stopped) { self.hover.due = Some(self.now + REST); }
            return
        }
        self.hover.leave();
        if matches!(self.peek, Some((Peek::Meaning(_), ..))) { self.peek = None; }
        if moved && word.is_some() { (self.hover.word, self.hover.due) = (word, Some(self.now + REST)); }
    }
    // you rested there long enough
    pub(super) fn step_hover(&mut self) {
        if self.hover.due.take_if(|d| self.now >= *d).is_none() { return }
        let Some(word) = self.hover.word.clone() else { return };
        self.hover.number += 1;
        self.hover.waits = true;
        let texts = self.texts_with(&word.path);
        self.wishes.push(Wish::Meaning(Arc::new(Question { number: self.hover.number, path: word.path, line: word.line, byte: word.from, texts, wanted: false })));
    }
    pub(super) fn meant(&mut self, about: &Question, meaning: Option<Meaning>) {
        if !self.hover.waits || about.number != self.hover.number { return }
        self.hover.waits = false;
        if let (Some(meaning), Some((x, y))) = (meaning, self.mouse) { self.peek = Some((Peek::Meaning(meaning), x, y)); }
    }

    #[cfg(feature = "check")]
    pub fn waits_for_hover(&self) -> bool { self.hover.waits || self.hover.due.is_some() }
    #[cfg(feature = "check")]
    pub fn say_peek(&self) -> String { match &self.peek { None => "nothing".into(), Some((Peek::Code { tile, .. }, ..)) => format!("the code of {}", self.view.world.map.full(*tile)), Some((Peek::Meaning(m), ..)) => format!("[{}] {} | {}", m.place, m.code.join(" "), m.words.iter().map(Part::text).collect::<Vec<_>>().join(" / ")), Some((other, ..)) => format!("{other:?}") } }
}
