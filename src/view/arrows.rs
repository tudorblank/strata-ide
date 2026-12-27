use super::*;

// the arrows: which ones you see, how clear they are, and what they say at the edge

// where an arrow starts or ends: a box, or a line of a tile
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum End { Box(Id), Line(Id, usize) }

#[derive(Clone, Copy)]
pub struct Line { pub from: End, pub to: End, pub out: bool, pub step: usize, pub dash: bool }

// `on`: what it's drawn on, and it goes behind everything in there
pub(super) struct Drawn { points: [Point; 4], from: End, to: End, on: On, faint: bool }
#[derive(Clone, Copy, PartialEq, PartialOrd)]
pub(super) enum On { Ground, Folder, All }

// Of the lines you can see, the first ones are clear, and then it's less and less. A map with all of them says nothing
const CLEAR: f64 = 7.0;
const FAINT: f64 = 16.0;
const LEAST: f64 = 0.0; // and then nothing at all, until you point at one of its ends
fn share(place: f64) -> f64 { (1.0 - (place - CLEAR) / (FAINT - CLEAR)).clamp(LEAST, 1.0) }

// Lines (from, to, how often) in the order you should notice them: what's used most first, and then the short ones, because
// a long line crosses more
pub(super) fn ranked(plan: &Plan, lines: impl Iterator<Item = (usize, Id, Id, usize)>) -> Vec<Ranked> {
    let middle = |id: Id| { let b = &plan.boxes[id]; (b.x + b.w / 2.0, b.y + b.h / 2.0) };
    let mut list: Vec<_> = lines.map(|(number, from, to, times)| { let (a, b) = (middle(from), middle(to)); (Ranked { number, from, to }, times, (a.0 - b.0).hypot(a.1 - b.1)) }).collect();
    list.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.total_cmp(&b.2)));
    list.into_iter().map(|it| it.0).collect()
}
#[derive(Clone, Copy)]
pub(super) struct Ranked { number: usize, from: Id, to: Id }
// how much of it you see, and is it a line of what you point at
struct Shown { line: Ranked, share: f64, mine: bool }

// a name at the edge, for an arrow that leaves the screen. No box: "12 more"
pub(super) struct Chip { pub to: Option<Id>, text: String, pub out: bool, away: bool, kind: Option<Kind>, at: f64, pub place: Rect, lines: Vec<(End, Line)> }

// From which zoom most of its files are open. That's very different for each project, and for a small folder that's drawn bigger
pub(super) fn level(plan: &Plan, folder: Id) -> f64 {
    let (mut files, mut todo) = (Vec::new(), vec![folder]);
    while let Some(id) = todo.pop() {
        let b = &plan.boxes[id];
        if b.what == What::File { files.extend(b.opens); }
        todo.extend(&b.children);
    }
    files.retain(|n: &f64| n.is_finite());
    files.sort_by(f64::total_cmp);
    files.get(files.len() / 2).copied().unwrap_or(0.0)
}

// how far a point is from the line between two others
fn beside_line(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy).max(1e-9)).clamp(0.0, 1.0);
    (a.0 + dx * t - p.0).hypot(a.1 + dy * t - p.1)
}

impl View {
    // the arrow under the mouse, closest first
    pub(super) fn arrow_at(&self, x: f64, y: f64, on: On) -> Option<(End, End)> {
        let (mut best, mut near) = (None, 7.0);
        for d in self.drawn.iter().filter(|d| d.on >= on && !d.faint) { // you can't see the others here
            let [p, a, b, q] = d.points;
            // too far away for sure
            let (left, right) = (p.0.min(a.0).min(b.0).min(q.0), p.0.max(a.0).max(b.0).max(q.0));
            let (top, bottom) = (p.1.min(a.1).min(b.1).min(q.1), p.1.max(a.1).max(b.1).max(q.1));
            if x < left - near || x > right + near || y < top - near || y > bottom + near { continue }
            let mut last = p;
            for i in 1..=64 {
                let at = on_curve(p, a, b, q, f64::from(i) / 64.0);
                let far = beside_line((x, y), last, at);
                if far < near { near = far; best = Some((d.from, d.to)); }
                last = at;
            }
        }
        best
    }

