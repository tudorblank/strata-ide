use crate::draw::fonts::Font;
use crate::draw::ink::{COLORS, DIM, FAINT, HOVER, TEXT};
use crate::draw::paint::{color, Painter, Rect, rect, Side};
use crate::map::code;
use crate::offers::{choose, Kind, Offer};
use crate::ui::{Act, Point, Scroll, Slide, Zones};

// What fits where you type, in a list below the cursor

const ROW: f64 = 22.0;
const ROWS: f64 = 9.0; // what you see at once
const SIZE: f64 = 12.0;
const EDGE: f64 = 5.0;
const SIDE: f64 = 10.0; // from its edge to the names
const WIDEST: f64 = 640.0;

#[derive(Default)]
pub struct List {
    all: Vec<Offer>,
    shown: Vec<usize>,
    chosen: usize, // of those
    moved: bool, // you chose that one yourself, so it stays
    slide: Slide,
    place: Rect,
}

impl List {
    // `last`: the one that was there until now
    pub fn new(all: Vec<Offer>, before: &str, typed: &str, last: Option<&Self>) -> Self {
        let mut it = Self { all, ..Self::default() };
        if let Some(last) = last {
            let mine = last.chosen().filter(|_| last.moved);
            it.moved = mine.is_some_and(|m| { it.all.iter().position(|o| same(o, m)).is_some_and(|n| { it.shown = vec![n]; true }) });
        }
        it.narrow(before, typed);
        it
    }
    // You typed on: which ones are left. That's faster than asking again, and until the answer is here it's all there is
    pub fn narrow(&mut self, before: &str, typed: &str) {
        let mine = self.shown.get(self.chosen).copied().filter(|_| self.moved);
        self.shown = choose(&self.all, before, typed);
        let at = mine.and_then(|m| self.shown.iter().position(|&n| n == m));
        (self.moved, self.chosen) = (at.is_some(), at.unwrap_or(0));
        self.slide.at = 0.0;
        self.see();
    }
    pub fn empty(&self) -> bool { self.shown.is_empty() }
    pub fn many(&self) -> usize { self.shown.len() }
    pub fn chosen(&self) -> Option<&Offer> { self.at(self.chosen) }
    pub fn at(&self, n: usize) -> Option<&Offer> { self.shown.get(n).and_then(|&n| self.all.get(n)) }
    // after the last one comes the first
    pub fn step(&mut self, by: isize) {
        let many = self.shown.len();
        if many == 0 { return }
        let to = self.chosen as isize + by;
        self.chosen = if by.abs() == 1 { to.rem_euclid(many as isize) as usize } else { to.clamp(0, many as isize - 1) as usize };
        self.moved = true;
        self.see();
    }
    pub fn page(&self) -> isize { ROWS as isize - 1 }
    fn see(&mut self) { let y = self.chosen as f64 * ROW; self.slide.set(self.shown.len() as f64 * ROW, (self.shown.len() as f64).min(ROWS) * ROW); self.slide.show(y, y + ROW); }
    pub fn has(&self, x: f64, y: f64) -> bool { self.place.has(x, y) }
    pub fn slide(&mut self) -> &mut Slide { &mut self.slide }
    pub fn place(&self) -> Rect { self.place }
    pub fn moved(&self) -> bool { self.moved }
    pub fn hide(&mut self) { self.place = Rect::default(); }

