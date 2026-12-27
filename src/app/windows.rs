use super::*;
use crate::dock::Kept;

// The Graph View, the File Views and the Block View: which ones are open, where they are, and what goes on in them.
// Where they can go is up to dock/, and how they look is up to side/

const BOTH: f64 = 1560.0; // a window this wide has room for a question on the left, and for all of your places. Smaller, and you only see the one with the graph
const SMALL: f64 = 160.0; // pixels. A file smaller than that isn't much to look at
const TWICE: f64 = 400.0; // milliseconds between two clicks that belong together
const HINT: f64 = 45.0; // about a third of the time it takes to show where a tab would go

// how it was the last time
pub(super) fn from_last_time(yours: &Yours) -> (Dock, Files) {
    let (mut files, some) = (Files::default(), !yours.pins().is_empty());
    let mut dock = match yours.windows() {
        Some(plan) => Dock::open(plan, &mut |kept| match kept { Kept::Graph => Some(Pane::Graph), Kept::Blocks => some.then_some(Pane::Blocks), Kept::File(path, top) => Some(Pane::File(files.again(path, *top))) }),
        None => Dock::default(),
    };
    if some && yours.windows().is_none() { let graph = dock.graph().id; dock.put(Pane::Blocks, Spot::Side(graph, Side::Right), BLOCKS); }
    files.rest(&dock);
    (dock, files)
}
const BLOCKS: f64 = 0.36; // how much of the room of the graph the Block View gets

impl App {
    // --- where they are

    // the strip on the left, and the side bar
    pub(super) fn sides(&self) -> (f64, f64) {
        let w = self.w;
        let panel = PANEL_WIDE.min(w * 0.45);
        let strip = if !self.strip.open { 0.0 } else if self.dock.many() && w > BOTH { 520.0f64.min(w * 0.3) } else { 620.0f64.min(w * 0.46).min(w - panel - 60.0).max(0.0) };
        (strip, panel)
    }
    // everything between those two
    pub(super) fn area(&self) -> Rect { let (strip, panel) = self.sides(); rect(strip, HEADER, (self.w - strip - panel).max(0.0), (self.h - HEADER).max(0.0)) }
    fn narrow(&self) -> bool { !self.ready || self.strip.open && self.w <= BOTH }
    pub fn map_frame(&self) -> Rect { if self.ready { self.dock.body(self.dock.graph().frame) } else { self.area() } }
    pub(super) fn sees_graph(&self) -> bool { self.ready && self.dock.sees(Pane::Graph) }

    // The window or the strip changed? Then they're there at once. You moved something? Then it glides
    pub(super) fn lay(&mut self) { let (area, narrow) = (self.area(), self.narrow()); if self.dock.lay(area, narrow) { self.dock.jump(); } }

    // everything goes one step further, and the map gets the room that's left. true: not there yet
    pub(super) fn step_windows(&mut self) -> bool {
        // after a while without a picture it doesn't jump to the end
        let past = (self.now - self.stepped).clamp(0.0, 40.0);
        self.stepped = self.now;
        self.lay();
        self.step_box();
        let (whole, was) = (self.sees_all() && !self.view.flies(), (self.view.w, self.view.h));
        let mut more = self.dock.glide(past);
        more |= self.files.step(past, &self.dock);
        self.fit();
        if whole && was != (self.view.w, self.view.h) { self.view.camera = self.view.aim(None); }
        // where that tab would go. It glides from one place to the next
        let spot = match (&self.down, self.mouse) { (Some(Down::Tab { pane, moved: true, .. }), Some((x, y))) => self.dock.spot(*pane, x, y), _ => None };
        more |= self.drag_further(past);
        self.look_in_file();
        self.hint = spot.map(|(_, to)| {
            let near = 1.0 - (-past / HINT).exp();
            let from = self.hint.filter(|h| h.w >= 8.0 && to.w >= 8.0).unwrap_or(to);
            let mut step = |a: f64, b: f64| if (b - a).abs() < 0.5 { b } else { more = true; a + (b - a) * near };
            rect(step(from.x, to.x), step(from.y, to.y), step(from.w, to.w), step(from.h, to.h))
        });
        more
    }

