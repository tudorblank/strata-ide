use crate::dock::{Dock, Pane};
use crate::draw::fonts::Font;
use crate::draw::motion::ease;
use crate::draw::ink::{COLORS, DARK, FAINT, FRESH, GONE, TEXT};
use crate::draw::paint::{color, Color, curve, Painter, Point, Rect, rect, Side};
use crate::side::doc::{dim, flow, write};
use crate::text::Text;
use crate::ui::{Act, Scroll, Slide, Zones};
use crate::view::{End, View};
use crate::view::layout::{Id, letters, What, FONT, LINE, PAD};

// The File View: whole files, the way they are on disk. A file comes flying out of its box on the graph, and goes back into it.
// Is it next to the graph? Then yellow dots go from the line you're at to where that is, so you always know where you are

const FLY: f64 = 240.0; // milliseconds
const SCROLL: f64 = 60.0; // about a third of the time it takes to scroll to a line
const EDGES: f64 = 6.0; // above the first line, and below the last
const ABOVE: f64 = 6.0; // lines you see above the one you came for
const LINK: Color = color(0xFFE45C);
pub const GROUND: Color = color(0x121212);
const SWITCHED_OFF: f64 = 0.45;

struct Open {
    id: u64,
    path: String,
    text: Option<Text>, // none: we don't know it yet, or it's gone
    slide: Slide,
    across: f64,
    here: Option<usize>, // the line you came for, or clicked
    goal: Option<f64>, // it's scrolling to there
    out: f64, // 0: still in its box. 1: here
    fresh: bool, // it comes out of its box, whatever else is open there
    leaves: bool, // its tab is closed
    used: u64, // the highest one is what you used last
    frame: Rect,
}

#[derive(Default)]
pub struct Files { list: Vec<Open>, uses: u64, number: u64 }

fn mix(a: f64, b: f64, t: f64) -> f64 { a + (b - a) * t }

impl Open {
    fn high(&self) -> f64 { self.text.as_ref().map_or(0, Text::len) as f64 * LINE + EDGES * 2.0 }
    // The line you're at: the one you clicked, while you can see it. Or else the further you scroll, the lower on the screen: so
    // the first line and the last one get their turn too
    fn line(&self) -> usize {
        let body = self.frame.h.max(LINE);
        let y = |line: usize| EDGES + line as f64 * LINE - self.slide.at;
        if let Some(here) = self.here && y(here) > -LINE && y(here) < body { return here }
        let part = self.slide.at / (self.high() - body).max(1.0);
        (((self.slide.at + part.min(1.0) * body - EDGES) / LINE).max(0.0) as usize).min(self.text.as_ref().map_or(1, Text::len).max(1) - 1)
    }
    // so that you see this line. You do already? Then nothing moves
    fn show(&mut self, line: usize) {
        self.here = Some(line);
        let (y, high) = (EDGES + line as f64 * LINE, self.frame.h);
        let at = self.goal.unwrap_or(self.slide.at);
        if y < at + LINE || y + LINE * 3.0 > at + high { self.goal = Some((y - (high * 0.25).min(LINE * ABOVE)).max(0.0)); }
    }
}

impl Files {
    fn one(&self, id: u64) -> Option<&Open> { self.list.iter().find(|o| o.id == id) }
    fn one_mut(&mut self, id: u64) -> Option<&mut Open> { self.list.iter_mut().find(|o| o.id == id) }
    fn add(&mut self, path: String, text: Option<Text>, line: Option<usize>) -> &mut Open {
        self.number += 1;
        self.uses += 1;
        let at = self.list.len();
        self.list.push(Open { id: self.number, path, text, slide: Slide::default(), across: 0.0, here: line, goal: None, out: 1.0, fresh: false, leaves: false, used: self.uses, frame: Rect::default() });
        &mut self.list[at]
    }

    // --- opening them. Which tab they're in, only the dock knows

