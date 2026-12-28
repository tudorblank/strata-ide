use std::ops::Range;

use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};
use unicode_width::UnicodeWidthChar;

// The text of one file. A place in it is a number of bytes from the start, always between two letters. One plain String is fast
// enough: a letter in a file of 20,000 lines costs less than a hundredth of a millisecond

pub const TAB: usize = 4;

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Buffer {
    all: String, // lines end with \n in here
    starts: Vec<usize>, // where each line begins
    windows: bool, // they end with \r\n on the disk
    marked: bool, // there's an invisible mark in front of it on the disk
}

// one piece of text that takes the place of another. `at`: in the text before anything changed
#[derive(Clone, PartialEq, Debug)]
pub struct Swap { pub at: usize, pub old: String, pub new: String }
// all of them at the same time, from the first to the last
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Change(pub Vec<Swap>);

impl Change {
    // the way back
    pub fn back(&self) -> Self {
        let mut by = 0isize;
        Self(self.0.iter().map(|s| { let at = s.at.saturating_add_signed(by); by += s.new.len() as isize - s.old.len() as isize; Swap { at, old: s.new.clone(), new: s.old.clone() } }).collect())
    }
    // Where this place is afterwards. `after`: what's put in right there comes before it
    pub fn follow(&self, place: usize, after: bool) -> usize {
        let mut by = 0isize;
        for s in &self.0 {
            let end = s.at + s.old.len();
            if place < s.at || place == s.at && !after { break }
            // it was in the middle of something that's gone
            if place < end || place == s.at && s.old.is_empty() || place == end && !after && !s.old.is_empty() {
                let at = s.at.saturating_add_signed(by);
                return if place == s.at && !s.old.is_empty() { at } else { at + s.new.len() }
            }
            by += s.new.len() as isize - s.old.len() as isize;
        }
        place.saturating_add_signed(by)
    }
    // The same for where a piece of code begins. What's put in right there is a part of it, but a `use` line never is
    pub fn follow_start(&self, place: usize) -> usize {
        let uses = |s: &Swap| s.at == place && s.old.is_empty() && s.new.trim_start().starts_with("use ") && s.new.ends_with('\n');
        self.follow(place, self.0.iter().any(uses))
    }
}

// how many columns a letter needs, if it starts in that one
pub fn cells(c: char, column: usize) -> usize { if c == '\t' { TAB - column % TAB } else if c == '\r' { 0 } else { c.width().unwrap_or(1) } }
pub fn columns(text: &str) -> usize { text.chars().fold(0, |at, c| at + cells(c, at)) }
pub fn is_word(c: char) -> bool { c.is_alphanumeric() || c == '_' }

fn starts(all: &str) -> Vec<usize> { std::iter::once(0).chain(all.bytes().enumerate().filter(|b| b.1 == b'\n').map(|b| b.0 + 1)).collect() }

impl Buffer {
    // how it is on the disk
    pub fn new(raw: &str) -> Self {
        let text = raw.strip_prefix('\u{feff}').unwrap_or(raw);
        // only if all of them are like that. Some are, and some aren't? Then those stay how they are
        let windows = text.contains('\n') && text.matches('\n').count() == text.matches("\r\n").count();
        let all = if windows { text.replace("\r\n", "\n") } else { text.to_string() };
        Self { starts: starts(&all), all, windows, marked: text.len() < raw.len() }
    }
    // exactly how it goes back to the disk
    pub fn raw(&self) -> String {
        let text = if self.windows { self.all.replace('\n', "\r\n") } else { self.all.clone() };
        if self.marked { format!("\u{feff}{text}") } else { text }
    }
    // from now on its lines end like the ones in here
    pub fn end_like(&mut self, raw: &str) { let other = Self::new(raw); if other.lines() > 1 { self.windows = other.windows; } self.marked = other.marked; }
    // what's in this one, how it would be in here
    pub fn like(&self, raw: &str) -> String { Self::new(raw).all }

