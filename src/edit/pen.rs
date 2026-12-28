use std::ops::Range;

use crate::edit::{Cursor, Cursors, Doc, How};
use crate::edit::buffer::{columns, is_word, Buffer, Change, Swap};
use crate::edit::code::{self, Kind};
use crate::edit::{find, merge};

// What every key does. All of them work with many cursors at the same time

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Move { Left, Right, WordLeft, WordRight, Up(usize), Down(usize), Start, End, Top, Bottom }

pub struct Pen<'a> { pub doc: &'a mut Doc, pub on: &'a mut Cursors, pub now: f64 }

// what one cursor does: this part becomes `new`, and it's here in it then. `closer`: a bracket came by itself, right behind it
struct One { range: Range<usize>, new: String, from: usize, to: usize, closer: bool }
fn one(range: Range<usize>, new: impl Into<String>) -> One { let new = new.into(); One { range, from: new.len(), to: new.len(), new, closer: false } }

// how this file moves things to the right
pub fn unit(text: &Buffer) -> String {
    let (mut tabs, mut spaces, mut twos) = (0, 0, 0);
    for line in (0..text.lines()).map(|n| text.indent(n)).filter(|i| !i.is_empty()).take(1000) {
        if line.starts_with('\t') { tabs += 1; } else { spaces += 1; if line.len() % 4 == 2 { twos += 1; } }
    }
    if tabs > spaces { "\t".into() } else if twos * 5 > spaces { "  ".into() } else { "    ".into() }
}
fn blank(text: &str) -> bool { text.trim().is_empty() }
// how far the line above says this one has to be
fn wanted(text: &Buffer, line: usize) -> String {
    let Some(above) = (0..line).rev().find(|&n| !blank(text.line(n))) else { return String::new() };
    let more = if text.line(above).trim_end().ends_with(['{', '(', '[']) { unit(text) } else { String::new() };
    format!("{}{more}", text.indent(above))
}

