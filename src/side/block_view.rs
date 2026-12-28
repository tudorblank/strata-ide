use std::collections::HashMap;

use crate::draw::fonts::Font;
use crate::draw::ink::{COLORS, EDGE, FAINT, FRESH, HOVER, PANEL, TEXT};
use crate::draw::paint::{Painter, Rect, rect};
use crate::map::code::kind_color;
use crate::side::doc::{dim, flow, write};
use crate::ui::{Act, button, Point, Scroll, Slide, Zones};
use crate::view::View;
use crate::view::layout::{letters, FONT};

// The Block View: functions and types you keep open while you go on. Only their own code, below each other, and always up to date

pub const MOST: usize = 8;
const HEAD: f64 = 34.0;
#[derive(Default)]
pub struct Blocks { pub keys: Vec<String>, pub seen: bool, pub slide: Slide, across: HashMap<String, f64>, frames: Vec<Frame> }
// one piece of code. `free`: its name covers what's above this
struct Frame { key: String, code: Rect, most: f64, free: f64 }
const ROW: f64 = 17.0;
const SIZE: f64 = 12.0;

impl Blocks {
    pub fn new(keys: Vec<String>) -> Self { Self { keys, ..Self::default() } }
    pub fn toggle(&mut self, key: &str) {
        if self.keys.iter().any(|k| k == key) { self.keys.retain(|k| k != key); } else { self.keys.insert(0, key.into()); self.keys.truncate(MOST); }
    }
    // a test can be hidden for a moment: it comes back with its key
    pub fn shown(&self, view: &View) -> Vec<usize> { self.keys.iter().filter_map(|k| view.plan.find(k)).filter(|&id| view.plan.is_tile(id)).map(|id| view.plan.boxes[id].tile).collect() }

    pub fn draw(&mut self, p: &mut Painter, zones: &mut Zones, view: &View, frame: Rect) {
        zones.block(p, frame);
        p.fill(frame, 0.0, PANEL);
        self.frames.clear();
        let map = &view.world.map;
        let (size, high, char) = (SIZE, ROW, view.char_width * SIZE / FONT);
        p.inside(rect(frame.x + 1.0, frame.y, frame.w - 1.0, frame.h), |p| {
            let shown = self.shown(view);
            if shown.is_empty() {
                let lines = flow(p, &[dim("The functions and types you keep open come here: select one, and press P. These are hidden or gone right now.")], (frame.w - 40.0).max(60.0));
                write(p, &lines, frame.x + 20.0, frame.y + 18.0, 19.0);
            }
            let mut y = frame.y - self.slide.at;
            for id in shown {
                let tile = &map.tiles[id];
                let key = view.plan.tiles[id].map(|b| view.plan.key(b).to_string()).unwrap_or_default();
                let code = rect(frame.x + 1.0, y + HEAD, frame.w - 1.0, tile.code.len() as f64 * high + 14.0);
                let longest = tile.code.iter().map(|l| letters(l)).max().unwrap_or(0) as f64 * char + 32.0;
                let across = self.across.get(&key).copied().unwrap_or(0.0).min((longest - code.w).max(0.0));
                p.inside(code, |p| {
                    let (first, last) = (((frame.y - code.y) / high).floor().max(0.0) as usize, ((frame.bottom() - code.y) / high).ceil().max(0.0) as usize);
                    for (n, parts) in view.world.parts(id).iter().enumerate().take(last).skip(first) {
                        let top = code.y + 2.0 + n as f64 * high;
                        if tile.changed.contains(&n) { p.fill(rect(code.x, top, code.w, high), 0.0, FRESH.part(0.09)); }
                        for part in parts {
                            let x = code.x + 16.0 - across + part.at as f64 * char;
                            p.text(x, top + high / 2.0, Font::Code, size, COLORS[part.color], &part.text);
                            let Some(link) = part.link.map(|l| &tile.links[l]).filter(|l| view.seen(l.to)) else { continue };
                            let r = rect(x, top, letters(&part.text) as f64 * char, high);
                            if zones.add(p, r, Act::Go { tile: link.to, line: Some(link.target), member: link.member }, Point::Code(link.to, link.target), "") { p.fill(rect(r.x, r.bottom() - 2.0, r.w, 1.0), 0.0, COLORS[part.color]); }
                        }
                    }
                });
                // its name stays on top while you see any of it
                let bottom = code.bottom();
                let top = y.max(frame.y).min(bottom - HEAD);
                self.frames.push(Frame { key, code, most: (longest - code.w).max(0.0), free: top + HEAD });
                let bar = rect(frame.x + 1.0, top, frame.w - 1.0, HEAD);
                zones.block(p, bar);
                p.fill(bar, 0.0, PANEL);
                let middle = top + HEAD / 2.0;
                let end = bar.right() - 48.0;
                button(p, zones, end, middle, "×", 9.0, TEXT, None, Act::Pin(id), "Close");
                let name = p.cut(Font::Code, 12.5, bar.w * 0.6, &map.full(id));
                let wide = p.wide(Font::Code, 12.5, &name) + 18.0;
                let r = rect(bar.x + 8.0, middle - 13.0, wide, 26.0);
                if zones.add(p, r, Act::Go { tile: id, line: None, member: None }, Point::None, "") { p.fill(r, 5.0, HOVER); }
                p.text(r.x + 9.0, middle, Font::Code, 12.5, COLORS[kind_color(tile.kind)], &name);
                let small = p.cut(Font::Ui, 11.5, end - r.right() - 16.0, &map.place(id));
                p.text(r.right() + 8.0, middle, Font::Ui, 11.5, FAINT, &small);
                y = bottom;
                p.fill(rect(frame.x, y, frame.w, 1.0), 0.0, EDGE);
                y += 1.0;
            }
            self.slide.set(y + self.slide.at - frame.y, frame.h);
            self.slide.draw(p, zones, frame, Scroll::Blocks);
        });
    }

    pub fn move_across(&mut self, x: f64, y: f64, by: f64) {
        if let Some(f) = self.frames.iter().find(|f| f.code.has(x, y)) { let at = self.across.entry(f.key.clone()).or_default(); *at = (*at + by).clamp(0.0, f.most); }
    }
    // which code is here, and which row and column of it
    pub fn cell(&self, view: &View, x: f64, y: f64) -> Option<(usize, (f64, f64))> {
        let f = self.frames.iter().find(|f| f.code.has(x, y) && y >= f.free)?;
        let across = self.across.get(&f.key).copied().unwrap_or(0.0).min(f.most);
        Some((view.plan.boxes[view.plan.find(&f.key)?].tile, ((y - f.code.y - 2.0) / ROW, (x - f.code.x - 16.0 + across) / (view.char_width * SIZE / FONT))))
    }
}