    // `line` none: from its beginning. `flies`: you see where it comes from. None: there's no such file
    pub fn open(&mut self, view: &View, path: &str, line: Option<usize>, flies: bool) -> Option<u64> {
        let text = Text::new(&view.world, path)?;
        let one = self.add(path.into(), Some(text), line);
        // it starts at its line, with a bit of what's above it
        one.slide.at = line.map_or(0.0, |l| l as f64 - ABOVE).max(0.0) * LINE;
        if flies { (one.out, one.fresh) = (0.0, true); }
        Some(one.id)
    }
    // from the last time. Its text comes later
    pub fn again(&mut self, path: &str, top: usize) -> u64 { let one = self.add(path.into(), None, None); one.goal = Some(top as f64 * LINE); one.id }
    // the same file once more, at the same line
    pub fn copy(&mut self, view: &View, id: u64) -> Option<u64> {
        let (path, here, slide) = self.one(id).map(|o| (o.path.clone(), o.here, o.slide))?;
        let copy = self.open(view, &path, here, false)?;
        if let Some(one) = self.one_mut(copy) { one.slide = slide; }
        Some(copy)
    }
    // the one with this file you used last
    pub fn find(&self, path: &str, dock: &Dock) -> Option<u64> { self.list.iter().filter(|o| o.path == path && dock.home(Pane::File(o.id)).is_some()).max_by_key(|o| o.used).map(|o| o.id) }
    pub fn path(&self, id: u64) -> &str { self.one(id).map_or("", |o| &o.path) }
    pub fn used(&self, id: u64) -> u64 { self.one(id).map_or(0, |o| o.used) }
    pub fn using(&mut self, id: u64) { self.uses += 1; let uses = self.uses; if let Some(one) = self.one_mut(id) { one.used = uses; } }
    // for the next time: the first line you see
    pub fn top(&self, id: u64) -> Option<(String, usize)> { self.one(id).map(|o| (o.path.clone(), (o.goal.unwrap_or(o.slide.at) / LINE).round() as usize)) }
    pub fn line(&self, id: u64) -> Option<(String, usize)> { self.one(id).map(|o| (o.path.clone(), o.line())) }
    pub fn is_at(&self, id: u64, line: usize) -> bool { self.one(id).is_some_and(|o| o.here == Some(line)) }
    pub fn show(&mut self, id: u64, line: usize) { if let Some(one) = self.one_mut(id) { one.show(line); } }
    // where you are in it, on the map
    pub fn piece(&self, id: u64) -> Option<(usize, usize)> { let one = self.one(id)?; one.text.as_ref()?.near(one.line()) }
    // What's on its tab. A mod.rs says nothing without its folder, and neither do two files with the same name
    pub fn name(&self, id: u64) -> String {
        let Some(one) = self.one(id) else { return String::new() };
        let last = |path: &str| path.rsplit('/').next().unwrap_or_default().to_string();
        let own = last(&one.path);
        let twin = self.list.iter().any(|o| !o.leaves && o.path != one.path && last(&o.path) == own);
        if own != "mod.rs" && !twin { return own }
        one.path.rsplit('/').skip(1).find(|f| *f != "src").map_or(own.clone(), |folder| format!("{folder}/{own}"))
    }

    // there's a newer map, and maybe newer texts. You go on reading at the same line
    pub fn renew(&mut self, view: &View) {
        for one in &mut self.list {
            let next = Text::new(&view.world, &one.path);
            if let (Some(old), Some(new)) = (&one.text, &next) {
                let top = (one.slide.at / LINE) as usize;
                let by = (old.after(new, top) as f64 - top as f64) * LINE;
                (one.slide.at, one.goal, one.here) = ((one.slide.at + by).max(0.0), one.goal.map(|g| (g + by).max(0.0)), one.here.map(|h| old.after(new, h)));
            }
            one.text = next;
        }
    }
    // You chose something on the map, and its file is open: then that goes there too
    pub fn follow(&mut self, view: &View, tile: usize, line: usize) {
        let file = view.world.map.tiles[tile].file;
        let Some(one) = self.list.iter_mut().filter(|o| !o.leaves && o.text.as_ref().is_some_and(|t| t.file == file)).max_by_key(|o| o.used) else { return };
        if let Some(line) = one.text.as_ref().map(|t| t.line_of(&view.world, (tile, line))) { one.show(line); }
    }
    // you clicked a line. Which piece of the map is that?
    pub fn click(&mut self, id: u64, line: usize) -> Option<(usize, usize)> {
        self.using(id);
        let one = self.one_mut(id)?;
        if line >= one.text.as_ref()?.len() { return None }
        one.here = Some(line);
        one.text.as_ref()?.piece(line)
    }