    // The room of the graph changes while something comes or goes, and where to fly depends on that. So this looks at it the way
    // it is when nothing moves anymore
    pub(super) fn settled<T>(&mut self, look: impl FnOnce(&View) -> T) -> T {
        self.lay();
        let (goal, camera, w, h) = (self.dock.goal(self.dock.graph()), self.view.camera, self.view.w, self.view.h);
        if self.ready { self.view.resize(goal.w, goal.h); }
        self.view.camera = camera;
        let seen = look(&self.view);
        self.view.resize(w, h);
        self.view.camera = camera;
        seen
    }
    // nobody sees the graph? Then it's just there
    pub(super) fn fly(&mut self, to: Camera) { self.view.fly(to, self.now); if !self.sees_graph() { self.view.land(); } }

    // --- opening and closing

    pub(super) fn show_graph(&mut self) { self.show(Pane::Graph); }
    pub(super) fn show(&mut self, pane: Pane) {
        if pane != Pane::Graph { self.written(); }
        self.leave_box();
        self.hide();
        self.dock.show(pane);
        if let Pane::File(id) = pane { self.files.using(id); }
        (self.in_text, self.wrote, self.touched) = (matches!(pane, Pane::File(_)), false, self.now);
        self.lay();
        self.keep_windows();
    }
    // a click on its tab
    pub(super) fn show_tab(&mut self, pane: Pane) {
        let twice = self.tapped_tab.take().is_some_and(|(when, was)| was == pane && self.now - when < TWICE);
        if twice { if let Some(id) = self.dock.home(pane).map(|p| p.id) { self.grow(id); } return }
        self.tapped_tab = Some((self.now, pane));
        self.show(pane);
    }
    pub(super) fn grow(&mut self, place: u64) { self.hide(); self.dock.grow(place); self.lay(); self.keep_windows(); }