    // An arrow that leaves the screen: the name of what's there, at the edge. Click it to go there.
    // Several from one file are one name
    fn leaving(&mut self, p: &mut Painter) -> Vec<Line> {
        let plan = self.plan.clone();
        let (w, h) = (self.w, self.h - self.below);
        let off = |r: Rect| r.x > w - 6.0 || r.y > h - 6.0 || r.right() < 6.0 || r.bottom() < 6.0;
        struct Far { owner: Id, near: End, line: Line }
        let mut groups: IndexMap<(Id, bool), (bool, Vec<Far>)> = IndexMap::new();
        let mut stays = Vec::new();
        for &line in &self.lines {
            let (a, b) = (self.visible(line.from), self.visible(line.to));
            let (gone, here) = (off(self.rect_of(a)), off(self.rect_of(b)));
            if gone == here { if !gone { stays.push(line); } continue } // both far away: nothing to see
            let (far, near) = if gone { (line.from, b) } else { (line.to, a) };
            let owner = match far { End::Line(tile, _) => tile, End::Box(id) if plan.is_member(id) => plan.boxes[id].parent.unwrap_or(id), End::Box(id) => id };
            groups.entry((plan.file_of(owner), line.out)).or_insert((gone, Vec::new())).1.push(Far { owner, near, line });
        }
        let mut sides: [Vec<Chip>; 4] = Default::default(); // left, right, top, bottom
        let many_groups = groups.len();
        for ((file, out), (away, list)) in groups {
            let owners: HashSet<Id> = list.iter().map(|l| l.owner).collect();
            let (list, many) = if owners.len() <= 1 || many_groups + list.len() <= 7 { (list, None) } else { (list.into_iter().take(1).map(|l| Far { owner: file, ..l }).collect(), Some(owners.len())) };
            for Far { owner, near, line } in list {
                let (n, o) = (self.port(near), self.rect(owner));
                let (cx, cy) = ((n.x + n.w / 2.0).max(0.0).min(w), (n.y + n.h / 2.0).max(0.0).min(h));
                let (dx, dy) = (o.x + o.w / 2.0 - cx, o.y + o.h / 2.0 - cy);
                let until = |d: f64, at: f64, end: f64| if d > 0.0 { (end - at) / d } else if d < 0.0 { -at / d } else { f64::INFINITY };
                let (tx, ty) = (until(dx, cx, w), until(dy, cy, h));
                let flat = tx >= ty;
                let side = &mut sides[if !flat { usize::from(dx > 0.0) } else { 2 + usize::from(dy > 0.0) }];
                if let Some(old) = side.iter_mut().find(|c| c.to == Some(owner) && c.out == line.out) { old.lines.push((near, line)); continue }
                let b = &plan.boxes[owner];
                let text = match many { Some(many) => format!("{}  {many}", b.name), None if b.what == What::Tile => self.world.map.full(b.tile), None => b.name.clone() };
                let at = if flat { cx + if ty.is_finite() { dx * ty } else { 0.0 } } else { cy + dy * tx };
                side.push(Chip { to: Some(owner), text, out, away, kind: (b.what == What::Tile).then(|| self.world.map.tiles[b.tile].kind), at, place: Rect::default(), lines: vec![(near, line)] });
            }
        }
        let writing = self.carets.as_ref().and_then(|c| plan.tiles[c.tile]).map(|id| self.rect(id));
        for (side, mut list) in sides.into_iter().enumerate() {
            let flat = side >= 2;
            let most = if flat { 5 } else { 8 };
            list.sort_by_key(|c| std::cmp::Reverse(c.lines.len()));
            if list.len() > most {
                let more = list.split_off(most - 1);
                list.push(Chip { to: None, text: format!("{} more", more.len()), out: more[0].out, away: more[0].away, kind: None, at: more[0].at, place: Rect::default(), lines: Vec::new() });
            }
            list.sort_by(|a, b| a.at.total_cmp(&b.at));
            for chip in &mut list { chip.place = rect(0.0, 0.0, (p.wide(Font::CodeMedium, 11.5, &chip.text) + 18.0).min(230.0), 21.0); }
            // next to each other, as close as they can be to where the arrow would leave
            let long = |c: &Chip| if flat { c.place.w } else { c.place.h } + 5.0;
            let mut from: f64 = 8.0;
            let mut starts: Vec<f64> = list.iter().map(|c| { let start = from.max(c.at - long(c) / 2.0); from = start + long(c); start }).collect();
            let mut to = if flat { w } else { h } - 8.0;
            for (start, chip) in starts.iter_mut().zip(&list).rev() { *start = start.min(to - long(chip)).max(8.0); to = *start; }
            for (mut chip, start) in list.into_iter().zip(starts) {
                (chip.place.x, chip.place.y) = match side { 0 => (8.0, start), 1 => (w - chip.place.w - 8.0, start), 2 => (start, 8.0), _ => (start, h - chip.place.h - 8.0) };
                // not over what you're writing
                if !writing.is_some_and(|r| { let both = r.both(&chip.place); both.w > 0.0 && both.h > 0.0 }) { self.chips.push(chip); }
            }
        }
        stays
    }

