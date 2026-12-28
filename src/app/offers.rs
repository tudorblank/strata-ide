use std::ops::Range;
use std::sync::Arc;

use super::*;
use crate::map::meaning::Meaning;
use crate::edit::{buffer::{is_word, Buffer}, code, merge, pen::unit};
use crate::offers::{fill, Edit, Offer, Question};
use crate::side::{meaning::beside, offers::List};

// Suggestions while you type: when they come, when they go, and what happens when you take one. What fits comes from rust-analyzer,
// a moment later and on another thread. So every answer is about a text that can be different by now

// The place where a word begins. As long as that's the same, it's still the same list
#[derive(Clone, PartialEq, Debug)]
struct Spot { file: u64, line: usize, before: String }

impl Spot {
    // and what you typed of the word until here
    fn of(file: u64, text: &Buffer, at: usize) -> (Self, String) {
        let line = text.line_of(at);
        let left = text.all().get(text.start(line)..at).unwrap_or_default();
        let (before, typed) = left.split_at(left.trim_end_matches(is_word).len());
        (Self { file, line, before: before.into() }, typed.into())
    }
}

struct Open { list: List, spot: Spot, typed: String, about: Arc<Question>, page: Page }

// What's written about the chosen one. You type? Then it's away: it only comes when you stop, or when you choose with the arrows
#[derive(Default)]
struct Page { name: Option<String>, due: Option<f64>, says: Option<Meaning> }
const STOPPED: f64 = 600.0; // milliseconds
const CHOSE: f64 = 150.0;

#[derive(Default)]
pub(super) struct Offers {
    number: u64, // of the last question
    waits: Option<Spot>, // it isn't answered yet
    open: Option<Open>,
    more: Option<(u64, u64, Option<String>)>, // you took one, and its `use` line is on its way: which question, which file, and what for
}

// the list you see
impl Offers {
    pub(super) fn list(&mut self) -> Option<&mut List> { self.open.as_mut().map(|o| &mut o.list).filter(|l| !l.empty()) }
    pub(super) fn due(&self) -> Option<f64> { self.open.as_ref()?.page.due }
}

impl App {
    // where you type now. None: you don't, or something is selected
    fn typing_at(&self) -> Option<(Spot, String)> {
        let id = self.pen().filter(|_| self.half.is_empty())?;
        let (text, on) = self.files.cursors(id)?;
        Some(on.main()).filter(|c| c.empty()).map(|c| Spot::of(id, text, c.to))
    }
    fn close_offers(&mut self) { (self.offers.open, self.offers.waits) = (None, None); }

    // --- when they come