    // --- moving

    pub fn slide(&mut self, id: u64) -> Option<&mut Slide> { let one = self.one_mut(id)?; one.goal = None; Some(&mut one.slide) }
    pub fn across(&mut self, id: u64, by: f64) { if let Some(one) = self.one_mut(id) { one.across += by; } }
    pub fn page(&mut self, id: u64, screens: f64) {
        let Some(one) = self.one_mut(id) else { return };
        let most = (one.high() - one.frame.h).max(0.0);
        one.goal = Some((one.goal.unwrap_or(one.slide.at) + screens * one.frame.h * 0.9).clamp(0.0, most));
    }
    // it isn't all here yet, or on its way back
    pub fn flies(&self, pane: Pane) -> bool { matches!(pane, Pane::File(id) if self.one(id).is_some_and(|o| o.out < 1.0)) }
    // it's somewhere else now. Was it in its box? Then you see it come out
    pub fn fresh(&mut self, id: u64) { if let Some(one) = self.one_mut(id) && one.out < 1.0 { one.fresh = true; } }

    // Where everybody is, without flying there
    pub fn rest(&mut self, dock: &Dock) {
        for one in &mut self.list { one.out = f64::from(u8::from(dock.home(Pane::File(one.id)).is_some_and(|p| p.front() == Pane::File(one.id)))); }
    }
    // One step of everything that's on its way. true: not there yet
    pub fn step(&mut self, past: f64, dock: &Dock) -> bool {
        let graph = dock.sees(Pane::Graph);
        let mut more = false;
        for one in &mut self.list {
            let pane = Pane::File(one.id);
            let place = dock.home(pane);
            one.leaves = place.is_none();
            let (goal, flies) = match place {
                None => (0.0, graph),
                // It comes out of its box if you just saw the graph there. Another file was in front of it? Then it's only another tab
                Some(p) if p.front() == pane => (1.0, one.fresh || p.before == Some(Pane::Graph)),
                Some(p) => (0.0, p.front() == Pane::Graph && graph),
            };
            if !flies { one.out = goal; } else if one.out != goal {
                one.out = if goal > one.out { (one.out + past / FLY).min(goal) } else { (one.out - past / FLY).max(goal) };
                more = true;
            }
            if one.out == goal { one.fresh = false; }
        }
        self.list.retain(|o| !o.leaves || o.out > 0.0);

        let near = 1.0 - (-past / SCROLL).exp();
        for one in &mut self.list {
            let Some(goal) = one.goal else { continue };
            let far = goal - one.slide.at;
            one.slide.at += far * near;
            if far.abs() < 0.5 || one.slide.high > 0.0 && goal > one.slide.high - one.slide.shown && one.slide.at >= one.slide.high - one.slide.shown { (one.slide.at, one.goal) = (goal, None); } else { more |= one.out > 0.0; }
        }
        more
    }

    // --- drawing

    // it's here, or on its way to here
    pub fn put(&mut self, id: u64, frame: Rect) {
        let Some(one) = self.one_mut(id) else { return };
        one.frame = frame;
        let high = one.high();
        if one.out >= 1.0 { one.slide.set(high, frame.h); } else { (one.slide.high, one.slide.shown) = (high, frame.h); }
    }
    // `linked`: the dots start here
    pub fn draw(&mut self, p: &mut Painter, zones: &mut Zones, view: &View, id: u64, linked: bool) { if let Some(one) = self.one_mut(id) { settled(p, zones, view, one, linked); } }
    // the ones on their way, on top of everything
    pub fn draw_flying(&self, p: &mut Painter, view: &View, map: Rect, all: Rect) { for one in self.list.iter().filter(|o| o.out > 0.0 && o.out < 1.0) { fly(p, view, one, map, all); } }

    // From each of these to where it is on the map. `main`: the one you're in
    pub fn draw_links(&self, p: &mut Painter, zones: &mut Zones, view: &View, map: Rect, seen: &[u64], main: Option<u64>) {
        if map.w < 60.0 || map.h < 60.0 { return }
        let main = main.filter(|m| seen.contains(m)).or_else(|| seen.iter().copied().max_by_key(|&id| self.used(id)));
        for one in seen.iter().filter_map(|&id| self.one(id)).filter(|o| o.out > 0.7 && o.frame.w > 40.0 && o.frame.h > LINE) {
            let Some(home) = home(view, one, map) else { continue };
            let y = one.frame.y + EDGES + (one.line() as f64 + 0.5) * LINE - one.slide.at;
            p.inside(map, |p| link(p, zones, door(one.frame, y, map), &home, map, ease((one.out - 0.7) / 0.3), Some(one.id) == main));
        }
    }
}