    pub(super) fn draw_chips(&self, p: &mut Painter) {
        for chip in &self.chips {
            let (r, over) = (chip.place, self.hover.chip == Some((chip.to, chip.out)));
            p.fill(r, 6.0, color(if over { 0x2B2B2B } else { 0x191919 }));
            p.border(r, 6.0, if over { 1.75 } else { 1.0 }, if chip.out { OUT } else { IN });
            p.squeezed(r.x + 9.0, r.y + r.h / 2.0 + 0.5, Side::Left, Font::CodeMedium, 11.5, r.w - 16.0, chip.kind.map_or(color(0xDBDBDB), |k| COLORS[kind_color(k)]), &chip.text);
        }
    }

    // a box too small for its name, or a folder with no room for what it's for: you see it when you point at it
    pub(super) fn name_hovered(&self, p: &mut Painter) {
        let Some(id) = self.hover.at else { return };
        let b = &self.plan.boxes[id];
        if b.what == What::Member || self.openness(id) > 0.5 { return }
        let r = self.rect(id);
        let put = |wide: f64| (r.x + r.w / 2.0 - wide / 2.0).min(self.w - wide - 4.0).max(4.0);
        if b.what == What::Folder {
            if b.note.is_empty() || self.told.contains(&id) { return }
            let lines = wrap(p, &b.note, Font::Ui, 12.5, 300.0, " ");
            let wide = lines.iter().map(|l| p.wide(Font::Ui, 12.5, l)).fold(0.0, f64::max) + 20.0;
            let high = lines.len() as f64 * 17.0 + 12.0;
            let (left, top) = (put(wide), if r.bottom() + high + 10.0 < self.h { r.bottom() + 6.0 } else { r.y - high - 6.0 });
            p.fill(rect(left, top, wide, high), 7.0, color(0x2B2B2B));
            for (i, line) in lines.iter().enumerate() { p.text(left + 10.0, top + 15.0 + i as f64 * 17.0, Font::Ui, 12.5, color(0xDBDBDB), line); }
            return;
        }
        let name = if b.what == What::Tile { self.world.map.full(b.tile) } else { b.name.clone() };
        if r.w > letters(&name) as f64 * 8.5 + 20.0 && r.h > 22.0 { return }
        let font = if b.what == What::File { Font::UiBold } else { Font::CodeBold };
        let wide = p.wide(font, 12.5, &name) + 16.0;
        let (left, top) = (put(wide), if r.y > 30.0 { r.y - 27.0 } else { r.bottom() + 5.0 });
        p.fill(rect(left, top, wide, 22.0), 6.0, color(0x2B2B2B));
        let ink = match b.what { What::Tile => COLORS[kind_color(self.world.map.tiles[b.tile].kind)], What::File => WHITE, _ => COLORS[crate::map::code::TYPE] };
        p.text(left + 8.0, top + 11.5, font, 12.5, ink, &name);
    }

