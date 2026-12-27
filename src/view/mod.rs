mod arrows;
pub mod ask;
mod boxes;
mod camera;
pub mod layout;
pub mod marks;
pub mod order;
pub mod question;
pub mod writing;

pub use arrows::{End, Line};
pub use camera::Camera;

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use indexmap::IndexMap;

use crate::draw::motion::ease;
use crate::draw::fonts::Font;
use crate::draw::ink::{ACCENT, COLORS, FRESH, GONE, GREY, IN, OUT, WHITE};
use crate::draw::paint::{color, Color, curve, on_curve, Painter, Point, Rect, rect, Side};
use crate::map::code::{kind_color, member_color};
use crate::map::data::{Kind, Link};
use crate::map::draft::Draft;
use crate::map::world::World;
use crate::view::layout::{Id, letters, Plan, Section, What, FONT, LINE, PAD, TOP};
use crate::view::marks::{Badge, Found, Mark};

use arrows::{level, ranked, Chip, Drawn, On, Ranked};
use boxes::{wrap, ASIDE, GROUND};
use camera::Flight;
use writing::Carets;

const GRAY: f64 = 0.45; // how much is left of code that's switched off

const FADE: f64 = 140.0; // milliseconds
const ASIDE_TIME: f64 = 200.0; // to make room for a box you moved
const BACK: f64 = 0.45; // so much less you see of the letters of something you don't look at
const READABLE: f64 = 9.5; // pixels. Smaller code is worse than none: you try to read it anyway

// what's drawn on top of what
const BOXES: usize = 0;
const ARROWS: usize = 1;
const COVER: usize = 2; // arrows never cross text
const OVER: usize = 3;
const NAMES: usize = 4;

// what's under the mouse
#[derive(Clone, Copy, PartialEq, Default)]
pub struct Hit {
    pub at: Option<Id>,
    pub link: Option<usize>, // of that tile
    pub member: Option<Id>,
    pub removed: Option<usize>,
    pub arrow: Option<(End, End)>,
    pub chip: Option<(Option<Id>, bool)>,
    pub badge: Option<Id>, // how many problems there are in that box
    pub sign: Option<usize>,
    pub problem: Option<usize>, // what the compiler says here
}

pub struct View {
    pub world: Rc<World>,
    pub plan: Rc<Plan>,
    pub w: f64, pub h: f64,
    pub char_width: f64,
    pub camera: Camera,
    pub selected: Option<Id>,
    pub picked: Vec<Id>, // by hand, with Ctrl: only these stay clear. The last one is the selected one. Empty: you didn't pick, you only clicked
    pub target: Option<usize>, // the line we came for
    pub hover: Hit,
    pub drafts: HashMap<usize, Draft>, // tiles that aren't saved like this yet
    pub carets: Option<Carets>, // you're writing in one of them
    pub marks: Option<(usize, Option<usize>)>, // a tile or a member: every use of it is marked in the code
    pub uses: Vec<Vec<(usize, usize)>>, // how often each member is used, and how often it's changed
    pub found: HashMap<usize, Vec<(usize, usize, usize)>>, // tile -> where the words are that we search for
    pub lit: IndexMap<usize, (usize, Color)>, // tile -> how far from the selected one
    pub spread: HashMap<Id, usize>, // closed box -> how many of the lit tiles are in it
    pub lines: Vec<Line>, // arrows of what's selected
    pub trail: Vec<Line>, // the way you point at in the strip
    pub chosen_arrow: Option<(End, End)>,
    pub pairs: Option<Vec<usize>>, // folders that use each other: only their arrows
    pub quiet: bool, // we asked something: the rest steps back
    pub problems: Vec<Found>, // what the compiler says, see marks.rs
    pub marked: HashMap<usize, Vec<Mark>>, // tile -> where in it
    pub badges: Vec<Badge>,
    pub signs: Vec<(Rect, Id, usize)>, // where they are, and which line they're about
    pub about: Option<usize>, // the one you asked about
    pub below: f64, // how much of the bottom is covered
    pub read: HashSet<u64>, // the changes you've read: the marks of that code
    pub unread: HashSet<Id>, // boxes with a change in them that you haven't
    pub moving: Option<(Id, f64, f64)>, // the box you're dragging, and how far it is from its place
    pub grab: Option<Id>, // the one you'd drag
    was: Option<(Vec<Rect>, f64)>, // where everything was before the last move, and when that was
    eased: f64, // how far they are on their way. 1: there
    lift: usize, // what you drag is above everything
    drawn: Vec<Drawn>, // the arrows on screen, to click on
    on: On, // what the arrows of now are drawn on
    ranks: Vec<Ranked>, // the arrows between folders, the most important one first
    inside: HashMap<Id, Vec<Ranked>>, // the same for the files in each folder
    chips: Vec<Chip>,
    pub fit: f64,
    levels: Vec<f64>, // of each folder: from which zoom you see what's in its files
    links: Option<(f64, f64)>, // how much you see of the arrows between folders, and of those between files
    open: Vec<Option<f64>>, // box -> how open it is, once you've seen it
    seen: Vec<u64>,
    aside: Vec<f64>, // box -> how far it stepped back, because you look at something else. 1: all the way
    told: HashSet<Id>, // the ones that already say what they're for
    frame: u64,
    last: f64,
    flight: Option<Flight>,
}