// Where the dots come in from this file, and which way they go then
fn door(file: Rect, y: f64, map: Rect) -> (Point, Point) {
    let (x, y) = ((file.x + 24.0).clamp(map.x, map.right()), y.clamp(file.y, file.bottom()).clamp(map.y, map.bottom()));
    if file.x >= map.right() - 1.0 { ((map.right(), y), (-1.0, 0.0)) }
    else if file.right() <= map.x + 1.0 { ((map.x, y), (1.0, 0.0)) }
    else if file.y >= map.bottom() - 1.0 { ((x, map.bottom()), (0.0, -1.0)) }
    else { ((x, map.y), (0.0, 1.0)) }
}

// where a text comes from: the box you can see there, and the line in it if that's readable
struct Home { id: Id, place: Rect, line: Option<Rect>, code: Rect, scale: f64, piece: (usize, usize), folder: bool }

fn home(view: &View, one: &Open, map: Rect) -> Option<Home> {
    let piece = one.text.as_ref()?.near(one.line())?;
    let id = view.plan.tiles[piece.0]?; // a test, and those are hidden
    let shown = view.visible_box(id);
    let moved = |r: Rect| rect(r.x + map.x, r.y + map.y, r.w, r.h);
    let code = moved(view.rect_of(End::Line(id, piece.1)));
    Some(Home { id, place: moved(view.rect(shown)), line: (shown == id && view.openness(id) > 0.5).then_some(code), code, scale: view.scale(id), piece, folder: view.plan.boxes[shown].what == What::Folder })
}

fn link(p: &mut Painter, zones: &mut Zones, (start, way): (Point, Point), home: &Home, map: Rect, much: f64, main: bool) {
    let ink = LINK.part(if main { much } else { much * 0.4 });
    let all = rect(map.x + 14.0, map.y + 14.0, map.w - 28.0, map.h - 28.0);
    let target = home.line.unwrap_or(home.place);
    let seen = target.both(&all);
    let on = seen.w > 0.0 && seen.h > 0.0;
    if !on && !main { return } // from every text to somewhere you can't see: that's only a mess
    // the side of it you come from
    let side = |way: f64, low: f64, long: f64| low + long * (1.0 - way) / 2.0;
    let end = if on { (side(way.0, seen.x, seen.w), side(way.1, seen.y, seen.h)) } else { ((target.x + target.w / 2.0).clamp(all.x, all.right()), (target.y + target.h / 2.0).clamp(all.y, all.bottom())) };
    if on {
        match home.line {
            Some(line) => p.fill(line, 0.0, ink.part(0.13)),
            None => p.border(rect(target.x - 2.0, target.y - 2.0, target.w + 4.0, target.h + 4.0), 7.0, 1.5, ink.part(if home.folder { 0.5 } else { 0.9 })),
        }
    }
    let far = ((start.0 - end.0) * way.0 + (start.1 - end.1) * way.1).abs() * 0.5 + 8.0;
    let before = ((end.0 - way.0 * far).clamp(map.x, map.right()), (end.1 - way.1 * far).clamp(map.y, map.bottom()));
    let points = curve(start, (start.0 + way.0 * far, start.1 + way.1 * far), before, end);
    p.path(&points, 6.0, DARK.part(0.55 * much), None); // or you'd lose it in the code
    dots(p, &points, 6.0, 1.35, ink);
    if on { p.dot(end.0, end.1, 6.0, DARK.part(much)); p.dot(end.0, end.1, 4.0, ink); return }
    // it's somewhere else: click, and you're there
    let r = rect(end.0 - 10.0, end.1 - 10.0, 20.0, 20.0);
    let hot = zones.add(p, r, Act::Box(Some(home.id)), crate::ui::Point::None, "It’s over there. Click to go to it");
    p.dot(end.0, end.1, 8.0, DARK.part(much));
    p.ring(end.0, end.1, if hot { 7.0 } else { 5.5 }, 2.0, ink);
}