    // you typed this
    pub(super) fn offer(&mut self, words: &str) {
        let mut letters = words.chars();
        let (Some(c), None, Some((spot, typed))) = (letters.next(), letters.next(), self.typing_at()) else { return self.close_offers() };
        let before = spot.before.as_str();
        let good = if is_word(c) { !typed.starts_with(|c: char| c.is_ascii_digit()) } else {
            // not 0..10, and not 1.5
            let number = || { let word = before.trim_end_matches('.').rsplit(|c| !is_word(c)).next().unwrap_or_default(); word.starts_with(|c: char| c.is_ascii_digit()) && !before[..before.len() - 1 - word.len()].ends_with('.') };
            c == ':' && before.ends_with("::") || c == '.' && !before.ends_with("..") && !number()
        };
        let quiet = || self.files.cursors(spot.file).is_some_and(|(text, on)| code::inside(&code::quiet(text.all()), on.main().to).is_some());
        if good && !quiet() { self.ask_offers(false); } else { self.close_offers(); }
    }
    // you took a letter away. Still in the same word? Then they stay
    pub(super) fn offer_less(&mut self) {
        let Some((spot, typed)) = self.typing_at() else { return self.close_offers() };
        let known = self.offers.waits.as_ref() == Some(&spot) || self.offers.open.as_ref().is_some_and(|o| o.spot == spot);
        if known && (!typed.is_empty() || spot.before.ends_with(['.', ':'])) { self.ask_offers(false); } else { self.close_offers(); }
    }
    // `wanted`: you pressed the key for it
    pub(super) fn ask_offers(&mut self, wanted: bool) {
        let Some((spot, _)) = self.typing_at() else { return };
        if wanted && self.reading { return self.say_short("Still reading the project. Suggestions come after that") }
        let Some((text, on)) = self.files.cursors(spot.file) else { return };
        let (path, at) = (self.files.path(spot.file).to_string(), on.main().to);
        let byte = at - text.start(spot.line);
        let texts = self.texts_with(&path);
        self.offers.number += 1;
        self.wishes.push(Wish::Offers(Arc::new(Question { number: self.offers.number, path, line: spot.line, byte, texts, wanted })));
        self.offers.waits = Some(spot);
        self.step_offers();
    }
    // this file, and everything that isn't saved
    pub(super) fn texts_with(&self, path: &str) -> Vec<(String, String)> {
        let mut texts: Vec<(String, String)> = self.files.opened.all().filter(|f| f.dirty() || f.path == path).map(|f| (f.path.clone(), f.doc.text.all().to_string())).collect();
        if !texts.iter().any(|t| t.0 == path) && let Some(text) = self.view.world.texts.get(path) { texts.push((path.into(), text.clone())); }
        texts
    }
    // The answer. You can be somewhere else by now, or a few letters further
    pub(super) fn offered(&mut self, about: Arc<Question>, all: Vec<Offer>) {
        self.step_offers();
        let last = about.number == self.offers.number;
        let Some((spot, typed)) = self.typing_at().filter(|(s, _)| self.offers.waits.as_ref() == Some(s) && self.files.path(s.file) == about.path) else { return };
        let text = Buffer::new(about.text());
        if Spot::of(spot.file, &text, text.start(about.line) + about.byte).0 != spot || self.offers.open.as_ref().is_some_and(|o| o.about.number > about.number) { return }
        if last { self.offers.waits = None; }
        let before = self.offers.open.take().filter(|o| o.spot == spot);
        let list = List::new(all, &spot.before, &typed, before.as_ref().map(|o| &o.list));
        if list.empty() { if last && about.wanted { self.say_short("Nothing fits here"); } return }
        let page = before.filter(|o| o.typed == typed).map(|o| o.page).unwrap_or_default();
        self.offers.open = Some(Open { list, spot, typed, about, page });
        // the only one, and it's there already
        if !last { return }
        if let Some(open) = &self.offers.open && open.list.many() == 1 && !about_to_change(open) { self.offers.open = None; }
    }
    // Are you still there? It's asked for each picture, so nothing else has to think of it
    pub(super) fn step_offers(&mut self) {
        if self.offers.open.is_none() && self.offers.waits.is_none() { return }
        let Some((spot, typed)) = self.typing_at() else { return self.close_offers() };
        if self.offers.waits.as_ref().is_some_and(|w| *w != spot) { self.offers.waits = None; }
        match &mut self.offers.open {
            Some(open) if open.spot != spot => self.offers.open = None,
            Some(open) if open.typed != typed => { open.list.narrow(&spot.before, &typed); (open.typed, open.page) = (typed, Page::default()); }
            _ => {}
        }
        self.step_page();
    }
    fn step_page(&mut self) {
        let Some(open) = &mut self.offers.open else { return };
        let Some(offer) = open.list.chosen().filter(|o| !o.rest.is_null()) else { open.page = Page::default(); return };
        let name = [offer.name.as_str(), &offer.about, offer.from.as_deref().unwrap_or_default()].join(" ");
        // you go through them, and you're reading: the next one comes at once
        if open.page.name.as_ref() != Some(&name) { open.page = Page { due: Some(self.now + if !open.list.moved() { STOPPED } else if open.page.says.is_some() { 0.0 } else { CHOSE }), name: Some(name.clone()), says: None }; }
        if open.page.due.take_if(|d| self.now >= *d).is_some() { self.wishes.push(Wish::Docs(open.about.clone(), name, offer.rest.clone())); }
    }
    pub(super) fn offer_says(&mut self, name: &str, says: Option<Meaning>) {
        if let Some(open) = &mut self.offers.open && open.page.name.as_deref() == Some(name) { open.page.says = says; }
    }

