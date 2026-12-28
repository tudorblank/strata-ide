use std::ops::Range;

use super::*;
use crate::edit::pen::{Move, Pen};
use crate::places::{System, SYSTEM};
use crate::ui::Seek;

// Writing in a file: which key and which click does what. The keys are the ones of VS Code on this system. What they do is up to edit/

const BLINK: f64 = 530.0; // milliseconds
const CALM: f64 = 10_000.0; // you did nothing for so long: then it stops blinking, and the window has nothing to do
const TWICE: f64 = 400.0;

// how much a drag takes along
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum By { Letter, Word, Line, Block }

impl App {
    pub(super) fn file_here(&self) -> Option<u64> { if let Some(id) = self.box_here() { return Some(id) } match self.dock.focused().front() { Pane::File(id) if self.ready && self.files.cursors(id).is_some() => Some(id), _ => None } }
    // the file that gets what you type. None: the keys are for the map
    pub fn pen(&self) -> Option<u64> { if !self.in_text || self.search.open || self.writing.is_some() || self.finds() { None } else { self.file_here() } }
    // the bar that finds words gets it
    pub(super) fn finds(&self) -> bool { self.finder.open && self.finder.focus && !self.search.open && self.writing.is_none() && self.file_here().is_some() }

    pub(super) fn edit<T>(&mut self, id: u64, what: impl FnOnce(&mut Pen) -> T) -> Option<T> {
        self.hide();
        self.touched = self.now;
        let version = |app: &Self| app.files.opened.get(app.files.path(id)).map(|f| f.doc.version);
        let was = version(self);
        let done = self.files.write(&self.view, id, self.now, what);
        self.wrote |= version(self) != was;
        done
    }
    pub fn typed_half(&mut self, words: &str) { self.half = words.into(); self.touched = self.now; }
    pub(super) fn blinks(&self) -> bool { let past = self.now - self.touched; past > CALM || (past / BLINK) as u64 % 2 == 0 }
    pub(super) fn next_blink(&self) -> Option<f64> {
        let past = (self.now - self.touched).max(0.0);
        ((self.pen().is_some() || self.finds()) && past < CALM).then(|| self.touched + ((past / BLINK).floor() + 1.0) * BLINK + 1.0)
    }

    // --- keys. false: that one isn't for the text