    pub fn all(&self) -> &str { &self.all }
    pub fn lines(&self) -> usize { self.starts.len() }
    pub fn start(&self, line: usize) -> usize { self.starts.get(line).copied().unwrap_or(self.all.len()) }
    // where the next one starts, or where the text ends
    pub fn next(&self, line: usize) -> usize { self.start(line + 1) }
    pub fn end(&self, line: usize) -> usize { self.start(line) + self.line(line).len() }
    // without what ends it
    pub fn line(&self, line: usize) -> &str {
        let text = &self.all[self.start(line)..self.next(line)];
        let text = text.strip_suffix('\n').unwrap_or(text);
        text.strip_suffix('\r').unwrap_or(text)
    }
    pub fn line_of(&self, at: usize) -> usize { self.starts.partition_point(|&s| s <= at).saturating_sub(1) }
    pub fn indent(&self, line: usize) -> &str { let text = self.line(line); &text[..text.len() - text.trim_start_matches([' ', '\t']).len()] }

    pub fn column(&self, at: usize) -> usize { columns(&self.all[self.start(self.line_of(at))..at]) }
    // The place in that column, or as close as there is. Past the end of the line: its end
    pub fn place(&self, line: usize, column: usize) -> usize {
        let line = line.min(self.lines() - 1);
        let (mut at, mut now) = (self.start(line), 0);
        for one in self.line(line).graphemes(true) {
            let wide = one.chars().fold(0, |w, c| w + cells(c, now + w));
            if now + wide > column { return if (column - now) * 2 > wide { at + one.len() } else { at } }
            (at, now) = (at + one.len(), now + wide);
        }
        at
    }
    // never in the middle of a letter
    pub fn safe(&self, at: usize) -> usize { let mut at = at.min(self.all.len()); while !self.all.is_char_boundary(at) { at -= 1; } at }

    // one letter further, the way people count them: 🇷🇴 is one
    pub fn left(&self, at: usize) -> usize { GraphemeCursor::new(at, self.all.len(), true).prev_boundary(&self.all, 0).ok().flatten().unwrap_or(0) }
    pub fn right(&self, at: usize) -> usize { GraphemeCursor::new(at, self.all.len(), true).next_boundary(&self.all, 0).ok().flatten().unwrap_or(self.all.len()) }
    pub fn before(&self, at: usize) -> Option<char> { self.all[..at].chars().next_back() }
    pub fn after(&self, at: usize) -> Option<char> { self.all[at..].chars().next() }

    // The word here, or the one that just ended. Between two signs: those. Never more than one line
    pub fn word(&self, at: usize) -> Range<usize> {
        let line = self.line_of(at);
        let (start, end) = (self.start(line), self.end(line));
        let at = at.min(end);
        let kind = |c: char| if is_word(c) { 2 } else if c.is_whitespace() { 0 } else { 1 };
        let (before, after) = (self.all[start..at].chars().next_back().map(kind), self.all[at..end].chars().next().map(kind));
        let Some(this) = before.max(after) else { return at..at };
        let left: usize = self.all[start..at].chars().rev().take_while(|&c| kind(c) == this).map(char::len_utf8).sum();
        let right: usize = self.all[at..end].chars().take_while(|&c| kind(c) == this).map(char::len_utf8).sum();
        at - left..at + right
    }
    // to where the next word ends, or where the last one begins. A single sign in front of a word goes with it
    pub fn word_right(&self, at: usize) -> usize {
        let line = self.line_of(at);
        let (from, line) = if at >= self.end(line) { if line + 1 >= self.lines() { return self.all.len() } (self.start(line + 1), line + 1) } else { (at, line) };
        let rest = &self.all[from..self.end(line)];
        let space = rest.len() - rest.trim_start().len();
        let words = &rest[space..];
        let run = |text: &str, word: bool| text.chars().take_while(|&c| !c.is_whitespace() && is_word(c) == word).map(char::len_utf8).sum::<usize>();
        let signs = run(words, false);
        let one = words.chars().next().is_some_and(|c| c.len_utf8() == signs);
        from + space + if signs == 0 || one { signs + run(&words[signs..], true) } else { signs }
    }
    pub fn word_left(&self, at: usize) -> usize {
        let line = self.line_of(at);
        if at == self.start(line) { return if line == 0 { 0 } else { self.end(line - 1) } }
        let before = self.all[self.start(line)..at].trim_end();
        let run = |text: &str, word: bool| text.chars().rev().take_while(|&c| !c.is_whitespace() && is_word(c) == word).map(char::len_utf8).sum::<usize>();
        let word = run(before, true);
        let rest = &before[..before.len() - word];
        // like `|self.` + `name`: only the name
        let signs = if word == 0 { run(rest, false) } else { 0 };
        let more = if word == 0 && signs == 1 { run(&rest[..rest.len() - 1], true) } else { 0 };
        self.start(line) + before.len() - word - signs - more
    }

