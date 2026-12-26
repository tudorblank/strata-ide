use serde::{Deserialize, Serialize};

use crate::draw::motion::ease;
use crate::draw::paint::{Rect, rect};

// The windows inside the window. Each place has tabs, places are next to each other or below each other, and you can put any tab
// anywhere. It only knows where things go: what's in them, and how that looks, is up to the others.
// The graph is always there, exactly once. You can move it, and put something in front of it, but never close it

pub const BAR: f64 = 34.0; // the tabs of a place
const LEAST: f64 = 150.0; // a place isn't smaller than this, if there's room
const TAB: (f64, f64) = (4.0, 190.0); // how wide a tab can be
const BUTTONS: f64 = 72.0; // on the right of the tabs
const NEAR: f64 = 0.24; // this close to a side of a place, you mean that side of it
const BORDER: f64 = 22.0; // and this close to the side of everything, all of it
const TIME: f64 = 210.0; // milliseconds, until a place has its new size
const MOST: usize = 60; // tabs, from a file

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Pane { Graph, Blocks, File(u64) }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side { Left, Right, Up, Down }
impl Side {
    fn down(self) -> bool { matches!(self, Side::Up | Side::Down) }
    fn first(self) -> bool { matches!(self, Side::Left | Side::Up) }
    // that much of it, on this side
    fn part(self, r: Rect, part: f64) -> Rect {
        let (w, h) = (r.w * part, r.h * part);
        match self { Side::Left => rect(r.x, r.y, w, r.h), Side::Right => rect(r.right() - w, r.y, w, r.h), Side::Up => rect(r.x, r.y, r.w, h), Side::Down => rect(r.x, r.bottom() - h, r.w, h) }
    }
}

// where you can put a tab: between the tabs of a place, in a new place next to it, or next to all of them
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Spot { Tab(u64, usize), Side(u64, Side), Edge(Side) }

pub struct Place {
    pub id: u64,
    pub panes: Vec<Pane>, // never empty
    pub at: usize, // the one you see
    pub before: Option<Pane>, // the one you saw before that
    pub frame: Rect, // where it is now, with its tabs
    pub goal: Rect, // and where it goes
    start: Rect, // where it was when that began
    last: Rect, // the goal it had then
    from: Option<Side>, // it's new, and comes from there
}
impl Place {
    pub fn front(&self) -> Pane { self.panes[self.at.min(self.panes.len() - 1)] }
    fn show(&mut self, at: usize) { if at != self.at { self.before = self.panes.get(self.at).copied(); self.at = at; } }
}

enum Node { One(Place), Split { id: u64, down: bool, parts: Vec<(f64, Node)> } }

// between two places: drag it to give one of them more room
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Edge { pub split: u64, pub number: usize, pub down: bool, pub at: Rect, from: f64, to: f64 }

pub struct Dock {
    root: Node,
    pub alone: Option<u64>, // you made this place as big as everything
    pub focus: u64, // the one you used last
    front: Option<u64>, // the only one there's room for now, or the big one
    pub edges: Vec<Edge>,
    area: Rect,
    bars: f64, // 0: only the graph, so it needs no tabs. 1: there are tabs
    was: (f64, f64), // that, when it began to move, and where it goes
    over: f64, // how much of the time is over. All of them move together, so there's never a hole between two
    number: u64,
}

// how it's remembered for the next time. Files with the line on top
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Kept { Graph, Blocks, File(String, usize) }
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Plan { Place(Vec<Kept>, usize), Split(bool, Vec<(f64, Plan)>) }

impl Default for Dock { fn default() -> Self { Self::with(Node::One(Place::new(1, vec![Pane::Graph])), 1) } }
impl Place { fn new(id: u64, panes: Vec<Pane>) -> Self { Self { id, panes, at: 0, before: None, frame: Rect::default(), goal: Rect::default(), start: Rect::default(), last: Rect::default(), from: None } } }