impl View {
    pub fn is_read(&self, tile: usize) -> bool { self.world.map.tiles[tile].turn.as_ref().is_some_and(|t| self.read.contains(&t.mark)) }
    pub fn find_unread(&mut self) {
        let plan = self.plan.clone();
        self.unread = self.changed().into_iter().filter(|&t| !self.is_read(t)).filter_map(|t| plan.tiles[t]).flat_map(|id| plan.up(id)).collect();
    }

    pub fn new(char_width: f64) -> Self {
        Self {
            read: HashSet::new(), unread: HashSet::new(),
            world: Rc::new(World::nothing()), plan: Rc::new(Plan::default()), w: 100.0, h: 100.0, char_width, camera: Camera { x: 0.0, y: 0.0, zoom: 1.0 }, selected: None, picked: Vec::new(), target: None, hover: Hit::default(), drafts: HashMap::new(), carets: None,
            marks: None, uses: Vec::new(), found: HashMap::new(), lit: IndexMap::new(), spread: HashMap::new(), lines: Vec::new(), trail: Vec::new(), chosen_arrow: None, pairs: None, quiet: false, problems: Vec::new(), marked: HashMap::new(), badges: Vec::new(), signs: Vec::new(), about: None, below: 0.0,
            moving: None, grab: None, was: None, eased: 1.0, lift: 0, drawn: Vec::new(), on: On::All, ranks: Vec::new(), inside: HashMap::new(), chips: Vec::new(), fit: 1.0, levels: Vec::new(), links: None, open: Vec::new(), seen: Vec::new(), aside: Vec::new(), told: HashSet::new(), frame: 1, last: 0.0, flight: None,
        }
    }