    pub fn apply(&mut self, change: &Change) {
        match &change.0[..] {
            [] => {}
            [one] => {
                let (first, last) = (self.line_of(one.at), self.line_of(one.at + one.old.len()));
                self.all.replace_range(one.at..one.at + one.old.len(), &one.new);
                let new: Vec<usize> = one.new.bytes().enumerate().filter(|b| b.1 == b'\n').map(|b| one.at + b.0 + 1).collect();
                let many = new.len();
                self.starts.splice(first + 1..=last, new);
                let by = one.new.len() as isize - one.old.len() as isize;
                for start in &mut self.starts[first + 1 + many..] { *start = start.saturating_add_signed(by); }
            }
            all => {
                let mut out = String::with_capacity(self.all.len() + all.iter().map(|s| s.new.len()).sum::<usize>());
                let mut at = 0;
                for s in all { out += &self.all[at..s.at]; out += &s.new; at = s.at + s.old.len(); }
                out += &self.all[at..];
                (self.starts, self.all) = (starts(&out), out);
            }
        }
    }
    // is it still in one piece
    #[cfg(any(test, feature = "check"))]
    pub fn fine(&self) -> bool { self.starts == starts(&self.all) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_gives_back_what_it_got() {
        for raw in ["", "a", "a\n", "a\r\nb\r\n", "\u{feff}a\r\nb", "a\r\nb\nc", "\n\n", "\r\n", "a\rb\n"] { assert_eq!(Buffer::new(raw).raw(), raw, "{raw:?}"); }
        let text = Buffer::new("one\r\ntwo\r\n");
        assert_eq!((text.all(), text.lines(), text.line(1), text.line(2)), ("one\ntwo\n", 3, "two", ""));
        assert_eq!(Buffer::new("a\r\nb\nc").line(0), "a");
    }

    #[test]
    fn letters_and_columns() {
        let text = Buffer::new("\tlet ă = \"🇷🇴漢\"; e\u{301}!\n");
        let flag = text.all().find('🇷').unwrap();
        assert_eq!((text.right(flag), text.left(flag + 8)), (flag + 8, flag));
        assert_eq!(text.column(flag), 4 + 9);
        let after = flag + 8;
        assert_eq!((text.column(after + 3) - text.column(after), text.place(0, text.column(after) + 2)), (2, after + 3));
        let accent = text.all().find("e\u{301}").unwrap();
        assert_eq!(text.right(accent), accent + 3);
        // every column has a place, and every place its column
        for column in 0..40 { let at = text.place(0, column); assert!(text.all().is_char_boundary(at) && text.column(at) <= column + 2); }
        assert_eq!((text.place(0, 1), text.place(0, 3), text.place(9, 9)), (0, 1, text.all().len()));
    }

    #[test]
    fn words() {
        let text = Buffer::new("    self.name += 12; // ăâ\nb");
        let mut stops = vec![0];
        while stops[stops.len() - 1] < text.all().len() { stops.push(text.word_right(stops[stops.len() - 1])); }
        let seen: Vec<&str> = stops.windows(2).map(|w| &text.all()[w[0]..w[1]]).collect();
        assert_eq!(seen, ["    self", ".name", " +=", " 12", ";", " //", " ăâ", "\nb"]);
        assert_eq!((text.word_left(13), text.word_left(9), text.word_left(4), text.word_left(0)), (9, 4, 0, 0));
        assert_eq!((text.word(6), text.word(8), text.word(14), text.word(1)), (4..8, 4..8, 14..16, 0..4));
    }

    #[test]
    fn a_place_moves_with_the_text() {
        let swap = |at, old: &str, new: &str| Swap { at, old: old.into(), new: new.into() };
        let change = Change(vec![swap(2, "", "XY"), swap(4, "ef", "")]);
        let mut text = Buffer::new("ab\ncefgh");
        let was = text.clone();
        text.apply(&change);
        assert_eq!((text.all(), text.fine()), ("abXY\ncgh", true));
        assert_eq!([1, 2, 3, 5, 6, 7].map(|at| change.follow(at, true)), [1, 4, 5, 6, 6, 7]);
        assert_eq!(change.follow(2, false), 2);
        text.apply(&change.back());
        assert_eq!(text, was);
    }
}