    pub(super) fn key_in_text(&mut self, id: u64, key: Press, held: Held) -> bool {
        let Held { ctrl, shift, alt } = held;
        let mac = SYSTEM == System::Mac;
        let (word, line) = if mac { (alt, ctrl) } else { (ctrl, false) };
        let go = |app: &mut Self, to: Move| { app.edit(id, |p| p.go(to, shift)); true };
        match key {
            Press::Left | Press::Right => {
                let on = key == Press::Right;
                if alt && !ctrl && !mac { if shift { self.edit(id, |p| if on { p.more() } else { p.less_again() }); } return shift } // without Shift: back to where you were
                go(self, match (on, word, line) { (true, _, true) => Move::End, (false, _, true) => Move::Start, (true, true, _) => Move::WordRight, (false, true, _) => Move::WordLeft, (true, ..) => Move::Right, _ => Move::Left })
            }
            Press::Up | Press::Down => {
                let down = key == Press::Down;
                let linux = SYSTEM == System::Linux;
                let copies = if linux { ctrl && shift && alt } else { shift && alt && !ctrl };
                let beside = ctrl && alt && !shift || linux && !copies && shift && (ctrl || alt);
                if copies { self.edit(id, |p| p.copy_lines(down)); }
                else if beside { self.edit(id, |p| p.beside(down)); }
                else if alt { self.edit(id, |p| p.move_lines(down)); }
                else if ctrl && mac { return go(self, if down { Move::Bottom } else { Move::Top }) }
                else if ctrl { if let Some(slide) = self.files.slide(id) { slide.by(if down { 1.0 } else { -1.0 } * crate::view::layout::LINE); } }
                else { return go(self, if down { Move::Down(1) } else { Move::Up(1) }) }
                true
            }
            Press::PageUp | Press::PageDown => { let screen = self.files.screen(id); go(self, if key == Press::PageDown { Move::Down(screen) } else { Move::Up(screen) }) }
            Press::Home => go(self, if ctrl { Move::Top } else { Move::Start }),
            Press::End => go(self, if ctrl { Move::Bottom } else { Move::End }),
            Press::Enter => { self.edit(id, |p| if ctrl { p.new_line(!shift) } else { p.enter() }); true }
            Press::Backspace => { self.edit(id, |p| if line || ctrl && shift { p.erase_line(false) } else { p.erase(word) }); true }
            Press::Delete if shift && !ctrl => { self.cut(id); true }
            Press::Delete => { self.edit(id, |p| if ctrl && shift { p.erase_line(true) } else { p.delete(word) }); true }
            Press::Tab => { self.edit(id, |p| p.tab(shift)); true }
            Press::Escape => {
                if self.edit(id, |p| p.less()) == Some(true) { return true }
                if self.box_here().is_some() { self.stop_writing(); return true }
                if self.finder.open { self.finder.close(); return true }
                // nothing left to let go of: then the graph is back. But not in the middle of writing
                if self.wrote || self.sees_graph() && self.dock.alone.is_none() { return true }
                self.in_text = false;
                false
            }
            Press::F3 => { self.seek(Seek::Next(!shift)); true }
            Press::F12 => { if let Some((tile, line, member)) = self.files.link(&self.view, id) { self.go(tile, Some(line), member); } true }
            Press::Char(c) if ctrl => self.key_with_ctrl(id, c, shift, alt),
            Press::Char('f') if alt && shift => { self.format(id); true }
            Press::Char('a') if alt && shift => { self.edit(id, |p| p.block_comment()); true }
            // letters come as text
            Press::Char(_) => true,
            Press::F5 | Press::F8 | Press::F11 => false,
        }
    }
    fn key_with_ctrl(&mut self, id: u64, c: char, shift: bool, alt: bool) -> bool {
        match c {
            _ if alt => {}
            'z' => self.undo_in(id, !shift),
            'y' => self.undo_in(id, false),
            's' => { let path = self.files.path(id).to_string(); self.save_file(&path); }
            'a' if shift => { self.edit(id, |p| p.block_comment()); }
            'a' => { self.edit(id, |p| p.all()); self.files.stay(id); }
            'c' => self.copy(id),
            'x' => self.cut(id),
            'v' => self.wishes.push(Wish::Paste),
            'd' => { self.edit(id, |p| p.next_same()); }
            'l' if shift => { self.edit(id, |p| p.all_same()); self.files.stay(id); }
            'l' => { self.edit(id, |p| p.whole_lines()); }
            'k' if shift => { self.edit(id, |p| p.delete_lines()); }
            '/' => { self.edit(id, |p| p.comment()); }
            ']' => { self.edit(id, |p| p.indent(false)); }
            '[' => { self.edit(id, |p| p.indent(true)); }
            '|' => { self.edit(id, |p| p.partner()); }
            '\\' if shift => { self.edit(id, |p| p.partner()); }
            'i' if shift => self.format(id),
            'i' | ' ' => self.ask_offers(true),
            'f' | 'h' | 'g' => { self.widen(); if let Some(id) = self.file_here() { self.start_find(id, c == 'h', c == 'g'); } }
            'p' => self.act(Act::Search),
            _ => return false,
        }
        true
    }

    // --- copy, paste and undo

