use std::ops::Range;

use crate::draw::fonts::Font;
use crate::draw::ink::{ACCENT, BRIGHT, DIM, FAINT, GONE, HOVER, RAISED, TEXT};
use crate::draw::paint::{color, Painter, Rect, rect, Side};
use crate::edit::find;
use crate::ui::{Act, Point, Seek, Zones};
use crate::yours::sticky::Typing;

// The small bar on top of a file: find words in it, change them into others, or go to a line

const ROW: f64 = 36.0;
const WIDE: f64 = 470.0;

#[derive(Default)]
pub struct Finder {
    pub open: bool,
    pub focus: bool, // what you type goes in here
    pub what: Typing,
    pub with: Typing,
    pub more: bool, // you can replace them too
    pub second: bool, // you're in the lower one
    pub line: bool, // it's about a line number
    pub case: bool,
    pub whole: bool,
    pub from: usize, // where you were in the text when you began
    pub found: Vec<Range<usize>>,
    known: Option<(String, u64, String, bool, bool)>, // which file, which version of it, and what for
}

impl Finder {
    pub fn start(&mut self, words: Option<String>, more: bool, line: bool, from: usize) {
        if line != self.line { self.what = Typing::default(); }
        if let Some(words) = words { self.what = Typing::new(&words); }
        self.what.all = !self.what.text.is_empty();
        (self.open, self.focus, self.second, self.line, self.from) = (true, true, false, line, from);
        self.more = !line && (more || self.more);
    }
    pub fn close(&mut self) { (self.open, self.focus, self.known) = (false, false, None); self.found.clear(); }
    pub fn field(&mut self) -> &mut Typing { if self.second { &mut self.with } else { &mut self.what } }
    // true: it's something else now
    pub fn look(&mut self, path: &str, version: u64, all: &str) -> bool {
        let key = (path.to_string(), version, self.what.typed(), self.case, self.whole);
        if !self.open || self.line || self.known.as_ref() == Some(&key) { return false }
        self.found = find::find(all, &key.2, self.case, self.whole);
        self.known = Some(key);
        true
    }
    // the first one from here on, or the last one before
    pub fn next(&self, at: &Range<usize>, on: bool) -> Option<Range<usize>> {
        if on { self.found.iter().find(|r| r.start >= at.end && *r != at).or(self.found.first()) } else { self.found.iter().rev().find(|r| r.end <= at.start && *r != at).or(self.found.last()) }.cloned()
    }

    // Gives back where the cursor is, if it's in here
    pub fn draw(&self, p: &mut Painter, zones: &mut Zones, frame: Rect, now: &Range<usize>, blink: bool) -> Option<Rect> {
        let wide = WIDE.min(frame.w - 24.0);
        if wide < 160.0 { return None }
        let r = rect(frame.right() - wide - 18.0, frame.y + 6.0, wide, if self.more { ROW * 2.0 } else { ROW });
        zones.block(p, r);
        p.shadow(rect(r.x, r.y + 3.0, r.w, r.h), 6.0, 16.0, color(0).part(0.6));
        p.fill(r, 6.0, RAISED);
        p.border(r, 6.0, 1.0, color(0x4A4A4A));
        let mut caret = None;
        p.inside(r, |p| {
            let middle = r.y + ROW / 2.0;
            let mut right = r.right() - 6.0;
            let mut tool = |p: &mut Painter, words: &str, seek: Seek, on: bool, tip: &str| {
                let long = p.wide(Font::Ui, 13.0, words).max(12.0) + 12.0;
                right -= long + 2.0;
                let place = rect(right, middle - 12.0, long, 24.0);
                let hot = zones.add(p, place, Act::Seek(seek), Point::None, tip);
                if on { p.fill(place, 4.0, ACCENT.part(0.3)); } else if hot { p.fill(place, 4.0, HOVER); }
                p.squeezed(right + long / 2.0, middle, Side::Middle, Font::Ui, 13.0, long, if on { BRIGHT } else { TEXT }, words);
            };
            tool(p, "×", Seek::Close, false, "Close (Esc)");
            if !self.line {
                tool(p, "↓", Seek::Next(true), false, "The next one (Enter)");
                tool(p, "↑", Seek::Next(false), false, "The one before (Shift Enter)");
                tool(p, "“ab”", Seek::Whole, self.whole, "Only whole words (Alt W)");
                tool(p, "Aa", Seek::Case, self.case, "Big and small letters are different (Alt C)");
                tool(p, "⇄", Seek::More, self.more, "Replace them too (Ctrl H)");
            }
            let words = if self.line { String::new() } else if self.what.text.is_empty() { String::new() } else if self.found.is_empty() { "nothing".into() } else {
                let many = if self.found.len() >= find::MOST { format!("{}+", find::MOST) } else { self.found.len().to_string() };
                match self.found.iter().position(|f| f == now) { Some(n) => format!("{} of {many}", n + 1), None => many }
            };
            let long = p.wide(Font::Ui, 12.0, &words);
            right -= long + 8.0;
            p.text(right, middle, Font::Ui, 12.0, if self.found.is_empty() { GONE } else { DIM }, &words);
            let mut field = |p: &mut Painter, zones: &mut Zones, words: &Typing, y: f64, end: f64, hint: &str, second: bool| {
                let place = rect(r.x + 6.0, y - 13.0, (end - r.x - 12.0).max(20.0), 26.0);
                let on = self.focus && self.second == second;
                zones.add(p, place, Act::Seek(Seek::Field(second)), Point::None, "");
                p.fill(place, 4.0, color(0x161616));
                p.edge(place, 4.0, if on { ACCENT } else { color(0x3A3A3A) });
                let text = words.typed();
                let before = p.wide(Font::Code, 13.0, &words.text[..words.cursor.min(words.text.len())].iter().collect::<String>());
                p.inside(rect(place.x + 6.0, place.y, place.w - 12.0, place.h), |p| {
                    // a long one: you see the part with the cursor
                    let x = place.x + 8.0 - (before - place.w + 24.0).max(0.0);
                    if text.is_empty() { p.text(x, y, Font::Ui, 13.0, FAINT, hint); }
                    if words.all && on { let all = p.wide(Font::Code, 13.0, &text); p.fill(rect(x, y - 9.0, all, 18.0), 0.0, ACCENT.part(0.35)); }
                    p.text(x, y, Font::Code, 13.0, BRIGHT, &text);
                    if on { caret = Some(rect(x + before, y - 9.0, 2.0, 18.0)); if blink { p.fill(rect(x + before - 0.5, y - 9.0, 1.5, 18.0), 0.0, ACCENT); } }
                });
            };
            field(p, zones, &self.what, middle, right, if self.line { "Go to line…" } else { "Find…" }, false);
            if self.more {
                let y = middle + ROW - 3.0;
                let mut end = r.right() - 6.0;
                for (words, seek, tip) in [("All", Seek::All, "Every one of them (Ctrl Alt Enter)"), ("Replace", Seek::Replace, "This one, and on to the next (Enter)")] {
                    let long = p.wide(Font::Ui, 13.0, words) + 18.0;
                    end -= long + 2.0;
                    let place = rect(end, y - 12.0, long, 24.0);
                    let hot = zones.add(p, place, Act::Seek(seek), Point::None, tip);
                    p.fill(place, 4.0, if hot { HOVER } else { color(0x303030) });
                    p.squeezed(end + long / 2.0, y, Side::Middle, Font::Ui, 13.0, long, TEXT, words);
                }
                field(p, zones, &self.with, y, end, "Replace with…", true);
            }
        });
        caret
    }
}
