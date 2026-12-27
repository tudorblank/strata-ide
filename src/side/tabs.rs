use crate::dock::{Dock, Pane, Place};
use crate::draw::fonts::Font;
use crate::draw::ink::{ACCENT, BRIGHT, DIM, EDGE, HOVER, PANEL, TEXT};
use crate::draw::paint::{color, Color, Painter, Rect, rect, Side};
use crate::side::file_view::GROUND;
use crate::ui::{Act, Point, Zones};

// The tabs on top of a place, and what you see while you drag one

const BACK: Color = color(0x181818);

pub fn draw(p: &mut Painter, zones: &mut Zones, dock: &Dock, place: &Place, name: &dyn Fn(Pane) -> (String, String), unsaved: &dyn Fn(Pane) -> bool) {
    let bar = dock.bar(place.frame);
    if bar.h < 1.0 { return }
    let (middle, used) = (bar.bottom() - crate::dock::BAR / 2.0, dock.many() && dock.focused().id == place.id);
    p.inside(bar, |p| {
        zones.block(p, bar);
        p.fill(bar, 0.0, BACK);
        p.fill(rect(bar.x, bar.bottom() - 1.0, bar.w, 1.0), 0.0, EDGE);
        for (&pane, r) in place.panes.iter().zip(dock.tabs(place)) {
            let front = place.front() == pane;
            let (words, tip) = name(pane);
            let hot = zones.add(p, r, Act::Show(pane), Point::None, &tip);
            let close = rect(r.right() - 25.0, middle - 10.0, 20.0, 20.0);
            let closes = pane != Pane::Graph && r.w >= 60.0;
            let over = closes && zones.add(p, close, Act::Off(pane), Point::None, if pane == Pane::Blocks { "Close it. What’s in it stays kept: P on one of them brings it back" } else { "Close it (Ctrl W)" });
            if front { p.fill(r, 0.0, if matches!(pane, Pane::File(_)) { GROUND } else { PANEL }); } else if hot || over { p.fill(r, 0.0, color(0x202020)); }
            if front { p.fill(rect(r.x, r.y, r.w, 2.0), 0.0, if used { ACCENT } else { color(0x4A4A4A) }); }
            p.fill(rect(r.right() - 1.0, r.y, 1.0, r.h), 0.0, EDGE);
            let words = p.cut(Font::Ui, 13.0, r.w - if closes { 40.0 } else { 22.0 }, &words);
            p.text(r.x + 12.0, middle, Font::Ui, 13.0, if front { BRIGHT } else { DIM }, &words);
            if over { p.fill(close, 4.0, HOVER); }
            if unsaved(pane) && !over { p.dot(if closes { close.x + 10.0 } else { r.right() - 8.0 }, middle, 4.0, BRIGHT); }
            else if closes && (front || hot || over) { p.squeezed(close.x + 10.0, middle, Side::Middle, Font::Ui, 14.0, 20.0, if over { BRIGHT } else { DIM }, "×"); }
        }
        let mut x = bar.right() - 6.0;
        let mut tool = |p: &mut Painter, act: Act, tip: &str| {
            x -= 30.0;
            let r = rect(x, middle - 13.0, 28.0, 26.0);
            if zones.add(p, r, act, Point::None, tip) { p.fill(r, 5.0, HOVER); }
            rect(r.x + 8.0, r.y + 8.0, 12.0, 10.0)
        };
        if dock.many() && (dock.alone.is_some() || dock.covers().is_none()) {
            let big = dock.alone == Some(place.id);
            let r = tool(p, Act::Grow(place.id), if big { "The others too again (Esc)" } else { "Only this one. Double click on its tab does that too" });
            p.border(r, 1.5, 1.4, if big { ACCENT } else { TEXT });
        }
        if let Pane::File(id) = place.front() {
            let r = tool(p, Act::Split(id), "Once more, next to it (Ctrl \\)");
            p.border(r, 1.5, 1.4, TEXT);
            p.fill(rect(r.x + 5.3, r.y, 1.4, r.h), 0.0, TEXT);
        }
    });
}

// where it goes if you let go now, and its name at the mouse
pub fn draw_held(p: &mut Painter, hint: Option<Rect>, name: &str, (x, y): (f64, f64)) {
    if let Some(r) = hint {
        p.fill(r, 3.0, ACCENT.part(if r.w < 8.0 { 1.0 } else { 0.16 }));
        if r.w >= 8.0 { p.border(r, 3.0, 1.5, ACCENT.part(0.8)); }
    }
    let wide = p.wide(Font::Ui, 13.0, name) + 22.0;
    let r = rect(x + 12.0, y + 10.0, wide, 28.0);
    p.shadow(rect(r.x, r.y + 3.0, r.w, r.h), 5.0, 14.0, color(0).part(0.7));
    p.fill(r, 5.0, HOVER);
    p.text(r.x + 11.0, r.y + 14.0, Font::Ui, 13.0, BRIGHT, name);
}