    // `caret`: where you type, `typed`: how wide that word is until there. `room`: it stays in here
    pub fn draw(&mut self, p: &mut Painter, zones: &mut Zones, caret: Rect, typed: f64, room: Rect) {
        let rows = (self.shown.len() as f64).min(ROWS);
        let (below, above) = (room.bottom() - caret.bottom() - 12.0, caret.y - room.y - 12.0);
        let down = below >= rows * ROW + EDGE * 2.0 || below >= above;
        let high = (rows * ROW).min(((if down { below } else { above } - EDGE * 2.0) / ROW).floor().max(1.0) * ROW);
        // as wide as the longest one needs, also those you'd have to scroll to: it stays the same while you do
        let letter = p.wide(Font::Code, SIZE, "0");
        let letters = |text: &str| text.chars().count() as f64 * letter;
        let need = self.shown.iter().take(200).filter_map(|&n| self.all.get(n)).map(|o| letters(&o.name) + letters(&o.tail) + letters(beside(o)) + 28.0).fold(180.0, f64::max);
        let wide = (need + SIDE * 2.0 + 8.0).min(WIDEST).min(room.w - 16.0);
        let r = rect((caret.x - typed - SIDE - 1.0).min(room.right() - wide - 8.0).max(room.x + 8.0).round(), if down { caret.bottom() + 5.0 } else { caret.y - high - EDGE * 2.0 - 5.0 }.round(), wide, high + EDGE * 2.0);
        self.place = r;
        zones.block(p, r);
        p.shadow(rect(r.x, r.y + 6.0, r.w, r.h), 7.0, 20.0, color(0).part(0.6));
        p.fill(r, 7.0, color(0x1C1C1C));
        p.edge(r, 7.0, color(0x383838));
        let body = rect(r.x + 1.0, r.y + EDGE, r.w - 2.0, high);
        self.slide.set(self.shown.len() as f64 * ROW, high);
        p.inside(body, |p| {
            let first = (self.slide.at / ROW) as usize;
            for (n, offer) in self.shown.iter().enumerate().skip(first).take(ROWS as usize + 1).filter_map(|(n, &o)| Some((n, self.all.get(o)?))) {
                let row = rect(body.x + EDGE - 1.0, body.y + n as f64 * ROW - self.slide.at, body.w - EDGE * 2.0 + 2.0, ROW);
                let (hot, middle) = (zones.add(p, row, Act::Offer(n), Point::None, ""), row.y + ROW / 2.0);
                if n == self.chosen { p.fill(row, 5.0, HOVER); } else if hot { p.fill(row, 5.0, HOVER.part(0.5)); }
                let (left, right) = (r.x + SIDE + 1.0, row.right() - 10.0);
                let name = p.cut(Font::Code, SIZE, right - left, &offer.name);
                let mut x = left + letters(&name);
                p.text(left, middle, Font::Code, SIZE, if offer.old { FAINT } else { ink(offer.kind) }, &name);
                if offer.old { p.fill(rect(left, middle, x - left, 1.0), 0.0, FAINT); }
                // too long for both? Then what you get stays, and what it needs is cut
                let (free, about) = (right - x, beside(offer));
                let room = (free - 20.0).max(0.0);
                let gets = letters(about).min((room * 0.6).max(room - letters(&offer.tail)));
                let tail = p.cut(Font::Code, SIZE, (free - gets - 20.0).max(0.0), &offer.tail);
                p.text(x, middle, Font::Code, SIZE, FAINT, &tail);
                x += letters(&tail);
                if gets < letter * 3.0 && gets < letters(about) { continue }
                let about = p.cut(Font::Code, SIZE, right - x - 20.0, about);
                p.squeezed(right, middle, Side::Right, Font::Code, SIZE, gets.max(letter), if n == self.chosen { TEXT } else { DIM }, &about);
            }
            self.slide.draw(p, zones, body, Scroll::Offers);
        });
    }

    #[cfg(feature = "check")]
    pub fn say(&self) -> String {
        self.shown.iter().take(12).filter_map(|&n| self.all.get(n)).enumerate().map(|(n, o)| format!("{} {}{}  {}{}", if n == self.chosen { ">" } else { " " }, o.name, o.tail, beside(o), if o.old { "  (old)" } else { "" })).collect::<Vec<_>>().join("\n")
    }
}

fn same(a: &Offer, b: &Offer) -> bool { a.name == b.name && a.about == b.about && a.from == b.from }
// Two with the same name are in different places. That says more than how it's called
fn beside(offer: &Offer) -> &str { offer.from.as_deref().unwrap_or(&offer.about) }
// the color it has in the code
fn ink(kind: Kind) -> crate::draw::paint::Color {
    COLORS[match kind { Kind::Word => code::KEYWORD, Kind::Function => code::FN, Kind::Type => code::TYPE, Kind::Value => code::VALUE, Kind::Field => code::MEMBER, Kind::Module | Kind::Other => code::PLAIN }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::offers::tests::offer;

    #[test]
    fn what_you_chose_stays() {
        let all = || vec![offer("map", "1"), offer("map_or", "2"), offer("max", "3"), offer("zip", "0")];
        let name = |list: &List| list.chosen().map(|o| o.name.clone()).unwrap_or_default();
        let mut list = List::new(all(), "a.", "", None);
        assert_eq!((name(&list), list.many()), ("zip".into(), 4));
        list.narrow("a.", "m");
        assert_eq!((name(&list), list.many()), ("map".into(), 3));
        list.step(-1);
        assert_eq!(name(&list), "max");
        list.step(1);
        list.step(1);
        assert_eq!(name(&list), "map_or");
        // you type on, and the answer comes
        list.narrow("a.", "ma");
        assert_eq!(name(&list), "map_or");
        let mut list = List::new(all(), "a.", "ma", Some(&list));
        assert_eq!(name(&list), "map_or");
        list.step(list.page());
        assert_eq!(name(&list), "max");
        // it doesn't fit anymore: then the best one
        list.narrow("a.", "map");
        assert_eq!(name(&list), "map");
        list.narrow("a.", "q");
        assert!(list.empty() && list.chosen().is_none());
        list.step(1);
        list.step(-5);
    }
}