    pub(super) fn draw_arrows(&mut self, p: &mut Painter) {
        let plan = self.plan.clone();
        if !self.lines.is_empty() {
            let many = self.quiet && self.lines.len() > 14;
            let bad = self.about.map(|n| crate::view::marks::ink(self.problems[n].problem.level));
            let ink = |out: bool| bad.unwrap_or(if out { OUT } else { IN });
            let mut lines = if self.quiet { self.lines.clone() } else { self.leaving(p) };
            let mut leave = Vec::new();
            for chip in &self.chips {
                for &(near, line) in &chip.lines {
                    // it starts at the part you can see
                    let part = self.port(near).both(&rect(0.0, 0.0, self.w, self.h));
                    leave.push((line, if chip.away { (chip.place, part) } else { (part, chip.place) }, chip.out, self.precise(near)));
                }
            }
            for (line, (a, b), out, level) in leave { self.arrow(p, (line.from, line.to), a, b, if out { OUT } else { IN }.part(0.8), 1.5, level, line.dash); }
            // solid ones first: if one of several changes something, that's what you see
            lines.sort_by_key(|l| l.dash);
            let mut seen = HashSet::new();
            for line in lines {
                let (a, b) = (self.visible(line.from), self.visible(line.to));
                let spot = |end: End| match end { End::Box(id) => (plan.boxes[id].x.to_bits(), plan.boxes[id].y.to_bits()), End::Line(tile, line) => (plan.boxes[tile].x.to_bits(), plan.y_of(tile, line as f64).to_bits()) };
                if a == b || !seen.insert((spot(a), spot(b))) { continue }
                let (much, thick) = if many { (0.2, 1.25) } else { ((0.95 - line.step as f64 * 0.12).max(0.5), 1.75) };
                self.arrow(p, (a, b), self.port(a), self.port(b), ink(line.out).part(much), thick, self.precise(a) || self.precise(b), line.dash);
            }
            for line in self.trail.clone() {
                let (a, b) = (self.visible(line.from), self.visible(line.to));
                if a != b { self.arrow(p, (a, b), self.port(a), self.port(b), if line.out { OUT } else { IN }, 2.25, false, false); }
            }
        }
    }

    // How far you are into the folder in the middle of the screen says which arrows you see: those between folders are there while
    // folders are closed, and those between files until you can see what's in the files
    pub(super) fn fade_links(&mut self, now: f64) -> bool {
        let far = |f: Id| { let b = &self.plan.boxes[f]; (b.x - self.camera.x).max(self.camera.x - b.x - b.w).max(0.0).hypot((b.y - self.camera.y).max(self.camera.y - b.y - b.h).max(0.0)) };
        let Some(files) = self.plan.folders.iter().zip(&self.levels).min_by(|a, b| far(*a.0).total_cmp(&far(*b.0))).map(|f| *f.1) else { return false };
        let files = files.max(self.fit * 2.5);
        let between = |low: f64, high: f64| ((self.camera.zoom / low).ln() / (high / low).ln()).clamp(0.0, 1.0);
        let goal = (1.0 - between(self.fit * 1.1, self.fit * 1.5), 1.0 - between(files * 1.3, files * 2.2));
        let step = ((now - self.last) / (FADE * 2.0)).clamp(0.0, 1.0);
        let to = |from: f64, goal: f64| from + (goal - from).clamp(-step, step);
        // the first time it's there at once
        let next = self.links.map_or(goal, |l| (to(l.0, goal.0), to(l.1, goal.1)));
        self.links = Some(next);
        next != goal
    }