    pub(super) fn draw_offers(&mut self, p: &mut Painter, zones: &mut Zones) {
        let (caret, room) = (self.caret, self.area());
        // you scrolled away from it
        let seen = caret.x >= room.x && caret.x <= room.right() && caret.y >= room.y && caret.bottom() <= room.bottom() + 1.0;
        let letter = self.view.char_width * caret.h / crate::view::layout::LINE;
        let Some(open) = &mut self.offers.open else { return };
        if open.list.empty() || !seen { return open.list.hide() }
        let typed = crate::edit::buffer::columns(&open.typed) as f64 * letter;
        open.list.draw(p, zones, caret, typed, room);
        if let Some(says) = &open.page.says { beside(p, zones, says, open.list.place(), room); }
    }

    // --- when you take one

    // true: that key was for the list
    pub(super) fn key_in_offers(&mut self, key: Press, held: Held) -> bool {
        self.step_offers();
        if held.ctrl || held.alt || held.shift { return false }
        let Some(open) = self.offers.open.as_mut().filter(|o| !o.list.empty()) else { return false };
        let page = open.list.page();
        match key {
            Press::Up => open.list.step(-1),
            Press::Down => open.list.step(1),
            Press::PageUp => open.list.step(-page),
            Press::PageDown => open.list.step(page),
            Press::Escape => self.close_offers(),
            // it's all there already: then you want a new line
            Press::Enter if !about_to_change(open) => { self.close_offers(); return false }
            Press::Enter | Press::Tab => self.take_offer(None),
            _ => return false,
        }
        true
    }
    // `at`: this row. None: the chosen one
    pub(super) fn take_offer(&mut self, at: Option<usize>) {
        self.step_offers();
        let Some(open) = self.offers.open.take() else { return };
        self.close_offers();
        let Some(offer) = at.map_or(open.list.chosen(), |n| open.list.at(n)).cloned() else { return };
        let id = open.spot.file;
        let Some((text, _)) = self.files.cursors(id) else { return };
        let (new, stop) = fill(&offer, text.indent(open.spot.line), &unit(text));
        let left = open.spot.before.len().checked_sub(offer.left).and_then(|n| open.spot.before.get(n..)).unwrap_or_default();
        let goes_on = new.ends_with("::") && stop.start == new.len();
        self.edit(id, |p| p.take(&format!("{left}{}", open.typed), &new, stop));
        // `a.dbg` becomes dbg!(a): what's in front of it goes. In the same step, so you never see it half done
        if !offer.also.is_empty() && let Some((text, _)) = self.files.cursors(id) && let Some(swaps) = now(&offer.also, &Buffer::new(open.about.text()), text) { self.edit(id, |p| p.everywhere(|p| p.also(&swaps))); }
        if !offer.rest.is_null() {
            self.offers.more = Some((open.about.number, id, offer.from));
            self.wishes.push(Wish::More(open.about, offer.rest));
        }
        if goes_on { self.ask_offers(false); }
    }
    // What else it needs, mostly a `use` line. It's about the text as it was when we asked, so first: where is that now?
    pub(super) fn more_of_it(&mut self, about: &Question, edits: Option<Vec<Edit>>) {
        let Some((_, id, from)) = self.offers.more.take_if(|m| m.0 == about.number) else { return };
        let Some((text, _)) = self.files.cursors(id).filter(|_| self.files.path(id) == about.path) else { return };
        let swaps = edits.and_then(|edits| now(&edits, &Buffer::new(about.text()), text));
        match (swaps, from) {
            (Some(swaps), from) if !swaps.is_empty() => {
                self.edit(id, |p| p.everywhere(|p| p.also(&swaps)));
                if let Some(from) = from { self.say_short(&format!("Added `use {from}`")); }
            }
            (_, Some(from)) => { self.say(format!("Couldn’t add `use {from}` by itself"), true); self.until = Some(self.now + 7000.0); }
            _ => {}
        }
    }