    // which place gets the next file: the last one with files next to the graph, or else on top of the graph
    fn room(&self) -> u64 {
        let graph = self.dock.graph().id;
        if self.narrow() { return graph }
        let used = |p: &Room| p.panes.iter().filter_map(|pane| match pane { Pane::File(id) => Some(self.files.used(*id)), _ => None }).max();
        let now = self.dock.focused();
        if used(now).is_some() && (now.id != graph || !self.sees_graph()) { return now.id }
        self.dock.places().into_iter().filter(|p| p.id != graph).filter_map(|p| used(p).map(|u| (u, p.id))).max().map_or(graph, |p| p.1)
    }
    // This file, at this line. `more`: is it there already? Then only that one
    pub fn open_file(&mut self, path: &str, line: Option<usize>, more: bool) {
        self.written();
        self.leave_box();
        self.hide();
        (self.in_text, self.wrote, self.touched) = (true, false, self.now); // you can write right away
        if let Some(id) = self.files.find(path, &self.dock) {
            let pane = Pane::File(id);
            let line = line.map(|l| self.files.now(path, l));
            let there = self.dock.sees(pane) && line.is_none_or(|l| self.files.is_at(id, l));
            if let Some(line) = line { self.files.show(id, line); }
            if more && there && let Some(place) = self.dock.home(pane).map(|p| p.id) { if self.dock.alone != Some(place) { self.grow(place); } } else { self.show(pane); }
            return
        }
        let (to, flies) = (self.room(), self.sees_graph());
        let Some(id) = self.files.open(&self.view, path, line, flies) else { return self.say_opened() };
        let at = self.dock.place(to).map_or(0, |p| p.at + 1);
        self.dock.put(Pane::File(id), Spot::Tab(to, at), 0.5);
        self.lay();
        self.keep_windows();
    }
    // the file of this box, at the line it's about. `more`: is it there already? Then only that one
    pub(super) fn open_text(&mut self, id: Id, more: bool) {
        if !self.ready || id >= self.view.plan.boxes.len() { return }
        let (world, b) = (self.view.world.clone(), &self.view.plan.boxes[id]);
        let place = match (self.view.what(id), b.what) {
            (Some((tile, member)), _) => Some((tile, self.view.target.filter(|_| self.view.selected == Some(id)).unwrap_or_else(|| member.map_or(0, |m| world.map.tiles[tile].members[m].from.0)))),
            // the type itself, not one of its consts
            (None, What::Type | What::Block) => { let all = self.view.tiles_in(id); all.iter().find(|&&t| world.map.tiles[t].kind.is_type()).or(all.first()).map(|&t| (t, 0)) }
            _ => None,
        };
        let file = match place { Some((tile, _)) => world.map.tiles[tile].file, None if b.what == What::File => b.file, None => return };
        let line = place.map(|(tile, line)| (world.map.tiles[tile].line + line).saturating_sub(1));
        self.remember();
        self.open_file(&world.map.files[file].path, line, more);
    }
    // this line of code, wherever you are. Nothing to see of the graph, or you're in a file? Then you want to read it
    pub(super) fn read_at(&mut self, tile: usize, line: usize) {
        let map = self.view.world.map.clone();
        self.open_file(&map.files[map.tiles[tile].file].path, Some((map.tiles[tile].line + line).saturating_sub(1)), false);
    }
    pub(super) fn reads(&self) -> bool { self.ready && (!self.sees_graph() || matches!(self.dock.focused().front(), Pane::File(_))) }
    // the file you're in, for the way back
    pub(super) fn reading_at(&self) -> Option<(String, usize)> { match self.dock.focused().front() { Pane::File(id) => self.files.line(id), _ => None } }

    pub(super) fn close(&mut self, pane: Pane) {
        self.hide();
        // it's the last one of a file that isn't saved: that's asked first
        if let Pane::File(id) = pane && self.files.dirty(id) && self.files.many(self.files.path(id), &self.dock) < 2 { self.asks = Some(pane); return }
        self.dock.close(pane);
        self.lay();
        self.keep_windows();
    }
    // Ctrl W, and Ctrl Tab. false: there's no tab here for that, so it's about the whole project
    pub fn close_tab(&mut self) -> bool { if self.box_here().is_some() { self.stop_writing(); return true } let pane = self.dock.focused().front(); let mine = self.ready && pane != Pane::Graph && !self.search.open; if mine { self.close(pane); } mine }
    pub fn next_tab(&mut self, on: bool) -> bool {
        if !self.ready || self.search.open || !self.dock.step(on) { return false }
        self.show(self.dock.focused().front());
        true
    }

    // the same file once more, on the right of this one
    pub(super) fn split(&mut self, id: u64) {
        let Some(place) = self.dock.home(Pane::File(id)).map(|p| p.id) else { return };
        let Some(copy) = self.files.copy(&self.view, id) else { return };
        self.dock.put(Pane::File(copy), Spot::Side(place, Side::Right), 0.5);
        self.lay();
        self.keep_windows();
    }
    // you let go of a tab here
    pub(super) fn drop_tab(&mut self, pane: Pane, x: f64, y: f64) {
        let Some((spot, _)) = self.dock.spot(pane, x, y) else { return };
        let graph = self.sees_graph();
        if let Pane::File(id) = pane { self.files.using(id); if graph && !matches!(spot, Spot::Tab(..)) { self.files.fresh(id); } }
        self.dock.put(pane, spot, if matches!(spot, Spot::Edge(_)) { 0.33 } else { 0.5 });
        self.lay();
        if !matches!(pane, Pane::File(_)) { self.keep_sight(); }
        self.keep_windows();
        // It's next to the graph now, and that got smaller. So it shows where you're reading
        if let Pane::File(id) = pane && self.sees_graph() && let Some(id) = self.files.piece(id).and_then(|(tile, _)| self.view.plan.tiles[tile]) { self.look_beside(id); }
    }
    // the whole file of this box. You see that already? Then nothing moves
    fn look_beside(&mut self, id: Id) {
        let file = self.view.plan.file_of(id);
        let (fine, aim) = self.settled(|view| {
            let r = view.rect(file);
            (r.both(&rect(0.0, 0.0, view.w, view.h)) == r && r.w.max(r.h) > SMALL, view.aim(Some(file)))
        });
        if !fine { self.fly(aim); }
    }