    fn copy(&mut self, id: u64) {
        let Some((words, whole)) = self.edit(id, |p| p.copy()) else { return };
        self.files.stay(id);
        self.copied = whole.then(|| words.clone());
        if !words.is_empty() { self.wishes.push(Wish::Copy(words)); }
    }
    fn cut(&mut self, id: u64) {
        let Some((words, whole)) = self.edit(id, |p| p.cut()) else { return };
        self.copied = whole.then(|| words.clone());
        if !words.is_empty() { self.wishes.push(Wish::Copy(words)); }
    }
    pub fn pasted(&mut self, words: &str) {
        let whole = self.copied.as_deref() == Some(words);
        match self.pen() { Some(id) => { self.edit(id, |p| p.paste(words, whole)); } None => self.typed(words) }
    }
    fn undo_in(&mut self, id: u64, back: bool) {
        let name = self.files.name(id);
        match self.edit(id, |p| p.undo(back)).flatten() {
            Some(what) => self.say_undone(back, &format!("{what}, in {name}")),
            None => self.say_short(if back { "Nothing left to undo in this file" } else { "Nothing to do again in this file" }),
        }
    }
    pub(super) fn say_undone(&mut self, back: bool, what: &str) { self.say(format!("{}: {what}", if back { "Undone" } else { "Done again" }), false); self.until = Some(self.now + 3500.0); }
    // Ctrl Z on the map is about the last thing you did, whatever it was. true: that was in a file, and it's done
    pub(super) fn undo_in_files(&mut self, back: bool) -> bool {
        let Some((path, when)) = self.files.opened.last(back) else { return false };
        // done again: what you undid last comes first, and that's the oldest
        if self.yours.when(back).is_some_and(|w| if back { w > when } else { w < when }) { return false }
        if self.sees_graph() && !self.files.find(&path, &self.dock).is_some_and(|id| self.dock.sees(Pane::File(id))) { self.undo_on_map(&path, back); return true }
        self.open_file(&path, None, false);
        if let Some(id) = self.files.find(&path, &self.dock) { self.undo_in(id, back); }
        true
    }

    // --- saving

    pub(super) fn save_file(&mut self, path: &str) -> bool {
        let was = self.files.opened.get(path).is_some_and(|f| f.dirty());
        let done = self.files.save(&self.view, path, self.now);
        self.say_opened();
        match done {
            Ok(()) => { if was { let name = path.rsplit('/').next().unwrap_or(path).to_string(); self.say_short(&format!("Saved {name}")); } true }
            Err(why) => { self.show_clash(path); self.say(why, true); self.until = Some(self.now + 15_000.0); false }
        }
    }
    pub(super) fn save_files(&mut self) -> bool { let mut fine = true; for path in self.files.opened.unsaved_paths() { fine &= self.save_file(&path); } fine }
    // what the files have to say
    pub(super) fn say_opened(&mut self) { if let Some((words, bad)) = std::mem::take(&mut self.files.opened.said).pop() { self.say(words, bad); self.until = Some(self.now + if bad { 20_000.0 } else { 7000.0 }); } }
    pub(super) fn stays(&mut self, id: u64, mine: bool) { self.files.choose(&self.view, id, mine, self.now); }

    // you want to close the last tab of a file that isn't saved. Whoever has the window asks
    pub fn asks(&self) -> Option<String> { match self.asks { Some(Pane::File(id)) => Some(self.files.name(id)), _ => None } }
    pub fn answered(&mut self, answer: Answer) {
        let Some(pane @ Pane::File(id)) = self.asks.take() else { return };
        let path = self.files.path(id).to_string();
        match answer { Answer::Stay => return, Answer::Save => if !self.save_file(&path) { return }, Answer::Drop => self.files.opened.forget(&path, self.now) }
        self.close(pane);
    }

    fn format(&mut self, id: u64) {
        let Some((text, _)) = self.files.cursors(id) else { return };
        let (path, text) = (self.files.path(id).to_string(), text.all().to_string());
        self.wishes.push(Wish::Format { path, text });
    }
    // rustfmt is done. You typed on in the meantime? Then it's about an old text
    pub(super) fn formatted(&mut self, path: &str, was: &str, now: Result<String, String>) {
        let Some(id) = self.box_here().filter(|&id| self.files.path(id) == path).or_else(|| self.files.find(path, &self.dock)).filter(|&id| self.files.cursors(id).is_some_and(|c| c.0.all() == was)) else { return };
        match now {
            Ok(now) if now == was => self.say_short("It’s formatted already"),
            Ok(now) => { self.edit(id, |p| p.everywhere(|p| p.become_(&now, crate::edit::How::Formatted))); self.files.stay(id); self.say_short("Formatted"); }
            Err(why) => { self.say(why, true); self.until = Some(self.now + 12_000.0); }
        }
    }