impl Node {
    fn places<'a>(&'a self, out: &mut Vec<&'a Place>) { match self { Node::One(p) => out.push(p), Node::Split { parts, .. } => for (_, n) in parts { n.places(out); } } }
    fn each(&mut self, with: &mut impl FnMut(&mut Place)) { match self { Node::One(p) => with(p), Node::Split { parts, .. } => for (_, n) in parts { n.each(with); } } }
    fn is(&self, place: u64) -> bool { matches!(self, Node::One(p) if p.id == place) }
    fn has(&self, place: u64) -> bool { match self { Node::One(p) => p.id == place, Node::Split { parts, .. } => parts.iter().any(|p| p.1.has(place)) } }

    // takes away places without tabs, and splits with only one thing in them. false: nothing is left
    fn clean(&mut self) -> bool {
        let Node::Split { down, parts, .. } = self else { return !matches!(self, Node::One(p) if p.panes.is_empty()) };
        parts.retain_mut(|p| p.1.clean());
        // a row in a row is one row
        let same = *down;
        for at in (0..parts.len()).rev() {
            if !matches!(&parts[at].1, Node::Split { down, .. } if *down == same) { continue }
            let (part, Node::Split { parts: inner, .. }) = parts.remove(at) else { continue };
            for (n, (one, node)) in inner.into_iter().enumerate() { parts.insert(at + n, (one * part, node)); }
        }
        let all: f64 = parts.iter().map(|p| p.0).sum();
        for p in parts.iter_mut() { p.0 /= all; }
        if parts.len() == 1 && let Some((_, only)) = parts.pop() { *self = only; return true }
        !matches!(self, Node::Split { parts, .. } if parts.is_empty())
    }

    fn lay(&mut self, r: Rect, edges: &mut Vec<Edge>) {
        match self {
            Node::One(p) => {
                p.goal = r;
                if let Some(side) = p.from.take() { p.frame = side.part(r, 0.0); }
            }
            Node::Split { id, down, parts } => {
                let (whole, start) = if *down { (r.h, r.y) } else { (r.w, r.x) };
                let sizes = sizes(&parts.iter().map(|p| p.0).collect::<Vec<_>>(), whole);
                let mut at = start;
                for (number, ((_, node), &size)) in parts.iter_mut().zip(&sizes).enumerate() {
                    node.lay(if *down { rect(r.x, at, r.w, size) } else { rect(at, r.y, size, r.h) }, edges);
                    if let Some(next) = sizes.get(number + 1) {
                        let line = at + size;
                        edges.push(Edge { split: *id, number, down: *down, at: if *down { rect(r.x, line - 3.0, r.w, 6.0) } else { rect(line - 3.0, r.y, 6.0, r.h) }, from: at, to: line + next });
                    }
                    at += size;
                }
            }
        }
    }

    // a new place next to this one
    fn insert(&mut self, place: u64, side: Side, part: f64, new: &mut Option<Node>, id: u64) {
        match self {
            Node::Split { down, parts, .. } if *down == side.down() && let Some(at) = parts.iter().position(|p| p.1.is(place)) => {
                let Some(new) = new.take() else { return };
                let all = parts[at].0;
                parts[at].0 = all * (1.0 - part);
                parts.insert(if side.first() { at } else { at + 1 }, (all * part, new));
            }
            Node::Split { parts, .. } => for (_, n) in parts { n.insert(place, side, part, new, id); },
            Node::One(p) if p.id == place => {
                let Some(new) = new.take() else { return };
                self.wrap(side, part, new, id);
            }
            Node::One(_) => {}
        }
    }
    fn wrap(&mut self, side: Side, part: f64, new: Node, id: u64) {
        let old = std::mem::replace(self, Node::Split { id, down: side.down(), parts: Vec::new() });
        if let Node::Split { parts, .. } = self { *parts = if side.first() { vec![(part, new), (1.0 - part, old)] } else { vec![(1.0 - part, old), (part, new)] }; }
    }
    fn split(&mut self, id: u64) -> Option<&mut Vec<(f64, Node)>> {
        let Node::Split { id: own, parts, .. } = self else { return None };
        if *own == id { Some(parts) } else { parts.iter_mut().find_map(|p| p.1.split(id)) }
    }
}