    #[cfg(feature = "check")]
    pub fn waits_for_offers(&self) -> bool { self.offers.waits.is_some() || self.offers.more.is_some() }
    #[cfg(feature = "check")]
    pub fn chooses(&self) -> bool { self.offers.open.is_some() }
    #[cfg(feature = "check")]
    pub fn say_offers(&self) -> String { self.offers.open.as_ref().map_or("no suggestions".into(), |o| format!("{} suggestions\n{}", o.list.many(), o.list.say())) }
}

// is anything different after you take the chosen one
fn about_to_change(open: &Open) -> bool { open.list.chosen().is_some_and(|o| o.from.is_some() || o.left > 0 || fill(o, "", "    ").0 != open.typed) }

// These places in the text from before, in the one of now. None: something else is there
fn now(edits: &[Edit], was: &Buffer, is: &Buffer) -> Option<Vec<(Range<usize>, String)>> {
    let change = merge::turn(was.all(), is.all());
    let mut out: Vec<(Range<usize>, String)> = edits.iter().map(|e| {
        let place = |(line, byte): (usize, usize)| Some(was.start(line) + byte).filter(|&at| line < was.lines() && was.all().is_char_boundary(at));
        let (a, b) = (place(e.from)?, place(e.to)?);
        let start = change.follow(a, a < b);
        let r = start..change.follow(b, false).max(start);
        (was.all().get(a..b)? == is.all().get(r.clone())?).then(|| (r, e.new.clone()))
    }).collect::<Option<_>>()?;
    out.sort_by_key(|e| e.0.start);
    out.windows(2).all(|w| w[0].0.end <= w[1].0.start).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_from_before() {
        let was = Buffer::new("use a::b;\n\nfn c() {\n    s.ar\n}\n");
        let edit = |from, to, new: &str| Edit { from, to, new: new.into() };
        let after = |is: &str, edits: &[Edit]| now(edits, &was, &Buffer::new(is)).map(|swaps| { let mut out = is.to_string(); for (r, new) in swaps.into_iter().rev() { out.replace_range(r, &new); } out });
        // you took it, and typed on
        let edits = [edit((3, 4), (3, 6), ""), edit((0, 0), (0, 0), "use x::Arc;\n")];
        assert_eq!(after("use a::b;\n\nfn c() {\n    s.Arc::new(s); d\n}\n", &edits).as_deref(), Some("use x::Arc;\nuse a::b;\n\nfn c() {\n    Arc::new(s); d\n}\n"));
        assert_eq!(after("// more\nuse a::b;\n\nfn c() {\n    s.Arc::new(s)\n}\n", &edits).as_deref(), Some("use x::Arc;\n// more\nuse a::b;\n\nfn c() {\n    Arc::new(s)\n}\n"));
        // what it wanted to change is something else now, or it was never there
        assert_eq!(after("use a::b;\n\nfn c() {\n    Arc::new(s)\n}\n", &edits), None);
        assert_eq!((after("", &[edit((9, 0), (9, 1), "")]), after("", &[edit((0, 0), (0, 99), "")])), (None, None));
    }

    #[test]
    fn where_a_word_begins() {
        let of = |text: &str| { let (spot, typed) = Spot::of(1, &Buffer::new(text), text.len()); (spot.line, spot.before, typed) };
        assert_eq!(of("a\n  self.vie"), (1, "  self.".into(), "vie".into()));
        assert_eq!(of("ăî"), (0, String::new(), "ăî".into()));
        assert_eq!(of("a::"), (0, "a::".into(), String::new()));
    }
}