    // --- finding

    pub(super) fn start_find(&mut self, id: u64, more: bool, line: bool) {
        self.hide();
        self.touched = self.now;
        let Some((text, on)) = self.files.cursors(id) else { return };
        let r = on.main().range();
        // what's selected is what you look for
        let words = Some(&text.all()[r.clone()]).filter(|w| !line && !w.is_empty() && !w.contains('\n')).map(String::from);
        self.finder.start(words, more, line, r.start);
        self.look_in_file();
    }
    // the places to show. true: they're others now
    pub(super) fn look_in_file(&mut self) -> bool {
        let Some(id) = self.file_here().filter(|_| self.finder.open && self.box_here().is_none()) else { return false };
        let path = self.files.path(id).to_string();
        self.files.opened.get(&path).is_some_and(|f| self.finder.look(&path, f.doc.version, f.doc.text.all()))
    }
    fn go_found(&mut self, id: u64, r: Range<usize>) { self.edit(id, |p| p.put(r.start, r.end)); }
    // you type in the bar: the first one from where you were
    fn sought(&mut self) {
        self.touched = self.now;
        let Some(id) = self.file_here() else { return };
        if self.finder.line {
            let Ok(line) = self.finder.what.typed().trim().parse::<usize>() else { return };
            self.edit(id, |p| { let at = p.doc.text.start(line.clamp(1, p.doc.text.lines()) - 1); p.put(at, at); });
            return
        }
        if !self.look_in_file() { return }
        let from = self.finder.from;
        match self.finder.next(&(from..from), true) { Some(r) => self.go_found(id, r), None => { self.edit(id, |p| p.put(from, from)); } }
    }
    pub(super) fn seek(&mut self, seek: Seek) {
        self.widen(); // the bar is only there
        let Some(id) = self.file_here() else { return };
        self.touched = self.now;
        // F3 without the bar: it comes back with what you looked for
        if !self.finder.open { if self.finder.what.text.is_empty() || seek == Seek::Close { return } let from = self.finder.from; self.finder.start(None, false, false, from); self.finder.focus = false; }
        self.look_in_file();
        let now = self.files.cursors(id).map_or(0..0, |c| c.1.main().range());
        let with = self.finder.with.typed();
        match seek {
            Seek::Next(on) => if let Some(r) = self.finder.next(&now, on) { self.finder.from = r.start; self.go_found(id, r); },
            Seek::Replace => {
                if self.finder.found.contains(&now) { self.edit(id, |p| { p.doc.pause(); p.replace(&[now.clone()], &with); p.put(now.start + with.len(), now.start + with.len()); }); self.look_in_file(); }
                let at = self.files.cursors(id).map_or(0, |c| c.1.main().to);
                if let Some(r) = self.finder.next(&(at..at), true) { self.go_found(id, r); }
            }
            Seek::All => {
                let places = std::mem::take(&mut self.finder.found);
                if places.is_empty() { return self.say_short("There’s nothing to replace") }
                self.edit(id, |p| { p.doc.pause(); p.replace(&places, &with); });
                self.files.stay(id);
                self.say_short(&format!("Replaced {}", crate::map::data::count(places.len(), "place")));
            }
            Seek::Case => { self.finder.case = !self.finder.case; self.sought(); }
            Seek::Whole => { self.finder.whole = !self.finder.whole; self.sought(); }
            Seek::Field(second) => (self.finder.focus, self.finder.second) = (true, second),
            Seek::More => { self.finder.more = !self.finder.more; self.finder.second &= self.finder.more; }
            Seek::Close => { self.finder.close(); self.in_text = true; }
        }
    }
    pub(super) fn key_in_find(&mut self, key: Press, held: Held) {
        self.touched = self.now;
        let Some(id) = self.file_here() else { return };
        let before = self.finder.what.typed();
        let word = held.ctrl || held.alt;
        let (second, number, more) = (self.finder.second, self.finder.line, self.finder.more);
        let line = self.finder.field();
        let end = line.text.len();
        match key {
            Press::Escape => return self.seek(Seek::Close),
            Press::Enter if number => return self.seek(Seek::Close),
            Press::Enter if held.ctrl && held.alt => return self.seek(Seek::All),
            Press::Enter if second => return self.seek(Seek::Replace),
            Press::Enter | Press::F3 => return self.seek(Seek::Next(!held.shift)),
            Press::Tab if more => self.finder.second = !second,
            Press::Backspace => line.erase(word),
            Press::Delete => line.delete(),
            Press::Left => { let at = if line.all { 0 } else { line.cursor.saturating_sub(1) }; line.move_to(at); }
            Press::Right => { let at = if line.all { end } else { line.cursor + 1 }; line.move_to(at); }
            Press::Home => line.move_to(0),
            Press::End => line.move_to(end),
            Press::Char('a') if held.ctrl => line.all = end > 0,
            Press::Char('v') if held.ctrl => self.wishes.push(Wish::Paste),
            Press::Char('c') if held.ctrl => { let words = line.typed(); if end > 0 { self.wishes.push(Wish::Copy(words)); } }
            Press::Char('c') if held.alt => return self.seek(Seek::Case),
            Press::Char('w') if held.alt => return self.seek(Seek::Whole),
            Press::Char('s') if held.ctrl => { let path = self.files.path(id).to_string(); self.save_file(&path); }
            Press::Char('z') if held.ctrl => self.undo_in(id, !held.shift),
            Press::Char('f') if held.ctrl => { self.finder.second = false; self.finder.what.all = !self.finder.what.text.is_empty(); }
            Press::Char('h') if held.ctrl => { self.finder.more = true; self.finder.second = true; }
            _ => {}
        }
        if self.finder.what.typed() != before { self.sought(); }
    }
    pub(super) fn typed_in_find(&mut self, words: &str) {
        // only the first line of what you paste
        let words = words.lines().next().unwrap_or_default();
        self.finder.field().write(words, false);
        if !self.finder.second { self.sought(); }
    }