fn dots(p: &mut Painter, points: &[Point], step: f64, radius: f64, ink: Color) {
    let mut left = step / 2.0; // until the next one
    for pair in points.windows(2) {
        let ((x, y), (dx, dy)) = (pair[0], (pair[1].0 - pair[0].0, pair[1].1 - pair[0].1));
        let long = dx.hypot(dy);
        let mut at = left;
        while at < long { p.dot(x + dx * at / long, y + dy * at / long, radius, ink); at += step; }
        left = at - long;
    }
}

// how the lines are drawn: how big, where the first letter is, and where the first line
struct Look { zoom: f64, left: f64, top: f64, gutter: f64 }

fn look(view: &View, one: &Open) -> Look {
    let gutter = (one.text.as_ref().map_or(1, Text::len).to_string().len().max(3) as f64 + 3.0) * view.char_width;
    Look { zoom: 1.0, left: one.frame.x + gutter - one.across, top: one.frame.y + EDGES - one.slide.at, gutter }
}

// On its way from its box to its place, or back. The line you came for starts exactly where it is on the map, and just as big
fn fly(p: &mut Painter, view: &View, one: &Open, map: Rect, all: Rect) {
    let Some(text) = &one.text else { return };
    let (t, there) = (ease(one.out), look(view, one));
    let line = one.line() as f64;
    // you opened all of it? Then it's its whole box that grows
    let whole = view.plan.boxes.iter().position(|b| b.what == What::File && b.file == text.file).filter(|_| one.here.is_none()).map(|id| view.rect(view.visible_box(id))).map(|r| rect(r.x + map.x, r.y + map.y, r.w, r.h).both(&map)).filter(|r| r.w > 0.0 && r.h > 0.0);
    let from = home(view, one, map);
    let (start, look) = match &from {
        Some(home) if let Some(start) = whole => {
            let zoom = mix(home.scale.min(1.0), 1.0, t);
            (start, Look { zoom, left: mix(start.x + PAD * zoom, there.left, t), top: mix(start.y, one.frame.y + EDGES, t) - one.slide.at * zoom, gutter: there.gutter * t })
        }
        Some(home) => {
            let zoom = mix(home.scale, 1.0, t);
            let shift = text.shift(text.line_of(&view.world, home.piece)) as f64 * view.char_width * home.scale;
            let (y, on) = (mix(home.code.y, there.top + line * LINE, t), home.place.both(&map));
            // out of view? Then it comes from that side
            let at = |low: f64, high: f64, side: f64, end: f64| ((low + high) / 2.0).clamp(side, end);
            let start = if on.w > 0.0 && on.h > 0.0 { on } else { rect(at(home.place.x, home.place.right(), map.x, map.right()), at(home.place.y, home.place.bottom(), map.y, map.bottom()), 0.0, 0.0) };
            (start, Look { zoom, left: mix(home.code.x + PAD * home.scale - shift, there.left, t), top: y - line * LINE * zoom, gutter: there.gutter * t })
        }
        None => (rect(one.frame.right(), one.frame.y, 0.0, one.frame.h), there),
    };
    let r = rect(mix(start.x, one.frame.x, t), mix(start.y, one.frame.y, t), mix(start.w, one.frame.w, t), mix(start.h, one.frame.h, t));
    p.inside(all, |p| {
        p.shadow(rect(r.x, r.y + 6.0, r.w, r.h), 6.0, 24.0, color(0).part(0.7));
        p.fill(r, 6.0 * (1.0 - t), GROUND);
        p.inside(r, |p| code(p, None, view, one, r, &look));
        p.edge(r, 6.0 * (1.0 - t), LINK.part(0.8 * (1.0 - t)));
    });
}

fn settled(p: &mut Painter, zones: &mut Zones, view: &View, one: &mut Open, linked: bool) {
    let frame = one.frame;
    zones.block(p, frame);
    p.fill(frame, 0.0, GROUND);
    let Some(text) = &one.text else {
        let lines = flow(p, &[dim(format!("{} isn’t in this project anymore.", one.path))], (frame.w - 40.0).max(60.0));
        return p.inside(frame, |p| write(p, &lines, frame.x + 20.0, frame.y + 18.0, 19.0))
    };
    let gutter = look(view, one).gutter;
    one.across = one.across.min((text.wide as f64 + 4.0) * view.char_width + gutter - frame.w).max(0.0);
    p.inside(frame, |p| {
        let look = look(view, one);
        code(p, Some(&mut *zones), view, one, frame, &look);
        if linked { p.fill(rect(frame.x, look.top + one.line() as f64 * LINE + 2.0, 3.0, LINE - 4.0), 1.5, LINK); }
        one.slide.draw(p, zones, frame, Scroll::File(one.id));
    });
}