impl Pen<'_> {
    fn text(&self) -> &Buffer { &self.doc.text }

    // --- moving

    pub fn go(&mut self, to: Move, select: bool) {
        let text = &self.doc.text;
        let list = self.on.list.iter().map(|c| {
            let (r, stays) = (c.range(), !select && !c.empty());
            let line = text.line_of(c.to);
            let mut want = None;
            let at = match to {
                Move::Left if stays => r.start,
                Move::Right if stays => r.end,
                Move::Left => text.left(c.to),
                Move::Right => text.right(c.to),
                Move::WordLeft => text.word_left(c.to),
                Move::WordRight => text.word_right(c.to),
                Move::Up(by) => {
                    let from = if stays { r.start } else { c.to };
                    let (line, column) = (text.line_of(from), c.want.unwrap_or_else(|| text.column(from)));
                    if line == 0 { 0 } else { want = Some(column); text.place(line.saturating_sub(by), column) }
                }
                Move::Down(by) => {
                    let from = if stays { r.end } else { c.to };
                    let (line, column) = (text.line_of(from), c.want.unwrap_or_else(|| text.column(from)));
                    if line + 1 >= text.lines() { text.all().len() } else { want = Some(column); text.place((line + by).min(text.lines() - 1), column) }
                }
                // where its words begin, and then where it really begins
                Move::Start => { let words = text.start(line) + text.indent(line).len(); if c.to == words { text.start(line) } else { words } }
                Move::End => text.end(line),
                Move::Top => 0,
                Move::Bottom => text.all().len(),
            };
            Cursor { from: if select { c.from } else { at }, to: at, want }
        }).collect();
        let main = self.on.main;
        self.choose(list, main);
    }
    // these are the cursors now
    fn choose(&mut self, list: Vec<Cursor>, main: usize) {
        self.on.set(list, main);
        (self.on.whole, self.on.grown) = (false, Vec::new());
        let (text, on) = (&self.doc.text, &mut *self.on);
        let lines: Vec<usize> = if on.closers.is_empty() { Vec::new() } else { on.list.iter().map(|c| text.line_of(c.to)).collect() };
        on.closers.retain(|&at| lines.contains(&text.line_of(at)));
        self.doc.pause();
    }
    pub fn put(&mut self, from: usize, to: usize) { self.choose(vec![Cursor::over(from, to)], 0); }
    // one more. There's one there already? Then that one goes
    pub fn add(&mut self, from: usize, to: usize) {
        let mut list = self.on.list.clone();
        if from == to && list.len() > 1 && let Some(n) = list.iter().position(|c| c.empty() && c.to == to) { list.remove(n); let main = list.len() - 1; return self.choose(list, main) }
        list.push(Cursor::over(from, to));
        let main = list.len() - 1;
        self.choose(list, main);
    }
    // the last one you made reaches to here
    pub fn reach(&mut self, from: usize, to: usize) { let (mut list, main) = (self.on.list.clone(), self.on.main); list[main] = Cursor::over(from, to); self.choose(list, main); }
    // one on each line, between these two columns
    pub fn block(&mut self, from: (usize, usize), to: (usize, usize)) {
        let last = self.text().lines() - 1;
        let (from, to) = ((from.0.min(last), from.1), (to.0.min(last), to.1));
        let list: Vec<Cursor> = (from.0.min(to.0)..=from.0.max(to.0)).map(|n| Cursor::over(self.text().place(n, from.1), self.text().place(n, to.1))).collect();
        let main = if to.0 >= from.0 { list.len() - 1 } else { 0 };
        self.choose(list, main);
    }
    // and one above each of them, or below
    pub fn beside(&mut self, down: bool) {
        let text = &self.doc.text;
        let mut list = self.on.list.clone();
        for c in &self.on.list {
            let (line, column) = (text.line_of(c.to), c.want.unwrap_or_else(|| text.column(c.to)));
            let next = if down { line + 1 } else { line.wrapping_sub(1) };
            if next < text.lines() { let at = text.place(next, column); list.push(Cursor { from: at, to: at, want: Some(column) }); }
        }
        let main = list.len() - 1;
        self.choose(list, main);
    }
    // Only the last one, and then nothing selected. false: that's how it is already
    pub fn less(&mut self) -> bool {
        let main = self.on.main();
        if self.on.many() { self.choose(vec![main], 0); } else if !main.empty() { self.put(main.to, main.to); } else { return false }
        true
    }

    // --- selecting

    pub fn all(&mut self) { let end = self.text().all().len(); self.put(0, end); }
    pub fn whole_lines(&mut self) {
        let text = &self.doc.text;
        let list = self.on.list.iter().map(|c| { let r = c.range(); Cursor::over(text.start(text.line_of(r.start)), text.next(text.line_of(r.end))) }).collect();
        let main = self.on.main;
        self.choose(list, main);
    }
    // The word you're in. You have one already? Then also the next one that's the same
    pub fn next_same(&mut self) {
        let text = &self.doc.text;
        if self.on.list.iter().any(Cursor::empty) {
            let list = self.on.list.iter().map(|c| if c.empty() { let r = text.word(c.to); if text.all()[r.clone()].chars().any(is_word) { Cursor::over(r.start, r.end) } else { *c } } else { *c }).collect();
            let main = self.on.main;
            self.choose(list, main);
            self.on.whole = true;
            return
        }
        let (whole, last) = (self.on.whole, self.on.main().range());
        let places = find::find(text.all(), &text.all()[last.clone()], true, whole);
        let free = |r: &&Range<usize>| !self.on.list.iter().any(|c| { let o = c.range(); r.start < o.end && o.start < r.end });
        let Some(next) = places.iter().filter(free).find(|r| r.start >= last.end).or_else(|| places.iter().find(free)).cloned() else { return };
        self.add(next.start, next.end);
        self.on.whole = whole;
    }
    pub fn all_same(&mut self) {
        if self.on.main().empty() { self.next_same(); }
        let (whole, r) = (self.on.whole, self.on.main().range());
        if r.is_empty() { return }
        let list: Vec<Cursor> = find::find(self.text().all(), &self.text().all()[r.clone()], true, whole).into_iter().map(|r| Cursor::over(r.start, r.end)).collect();
        let main = list.iter().position(|c| c.range() == r).unwrap_or(0);
        self.choose(list, main);
        self.on.whole = whole;
    }
    // What's around it: the word, the text, the line, what's in the brackets, and those too
    pub fn more(&mut self) {
        let text = &self.doc.text;
        let quiet = code::quiet(text.all());
        let list: Vec<Cursor> = self.on.list.iter().map(|c| {
            let r = c.range();
            let mut all = vec![0..text.all().len()];
            if r.is_empty() { all.push(text.word(r.start)); } else { let w = text.word(r.start); all.push(w); }
            if let Some((q, kind)) = quiet.iter().find(|q| q.0.start <= r.start && r.end <= q.0.end) {
                all.push(q.clone());
                let words = &text.all()[q.clone()];
                if *kind == Kind::Text && let (Some(a), Some(b)) = (words.find(['"', '\'']), words.rfind(['"', '\''])) && a < b { all.push(q.start + a + 1..q.start + b); }
            }
            let (first, last) = (text.line_of(r.start), text.line_of(r.end));
            all.push(text.start(first) + text.indent(first).len()..text.end(last));
            if let Some((a, b)) = code::around(text.all(), &r) { all.extend([a + 1..b, a..b + 1]); }
            let best = all.into_iter().filter(|o| o.start <= r.start && r.end <= o.end && o.len() > r.len()).min_by_key(Range::len).unwrap_or(r);
            Cursor::over(best.start, best.end)
        }).collect();
        let (before, mut grown, main) = (self.on.list.clone(), std::mem::take(&mut self.on.grown), self.on.main);
        self.choose(list, main);
        grown.push(before);
        self.on.grown = grown;
    }
    pub fn less_again(&mut self) {
        let mut grown = std::mem::take(&mut self.on.grown);
        let Some(list) = grown.pop() else { return };
        self.choose(list, 0);
        self.on.grown = grown;
    }
    // to the bracket that belongs to this one, or to the one around you
    pub fn partner(&mut self) {
        let text = &self.doc.text;
        let list = self.on.list.iter().map(|c| {
            let here = [Some(c.to), text.before(c.to).map(|b| c.to - b.len_utf8())].into_iter().flatten().find_map(|at| code::partner(text.all(), at));
            Cursor::at(here.or_else(|| code::around(text.all(), &(c.to..c.to)).map(|a| a.1)).unwrap_or(c.to))
        }).collect();
        let main = self.on.main;
        self.choose(list, main);
    }

    // --- changing

    fn done(&mut self, swaps: Vec<Swap>, list: Vec<Cursor>, closers: &[usize], how: How) {
        // you write in one piece of it: nothing outside of that changes
        if let Some(r) = &self.on.within && swaps.iter().any(|s| s.at < r.start || s.at + s.old.len() > r.end) { return }
        let (before, change) = (self.on.clone(), Change(swaps));
        self.on.stretch(&change);
        self.on.closers = self.on.closers.iter().map(|&at| change.follow(at, true)).chain(closers.iter().copied()).collect();
        self.on.grown.clear();
        let main = self.on.main;
        self.on.set(list, main);
        self.doc.change(change, before, self.on, how, self.now);
    }
    // each cursor changes its own part
    fn each(&mut self, how: How, mut what: impl FnMut(&Buffer, Cursor) -> One) {
        let text = &self.doc.text;
        let (mut swaps, mut list, mut closers, mut by, mut last) = (Vec::new(), Vec::new(), Vec::new(), 0isize, 0);
        for &c in &self.on.list {
            let one = what(text, c);
            // two of them want the same part? The first one gets it
            let range = one.range.start.max(last)..one.range.end.max(last);
            last = range.end;
            let start = range.start.saturating_add_signed(by);
            if one.closer { closers.push(start + one.to); }
            list.push(Cursor::over(start + one.from, start + one.to));
            by += one.new.len() as isize - range.len() as isize;
            let old = &text.all()[range.clone()];
            if old != one.new { swaps.push(Swap { at: range.start, old: old.into(), new: one.new }); }
        }
        self.done(swaps, list, &closers, how);
    }

    // What you type. One letter can do more: close its bracket, go past one, or put brackets around what's selected
    pub fn typed(&mut self, words: &str) {
        let mut letters = words.chars();
        let (Some(c), None) = (letters.next(), letters.next()) else { return self.write(words, How::Typed) };
        if c.is_control() { return }
        let around = code::closes(c).or(match c { '"' | '\'' | '`' => Some(c), '<' => Some('>'), _ => None });
        let quiet = if c == '"' { code::quiet(self.text().all()) } else { Vec::new() };
        let closers = self.on.closers.clone();
        self.each(How::Typed, |text, at| {
            let r = at.range();
            if let Some(end) = around.filter(|_| !r.is_empty() && !(c == '<' && text.line_of(r.start) != text.line_of(r.end))) {
                let long = c.len_utf8();
                return One { from: at.from - r.start + long, to: at.to - r.start + long, new: format!("{c}{}{end}", &text.all()[r.clone()]), range: r, closer: false }
            }
            let (before, after) = (text.before(r.start), text.after(r.end));
            if r.is_empty() && after == Some(c) && closers.contains(&r.start) { return one(r.start..r.end + c.len_utf8(), c) }
            // something is right behind it? Then you want the bracket around that, and not an empty pair
            let free = after.is_none_or(|a| a.is_whitespace() || ")]};:.,=>?".contains(a));
            if free && let Some(end) = code::closes(c) { return One { range: r, new: format!("{c}{end}"), from: 1, to: 1, closer: true } }
            if free && c == '"' && !before.is_some_and(|b| b == '"' || b == '\\' || is_word(b) && b != 'b' && b != 'r') && code::inside(&quiet, r.start).is_none() { return One { range: r, new: "\"\"".into(), from: 1, to: 1, closer: true } }
            // it closes a block: then it goes below where that began
            if let Some(open) = code::opens(c) {
                let line = text.line_of(r.start);
                let start = text.start(line);
                if start < r.start && blank(&text.all()[start..r.start]) {
                    let far = format!("{}{c}{}", &text.all()[..r.start], "");
                    let to = code::partner(&far, r.start).filter(|&n| far[n..].starts_with(open)).map(|n| text.indent(text.line_of(n)).to_string());
                    if let Some(to) = to { return one(start..r.end, format!("{to}{c}")) }
                }
            }
            one(r, c)
        });
    }
    // as it is, and nothing more
    pub fn write(&mut self, words: &str, how: How) {
        let words: String = words.replace("\r\n", "\n").chars().filter(|&c| !c.is_control() || c == '\n' || c == '\t').collect();
        if !words.is_empty() { self.each(how, |_, c| one(c.range(), words.as_str())); }
    }

    pub fn enter(&mut self) {
        let unit = unit(self.text());
        let quiet = code::quiet(self.text().all());
        self.each(How::Line, |text, c| {
            let r = c.range();
            let line = text.line_of(r.start);
            let (start, end) = (text.start(line), text.end(text.line_of(r.end)));
            let (left, right) = (&text.all()[start..r.start], &text.all()[r.end..end]);
            let near = right.trim_start_matches([' ', '\t']);
            let far = r.end + right.len() - near.len();
            let indent = &text.indent(line)[..text.indent(line).len().min(left.len())];
            // a comment goes on
            let words = left.trim_start();
            if code::inside(&quiet, r.start) == Some(Kind::Comment) {
                let sign = ["///", "//!", "//"].into_iter().find(|s| words.starts_with(s));
                if let Some(sign) = sign.filter(|s| *s != "//" || !near.is_empty()) { return one(r.start..far, format!("\n{indent}{sign} ")) }
                return one(r.start..far, format!("\n{indent}"))
            }
            // nothing on this line: those spaces were only for you
            if words.is_empty() && near.is_empty() { return one(start..far, format!("\n{indent}")) }
            let open = words.trim_end().chars().next_back().filter(|&c| code::closes(c).is_some() && code::inside(&quiet, r.start).is_none());
            let Some(open) = open else { return one(r.start..far, format!("\n{indent}")) };
            let new = format!("\n{indent}{unit}");
            if near.chars().next() == code::closes(open) { let at = new.len(); return One { range: r.start..far, new: format!("{new}\n{indent}"), from: at, to: at, closer: false } }
            one(r.start..far, new)
        });
        self.on.closers.clear();
    }
    // a new line below this one, or above it, wherever you are in it
    pub fn new_line(&mut self, below: bool) {
        self.each(How::Line, |text, c| {
            let line = text.line_of(c.to);
            if below || line == 0 && !below && text.lines() == 0 {
                let next = wanted(text, line + 1);
                let indent = if blank(text.line(line)) { text.indent(line).to_string() } else { next };
                return one(text.end(line)..text.end(line), format!("\n{indent}"))
            }
            let indent = text.indent(line).to_string();
            One { range: text.start(line)..text.start(line), from: indent.len(), to: indent.len(), new: format!("{indent}\n"), closer: false }
        });
    }

    pub fn erase(&mut self, word: bool) {
        let closers = self.on.closers.clone();
        let wide = columns(&unit(self.text()));
        self.each(How::Erased, |text, c| {
            let r = c.range();
            if !r.is_empty() { return one(r, "") }
            let start = text.start(text.line_of(r.start));
            let left = &text.all()[start..r.start];
            if left.is_empty() { return one(text.left(r.start)..r.start, "") }
            if word {
                // many spaces are a word too
                let space = left.len() - left.trim_end().len();
                return one(if space > 1 { r.start - space..r.start } else { text.word_left(r.start)..r.start }, "")
            }
            // an empty pair that came by itself goes as a whole
            let pair = text.before(r.start).zip(text.after(r.start)).is_some_and(|(a, b)| code::closes(a) == Some(b) || a == '"' && b == '"');
            if pair && closers.contains(&r.start) { return one(r.start - 1..r.start + 1, "") }
            // in front of the words, back to where the indent was before
            if left.bytes().all(|b| b == b' ') { let back = (left.len() - 1) % wide + 1; return one(r.start - back..r.start, "") }
            one(text.left(r.start)..r.start, "")
        });
    }
    pub fn delete(&mut self, word: bool) {
        self.each(How::Erased, |text, c| {
            let r = c.range();
            if !r.is_empty() { return one(r, "") }
            let right = &text.all()[r.start..text.end(text.line_of(r.start))];
            if right.is_empty() || !word { return one(r.start..text.right(r.start), "") }
            let space = right.len() - right.trim_start().len();
            one(r.start..if space > 1 { r.start + space } else { text.word_right(r.start) }, "")
        });
    }
    // to the beginning of the line, or to its end
    pub fn erase_line(&mut self, forward: bool) {
        self.each(How::Erased, |text, c| {
            let r = c.range();
            let line = text.line_of(c.to);
            if !r.is_empty() { one(r, "") } else if forward { one(r.start..if text.end(line) == r.start { text.right(r.start) } else { text.end(line) }, "") } else { one(if text.start(line) == r.start { text.left(r.start) } else { text.start(line) }..r.start, "") }
        });
    }

    // --- whole lines

    // the lines with a cursor in them. Two that are next to each other are one
    fn blocks(&self) -> Vec<Range<usize>> {
        let text = self.text();
        let mut out: Vec<Range<usize>> = Vec::new();
        for c in &self.on.list {
            let r = c.range();
            let (first, mut last) = (text.line_of(r.start), text.line_of(r.end));
            // it ends where the next line begins? Then nothing of that one is selected
            if last > first && text.start(last) == r.end { last -= 1; }
            match out.last_mut() { Some(before) if first <= before.end => before.end = before.end.max(last + 1), _ => out.push(first..last + 1) }
        }
        out
    }
    fn follow(&self, change: &Change) -> Vec<Cursor> {
        self.on.list.iter().map(|c| { let r = c.range(); let (a, b) = (change.follow(r.start, true), change.follow(r.end, true)); if c.from <= c.to { Cursor::over(a, b) } else { Cursor::over(b, a) } }).collect()
    }
    fn swap(&mut self, swaps: Vec<Swap>, how: How) { let list = self.follow(&Change(swaps.clone())); self.done(swaps, list, &[], how); }

    pub fn tab(&mut self, back: bool) {
        let text = &self.doc.text;
        let many = self.on.list.iter().any(|c| { let r = c.range(); let (a, b) = (text.line_of(r.start), text.line_of(r.end)); a != b || !c.empty() && r.start == text.start(a) && r.end == text.end(a) });
        if back || many { return self.indent(back) }
        let unit = unit(text);
        self.each(How::Typed, |text, c| {
            let r = c.range();
            let line = text.line_of(r.start);
            // an empty line: to where the code is
            if r.is_empty() && blank(text.line(line)) {
                let want = wanted(text, line);
                if columns(&want) > text.column(r.start) { return one(text.start(line)..text.end(line), want) }
            }
            if unit == "\t" { return one(r, "\t") }
            let more = unit.len() - text.column(r.start) % unit.len();
            one(r, " ".repeat(more))
        });
    }
    pub fn indent(&mut self, back: bool) {
        let text = &self.doc.text;
        let (unit, wide) = (unit(text), columns(&unit(text)));
        let swaps = self.blocks().into_iter().flatten().filter_map(|n| {
            let (start, now) = (text.start(n), text.indent(n));
            if !back { return (!blank(text.line(n))).then(|| Swap { at: start, old: String::new(), new: unit.clone() }) }
            let cut = if now.starts_with('\t') { 1 } else { let spaces = now.len() - now.trim_start_matches(' ').len(); if spaces == 0 { 0 } else { (spaces - 1) % wide + 1 } };
            (cut > 0).then(|| Swap { at: start, old: now[..cut].into(), new: String::new() })
        }).collect();
        self.swap(swaps, How::Indented);
    }
    pub fn move_lines(&mut self, down: bool) {
        let text = &self.doc.text;
        let (mut swaps, mut moves) = (Vec::new(), Vec::new());
        for b in self.blocks() {
            if if down { b.end >= text.lines() } else { b.start == 0 } { return }
            let whole = |a: usize, b: usize| { let part = &text.all()[text.start(a)..text.next(b - 1)]; part.strip_suffix('\n').unwrap_or(part) };
            let (first, middle, last) = if down { (b.start, b.end, b.end + 1) } else { (b.start - 1, b.start, b.end) };
            let (one, two) = (whole(first, middle), whole(middle, last));
            swaps.push(Swap { at: text.start(first), old: format!("{one}\n{two}"), new: format!("{two}\n{one}") });
            moves.push((b, if down { two.len() as isize + 1 } else { -(one.len() as isize) - 1 }));
        }
        let list = self.on.list.iter().map(|c| {
            let line = text.line_of(c.range().start);
            let by = moves.iter().find(|m| m.0.contains(&line)).map_or(0, |m| m.1);
            Cursor::over(c.from.saturating_add_signed(by), c.to.saturating_add_signed(by))
        }).collect();
        self.done(swaps, list, &[], How::Moved);
        // it was at the start of the line after the last one
        self.on.fit(&self.doc.text);
    }
    // `down`: you go on in the lower one
    pub fn copy_lines(&mut self, down: bool) {
        let text = &self.doc.text;
        let swaps: Vec<Swap> = self.blocks().into_iter().map(|b| { let part = &text.all()[text.start(b.start)..text.next(b.end - 1)]; Swap { at: text.start(b.start), old: String::new(), new: format!("{}\n", part.strip_suffix('\n').unwrap_or(part)) } }).collect();
        let change = Change(swaps.clone());
        let list = if down { self.follow(&change) } else {
            let mut by = 0;
            let mut n = 0;
            self.on.list.iter().map(|c| { while n < swaps.len() && swaps[n].at <= c.range().start { by += swaps[n].new.len(); n += 1; } let by = by - swaps[n.max(1) - 1].new.len(); Cursor::over(c.from + by, c.to + by) }).collect()
        };
        self.done(swaps, list, &[], How::Copied);
    }
    pub fn delete_lines(&mut self) {
        let text = &self.doc.text;
        let columns: Vec<usize> = self.on.list.iter().map(|c| text.column(c.to)).collect();
        let swaps: Vec<Swap> = self.blocks().into_iter().map(|b| {
            let (mut start, end) = (text.start(b.start), text.next(b.end - 1));
            if b.end >= text.lines() && start > 0 { start -= 1; } // the last line takes the end of the one above it
            Swap { at: start, old: text.all()[start..end].into(), new: String::new() }
        }).collect();
        let change = Change(swaps.clone());
        let at: Vec<usize> = self.on.list.iter().map(|c| change.follow(c.range().start, true)).collect();
        self.done(swaps, at.iter().map(|&at| Cursor::at(at)).collect(), &[], How::Erased);
        self.doc.pause();
        let list = at.iter().zip(columns).map(|(&at, column)| Cursor::at(self.text().place(self.text().line_of(at), column))).collect();
        self.on.set(list, 0);
    }
    pub fn comment(&mut self) {
        let text = &self.doc.text;
        let mut swaps = Vec::new();
        for b in self.blocks() {
            let lines: Vec<usize> = b.clone().filter(|&n| !blank(text.line(n))).collect();
            let lines = if lines.is_empty() { b.collect() } else { lines };
            // what explains the code isn't code that's switched off
            let off = |n: usize| { let words = text.line(n).trim_start(); words.starts_with("//") && !words.starts_with("///") && !words.starts_with("//!") };
            if lines.iter().all(|&n| off(n)) {
                for n in lines { let at = text.start(n) + text.indent(n).len(); let old = if text.all()[at..].starts_with("// ") { "// " } else { "//" }; swaps.push(Swap { at, old: old.into(), new: String::new() }); }
            } else {
                let left = lines.iter().map(|&n| text.indent(n).len()).min().unwrap_or(0);
                for n in lines { swaps.push(Swap { at: text.start(n) + left, old: String::new(), new: "// ".into() }); }
            }
        }
        self.swap(swaps, How::Comment);
    }
    pub fn block_comment(&mut self) {
        self.each(How::Comment, |text, c| {
            let r = c.range();
            let words = &text.all()[r.clone()];
            if let Some(inside) = words.strip_prefix("/*").and_then(|w| w.strip_suffix("*/")) {
                let inside = inside.strip_prefix(' ').unwrap_or(inside);
                let inside = inside.strip_suffix(' ').unwrap_or(inside).to_string();
                return One { range: r, from: 0, to: inside.len(), new: inside, closer: false }
            }
            let new = format!("/* {words} */");
            if r.is_empty() { One { range: r, new, from: 3, to: 3, closer: false } } else { One { range: r, from: 0, to: new.len(), new, closer: false } }
        });
    }

    // --- copy and paste

    // What's selected. Nothing? Then the whole lines, and that's true
    pub fn copy(&self) -> (String, bool) {
        let text = self.text();
        if self.on.selects() { return (self.on.list.iter().filter(|c| !c.empty()).map(|c| &text.all()[c.range()]).collect::<Vec<_>>().join("\n"), false) }
        (self.blocks().into_iter().flatten().map(|n| format!("{}\n", text.line(n))).collect(), true)
    }
    pub fn cut(&mut self) -> (String, bool) {
        let words = self.copy();
        if words.1 { self.delete_lines(); } else { self.each(How::Cut, |_, c| one(c.range(), "")); }
        words
    }
    // `whole`: those were whole lines, so they go above this one
    pub fn paste(&mut self, words: &str, whole: bool) {
        let words = words.replace("\r\n", "\n");
        if words.is_empty() { return }
        self.doc.pause();
        // as many lines as cursors: one for each
        let lines: Vec<&str> = words.strip_suffix('\n').unwrap_or(&words).split('\n').collect();
        if self.on.many() && lines.len() == self.on.list.len() { let mut next = lines.into_iter(); return self.each(How::Pasted, |_, c| one(c.range(), next.next().unwrap_or_default())) }
        if whole && !self.on.selects() {
            let mut last = None;
            let swaps = self.on.list.iter().map(|c| self.text().line_of(c.to)).filter(|&n| last.replace(n) != Some(n)).map(|n| Swap { at: self.text().start(n), old: String::new(), new: words.clone() }).collect();
            return self.swap(swaps, How::Pasted)
        }
        self.each(How::Pasted, |_, c| one(c.range(), words.as_str()));
    }

    // --- all of it

    // these places become this
    pub fn replace(&mut self, places: &[Range<usize>], with: &str) {
        let swaps = places.iter().map(|r| Swap { at: r.start, old: self.text().all()[r.clone()].into(), new: with.into() }).collect();
        self.swap(swaps, How::Replaced);
    }
    // the whole text is this now, and only what's different changes
    pub fn become_(&mut self, new: &str, how: How) { let change = merge::turn(self.text().all(), new); self.swap(change.0, how); }

    // You took a suggestion for the word you were typing. `stop`: what you fill in next
    pub fn take(&mut self, typed: &str, new: &str, stop: Range<usize>) {
        self.each(How::Taken, |text, c| {
            let r = c.range();
            let start = if text.all()[..r.start].ends_with(typed) { r.start - typed.len() } else { r.start };
            // In the middle of a word: is the rest of it in the new one too? `vi|ew` and `view`
            let rest: usize = text.all()[r.end..].chars().take_while(|&c| is_word(c)).map(char::len_utf8).sum();
            let name = new.split(|c| !is_word(c)).next().unwrap_or_default();
            let end = if rest > 0 && r.is_empty() && name.ends_with(&text.all()[r.end..r.end + rest]) { r.end + rest } else { r.end };
            // its own bracket, so typing that goes past it
            let closer = new[stop.end..].starts_with([')', ']', '}', '>']);
            One { range: start..end, new: new.into(), from: stop.start, to: stop.end, closer }
        });
    }
    // and this has to change for it too, somewhere else
    pub fn also(&mut self, swaps: &[(Range<usize>, String)]) {
        let swaps = swaps.iter().map(|(r, new)| Swap { at: r.start, old: self.text().all()[r.clone()].into(), new: new.clone() }).collect();
        self.swap(swaps, How::Also);
    }

    // you write in one piece, but this is about the whole text
    pub fn everywhere(&mut self, what: impl FnOnce(&mut Self)) {
        let (within, known) = (self.on.within.take(), self.doc.fresh().len());
        what(self);
        self.on.within = within;
        for change in &self.doc.fresh()[known..] { self.on.stretch(change); }
        let (list, main) = (self.on.list.clone(), self.on.main);
        self.on.set(list, main);
    }

    pub fn undo(&mut self, back: bool) -> Option<String> {
        let known = self.doc.news.len();
        let (cursors, name) = self.doc.undo(back)?;
        // these cursors can be from when you wrote in the whole file, or in another piece
        for change in &self.doc.news[known..] { self.on.stretch(change); }
        let within = self.on.within.take();
        *self.on = Cursors { within, ..cursors };
        let (list, main) = (self.on.list.clone(), self.on.main);
        self.on.set(list, main);
        Some(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // | is a cursor, and [ to | or | to ] what's selected... with ‹ and › for the other end
    fn read(text: &str) -> (Doc, Cursors) {
        let (mut out, mut list, mut other) = (String::new(), Vec::new(), None);
        for c in text.chars() {
            match c {
                '‹' => other = Some(out.len()),
                '|' => { match other.take() { Some(from) => list.push(Cursor::over(from, out.len())), None => list.push(Cursor::at(out.len())) } }
                '›' => { if let Some(c) = list.last_mut() { c.from = out.len(); } }
                c => out.push(c),
            }
        }
        let mut on = Cursors::default();
        let main = list.len() - 1;
        on.set(list, main);
        (Doc::new(Buffer::new(&out)), on)
    }
    fn say(doc: &Doc, on: &Cursors) -> String {
        let mut out = doc.text.all().to_string();
        for c in on.list.iter().rev() {
            let r = c.range();
            if c.empty() { out.insert(c.to, '|'); } else if c.from < c.to { out.insert(r.end, '|'); out.insert(r.start, '‹'); } else { out.insert(r.end, '›'); out.insert(r.start, '|'); }
        }
        out
    }
    fn check(before: &str, what: impl Fn(&mut Pen), after: &str) {
        let (mut doc, mut on) = read(before);
        what(&mut Pen { doc: &mut doc, on: &mut on, now: 0.0 });
        assert_eq!(say(&doc, &on), after, "from {before:?}");
        // and back, as far as it goes
        while (Pen { doc: &mut doc, on: &mut on, now: 0.0 }).undo(true).is_some() {}
        assert_eq!(doc.text.all(), read(before).0.text.all());
    }
    fn types(words: &'static str) -> impl Fn(&mut Pen) { move |p| for c in words.chars() { if c == '\n' { p.enter(); } else { p.typed(&c.to_string()); } } }

    #[test]
    fn typing_helps_a_bit() {
        check("|", types("fn a(x: u8) {\nb(\"hi\")"), "fn a(x: u8) {\n    b(\"hi\")|\n}");
        check("a|b", types("("), "a(|b");
        check("(|)", types(")"), "()|)"); // that one was there before
        check("‹ab|", types("("), "(‹ab|)");
        check("|ab› |cd›", types("\""), "\"|ab›\" \"|cd›\"");
        check("it|", types("'s"), "it's|");
        check("\"a|\"", types("\""), "\"a\"|\"");
        check("&|", types("'a "), "&'a |");
        check("fn a() {\n    if b {\n        c();\n        |", types("}"), "fn a() {\n    if b {\n        c();\n    }|");
        check("‹a| ‹b|", types("x"), "x| x|");
        check("a|", types("ă🦀"), "aă🦀|");
    }

    #[test]
    fn enter_knows_where_the_code_is() {
        check("    a;|", types("\n"), "    a;\n    |");
        check("    a(|b);", types("\n"), "    a(\n        |b);");
        check("fn a() {|}", types("\n"), "fn a() {\n    |\n}");
        check("\tif a {|", types("\n"), "\tif a {\n\t\t|");
        check("    /// one|", types("\ntwo"), "    /// one\n    /// two|");
        check("// one| two", types("\n"), "// one\n// |two");
        check("// one {|", types("\n"), "// one {\n|");
        check("a {\n    |\n}", types("\n"), "a {\n\n    |\n}");
        check("fn a() {\n    b|()\n}", |p| p.new_line(true), "fn a() {\n    b()\n    |\n}");
        check("fn a() {|\n}", |p| p.new_line(true), "fn a() {\n    |\n}");
        check("a\n    b|()", |p| p.new_line(false), "a\n    |\n    b()");
        check("ab|", |p| p.new_line(true), "ab\n|");
    }

    #[test]
    fn erasing() {
        check("a|b", |p| p.erase(false), "|b");
        check("        |b", |p| p.erase(false), "    |b");
        check("      |b", |p| p.erase(false), "    |b");
        check("a\n|b", |p| p.erase(false), "a|b");
        check("|", |p| { p.typed("("); p.erase(false); }, "|");
        check("(|)", |p| p.erase(false), "|)");
        check("a.name|", |p| p.erase(true), "a.|");
        check("a    |", |p| p.erase(true), "a|");
        check("a| b.c", |p| p.delete(true), "a|.c");
        check("a|\nb", |p| p.delete(false), "a|b");
        check("|ab |ab", |p| p.delete(false), "|b |b");
        check("e\u{301}|", |p| p.erase(false), "|");
        check("🇷🇴|", |p| p.erase(false), "|");
        check("ab|cd", |p| p.erase_line(true), "ab|");
        check("ab|cd", |p| p.erase_line(false), "|cd");
        check("a b|c| d", |p| p.erase(true), "a | d"); // both words are one place now
    }

    #[test]
    fn tab_and_back() {
        check("a|", |p| p.tab(false), "a   |");
        check("fn a() {\n|\n}", |p| p.tab(false), "fn a() {\n    |\n}");
        check("‹a\n\n    b|", |p| p.tab(false), "    ‹a\n\n        b|");
        check("‹a\n  b|", |p| p.tab(false), "  ‹a\n    b|"); // this one goes two at a time
        check("    ‹a\n    b\nc|", |p| p.tab(true), "‹a\nb\nc|");
        check("\ta\n\tb|", |p| p.tab(false), "\ta\n\tb\t|");
        check("\t\ta|", |p| p.tab(true), "\ta|");
        check("a|", |p| p.tab(true), "a|");
        check("‹ab\n|cd", |p| p.indent(false), "    ‹ab\n|cd");
    }

    #[test]
    fn whole_lines() {
        check("a\nb|\nc", |p| p.move_lines(true), "a\nc\nb|");
        check("a\n‹b\nc|\nd\n", |p| p.move_lines(false), "‹b\nc|\na\nd\n");
        check("a|\nb", |p| p.move_lines(false), "a|\nb");
        check("a\nb|", |p| p.move_lines(false), "b|\na");
        check("a|\nb\nc|\nd", |p| p.move_lines(true), "b\na|\nd\nc|");
        check("a|b\nc", |p| p.copy_lines(true), "ab\na|b\nc");
        check("a|b\nc", |p| p.copy_lines(false), "a|b\nab\nc");
        check("a|\nb|", |p| p.copy_lines(true), "a\nb\na|\nb|");
        check("x\na|\ny\nb|", |p| p.copy_lines(false), "x\na|\na\ny\nb|\nb");
        check("ab|c\ndefg\nh", |p| p.delete_lines(), "de|fg\nh");
        check("a\nb|", |p| p.delete_lines(), "a|");
        check("a|", |p| p.delete_lines(), "|");
        check("    a|\n  b", |p| { p.whole_lines(); p.comment(); }, "‹    // a\n|  b");
        check("‹  a\n\n    b|", |p| p.comment(), "‹  // a\n\n  //   b|");
        check("‹  // a\n\n  //   b|", |p| p.comment(), "‹  a\n\n    b|");
        check("/// why\nfn a|", |p| { p.all(); p.comment(); p.comment(); }, "‹/// why\nfn a|");
        check("a ‹b| c", |p| { p.block_comment(); p.block_comment(); }, "a ‹b| c");
    }

    #[test]
    fn many_cursors() {
        check("a|b ab ab abc", |p| { p.next_same(); p.next_same(); }, "‹ab| ‹ab| ab abc");
        check("a|b ab abc", |p| { p.all_same(); p.typed("x"); }, "x| x| abc");
        check("‹ab| abc ab", |p| p.all_same(), "‹ab| ‹ab|c ‹ab|");
        check("ab|c\nx\nabcd", |p| { p.beside(true); p.beside(true); p.typed("-"); }, "ab-|c\nx-|\nab-|cd");
        check("|abc\nabc", |p| { p.block((0, 1), (1, 2)); p.erase(false); }, "a|c\na|c");
        check("a| b|", |p| { p.less(); }, "a b|");
        check("a|b", |p| { p.add(2, 2); p.add(1, 1); }, "ab|");
        // two in the same place are one
        check("a|b|", |p| p.go(Move::End, false), "ab|");
        check("‹a|b", |p| { p.next_same(); }, "‹a|b");
    }

    #[test]
    fn going_places() {
        check("  ab|", |p| p.go(Move::Start, false), "  |ab");
        check("  |ab", |p| p.go(Move::Start, true), "|  ›ab");
        check("abcd|\na\nabcd", |p| { p.go(Move::Down(1), false); p.go(Move::Down(1), false); }, "abcd\na\nabcd|");
        check("a|b", |p| p.go(Move::Up(1), false), "|ab");
        check("a‹b|c", |p| p.go(Move::Left, false), "a|bc");
        check("a(b[c|d])", |p| p.partner(), "a(b[cd|])");
        check("|(b)", |p| { p.partner(); p.partner(); }, "|(b)");
        check("a(b, \"c |d\")", |p| { p.more(); p.more(); }, "a(b, \"‹c d|\")");
        check("a(b, c|d)", |p| { p.more(); p.more(); p.more(); p.less_again(); }, "a(‹b, cd|)");
    }

    #[test]
    fn copy_and_paste() {
        let copy = |text: &str| { let (mut doc, mut on) = read(text); Pen { doc: &mut doc, on: &mut on, now: 0.0 }.copy() };
        assert_eq!((copy("a|b\nc"), copy("‹a|b ‹c|")), (("ab\n".into(), true), ("a\nc".into(), false)));
        check("a\nb|c", |p| p.paste("x\r\n", true), "a\nx\nb|c");
        check("a|b|", |p| p.paste("1\n2", false), "a1|b2|");
        check("‹a|b", |p| p.paste("x\ny", false), "x\ny|b");
        check("a|b\nc", |p| { let (words, whole) = p.cut(); p.paste(&words, whole); }, "ab\nc|".replace("ab\nc|", "ab\nc|").as_str());
    }

    // on the map you write in one function: whatever you do, the code around it stays
    #[test]
    fn a_piece_stays_a_piece() {
        let (mut doc, mut on) = (Doc::new(Buffer::new("one\nfn a() {\n}\ntwo")), Cursors::default());
        on.within = Some(4..14);
        let mut p = Pen { doc: &mut doc, on: &mut on, now: 0.0 };
        p.go(Move::Top, false);
        p.erase(false); // the line above it isn't yours
        p.move_lines(false);
        p.enter();
        p.go(Move::Bottom, false);
        p.delete(false);
        p.typed("x");
        assert_eq!(p.doc.text.all(), "one\n\nfn a() {\n}x\ntwo");
        assert_eq!(p.on.within, Some(4..16));
        p.all();
        p.erase(false);
        assert_eq!((p.doc.text.all(), p.on.within.clone()), ("one\n\ntwo", Some(4..4)));
        while p.undo(true).is_some() {}
        assert_eq!((p.doc.text.all(), p.on.within.clone()), ("one\nfn a() {\n}\ntwo", Some(4..14)));
        // a step from before you were in this piece
        p.on.within = None;
        p.go(Move::Top, false);
        p.typed("//");
        p.on.within = Some(6..16);
        assert!(p.undo(true).is_some() && p.on.within == Some(4..14) && p.on.main().to == 4);
    }

    #[test]
    fn takes_a_suggestion() {
        let take = |typed: &'static str, new: &'static str, stop: Range<usize>| move |p: &mut Pen| p.take(typed, new, stop.clone());
        check("s.sp|;", take("sp", "split()", 6..6), "s.split(|);");
        check("So| So|", take("So", "Some(())", 5..7), "Some(‹()|) Some(‹()|)");
        check("self.vi|ew.a", take("vi", "view", 4..4), "self.view|.a");
        check("So|me_x", take("So", "Some()", 5..5), "Some(|)me_x"); // not the end of that one
        check("fn ne|", take("fn ne", "fn next() {}", 11..11), "fn next() {|}");
        check("a.| b", take("", "len()", 5..5), "a.len()| b");
        // its bracket is there already, and then you type on
        check("sp|", |p| { p.take("sp", "split()", 6..6); p.typed("x"); p.typed(")"); }, "split(x)|");
        // the `use` line is part of it, also when you write in one piece only
        let (mut doc, mut on) = read("fn a() { Ha| }");
        on.within = Some(0..13);
        let mut pen = Pen { doc: &mut doc, on: &mut on, now: 0.0 };
        pen.take("Ha", "HashMap", 7..7);
        pen.everywhere(|p| p.also(&[(0..0, "use x;\n".into())]));
        assert_eq!((say(pen.doc, pen.on), pen.on.within.clone()), ("use x;\nfn a() { HashMap| }".into(), Some(7..25)));
        assert_eq!(pen.undo(true).as_deref(), Some("the suggestion “HashMap”"));
        assert_eq!(say(pen.doc, pen.on), "fn a() { Ha| }");
        pen.undo(false);
        assert_eq!(say(pen.doc, pen.on), "use x;\nfn a() { HashMap| }");
        // you typed on before it came: then it's one of its own
        let mut pen = Pen { doc: &mut doc, on: &mut on, now: 0.0 };
        pen.typed("x");
        pen.everywhere(|p| p.also(&[(0..0, "use y;\n".into())]));
        assert_eq!(pen.undo(true).as_deref(), Some("a `use` line"));
    }

    #[test]
    fn undo_says_what_it_was() {
        let (mut doc, mut on) = read("|");
        let mut now = 0.0;
        for c in "let a = b;".chars() { now += 50.0; Pen { doc: &mut doc, on: &mut on, now }.typed(&c.to_string()); }
        let mut undo = |back| Pen { doc: &mut doc, on: &mut on, now }.undo(back);
        let names: Vec<String> = std::iter::from_fn(|| undo(true)).collect();
        assert_eq!(names, ["typed “b;”", "typed “=”", "typed “a”", "typed “let”"]);
        assert!(undo(false).is_some() && undo(false).is_some() && undo(true).is_some() && undo(false).is_some());
        assert_eq!(say(&doc, &on), "let a |");
        // something new: what you undid is gone
        Pen { doc: &mut doc, on: &mut on, now }.typed("x");
        assert!(Pen { doc: &mut doc, on: &mut on, now }.undo(false).is_none());
        // a pause is a new step too
        Pen { doc: &mut doc, on: &mut on, now: now + 5000.0 }.typed("y");
        assert_eq!(Pen { doc: &mut doc, on: &mut on, now }.undo(true).unwrap(), "typed “y”");
        assert_eq!(doc.text.all(), "let a x");
    }

    // Everything at random, on strange texts. It never breaks, and all of it can be undone and done again
    #[test]
    fn anything_can_happen() {
        let words = ["(", ")", "{", "}", "\"", "'", "a", "ă", "🇷🇴", " ", "/", "\t", "x\ny", "漢", "e\u{301}", "\\", "<", "[", "]"];
        let texts = ["", "fn a() {\n    b(\"c\");\n}\n", "\tx\r\n\ty\n\n\n", "ă🇷🇴漢\n  // e\u{301}\n/* a\n", "a\r\nb\r\n", "((([[[{{{\n\"\n'"];
        let mut state = 7u64;
        for round in 0..400 {
            let mut next = |most: usize| { state ^= state << 13; state ^= state >> 7; state ^= state << 17; (state >> 20) as usize % most.max(1) };
            let raw = texts[round % texts.len()];
            let (mut doc, mut on, mut other) = (Doc::new(Buffer::new(raw)), Cursors::default(), Cursors::default());
            let mut now = 0.0;
            for _ in 0..60 {
                now += next(900) as f64;
                let long = doc.text.all().len();
                let mut p = Pen { doc: &mut doc, on: &mut on, now };
                let (a, b, yes) = (p.doc.text.safe(next(long + 1)), p.doc.text.safe(next(long + 1)), next(2) == 0);
                match next(34) {
                    0..=5 => p.typed(words[next(words.len())]),
                    6 => p.enter(), 7 => p.erase(yes), 8 => p.delete(yes), 9 => p.tab(yes), 10 => p.indent(yes), 11 => p.move_lines(yes), 12 => p.copy_lines(yes), 13 => p.delete_lines(),
                    14 => p.comment(), 15 => p.block_comment(), 16 => { let (words, whole) = p.cut(); if yes { p.paste(&words, whole); } } 17 => p.paste(["a\nb\n", "x", "1\n2\n3"][next(3)], yes),
                    18 => p.add(a, b), 19 => p.put(a, b), 20 => p.beside(yes), 21 => p.next_same(), 22 => p.all_same(), 23 => p.more(), 24 => p.less_again(), 25 => p.partner(),
                    26 => p.go([Move::Left, Move::Right, Move::WordLeft, Move::WordRight, Move::Up(1), Move::Down(1), Move::Up(9), Move::Down(9), Move::Start, Move::End, Move::Top, Move::Bottom][next(12)], yes),
                    27 => { p.undo(yes); } 28 => p.new_line(yes), 29 => p.erase_line(yes), 30 => p.whole_lines(),
                    31 => { let places = find::find(p.doc.text.all(), "a", yes, !yes); p.replace(&places, "bb"); }
                    32 => { let new: String = p.doc.text.all().lines().rev().map(|l| format!("{l}\n")).collect(); p.become_(&new, How::Formatted); }
                    _ => { p.block((next(5), next(9)), (next(5), next(9))); }
                }
                for change in doc.news() { other.follow(&change); }
                assert!(doc.text.fine(), "round {round}");
                for on in [&on, &other] {
                    assert!(on.list.iter().all(|c| doc.text.safe(c.from) == c.from && doc.text.safe(c.to) == c.to), "round {round}: {on:?}");
                    assert!(on.list.windows(2).all(|w| w[0].range().end <= w[1].range().start) && on.main < on.list.len(), "round {round}: {on:?}");
                }
            }
            let last = doc.text.raw();
            let mut p = Pen { doc: &mut doc, on: &mut on, now };
            while p.undo(true).is_some() {}
            assert_eq!(p.doc.text.raw(), raw);
            while p.undo(false).is_some() {}
            // what was undone in the end is done again too, so it can only be further
            if p.doc.text.raw() != last { let mut found = false; while p.undo(true).is_some() { found |= p.doc.text.raw() == last; } assert!(found, "round {round}"); }
        }
    }
}