    // --- the mouse

    pub(super) fn press_text(&mut self, id: u64, x: f64, y: f64) {
        if self.just_opened() { return } // the second half of a double click on the map
        if self.boxed != Some(id) { self.leave_box(); }
        (self.in_text, self.finder.focus) = (true, false);
        let (Some((at, number)), Some(cell)) = (self.files.place(&self.view, id, x, y), self.files.cell(&self.view, id, x, y)) else { return };
        let many = match self.tapped_text.take() { Some((when, was, many)) if was == at && self.now - when < TWICE => many % 3 + 1, _ => 1 };
        self.tapped_text = Some((self.now, at, many));
        let Held { ctrl, shift, alt } = self.held;
        let Some((text, on)) = self.files.cursors(id) else { return };
        let main = on.main();
        let line = text.line_of(at);
        let by = if shift && alt { By::Block } else if number || many == 3 { By::Line } else if many == 2 { By::Word } else { By::Letter };
        let (mut from, start) = match by { By::Word => (text.word(at), cell), By::Line => (text.start(line)..text.next(line), cell), By::Block => (at..at, (text.line_of(main.from), text.column(main.from))), By::Letter => (at..at, cell) };
        if shift && by != By::Block { from = main.from..main.from; }
        self.edit(id, |p| match by {
            By::Block => p.block(start, cell),
            _ if shift => p.reach(from.start, at),
            _ if alt && !ctrl => p.add(from.start, from.end),
            _ => p.put(from.start, from.end),
        });
        self.files.stay(id);
        self.down = Some(Down::Text { id, by, from, start, x, y, moved: false });
    }
    // the button is down, and the mouse is here now
    pub(super) fn drag_text(&mut self, x: f64, y: f64) {
        let Some(Down::Text { id, by, from, start, x: px, y: py, moved }) = &mut self.down else { return };
        if !*moved && (x - *px).hypot(y - *py) < 3.0 { return }
        *moved = true;
        let (id, by, from, start) = (*id, *by, from.clone(), *start);
        let (Some((at, _)), Some(cell), Some((text, _))) = (self.files.place(&self.view, id, x, y), self.files.cell(&self.view, id, x, y), self.files.cursors(id)) else { return };
        let one = match by { By::Word => text.word(at), By::Line => { let line = text.line_of(at); text.start(line)..text.next(line) } _ => at..at };
        self.edit(id, |p| if by == By::Block { p.block(start, cell) } else if at < from.start { p.reach(from.end, one.start) } else { p.reach(from.start, one.end.max(from.end)) });
        self.files.stay(id);
    }
    // the mouse is above the text, or below it: that goes along. true: it's still moving
    pub(super) fn drag_further(&mut self, past: f64) -> bool {
        let (Some(Down::Text { id, moved: true, .. }), Some((x, y))) = (&self.down, self.mouse) else { return false };
        let id = *id;
        let Some(frame) = self.files.frame(id) else { return false };
        if self.boxed == Some(id) {
            let by = |at: f64, from: f64, to: f64| (if at < from { at - from } else if at > to { at - to } else { 0.0 }).clamp(-120.0, 120.0) * past * 0.012 / self.view.camera.zoom;
            let (dx, dy) = (by(x, frame.x, frame.right()), by(y, frame.y, frame.bottom()));
            if (dx, dy) == (0.0, 0.0) { return false }
            (self.view.camera.x, self.view.camera.y) = (self.view.camera.x + dx, self.view.camera.y + dy);
            self.drag_text(x, y);
            return true
        }
        let far = if y < frame.y { y - frame.y } else if y > frame.bottom() { y - frame.bottom() } else { return false };
        if let Some(slide) = self.files.slide(id) { slide.by(far.clamp(-120.0, 120.0) * past * 0.012); }
        self.drag_text(x, y);
        true
    }