// Everybody gets their part, but not less than what you can still use. Is that too much together? Then all get the same
fn sizes(parts: &[f64], whole: f64) -> Vec<f64> {
    let least = LEAST.min(whole / parts.len().max(1) as f64);
    let short: f64 = parts.iter().map(|p| (least - p * whole).max(0.0)).sum();
    let over: f64 = parts.iter().map(|p| (p * whole - least).max(0.0)).sum();
    parts.iter().map(|p| { let own = p * whole; if own <= least { least } else { own - (own - least) * (short / over.max(1e-9)).min(1.0) } }).collect()
}

impl Dock {
    fn with(root: Node, number: u64) -> Self {
        let mut it = Self { root, alone: None, focus: 0, front: None, edges: Vec::new(), area: Rect::default(), bars: 0.0, was: (0.0, 0.0), over: 1.0, number };
        it.focus = it.graph().id;
        it
    }

    // --- what's where

    pub fn places(&self) -> Vec<&Place> { let mut out = Vec::new(); self.root.places(&mut out); out }
    pub fn place(&self, id: u64) -> Option<&Place> { self.places().into_iter().find(|p| p.id == id) }
    pub fn home(&self, pane: Pane) -> Option<&Place> { self.places().into_iter().find(|p| p.panes.contains(&pane)) }
    // the place with the graph. There's always one, see `mend`
    pub fn graph(&self) -> &Place { let all = self.places(); all.iter().find(|p| p.panes.contains(&Pane::Graph)).copied().unwrap_or(all[0]) }
    // this one is in front of all the others
    pub fn covers(&self) -> Option<u64> { self.front }
    pub fn many(&self) -> bool { matches!(self.root, Node::Split { .. }) }
    // The places you can see, the one on top last. A big one still grows? Then the others are still there, behind it
    pub fn shown(&self) -> Vec<&Place> {
        let mut all = self.places();
        let Some(front) = self.front else { return all };
        if all.iter().any(|p| p.id == front && p.frame == p.goal) { all.retain(|p| p.id == front); } else { all.sort_by_key(|p| p.id == front); }
        all
    }
    // it's in front in its place, and nothing covers that place
    pub fn sees(&self, pane: Pane) -> bool { self.home(pane).is_some_and(|p| p.front() == pane && self.front.is_none_or(|f| f == p.id)) }
    pub fn focused(&self) -> &Place { self.place(self.focus).unwrap_or_else(|| self.graph()) }
    pub fn bar(&self, r: Rect) -> Rect { rect(r.x, r.y, r.w, (BAR * self.bars).min(r.h)) }
    pub fn body(&self, r: Rect) -> Rect { let bar = self.bar(r).h; rect(r.x, r.y + bar, r.w, r.h - bar) }
    // where the inside of a place is when nothing moves anymore
    pub fn goal(&self, p: &Place) -> Rect { let bar = if self.has_bars() { BAR.min(p.goal.h) } else { 0.0 }; rect(p.goal.x, p.goal.y + bar, p.goal.w, p.goal.h - bar) }
    fn has_bars(&self) -> bool { !matches!(&self.root, Node::One(p) if p.panes.len() == 1) }
    // the place under the mouse
    pub fn at(&self, x: f64, y: f64) -> Option<&Place> { self.shown().into_iter().rev().find(|p| p.frame.has(x, y)) }
    pub fn tabs(&self, p: &Place) -> Vec<Rect> {
        let bar = self.bar(p.frame);
        let wide = ((bar.w - BUTTONS) / p.panes.len() as f64).clamp(TAB.0, TAB.1);
        (0..p.panes.len()).map(|n| rect(bar.x + n as f64 * wide, bar.y, wide, bar.h)).collect()
    }

    // --- changing it

    fn next(&mut self) -> u64 { self.number += 1; self.number }
    fn change(&mut self, id: u64, with: impl FnOnce(&mut Place)) { let mut with = Some(with); self.root.each(&mut |p| if p.id == id && let Some(with) = with.take() { with(p); }); }