    pub fn show(&mut self, world: Rc<World>, plan: Rc<Plan>) {
        self.uses = world.map.tiles.iter().map(|t| vec![(0, 0); t.members.len()]).collect();
        for (_, tile) in world.map.tiles.iter().enumerate().filter(|(id, _)| plan.tiles[*id].is_some()) {
            for l in &tile.links { if let Some(m) = l.member { let one = &mut self.uses[l.to][m]; one.0 += 1; one.1 += usize::from(l.changes()); } }
        }
        self.open = vec![None; plan.boxes.len()];
        self.seen = vec![0; plan.boxes.len()];
        self.aside = vec![0.0; plan.boxes.len()];
        (self.world, self.plan) = (world, plan);
        (self.hover, self.marks, self.selected, self.chosen_arrow, self.pairs) = (Hit::default(), None, None, None, None);
        self.picked.clear();
        (self.moving, self.grab, self.was, self.eased) = (None, None, None, 1.0);
        // whoever shows another map places them again
        self.problems.clear(); self.marked.clear(); self.badges.clear(); self.signs.clear(); self.about = None;
        self.drawn.clear(); self.chips.clear(); self.lines.clear(); self.trail.clear(); self.lit.clear(); self.spread.clear(); self.found.clear(); self.told.clear();
        self.fit = self.fit_zoom();
        self.links = None;
        self.levels = self.plan.folders.iter().map(|&f| level(&self.plan, f)).collect();
        let plan = &*self.plan;
        let folder = |name: &str| plan.folders.iter().copied().find(|&f| plan.boxes[f].name == name);
        self.ranks = ranked(plan, plan.arrows.iter().enumerate().filter_map(|(i, a)| Some((i, folder(&a.from)?, folder(&a.to)?, a.times))));
        let mut each: HashMap<Id, Vec<_>> = HashMap::new();
        for (i, &(from, to, times)) in plan.inside.iter().enumerate() { if let Some(up) = plan.boxes[from].parent { each.entry(up).or_default().push((i, from, to, times)); } }
        self.inside = each.into_iter().map(|(f, list)| (f, ranked(plan, list.into_iter()))).collect();
    }

    // --- where things are