    // The graph gets less room, and what you selected had its left side in view? Then it still does
    fn keep_sight(&mut self) {
        let Some(id) = self.view.selected.filter(|_| self.sees_graph() && !self.view.flies()) else { return };
        let seen = |view: &View| view.rect(id).x >= 0.0;
        if seen(&self.view) && !self.settled(seen) { let to = self.settled(|v| v.aim(Some(id))); self.fly(to); }
    }

    // --- the Block View

    // Keeps it open, or not anymore. The Block View is closed? Then this opens it, and nothing goes away
    pub(super) fn pin(&mut self, tile: usize) {
        let Some(id) = self.view.plan.tiles.get(tile).copied().flatten() else { return };
        let key = self.view.plan.key(id).to_string();
        if !self.blocks.keys.contains(&key) || self.dock.sees(Pane::Blocks) || self.narrow() && self.dock.home(Pane::Blocks).is_some() {
            self.blocks.toggle(&key);
            self.yours.pin(self.blocks.keys.clone());
        }
        let focus = self.dock.focus;
        if self.blocks.keys.is_empty() { self.dock.close(Pane::Blocks); }
        else if self.blocks.keys.contains(&key) {
            if self.dock.home(Pane::Blocks).is_some() { self.dock.show(Pane::Blocks); } else { let graph = self.dock.graph().id; self.dock.put(Pane::Blocks, Spot::Side(graph, Side::Right), BLOCKS); }
            if self.narrow() { self.say_short("Kept. You see it when there’s room again"); }
        }
        // you go on where you were
        if self.dock.place(focus).is_some() { self.dock.focus = focus; }
        self.lay();
        self.keep_sight();
        self.keep_windows();
        self.light();
    }

    // --- clicks and keys

    // where the cursor is now, on the map
    pub(super) fn click_text(&mut self, id: u64) {
        if self.boxed == Some(id) { if self.held.ctrl && let Some((tile, line, member)) = self.files.link(&self.view, id) { self.go(tile, Some(line), member); } return }
        let Some((tile, line)) = self.files.piece_here(id) else { return };
        if let Some(id) = self.view.plan.tiles.get(tile).copied().flatten() { self.select(Some(id), Some(line)); }
    }
    pub(super) fn click_open(&mut self, id: Id) { self.opened = self.now; self.open_text(id, true); }
    pub(super) fn just_opened(&self) -> bool { self.now - self.opened < TWICE }
    // a second click, right after the first one and on the same thing
    pub(super) fn twice(&mut self, id: Option<Id>) -> bool {
        let before = self.tapped.take();
        let twice = id.is_some() && before.is_some_and(|(when, was)| Some(was) == id && self.now - when < TWICE);
        if !twice { self.tapped = id.map(|id| (self.now, id)); }
        twice
    }

    // keys for the file under the mouse, or else the one you're in. false: it's not for that
    pub(super) fn key_in_file(&mut self, key: Press) -> bool {
        let file = |place: &Room| match place.front() { Pane::File(id) => Some(id), _ => None };
        let Some(id) = self.mouse.and_then(|(x, y)| self.dock.at(x, y)).and_then(file).or_else(|| file(self.dock.focused())) else { return false };
        let screens = match key { Press::PageDown => 1.0, Press::PageUp => -1.0, Press::Home => -1e9, Press::End => 1e9, _ => return false };
        self.files.page(id, screens);
        true
    }
    // Esc: first the others are back, then the graph. false: there's nothing in front of it
    pub(super) fn step_back(&mut self) -> bool {
        if let Some(place) = self.dock.alone { self.grow(place); return true }
        let covered = !self.sees_graph();
        if covered { self.show_graph(); }
        covered
    }