    pub fn show(&mut self, pane: Pane) {
        let Some(id) = self.home(pane).map(|p| p.id) else { return };
        self.change(id, |p| if let Some(at) = p.panes.iter().position(|&o| o == pane) { p.show(at); });
        self.focus = id;
        if self.alone.is_some_and(|a| a != id) { self.alone = None; }
    }
    // the next tab of the place you're in. false: there's only one
    pub fn step(&mut self, on: bool) -> bool {
        let place = self.focused();
        let many = place.panes.len();
        let next = place.panes[(place.at + if on { 1 } else { many - 1 }) % many];
        if many > 1 { self.show(next); }
        many > 1
    }
    pub fn grow(&mut self, place: u64) { self.focus = place; self.alone = if self.alone == Some(place) || !self.many() { None } else { Some(place) }; }

    // A new tab, or one that was somewhere else. `part`: how much of the room it gets, if that's a new place
    pub fn put(&mut self, pane: Pane, spot: Spot, part: f64) {
        let from = self.home(pane).map(|p| (p.id, p.panes.iter().position(|&o| o == pane).unwrap_or(0), p.panes.len()));
        let to = match spot {
            Spot::Tab(to, _) | Spot::Side(to, _) if !self.root.has(to) => return,
            Spot::Side(to, _) if from.is_some_and(|f| f.0 == to && f.2 == 1) => return, // next to itself
            Spot::Tab(to, at) => Some((to, match from { Some((id, was, _)) if id == to && was < at => at - 1, _ => at })),
            Spot::Side(..) | Spot::Edge(_) => None,
        };
        self.take(pane);
        if to.map(|t| t.0) != self.alone { self.alone = None; }
        if let Some((to, at)) = to {
            self.change(to, |p| {
                let at = at.min(p.panes.len());
                let was = p.panes.get(p.at).copied();
                p.panes.insert(at, pane);
                (p.before, p.at) = (was, at);
            });
            self.focus = to;
        } else {
            let (id, split) = (self.next(), self.next());
            let mut place = Place::new(id, vec![pane]);
            let side = match spot { Spot::Side(_, side) | Spot::Edge(side) => side, Spot::Tab(..) => Side::Right };
            place.from = Some(side);
            match spot { Spot::Side(to, side) => self.root.insert(to, side, part, &mut Some(Node::One(place)), split), _ => self.root.wrap(side, part, Node::One(place), split) }
            self.focus = id;
        }
        self.mend();
    }
    // away with it. The graph stays, whatever you ask
    pub fn close(&mut self, pane: Pane) { if pane != Pane::Graph { self.take(pane); self.mend(); } }
    fn take(&mut self, pane: Pane) {
        self.root.each(&mut |p| {
            let Some(at) = p.panes.iter().position(|&o| o == pane) else { return };
            p.panes.remove(at);
            if p.before == Some(pane) { p.before = None; }
            // you go back to the one you saw before it
            if at == p.at { p.at = p.before.take().and_then(|b| p.panes.iter().position(|&o| o == b)).unwrap_or(at.min(p.panes.len().saturating_sub(1))); } else if at < p.at { p.at -= 1; }
        });
    }
    // no empty places, no splits of one, and the graph is there
    fn mend(&mut self) {
        if !self.root.clean() { self.root = Node::One(Place::new(self.number + 1, vec![Pane::Graph])); self.number += 1; }
        if self.home(Pane::Graph).is_none() { let first = self.places()[0].id; self.change(first, |p| { p.panes.insert(0, Pane::Graph); p.at += 1; }); }
        if !self.root.has(self.focus) { self.focus = self.graph().id; }
        if self.alone.is_some_and(|a| !self.root.has(a)) || !self.many() { self.alone = None; }
    }

    // --- where they go