    // is every line drawn the way it is, and is every cursor somewhere
    #[cfg(feature = "check")]
    pub fn strange_text(&self) -> Option<String> { self.files.strange(&self.view).or_else(|| self.files.strange_box(self.boxed?)) }
    #[cfg(feature = "check")]
    pub fn say_text(&self, around: usize) -> String {
        let Some((id, (text, on))) = self.file_here().and_then(|id| Some((id, self.files.cursors(id)?))) else { return "no file here".into() };
        let mut all = text.all().to_string();
        for c in on.list.iter().rev() { let r = c.range(); if c.empty() { all.insert(r.start, '|'); } else { all.insert(r.end, '»'); all.insert(r.start, '«'); } }
        let here = text.line_of(on.list[0].range().start);
        let lines: Vec<String> = all.split('\n').enumerate().skip(here.saturating_sub(around)).take(around * 2 + 1).map(|(n, l)| format!("{:4} {l}", n + 1)).collect();
        format!("{}{}, {} cursors, typing {}, {} found\n{}", self.files.path(id), if self.files.dirty(id) { " (not saved)" } else { "" }, on.list.len(), if self.pen().is_some() { "in it" } else if self.finds() { "in the bar" } else { "nowhere" }, self.finder.found.len(), lines.join("\n"))
    }
    #[cfg(feature = "check")]
    pub fn all_back(&mut self, path: &str, disk: &[u8]) -> Result<(), String> {
        let id = self.box_here().filter(|&id| self.files.path(id) == path).or_else(|| self.files.find(path, &self.dock)).ok_or(format!("{path} is closed"))?;
        while self.edit(id, |p| p.undo(true)).flatten().is_some() {}
        let file = self.files.opened.get(path).ok_or("it's gone")?;
        if file.doc.text.raw().as_bytes() != disk || file.dirty() { return Err(format!("{path} isn’t what it was, after undoing everything")) }
        self.strange_text().map_or(Ok(()), Err)
    }
    #[cfg(feature = "check")]
    pub fn spot(&self, line: usize, column: usize) -> Option<(f64, f64)> { self.files.spot(&self.view, self.file_here()?, line, column) }
}