    pub(super) fn keep_windows(&mut self) {
        let files = &self.files;
        let plan = self.dock.plan(&|pane| match pane { Pane::Graph => Some(Kept::Graph), Pane::Blocks => Some(Kept::Blocks), Pane::File(id) => files.top(id).map(|(path, top)| Kept::File(path, top)) });
        self.yours.put_windows(plan);
        // the button in the side bar says what P does now
        let seen = self.dock.sees(Pane::Blocks);
        if self.ready && std::mem::replace(&mut self.blocks.seen, seen) != seen { self.light(); }
    }

    // --- drawing them. true: draw again, something still moves

    pub(super) fn draw_windows(&mut self, p: &mut Painter, zones: &mut Zones, now: f64) -> bool {
        let (map, area, cover) = (self.map_frame(), self.area(), self.dock.covers());
        struct One { id: u64, frame: Rect, front: Pane, before: Option<Pane>, graph: bool }
        // The graph is always below the others. So if that gets big, the others aren't there
        let shown: Vec<One> = self.dock.shown().into_iter().filter(|p| cover != Some(self.dock.graph().id) || cover == Some(p.id)).map(|p| One { id: p.id, frame: p.frame, front: p.front(), before: p.before, graph: p.panes.contains(&Pane::Graph) }).collect();
        let graph = !self.ready || shown.iter().any(|o| o.graph && (o.front == Pane::Graph || self.files.flies(o.front)));
        let mut more = false;
        if graph {
            more = p.inside(map, |p| {
                p.shift = (map.x, map.y);
                let more = self.view.paint(p, now);
                p.layer = 4; // like the names
                self.draw_box_tools(p, zones, map);
                self.draw_notes(p, zones);
                p.shift = (0.0, 0.0);
                more
            });
        } else { self.view.land(); self.placed.clear(); }
        p.layer = 5;
        if !self.ready { return more }

        for one in &shown {
            let body = self.dock.body(one.frame);
            if body.w < 1.0 || body.h < 1.0 { continue }
            // the one on its way is on top of what was there
            let mut list = vec![one.front];
            if self.files.flies(one.front) {
                list = one.before.filter(|b| !one.graph && !self.files.flies(*b)).into_iter().collect();
                if let Pane::File(id) = one.front { self.files.put(id, body, self.view.char_width); }
            }
            for pane in &list {
                match *pane {
                    Pane::Graph => {}
                    Pane::Blocks => self.blocks.draw(p, zones, &self.view, body),
                    Pane::File(id) => {
                        self.files.put(id, body, self.view.char_width);
                        let (pen, linked) = (self.pen(), self.sees_graph());
                        let found: &[std::ops::Range<usize>] = if self.finder.open && self.dock.focused().id == one.id { &self.finder.found } else { &[] };
                        let pencil = Pencil { here: pen == Some(id), caret: self.blinks(), jumps: self.held.ctrl, half: &self.half, found };
                        let caret = self.files.draw(p, zones, &self.view, id, linked, &pencil);
                        if pen == Some(id) && let Some(caret) = caret { self.caret = caret; }
                        if self.finder.open && self.dock.focused().id == one.id && let Some(now) = self.files.cursors(id).map(|c| c.1.main().range()) && let Some(caret) = self.finder.draw(p, zones, body, &now, self.blinks()) { self.caret = caret; }
                    }
                }
            }
            if list.is_empty() && !one.graph { zones.block(p, body); p.fill(body, 0.0, PANEL); }
        }
        if self.sees_graph() {
            let seen: Vec<u64> = shown.iter().filter_map(|o| match o.front { Pane::File(id) => Some(id), _ => None }).collect();
            // the one you point at, or else the one you used last
            let main = self.mouse.and_then(|(x, y)| self.dock.at(x, y)).and_then(|p| match p.front() { Pane::File(id) => Some(id), _ => None });
            self.files.draw_links(p, zones, &self.view, map, &seen, main);
        }
        for one in &shown {
            let Some(place) = self.dock.place(one.id) else { continue };
            let (files, r) = (&self.files, one.frame);
            tabs::draw(p, zones, &self.dock, place, &|pane| match pane {
                Pane::Graph => ("Graph View".into(), "Everything on one map. It’s always there".into()),
                Pane::Blocks => ("Block View".into(), "The functions and types you keep open".into()),
                Pane::File(id) => (files.name(id), files.path(id).into()),
            }, &|pane| matches!(pane, Pane::File(id) if files.dirty(id)));
            if r.x > area.x + 1.0 { p.fill(rect(r.x, r.y, 1.0, r.h), 0.0, EDGE); }
            if r.y > area.y + 1.0 { p.fill(rect(r.x, r.y, r.w, 1.0), 0.0, EDGE); }
        }
        self.files.draw_flying(p, &self.view, map, area);
        let held = match self.down { Some(Down::Edge { split, number }) => Some((split, number)), _ => None };
        for edge in &self.dock.edges {
            let (r, act) = (edge.at, Act::Edge(edge.split, edge.number));
            let hot = zones.add(p, r, act, Point::None, "");
            if hot || held == Some((edge.split, edge.number)) { p.fill(if edge.down { rect(r.x, r.y + 2.0, r.w, 2.0) } else { rect(r.x + 2.0, r.y, 2.0, r.h) }, 0.0, ACCENT); }
        }
        if let (Some(Down::Tab { pane, moved: true, .. }), Some(at)) = (&self.down, self.mouse) {
            let name = match *pane { Pane::Graph => "Graph View".into(), Pane::Blocks => "Block View".into(), Pane::File(id) => self.files.name(id) };
            p.layer = 6;
            tabs::draw_held(p, self.hint, &name, at);
            p.layer = 5;
        }
        more
    }