    // `only`: there's only room for the place with the graph. true: there's more room than before, or less
    pub fn lay(&mut self, area: Rect, only: bool) -> bool {
        let other = std::mem::replace(&mut self.area, area) != area;
        self.front = if only && self.many() { Some(self.graph().id) } else { self.alone };
        self.edges.clear();
        let mut edges = Vec::new();
        self.root.lay(area, &mut edges);
        if let Some(front) = self.front { self.change(front, |p| p.goal = area); } else { self.edges = edges; }
        // somebody has to go somewhere else? Then all of them start from where they are now
        let bars = f64::from(u8::from(self.has_bars()));
        if self.places().iter().any(|p| p.goal != p.last) || bars != self.was.1 {
            self.root.each(&mut |p| (p.start, p.last) = (p.frame, p.goal));
            (self.was, self.over) = ((self.bars, bars), 0.0);
        }
        other
    }
    // everything a bit closer to where it goes. true: not there yet
    pub fn glide(&mut self, past: f64) -> bool {
        if self.over >= 1.0 { return false }
        self.over += past / TIME;
        if self.over >= 1.0 { self.jump(); return false }
        let part = ease(self.over);
        let to = |a: f64, b: f64| a + (b - a) * part;
        self.root.each(&mut |p| { let (a, b) = (p.start, p.goal); p.frame = rect(to(a.x, b.x), to(a.y, b.y), to(a.w, b.w), to(a.h, b.h)); });
        self.bars = to(self.was.0, self.was.1);
        true
    }
    pub fn jump(&mut self) {
        self.root.each(&mut |p| (p.frame, p.start, p.last) = (p.goal, p.goal, p.goal));
        self.bars = f64::from(u8::from(self.has_bars()));
        (self.was, self.over) = ((self.bars, self.bars), 1.0);
    }

    // you drag the edge between two places to here
    pub fn drag(&mut self, split: u64, number: usize, to: f64) {
        let Some(edge) = self.edges.iter().find(|e| e.split == split && e.number == number).copied() else { return };
        let whole = edge.to - edge.from;
        let least = LEAST.min(whole / 2.0);
        let part = ((to - edge.from).clamp(least, whole - least) / whole.max(1.0)).clamp(0.02, 0.98);
        let Some(parts) = self.root.split(split) else { return };
        if number + 1 >= parts.len() { return }
        let both = parts[number].0 + parts[number + 1].0;
        (parts[number].0, parts[number + 1].0) = (both * part, both * (1.0 - part));
        self.lay(self.area, false);
        self.jump();
    }

    // you hold a tab above here: where it would go, and the room it gets there
    pub fn spot(&self, pane: Pane, x: f64, y: f64) -> Option<(Spot, Rect)> {
        let r = self.area;
        if !r.has(x, y) { return None }
        let lonely = |p: &Place| p.panes == [pane];
        let near = |r: Rect| [(x - r.x, Side::Left), (r.right() - x, Side::Right), (y - r.y, Side::Up), (r.bottom() - y, Side::Down)];
        let bar = self.at(x, y).is_some_and(|p| self.bar(p.frame).has(x, y));
        if self.front.is_none() && self.many() && !bar && let Some((_, side)) = near(r).into_iter().find(|n| n.0 < BORDER) { return Some((Spot::Edge(side), side.part(r, 0.33))) }
        let p = self.at(x, y)?;
        if bar {
            let tabs = self.tabs(p);
            let at = tabs.iter().filter(|t| t.x + t.w / 2.0 < x).count();
            let line = tabs.get(at).map_or_else(|| tabs.last().map_or(r.x, Rect::right), |t| t.x);
            return Some((Spot::Tab(p.id, at), rect(line - 1.5, p.frame.y, 3.0, BAR)))
        }
        let body = self.body(p.frame);
        let part = |(far, side): (f64, Side)| (far / if side.down() { body.h } else { body.w }.max(1.0), side);
        let (far, side) = near(body).map(part).into_iter().min_by(|a, b| a.0.total_cmp(&b.0))?;
        let room = if side.down() { body.h } else { body.w } > LEAST * 1.2;
        if far < NEAR && room && !lonely(p) && self.front.is_none() { return Some((Spot::Side(p.id, side), side.part(body, 0.5))) }
        Some((Spot::Tab(p.id, p.panes.len()), body))
    }