    pub fn rect(&self, id: Id) -> Rect { let r = self.place(id); self.on_screen(r.x, r.y, r.w, r.h) }
    // where it is on the map right now: maybe you're dragging it, or it's making room for one you moved
    fn place(&self, id: Id) -> Rect {
        let b = &self.plan.boxes[id];
        let mut r = rect(b.x, b.y, b.w, b.h);
        if let Some((moving, dx, dy)) = self.moving && self.plan.up(id).any(|u| u == moving) { (r.x, r.y) = (r.x + dx, r.y + dy); }
        if self.eased < 1.0 && let Some(was) = self.was.as_ref().and_then(|w| w.0.get(id)) {
            let mix = |a: f64, b: f64| a + (b - a) * self.eased;
            r = rect(mix(was.x, r.x), mix(was.y, r.y), mix(was.w, r.w), mix(was.h, r.h));
        }
        r
    }
    // everything was somewhere else: `old`, and the camera moved by this much
    // `moved`: the one you let go of, and how far it was from its place then
    pub fn glide(&mut self, old: &Plan, by: Point, moved: Option<(Id, f64, f64)>, now: f64) {
        let places = (0..self.plan.boxes.len()).map(|id| {
            let b = &self.plan.boxes[id];
            old.find(self.plan.key(id)).map_or(rect(b.x, b.y, b.w, b.h), |o| {
                let (dx, dy) = moved.filter(|m| old.up(o).any(|u| u == m.0)).map_or((0.0, 0.0), |m| (m.1, m.2));
                let o = &old.boxes[o];
                rect(o.x + by.0 + dx, o.y + by.1 + dy, o.w, o.h)
            })
        }).collect();
        (self.was, self.eased) = (Some((places, now)), 0.0);
    }
    // The box you'd drag from here: the deepest one you can see. Its bar or its edge is the box itself, a function in it isn't
    pub fn grab_at(&self, x: f64, y: f64) -> Option<Id> {
        let (mx, my) = self.to_map(x, y);
        let plan = &*self.plan;
        let inside = |id: Id| { let b = &plan.boxes[id]; rect(b.x, b.y, b.w, b.h).has(mx, my) };
        let label = |&f: &Id| { let r = self.rect(f); self.openness(f) > 0.5 && rect(r.x, r.y - 20.0, r.w, 20.0).has(x, y) };
        let mut at = plan.folders.iter().copied().find(|&f| inside(f)).or_else(|| plan.folders.iter().copied().find(label))?;
        while self.openness(at) > 0.5 && let Some(next) = plan.boxes[at].children.iter().copied().find(|&c| inside(c)) { at = next; }
        // the parts of a type always fill it, so they don't go anywhere without it
        if plan.boxes[at].what == What::Block && let Some(up) = plan.boxes[at].parent { at = up; }
        Some(at)
    }
    // put next to others, it lines up with them
    pub fn snap(&self, id: Id, x: f64, y: f64) -> Point {
        let plan = &*self.plan;
        let b = &plan.boxes[id];
        let near = 8.0 / self.camera.zoom;
        let (list, gap) = b.parent.map_or((&plan.folders, 0.0), |up| (&plan.boxes[up].children, crate::view::layout::gap(plan.boxes[up].what) * b.k));
        let others = || list.iter().filter(|&&o| o != id).map(|&o| &plan.boxes[o]);
        let best = |at: f64, all: &mut dyn Iterator<Item = f64>| all.filter(|t| (t - at).abs() < near).min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs())).unwrap_or(at);
        (best(x, &mut others().flat_map(|o| [o.x, o.x + o.w - b.w, o.x + o.w + gap, o.x - b.w - gap])), best(y, &mut others().flat_map(|o| [o.y, o.y + o.h + gap, o.y - b.h - gap])))
    }
    pub fn rect_of(&self, end: End) -> Rect {
        match end {
            End::Box(id) => self.rect(id),
            End::Line(tile, line) => { let (b, r) = (&self.plan.boxes[tile], self.place(tile)); self.on_screen(r.x, r.y + self.plan.y_of(tile, line as f64) - b.y, r.w, LINE * b.k) }
        }
    }

    // how big the code in it is on screen: 1 is 100%
    pub fn scale(&self, id: Id) -> f64 { self.camera.zoom * self.plan.boxes[id].k }

    // is it big enough on screen to show what's inside?
    fn roomy(&self, id: Id) -> bool {
        // open already? Then it closes a bit later than it opened, so it never flickers
        let zoom = self.camera.zoom * if self.open[id].is_some_and(|o| o > 0.5) { 1.18 } else { 1.0 };
        self.opens(id, zoom)
    }
    fn opens(&self, id: Id, zoom: f64) -> bool {
        let b = &self.plan.boxes[id];
        match b.what {
            What::Folder => zoom / self.fit > 1.5,
            What::Tile => FONT * zoom * b.k > READABLE,
            _ => b.opens.is_none_or(|opens| zoom > opens),
        }
    }

    // would you see its code from there
    pub fn readable_at(&self, id: Id, zoom: f64) -> bool { self.plan.up(id).all(|up| self.opens(up, zoom)) }

    // 0: closed, only a name. 1: open, you see what's inside. In between only while it switches
    pub fn openness(&self, id: Id) -> f64 { self.open[id].unwrap_or_else(|| if self.roomy(id) { 1.0 } else { 0.0 }) }

    // a member is a part of its box
    pub fn whole(&self, id: Id) -> Id { self.plan.boxes[id].parent.filter(|_| self.plan.is_member(id)).unwrap_or(id) }
    pub fn is_chosen(&self, id: Id) -> bool { self.selected == Some(id) || (!self.quiet && self.picked.contains(&id)) }

    // What you look at: the others step back a bit. A question does that in its own way. Empty: nothing, or you can't see any of it from here
    fn focus(&self) -> Vec<Id> {
        if self.quiet { return Vec::new() }
        let all = if self.picked.is_empty() { self.selected.map(|id| self.whole(id)).into_iter().collect() } else { self.picked.clone() };
        let seen = |&id: &Id| { let r = self.rect(id); r.right() > 0.0 && r.bottom() > 0.0 && r.x < self.w && r.y < self.h };
        if all.iter().any(seen) { all } else { Vec::new() }
    }
    // It has to do with what you look at: it's that, it's in there, or an arrow goes to it. Or you point at it.
    // What you picked by hand is only that: the one you just let go of steps back, also while the mouse is still on it
    fn stands_out(&self, id: Id, focus: &[Id], inside: bool) -> bool {
        let b = &self.plan.boxes[id];
        if inside || (self.picked.is_empty() && self.hover.at == Some(id)) { return true }
        if b.what == What::Tile { self.lit.contains_key(&b.tile) } else { self.openness(id) < 0.5 && (self.spread.contains_key(&id) || focus.iter().any(|&f| self.plan.up(f).any(|up| up == id))) }
    }
    // how much is left of its letters
    pub fn part(&self, id: Id) -> f64 { 1.0 - self.aside[id] * BACK }

    // one step of the switching, for every box you could see. true: not done yet
    fn switching(&mut self, id: Id, now: f64, focus: &[Id], inside: bool) -> bool {
        let goal = if self.roomy(id) { 1.0 } else { 0.0 };
        let step = if self.seen[id] + 1 == self.frame { ((now - self.last) / FADE).clamp(0.0, 1.0) } else { 1.0 }; // just appeared: no fade
        let open = self.open[id].unwrap_or(goal);
        let open = if goal > open { (open + step).min(goal) } else { (open - step).max(goal) };
        self.open[id] = Some(open);
        self.seen[id] = self.frame;
        let inside = inside || focus.contains(&id);
        let back = if !focus.is_empty() && !self.stands_out(id, focus, inside) { 1.0 } else { 0.0 };
        let aside = self.aside[id];
        self.aside[id] = if back > aside { (aside + step).min(back) } else { (aside - step).max(back) };
        let mut more = open != goal || self.aside[id] != back;
        if open > 0.0 { let plan = self.plan.clone(); for &child in &plan.boxes[id].children { more |= self.switching(child, now, focus, inside); } }
        more
    }

    // the deepest thing under the mouse, and the name in the code if there is one
    pub fn hit(&self, x: f64, y: f64) -> Hit {
        if let Some(sign) = self.signs.iter().position(|s| s.0.has(x, y)) { return Hit { sign: Some(sign), ..Default::default() } }
        if let Some(badge) = self.badges.iter().rev().find(|b| b.place.has(x, y)) { return Hit { badge: Some(badge.id), ..Default::default() } }
        if let Some(chip) = self.chips.iter().find(|c| c.place.has(x, y)) { return Hit { chip: Some((chip.to, chip.out)), ..Default::default() } }
        let plan = &*self.plan;
        let (mx, my) = self.to_map(x, y);
        let inside = |id: Id| { let b = &plan.boxes[id]; rect(b.x, b.y, b.w, b.h).has(mx, my) };
        let mut at = plan.folders.iter().copied().find(|&f| inside(f));
        while let Some(here) = at && self.openness(here) > 0.5 && let Some(next) = plan.boxes[here].children.iter().copied().find(|&c| inside(c)) { at = Some(next); }
        while let Some(here) = at && plan.boxes[here].what == What::Block { at = plan.boxes[here].parent; }
        let mut hit = Hit { at, ..Default::default() };
        // arrows are behind the code and behind closed boxes
        if !at.is_some_and(|b| plan.is_tile(b) || self.openness(b) <= 0.5) { hit.arrow = self.arrow_at(x, y, match at.map(|b| plan.boxes[b].what) { None => On::Ground, Some(What::Folder) => On::Folder, _ => On::All }); }
        if let Some(id) = at.filter(|&b| plan.is_tile(b) && self.openness(b) > 0.5) {
            let (b, tile) = (&plan.boxes[id], &self.world.map.tiles[plan.boxes[id].tile]);
            let (line, column) = ((((my - b.y) / b.k - TOP) / LINE).floor(), ((mx - b.x) / b.k - PAD) / self.char_width);
            if line >= 0.0 {
                let row = line as usize;
                // you changed this one, so the map doesn't know what's in it
                let line = self.drafts.get(&b.tile).map_or(Some(row), |d| d.rows.get(row).and_then(|r| r.known)).unwrap_or(usize::MAX);
                if line < tile.code.len() { if !self.drafts.contains_key(&b.tile) { hit.problem = self.mistake_at(b.tile, line, column); } }
                if column < 0.0 { hit.removed = tile.removed.iter().position(|r| r.0.min(tile.code.len() - 1) == line); }
                hit.link = tile.links.iter().position(|l| l.line == line && column >= l.start as f64 && column < l.end as f64).filter(|&l| plan.tiles[tile.links[l].to].is_some());
            }
            let size = |m: &Id| plan.boxes[*m].w * plan.boxes[*m].h;
            hit.member = b.members.iter().copied().filter(|&m| inside(m)).reduce(|a, b| if size(&b) < size(&a) { b } else { a });
        }
        hit
    }

    pub fn link(&self, hit: &Hit) -> Option<&Link> { self.world.map.tiles[self.plan.boxes[hit.at?].tile].links.get(hit.link?) }

    // --- drawing. true: something still moves, so draw again

    pub fn paint(&mut self, p: &mut Painter, now: f64) -> bool {
        let mut more = self.flying(now);
        p.layer = BOXES;
        p.fill(rect(0.0, 0.0, self.w, self.h), 0.0, GROUND);
        self.dots(p);
        let plan = self.plan.clone();
        self.frame += 1;
        if let Some((_, start)) = self.was {
            let t = ((now - start) / ASIDE_TIME).clamp(0.0, 1.0);
            self.eased = ease(t);
            if t >= 1.0 { self.was = None; } else { more = true; }
        }
        let focus = self.focus();
        for &folder in &plan.folders { more |= self.switching(folder, now, &focus, false); }
        more |= self.fade_links(now);
        self.last = now;
        self.drawn.clear();
        self.chips.clear();
        // From the back to the front: the dots, the arrows between folders, a folder, the arrows between its files, its files.
        // So an arrow never runs over something you're looking at
        self.on = On::Ground;
        if self.lines.is_empty() && self.picked.is_empty() { self.folder_arrows(p, 1.0); } else if !self.quiet { self.folder_arrows(p, 0.4); } // behind what you selected they're still there
        self.on = On::Folder;
        for &folder in &plan.folders { self.draw_box(p, folder, 1.0); }
        if let Some((id, dx, dy)) = self.moving {
            // in a file it goes between two others: a line says where
            let b = &plan.boxes[id];
            if let Some(slot) = plan.slot(id, (b.x + dx, b.y + dy)) {
                let r = self.on_screen(slot.line.x, slot.line.y, slot.line.w, slot.line.h);
                p.layer = COVER;
                p.fill(rect(r.x - 1.5, r.y - 1.5, r.w + 3.0, r.h + 3.0), 1.5, ACCENT);
            }
            self.lift = OVER;
            let r = self.rect(id);
            p.layer = BOXES + self.lift;
            p.shadow(rect(r.x, r.y + 8.0, r.w, r.h), 8.0, 30.0, color(0).part(0.8));
            self.draw_box(p, id, 1.0);
            self.lift = 0;
        }
        p.layer = ARROWS;
        self.on = On::All;
        self.draw_arrows(p);
        p.layer = NAMES;
        self.draw_badges(p);
        self.draw_chips(p);
        self.draw_signs(p);
        self.name_hovered(p);
        more
    }

    fn away(&self, id: Id) -> f64 { if self.quiet && !self.spread.is_empty() && !self.spread.contains_key(&id) { ASIDE } else { 1.0 } }

    // a tile, or the closed box it's hidden in
    fn visible(&self, end: End) -> End {
        let (mut shown, mut up) = (end, match end { End::Box(id) => self.plan.boxes[id].parent, End::Line(tile, _) => Some(tile) });
        while let Some(id) = up { if self.openness(id) < 0.5 { shown = End::Box(id); } up = self.plan.boxes[id].parent; }
        shown
    }
    pub fn visible_box(&self, id: Id) -> Id { match self.visible(End::Box(id)) { End::Box(id) | End::Line(id, _) => id } }

    fn precise(&self, end: End) -> bool { match end { End::Line(..) => true, End::Box(id) => self.plan.is_member(id) } }
}

#[cfg(test)]
mod tests {
}