    #[cfg(feature = "check")]
    pub fn strange_windows(&self) -> Option<String> {
        let files: Vec<Pane> = self.dock.places().iter().flat_map(|p| p.panes.iter().copied()).filter(|p| matches!(p, Pane::File(_))).collect();
        self.dock.wrong().or_else(|| files.iter().find(|p| matches!(p, Pane::File(id) if self.files.path(*id).is_empty())).map(|p| format!("{p:?} has no file")))
    }
    #[cfg(feature = "check")]
    pub fn say_windows(&self) -> String {
        let name = |pane: Pane| match pane { Pane::Graph => "Graph View".to_string(), Pane::Blocks => "Block View".into(), Pane::File(id) => self.files.name(id) };
        self.dock.places().iter().map(|p| { let f = p.frame; format!("{:.0} {:.0}, {:.0}x{:.0}: {}", f.x, f.y, f.w, f.h, p.panes.iter().enumerate().map(|(n, &pane)| format!("{}{}", if n == p.at { ">" } else { "" }, name(pane))).collect::<Vec<_>>().join(", ")) }).collect::<Vec<_>>().join("\n")
    }
    #[cfg(feature = "check")]
    pub fn tab_at(&self, name: &str) -> Option<(f64, f64)> {
        self.dock.places().into_iter().find_map(|p| p.panes.iter().zip(self.dock.tabs(p)).find(|(pane, _)| match pane { Pane::Graph => name == "Graph View", Pane::Blocks => name == "Block View", Pane::File(id) => self.files.name(*id) == name }).map(|(_, r)| (r.x + 20.0, r.y + r.h / 2.0)))
    }
}