    // --- for the next time

    pub fn plan(&self, kept: &impl Fn(Pane) -> Option<Kept>) -> Plan {
        fn read(node: &Node, kept: &impl Fn(Pane) -> Option<Kept>) -> Plan {
            match node {
                Node::One(p) => Plan::Place(p.panes.iter().filter_map(|&one| kept(one)).collect(), p.at),
                Node::Split { down, parts, .. } => Plan::Split(*down, parts.iter().map(|(part, n)| (*part, read(n, kept))).collect()),
            }
        }
        read(&self.root, kept)
    }
    // it comes from a file, and anything can be in a file
    pub fn open(plan: &Plan, make: &mut impl FnMut(&Kept) -> Option<Pane>) -> Self {
        fn read(plan: &Plan, make: &mut impl FnMut(&Kept) -> Option<Pane>, seen: &mut Vec<Pane>, number: &mut u64) -> Node {
            *number += 1;
            let id = *number;
            match plan {
                Plan::Place(list, at) => {
                    let mut panes = Vec::new();
                    for one in list { if seen.len() < MOST && let Some(pane) = make(one) && !seen.contains(&pane) { seen.push(pane); panes.push(pane); } }
                    let at = (*at).min(panes.len().saturating_sub(1));
                    Node::One(Place { at, ..Place::new(id, panes) })
                }
                Plan::Split(down, parts) => Node::Split { id, down: *down, parts: parts.iter().map(|(part, p)| (if part.is_finite() { part.clamp(0.02, 1.0) } else { 0.5 }, read(p, make, seen, number))).collect() },
            }
        }
        let (mut seen, mut number) = (Vec::new(), 0);
        let root = read(plan, make, &mut seen, &mut number);
        let mut it = Self { root, alone: None, focus: 0, front: None, edges: Vec::new(), area: Rect::default(), bars: 0.0, was: (0.0, 0.0), over: 1.0, number };
        it.mend();
        it.jump();
        it
    }