    // Which folders use each other. Only while they're closed: inside one, a line to somewhere else is only in the way
    pub(super) fn folder_arrows(&mut self, p: &mut Painter, part: f64) {
        let plan = self.plan.clone();
        let alpha = self.links.map_or(1.0, |l| l.0) * part;
        if alpha <= 0.01 { return }
        let folder = |id: Option<Id>| id.filter(|&i| plan.boxes[i].what == What::Folder);
        // you picked some by hand: then only the arrows between those matter, see light_picked
        let about = if self.quiet || !self.picked.is_empty() { None } else { folder(self.selected).or(folder(self.hover.at).filter(|_| self.hover.arrow.is_none())) };
        for Shown { line: Ranked { number, from: a, to: b }, share, mine } in self.shares(&self.ranks, about) {
            let arrow = &plan.arrows[number];
            if self.pairs.as_ref().is_some_and(|pairs| !pairs.contains(&number)) { continue }
            let wrong = self.world.map.broken.iter().any(|r| r.from == arrow.from && r.to == arrow.to);
            let ink = if wrong { GONE } else if !mine { GREY } else if Some(a) == about { OUT } else { IN };
            let much = if mine || wrong || self.pairs.is_some() { share.max(0.6) } else { share * if about.is_some() { 0.12 } else { 0.5 } };
            if much < 0.02 { continue }
            self.arrow(p, (End::Box(a), End::Box(b)), self.rect(a), self.rect(b), ink.part(alpha * much), (0.8 + (arrow.times as f64).log2() * 0.35).min(3.0), false, false);
        }
    }

    // Which lines matter most now. One between two things you see takes a whole place, one that leaves the screen half of one, and
    // one that only passes by none: that one is in the way. The lines of what you point at have places of their own.
    // The last ones go over the others
    fn shares(&self, lines: &[Ranked], about: Option<Id>) -> Vec<Shown> {
        let seen = |id: Id| {
            let r = self.rect(id);
            let part = |from: f64, to: f64, room: f64| (to.min(room) - from.max(0.0)) / (to - from).min(room).max(1.0);
            (part(r.x, r.right(), self.w).min(part(r.y, r.bottom(), self.h)) * 5.0).clamp(0.0, 1.0)
        };
        let mut places = [0.0, 0.0];
        let mut list: Vec<Shown> = lines.iter().map(|&line| {
            let mine = about.is_some_and(|id| id == line.from || id == line.to);
            let here = (seen(line.from) + seen(line.to)) / 2.0;
            let place = &mut places[usize::from(mine)];
            let share = share(*place) * if mine { 1.0 } else { 0.08 + 0.92 * here };
            *place += here;
            Shown { line, share, mine }
        }).collect();
        list.reverse();
        list.sort_by_key(|l| l.mine);
        list
    }

    // inside an open folder: which files use each other
    pub(super) fn file_arrows(&mut self, p: &mut Painter, folder: Id, open: f64) {
        let open = open * self.links.map_or(1.0, |l| l.1);
        if self.pairs.is_some() || open <= 0.01 { return }
        let plan = self.plan.clone();
        let file = |id: Option<Id>| id.map(|i| plan.file_of(i)).filter(|&f| plan.boxes[f].what == What::File);
        let about = self.selected.filter(|&s| plan.boxes[s].what == What::File).or(file(self.hover.at).filter(|_| self.hover.arrow.is_none())).filter(|&f| plan.boxes[f].parent == Some(folder));
        let list = self.inside.get(&folder).map_or(Vec::new(), |lines| self.shares(lines, about));
        for Shown { line: Ranked { number, from, to }, share, mine } in list {
            let ink = if !mine { GREY } else if Some(from) == about { OUT } else { IN };
            let much = if mine { share.max(0.5) } else { share * if about.is_some() { 0.12 } else { 0.5 } };
            if much < 0.02 { continue }
            self.arrow(p, (End::Box(from), End::Box(to)), self.rect(from), self.rect(to), ink.part(open * much), (0.8 + (plan.inside[number].2 as f64).log2() * 0.35).min(3.0), false, false);
        }
    }

    // a line of code or a member: arrows touch the edge of its tile, at that height
    fn port(&self, end: End) -> Rect {
        let r = self.rect_of(end);
        if !self.precise(end) { return r }
        let tile = match end { End::Line(tile, _) => tile, End::Box(id) => self.plan.boxes[id].parent.unwrap_or(id) };
        let up = self.rect(tile);
        rect(up.x, r.y, up.w, r.h.min(LINE * self.scale(tile)))
    }