// the lines you can see. `zones`: only when it stands still, there's something to click
fn code(p: &mut Painter, mut zones: Option<&mut Zones>, view: &View, one: &Open, frame: Rect, look: &Look) {
    let Some(text) = &one.text else { return };
    let (world, map) = (&view.world, &view.world.map);
    let (zoom, high, char) = (look.zoom, LINE * look.zoom, view.char_width * look.zoom);
    if FONT * zoom < 3.0 { return } // nobody can read that
    let y = |line: usize| look.top + line as f64 * high;
    let first = ((frame.y - look.top) / high).floor().max(0.0) as usize;
    let last = (((frame.bottom() - look.top) / high).ceil().max(0.0) as usize).min(text.len());
    let numbers = frame.x + look.gutter - 2.0 * view.char_width;
    let mut seen: Vec<usize> = Vec::new(); // pieces
    for line in first..last {
        let (row, piece) = (rect(frame.x, y(line), frame.w, high), text.piece(line));
        let hot = zones.as_mut().is_some_and(|z| z.add(p, row, Act::Line(one.id, line), crate::ui::Point::None, ""));
        if one.here == Some(line) { p.fill(row, 0.0, color(0xFFFFFF).part(0.07)); } else if hot { p.fill(row, 0.0, color(0xFFFFFF).part(0.025)); }
        let mut alpha = 1.0;
        if let Some((tile, n)) = piece {
            if seen.last() != Some(&tile) { seen.push(tile); }
            let tile = &map.tiles[tile];
            if tile.changed.contains(&n) { p.fill(row, 0.0, FRESH.part(0.09)); p.fill(rect(row.x, row.y, 3.0, high), 0.0, FRESH); }
            if tile.off || tile.gray.iter().any(|g| g.0 <= n && n <= g.1) { alpha = SWITCHED_OFF; }
        }
        let (shift, parts) = text.parts(world, line);
        let middle = row.y + high / 2.0;
        // a long line goes below the numbers
        p.inside(rect(frame.x + look.gutter - view.char_width, row.y, frame.right() - frame.x - look.gutter + view.char_width, high), |p| for part in parts {
            let x = look.left + (shift + part.at) as f64 * char;
            if x > frame.right() { break }
            p.text(x, middle, Font::Code, FONT * zoom, COLORS[part.color].part(alpha), &part.text);
            let link = part.link.zip(piece).map(|(l, (tile, _))| map.tiles[tile].links[l]).filter(|l| view.seen(l.to));
            let (Some(link), Some(zones)) = (link, zones.as_mut()) else { continue };
            let r = rect(x, row.y, letters(&part.text) as f64 * char, high);
            if zones.add(p, r, Act::Go { tile: link.to, line: Some(link.target), member: link.member }, crate::ui::Point::Code(link.to, link.target), "") { p.fill(rect(r.x, middle + high * 0.36, r.w, 1.0), 0.0, COLORS[part.color]); }
        });
        if numbers > frame.x + 8.0 { p.squeezed(numbers, middle, Side::Right, Font::Code, 11.0, look.gutter, if one.here == Some(line) { TEXT } else { FAINT.part(0.6) }, &(line + 1).to_string()); }
    }
    for id in seen {
        let tile = &map.tiles[id];
        let top = tile.line.saturating_sub(1); // its first line in the file
        for (n, _) in &tile.removed { p.fill(rect(frame.x, y(top + n) - 2.0, 9.0, 4.0), 0.0, GONE); }
        // what the compiler says, the same as on the map
        let left = look.left + text.shift(top) as f64 * char - PAD * zoom;
        view.draw_mistakes(p, id, tile, rect(left, frame.y, frame.right() - left, frame.h), zoom, 1.0, (first.saturating_sub(top), last.saturating_sub(top).min(tile.code.len())), &|n| y(top + n));
    }
}
