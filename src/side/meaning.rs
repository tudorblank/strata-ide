use crate::draw::fonts::Font;
use crate::draw::ink::{COLORS, DIM, HOVER, TEXT};
use crate::draw::paint::{color, Painter, Rect, rect};
use crate::map::code::Brush;
use crate::map::intro::Part;
use crate::map::meaning::Meaning;
use crate::side::doc::{flow, Lines, span, write};
use crate::side::panel::with_code;
use crate::ui::Zones;

// What a name is, in a small window: where it's from, its code, and what its documentation says. When the mouse rests on it, and next to
// the suggestions

const SIDE: f64 = 14.0;
const EDGE: f64 = 11.0;
const LINE: f64 = 19.0;
const CODE: f64 = 17.0;
pub const WIDEST: f64 = 560.0;
pub const HIGHEST: f64 = 240.0;
const NARROW: f64 = 200.0; // less than this, and nobody can read it

pub struct Card { rows: Vec<(f64, f64, f64, Lines)>, wide: f64, pub high: f64 } // each one: how far from the left and from the top, and how high a line is

impl Card {
    // it's never bigger than this. What doesn't fit ends with …
    pub fn new(p: &mut Painter, it: &Meaning, wide: f64, high: f64) -> Self {
        let mut card = Self { rows: Vec::new(), wide: 0.0, high: EDGE };
        let room = wide - SIDE * 2.0;
        let mut brush = Brush::default();
        let code: Vec<_> = it.code.iter().map(|l| brush.line(l).into_iter().map(|part| span(part.text, Font::Code, 12.0, COLORS[part.color])).collect::<Vec<_>>()).collect();
        let mut parts: Vec<(f64, f64, f64, Vec<_>)> = Vec::new(); // the same, but how far it is from the one above, and not in lines yet
        if !it.place.is_empty() { parts.push((0.0, 0.0, LINE, vec![span(it.place.as_str(), Font::Ui, 12.0, DIM)])); }
        let below = if parts.is_empty() { 0.0 } else { 3.0 };
        parts.extend(code.into_iter().enumerate().map(|(n, line)| (0.0, if n == 0 { below } else { 0.0 }, CODE, line)));
        for part in &it.words {
            let above = if parts.is_empty() { 0.0 } else { 8.0 };
            match part {
                Part::Title(text) | Part::Text(text) => parts.push((0.0, above, LINE, with_code(text))),
                Part::Point(text) => parts.push((14.0, above / 2.0, LINE, with_code(text))),
                Part::Code(lines) => parts.extend(lines.iter().enumerate().map(|(n, l)| (14.0, if n == 0 { above } else { 0.0 }, CODE, vec![span(l.as_str(), Font::Code, 12.0, TEXT)]))),
            }
        }
        for (left, above, line, spans) in parts {
            let mut lines = flow(p, &spans, (room - left).max(1.0));
            let fits = ((high - EDGE - card.high - above) / line).floor().max(0.0) as usize;
            let cut = lines.len() > fits;
            lines.truncate(fits);
            for (at, last) in lines.iter().filter_map(|l| l.last()) { card.wide = card.wide.max(left + at + p.wide(last.font, last.size, last.text.trim_end())); }
            if !lines.is_empty() { card.rows.push((left, card.high + above, line, lines)); }
            if cut { card.more(); break }
            card.high += above + card.rows.last().map_or(0.0, |r| r.3.len() as f64 * line);
        }
        card.high += EDGE;
        card.wide += SIDE * 2.0;
        card
    }
    // there's more than what you see
    fn more(&mut self) {
        let Some((_, top, line, lines)) = self.rows.last_mut() else { return };
        self.high = *top + lines.len() as f64 * *line;
        if let Some((_, last)) = lines.last_mut().and_then(|l| l.last_mut()) { last.text = format!("{} …", last.text.trim_end()); }
        self.wide += 14.0;
    }
    pub fn empty(&self) -> bool { self.rows.is_empty() }
    pub fn size(&self) -> (f64, f64) { (self.wide, self.high) }

    pub fn draw(&self, p: &mut Painter, r: Rect) {
        p.shadow(rect(r.x, r.y + 6.0, r.w, r.h), 7.0, 20.0, color(0).part(0.6));
        p.fill(r, 7.0, color(0x1C1C1C));
        p.edge(r, 7.0, HOVER);
        p.inside(rect(r.x + 1.0, r.y + 1.0, r.w - 2.0, r.h - 2.0), |p| for (left, top, line, lines) in &self.rows { write(p, lines, r.x + SIDE + left, r.y + top, *line); });
    }
}

// Next to the list, on the side with room. Nowhere is any? Then the list is more important
pub fn beside(p: &mut Painter, zones: &mut Zones, it: &Meaning, list: Rect, room: Rect) {
    const GAP: f64 = 6.0;
    let (right, left) = (room.right() - list.right() - GAP * 2.0, list.x - room.x - GAP * 2.0);
    let wide = right.max(left).min(420.0);
    if wide < NARROW { return }
    let card = Card::new(p, it, wide, HIGHEST.min(room.h - GAP * 2.0));
    if card.empty() { return }
    let (w, h) = card.size();
    let x = if right >= wide { list.right() + GAP } else { list.x - GAP - w };
    let r = rect(x, list.y.min(room.bottom() - h - GAP).max(room.y + GAP), w, h);
    zones.block(p, r);
    card.draw(p, r);
}