    // what can never be. Only the checks ask this
    #[cfg(any(test, feature = "check"))]
    pub fn wrong(&self) -> Option<String> {
        let all = self.places();
        let panes: Vec<Pane> = all.iter().flat_map(|p| p.panes.iter().copied()).collect();
        if panes.iter().filter(|p| **p == Pane::Graph).count() != 1 { return Some(format!("not one graph: {panes:?}")) }
        if panes.iter().enumerate().any(|(n, p)| panes[..n].contains(p)) { return Some(format!("twice the same tab: {panes:?}")) }
        if all.iter().any(|p| p.panes.is_empty() || p.at >= p.panes.len()) { return Some("a place without a tab".into()) }
        if !self.root.has(self.focus) || self.alone.is_some_and(|a| !self.root.has(a)) { return Some("it means a place that's gone".into()) }
        if self.front.is_some() { return None }
        // together they fill all of it, and none is on top of another
        let area: f64 = all.iter().map(|p| p.goal.w * p.goal.h).sum();
        if (area - self.area.w * self.area.h).abs() > 1.0 + area * 1e-6 { return Some(format!("they fill {area}, not {:?}", self.area)) }
        for (n, a) in all.iter().enumerate() { for b in &all[n + 1..] { let both = a.goal.both(&b.goal); if both.w > 0.01 && both.h > 0.01 { return Some(format!("{:?} is on top of {:?}", a.goal, b.goal)) } } }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Rect = Rect { x: 100.0, y: 40.0, w: 1200.0, h: 800.0 };
    fn fine(dock: &mut Dock) { dock.lay(ALL, false); assert_eq!(dock.wrong(), None); dock.jump(); }

    #[test]
    fn a_tab_goes_where_you_drop_it() {
        let mut dock = Dock::default();
        fine(&mut dock);
        let graph = dock.graph().id;
        assert!(!dock.many() && dock.body(dock.graph().frame) == ALL);
        // in front of the graph, and the graph is still behind it
        dock.put(Pane::File(1), Spot::Tab(graph, 9), 0.5);
        fine(&mut dock);
        assert!(dock.sees(Pane::File(1)) && !dock.sees(Pane::Graph) && dock.home(Pane::Graph).is_some());
        // hold it at the left of what you see: a new place there
        let (spot, room) = dock.spot(Pane::File(1), 130.0, 400.0).unwrap();
        assert_eq!((spot, room.w), (Spot::Side(graph, Side::Left), 600.0));
        dock.put(Pane::File(1), spot, 0.5);
        fine(&mut dock);
        assert!(dock.sees(Pane::File(1)) && dock.sees(Pane::Graph) && dock.home(Pane::File(1)).unwrap().goal.x == 100.0);
        // below that one, then all the way on the right
        let left = dock.home(Pane::File(1)).unwrap().id;
        dock.put(Pane::File(2), Spot::Side(left, Side::Down), 0.5);
        dock.put(Pane::File(3), Spot::Edge(Side::Right), 0.25);
        fine(&mut dock);
        assert_eq!(dock.places().len(), 4);
        assert_eq!(dock.home(Pane::File(3)).unwrap().goal, rect(1000.0, 40.0, 300.0, 800.0));
        // the graph itself can go somewhere else too. Its old place is gone, and the others fill that
        dock.put(Pane::Graph, Spot::Tab(left, 0), 0.5);
        fine(&mut dock);
        assert_eq!(dock.home(Pane::Graph).unwrap().panes, [Pane::Graph, Pane::File(1)]);
        // next to itself is nowhere
        let right = dock.home(Pane::File(3)).unwrap().id;
        dock.put(Pane::File(3), Spot::Side(right, Side::Up), 0.5);
        dock.close(Pane::Graph);
        fine(&mut dock);
        assert!(dock.home(Pane::File(3)).unwrap().id == right && dock.sees(Pane::Graph));
        for n in 1..=3 { dock.close(Pane::File(n)); }
        fine(&mut dock);
        assert!(!dock.many() && dock.body(dock.graph().frame) == ALL);
    }

    #[test]
    fn tabs_keep_their_order() {
        let mut dock = Dock::default();
        let home = dock.graph().id;
        for n in 1..=3 { dock.put(Pane::File(n), Spot::Tab(home, n as usize), 0.5); }
        let list = |dock: &Dock| dock.graph().panes.clone();
        dock.put(Pane::File(1), Spot::Tab(home, 4), 0.5);
        assert_eq!(list(&dock), [Pane::Graph, Pane::File(2), Pane::File(3), Pane::File(1)]);
        dock.put(Pane::File(1), Spot::Tab(home, 0), 0.5);
        assert_eq!(list(&dock), [Pane::File(1), Pane::Graph, Pane::File(2), Pane::File(3)]);
        // closing one brings back the one you saw before it
        dock.show(Pane::Graph);
        dock.show(Pane::File(3));
        dock.close(Pane::File(3));
        assert!(dock.sees(Pane::Graph));
        assert!(dock.step(true) && dock.sees(Pane::File(2)) && dock.step(true) && dock.sees(Pane::File(1)));
    }

    #[test]
    fn edges_big_ones_and_small_windows() {
        let mut dock = Dock::default();
        let graph = dock.graph().id;
        dock.put(Pane::File(1), Spot::Side(graph, Side::Right), 0.5);
        dock.put(Pane::File(2), Spot::Side(graph, Side::Right), 0.5);
        fine(&mut dock);
        let edge = dock.edges[0];
        dock.drag(edge.split, edge.number, 300.0);
        fine(&mut dock);
        assert_eq!(dock.graph().goal.w, 200.0);
        dock.drag(edge.split, edge.number, -900.0);
        assert_eq!(dock.graph().goal.w, LEAST);
        // one as big as everything, and back
        let big = dock.home(Pane::File(2)).unwrap().id;
        dock.grow(big);
        dock.lay(ALL, false);
        dock.jump();
        assert!(dock.shown().len() == 1 && dock.sees(Pane::File(2)) && !dock.sees(Pane::Graph) && dock.place(big).unwrap().frame == ALL);
        dock.show(Pane::Graph);
        fine(&mut dock);
        assert!(dock.sees(Pane::Graph) && dock.shown().len() == 3);
        // no room for more than the graph
        dock.lay(ALL, true);
        dock.jump();
        assert!(dock.sees(Pane::Graph) && !dock.sees(Pane::File(1)));
        for size in [0.0, 1.0, 50.0] { dock.lay(rect(0.0, 0.0, size, size), false); assert_eq!(dock.wrong(), None); }
    }

    #[test]
    fn it_comes_back_the_way_it_was() {
        let mut dock = Dock::default();
        let graph = dock.graph().id;
        dock.put(Pane::File(1), Spot::Side(graph, Side::Left), 0.3);
        dock.put(Pane::File(2), Spot::Tab(graph, 1), 0.5);
        dock.put(Pane::Blocks, Spot::Edge(Side::Down), 0.4);
        let kept = |p: Pane| Some(match p { Pane::Graph => Kept::Graph, Pane::Blocks => Kept::Blocks, Pane::File(n) => Kept::File(format!("{n}.rs"), n as usize) });
        let make = |k: &Kept| Some(match k { Kept::Graph => Pane::Graph, Kept::Blocks => Pane::Blocks, Kept::File(_, n) => Pane::File(*n as u64) });
        let text = serde_json::to_string(&dock.plan(&kept)).unwrap();
        let mut again = Dock::open(&serde_json::from_str(&text).unwrap(), &mut { make });
        assert_eq!(again.plan(&kept), dock.plan(&kept));
        fine(&mut again);
        // anything can be in a file: two graphs, nothing at all, a split of nothing, numbers that aren't
        for text in [r#"{"Place":[[],7]}"#, r#"{"Split":[true,[]]}"#, r#"{"Place":[["Graph","Graph",{"File":["a",1]},{"File":["a",1]}],9]}"#, r#"{"Split":[false,[[-5.0,{"Place":[["Blocks"],0]}],[1e300,{"Split":[false,[[0.0,{"Place":[[],0]}],[0.0,{"Place":[["Graph"],3]}]]]}]]]}"#] {
            fine(&mut Dock::open(&serde_json::from_str(text).unwrap(), &mut { make }));
        }
    }

    // someone who drags tabs anywhere
    #[test]
    fn nothing_gets_lost() {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move |most: usize| { state ^= state << 13; state ^= state >> 7; state ^= state << 17; (state >> 20) as usize % most };
        for _ in 0..60 {
            let mut dock = Dock::default();
            fine(&mut dock);
            for step in 0..120 {
                let pane = [Pane::Graph, Pane::Blocks, Pane::File(1), Pane::File(2), Pane::File(3), Pane::File(4)][next(6)];
                let had = dock.places().iter().map(|p| p.panes.len()).sum::<usize>() + usize::from(dock.home(pane).is_none());
                match next(9) {
                    0 => dock.close(pane),
                    1 => dock.show(pane),
                    2 => { let id = dock.focus; dock.grow(id); }
                    3 => { dock.step(next(2) == 0); }
                    4 if !dock.edges.is_empty() => { let e = dock.edges[next(dock.edges.len())]; dock.drag(e.split, e.number, next(1400) as f64); }
                    5 => { dock.glide(16.0); }
                    _ => if let Some((spot, _)) = dock.spot(pane, 100.0 + next(1200) as f64, 40.0 + next(800) as f64) {
                        dock.put(pane, spot, 0.5);
                        assert_eq!(dock.places().iter().map(|p| p.panes.len()).sum::<usize>(), had, "step {step}: {pane:?} to {spot:?}");
                        dock.lay(ALL, false);
                        assert!(dock.sees(pane), "step {step}: {pane:?} to {spot:?}");
                    }
                }
                dock.lay(ALL, false);
                assert_eq!(dock.wrong(), None, "step {step}");
            }
        }
    }
}