    // leaves and arrives at the sides that face each other. `level`: only left or right, at half height
    #[allow(clippy::too_many_arguments)]
    fn arrow(&mut self, p: &mut Painter, it: (End, End), a: Rect, b: Rect, mut ink: Color, mut thick: f64, level: bool, dash: bool) {
        let (dx, dy) = (b.x + b.w / 2.0 - a.x - a.w / 2.0, b.y + b.h / 2.0 - a.y - a.h / 2.0);
        let (gap_x, gap_y) = ((b.x - a.right()).max(a.x - b.right()), (b.y - a.bottom()).max(a.y - b.bottom()));
        let slide = |from: f64, size: f64, toward: f64| toward.max(from + size * 0.12).min(from + size * 0.88);
        let bend = |far: f64| (far * 0.45).max(18.0).min(far * 0.6);
        let points = if level && gap_x <= 24.0 { // above each other: around the right side
            let (from, to) = ((a.right(), a.y + a.h / 2.0), (b.right() + 2.0, b.y + b.h / 2.0));
            let out = from.0.max(to.0) + (26.0 + (to.1 - from.1).abs() * 0.22).min(130.0);
            [from, (out, from.1), (out, to.1), to]
        } else if level || gap_y < gap_x {
            let right = if dx >= 0.0 { 1.0 } else { -1.0 };
            let (from_y, to_y) = if level { (a.y + a.h / 2.0, b.y + b.h / 2.0) } else { (slide(a.y, a.h, a.y + a.h / 2.0 + dy * 0.3), slide(b.y, b.h, b.y + b.h / 2.0 - dy * 0.3)) };
            let from = (if right > 0.0 { a.right() } else { a.x }, from_y);
            let to = (if right > 0.0 { b.x } else { b.right() } - right * 2.0, to_y);
            let bend = bend((to.0 - from.0).abs()) * right;
            [from, (from.0 + bend, from.1), (to.0 - bend, to.1), to]
        } else {
            let down = if dy >= 0.0 { 1.0 } else { -1.0 };
            let from = (slide(a.x, a.w, a.x + a.w / 2.0 + dx * 0.3), if down > 0.0 { a.bottom() } else { a.y });
            let to = (slide(b.x, b.w, b.x + b.w / 2.0 - dx * 0.3), if down > 0.0 { b.y } else { b.bottom() } - down * 2.0);
            let bend = bend((to.1 - from.1).abs()) * down;
            [from, (from.0, from.1 + bend), (to.0, to.1 - bend), to]
        };
        if Some(it) == self.chosen_arrow { ink = WHITE; thick += 1.0; } else if Some(it) == self.hover.arrow { ink = Color(ink.0, 1.0); thick += 0.8; }
        let [from, c1, c2, to] = points;
        self.drawn.push(Drawn { points, from: it.0, to: it.1, on: self.on, faint: ink.1 < 0.06 });
        // nothing of it on screen
        let all = |f: fn(f64, f64) -> f64, n: fn(&Point) -> f64| points.iter().map(n).reduce(f).unwrap_or(0.0);
        if all(f64::max, |p| p.0) < -9.0 || all(f64::min, |p| p.0) > self.w + 9.0 || all(f64::max, |p| p.1) < -9.0 || all(f64::min, |p| p.1) > self.h + 9.0 { return }
        let (head, angle) = (5.0 + thick * 1.6, (to.1 - c2.1).atan2(to.0 - c2.0));
        let base = (to.0 - angle.cos() * head, to.1 - angle.sin() * head);
        p.path(&curve(from, c1, c2, base), thick, ink, dash.then_some((6.0, 5.0)));
        p.tip(to, angle, head * 1.1, ink);
    }

    // which arrow on screen goes from this one to that one
    pub fn drawn_between(&self, fits: impl Fn(End, End) -> bool) -> Option<(End, End)> { self.drawn.iter().find(|d| fits(d.from, d.to)).map(|d| (d.from, d.to)) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_first_lines_are_clear() {
        assert!((super::share(0.0), super::share(super::CLEAR), super::share(500.0)) == (1.0, 1.0, super::LEAST));
        assert!((1..60).all(|n| super::share(f64::from(n)) <= super::share(f64::from(n - 1))));
    }
}
