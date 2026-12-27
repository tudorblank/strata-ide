use super::*;
use crate::draw::paint::Rect;
use crate::map::draft::Fit;
use crate::side::in_box::{draw_pen, near};

// Writing in a function, a const or a type right on the map: a double click, and you're in it. While you write, the map makes room for it.
// What you didn't save stays visible on the map, also when you go on somewhere else

const JUMP: f64 = 300.0; // milliseconds: a click on a name waits this long, because maybe it's a double click
const FROM: f64 = 0.7; // smaller than this it's not nice to write, so then it comes closer first

type Place = (String, usize, crate::edit::Cursors); // a file, a line, and all the cursors in it

impl App {
    // The box you write in. It can be gone, when the map is another one
    pub(super) fn box_here(&self) -> Option<u64> { self.boxed.filter(|&id| self.in_text && self.sees_graph() && self.files.tile(id).is_some_and(|t| self.view.plan.tiles.get(t).is_some_and(Option::is_some))) }

    // `at`: which row and column of it you clicked at. None: its first line
    pub fn write_here(&mut self, id: Id, at: Option<(f64, f64)>) {
        let Some((tile, _)) = self.view.what(id) else { return };
        let Some(id) = self.view.plan.tiles[tile] else { return };
        self.written();
        self.hide();
        self.leave_box();
        // you can't see its code from here, so you can't have meant a place in it
        let at = at.filter(|_| self.view.openness(id) > 0.5).unwrap_or((0.0, 1e6));
        let Some(pen) = self.files.write_in_box(&self.view.world, tile, at) else {
            // It isn't in its file anymore? The file itself says best what is
            if self.files.opened.said.is_empty() { self.open_text(id, false); }
            return self.say_opened()
        };
        self.dock.focus = self.dock.graph().id;
        if self.view.selected != Some(id) || !self.view.picked.is_empty() || self.mode.is_some() { self.select(Some(id), None); }
        self.view.target = None;
        (self.boxed, self.in_text, self.wrote, self.touched, self.finder.focus) = (Some(pen), true, false, self.now, false);
        let map = self.map_frame();
        self.files.sit(pen, map);
        if self.view.openness(id) < 0.9 || self.view.scale(id) < FROM {
            self.remember();
            self.opened = self.now;
            let to = self.settled(|v| v.aim(Some(id)));
            self.fly(to);
        }
    }
    // What you wrote stays. It isn't saved yet, and you see that on the map
    pub(super) fn leave_box(&mut self) {
        let Some(id) = self.boxed.take() else { return };
        self.files.leave_box(id);
        self.half.clear();
        (self.in_text, self.view.carets) = (false, None);
    }
    // Esc, or the pen: you're done here. Now everything can go to where it fits best
    pub(super) fn stop_writing(&mut self) {
        let wrote = std::mem::take(&mut self.wrote);
        self.leave_box();
        if wrote && !self.view.flies() { let before = self.view.seen_now(); self.lay_again(None, false); self.view.come_from(&before, None, self.now); }
    }
    // the whole file, with the cursors where they are
    pub(super) fn widen(&mut self) {
        let Some(place) = self.box_place() else { return };
        self.remember();
        self.go_on_in_file(place);
    }
    pub(super) fn box_place(&self) -> Option<Place> { let id = self.box_here()?; let (path, line) = self.files.line(id)?; Some((path, line, self.files.cursors(id)?.1.clone())) }
    fn go_on_in_file(&mut self, (path, line, on): Place) {
        self.leave_box();
        self.open_file(&path, Some(line), false);
        if let Some(id) = self.files.find(&path, &self.dock) { self.files.take_over(id, on); }
    }
    // There's a newer map, and nothing of the file you write in is on it: it can't be read, or it's gone. You go on in the file itself
    pub(super) fn stay_with(&mut self, place: Place) {
        let map = &self.view.world.map;
        if self.box_here().is_some() || map.tiles.iter().any(|t| map.files[t.file].path == place.0) { return }
        self.go_on_in_file(place);
        self.say_short("This file isn’t on the map right now");
    }

    // --- the map goes along

    pub(super) fn fits(world: &World, files: &Files) -> (HashMap<usize, crate::map::draft::Draft>, HashMap<usize, Fit>) {
        let drafts = files.drafts(world);
        let fits = drafts.iter().map(|(&tile, draft)| (tile, draft.fit(&world.map.tiles[tile].code))).collect();
        (drafts, fits)
    }
    // Something changed in a text? Then the map shows that, and makes room for it. Not in the middle of something: it can wait for that
    pub(super) fn sketch(&mut self) {
        if !self.ready || self.sketched == self.files.opened.turns || self.view.flies() || self.down.as_ref().is_some_and(|d| !matches!(d, Down::Text { .. })) { return }
        let (drafts, fits) = Self::fits(&self.view.world, &self.files);
        if fits == self.view.plan.fits { (self.view.drafts, self.sketched) = (drafts, self.files.opened.turns); return }
        let before = self.view.seen_now();
        self.lay_again(None, true);
        let tile = self.box_here().and_then(|id| self.files.tile(id)).and_then(|t| self.view.plan.tiles[t]);
        self.view.come_from(&before, tile, self.now);
    }
    // one step of what you write in: the map goes along with the cursor
    pub(super) fn step_box(&mut self) {
        if self.jump.as_ref().is_some_and(|j| self.now >= j.0) && let Some((_, (tile, line, member))) = self.jump.take() { self.opened = self.now; self.go(tile, Some(line), member); }
        if self.boxed.is_some() && self.box_here().is_none() { self.leave_box(); }
        self.sketch();
        let Some(id) = self.box_here() else { self.view.carets = None; return };
        let map = self.map_frame();
        self.files.sit(id, map);
        if !self.view.flies() && self.down.is_none() && self.files.moved_in_box(id) && let Some(caret) = self.files.caret_in_box(&self.view, id) {
            let at = self.files.tile(id).and_then(|t| self.view.plan.tiles[t]);
            // you zoomed out until it was only bars, and now you type: closer again, to where you are
            if let Some(at) = at && self.view.openness(at) < 0.9 {
                let (x, y) = self.view.to_map(caret.x, caret.y);
                let mut to = self.view.aim(Some(at));
                let there = rect((x - to.x) * to.zoom + map.w / 2.0, (y - to.y) * to.zoom + map.h / 2.0, 1.0, crate::view::layout::LINE);
                let (dx, dy) = near(there, map);
                (to.x, to.y) = (to.x + dx / to.zoom, to.y + dy / to.zoom);
                return self.view.fly(to, self.now);
            }
            let (dx, dy) = near(caret, map);
            if (dx, dy) != (0.0, 0.0) {
                let c = self.view.camera;
                let to = Camera { x: c.x + dx / c.zoom, y: c.y + dy / c.zoom, ..c };
                // the next line comes at once, and far away it glides there
                if dx.hypot(dy) < map.h * 0.3 { self.view.camera = to; } else { self.view.fly(to, self.now); }
            }
        }
        self.view.carets = self.files.carets(id, &Pencil { here: true, caret: self.blinks(), half: &self.half, ..Pencil::default() });
    }
    // on the map, over the code
    pub(super) fn draw_box_tools(&mut self, p: &mut Painter, zones: &mut Zones, map: Rect) {
        let Some(id) = self.box_here() else { return };
        let Some(at) = self.files.tile(id).and_then(|t| self.view.plan.tiles.get(t).copied().flatten()) else { return };
        draw_pen(p, zones, id, self.view.rect(at), map, self.files.dirty(id));
        if let Some(caret) = self.files.caret_in_box(&self.view, id) { self.caret = rect(caret.x + map.x, caret.y + map.y, caret.w, caret.h); }
    }

    // --- clicks

    // A name in the code: there's where it goes, but not if this turns out to be a double click
    pub(super) fn soon(&mut self, tile: usize, line: usize, member: Option<usize>) { self.jump = Some((self.now + JUMP, (tile, line, member))); }
    // which row and column of this box is there
    pub(super) fn cell_at(&self, tile: Id, x: f64, y: f64) -> (f64, f64) { self.view.cell(tile, x, y) }

    // Ctrl Z on the map, and the last thing you did was in a file. It's undone where you see it
    pub(super) fn undo_on_map(&mut self, path: &str, back: bool) {
        let Some((what, line, tile)) = self.files.undo_in_place(&self.view, path, back, self.now) else { return };
        match tile.and_then(|t| self.view.plan.tiles[t]) {
            Some(id) => {
                self.select(Some(id), None);
                let r = self.view.rect(id);
                // out of sight? Then it goes there
                if r.right() < 40.0 || r.bottom() < 40.0 || r.x > self.view.w - 40.0 || r.y > self.view.h - 40.0 || self.view.openness(id) < 0.5 { self.remember(); let to = self.settled(|v| v.aim(Some(id))); self.fly(to); }
            }
            None => self.open_file(path, Some(line), false),
        }
        self.say_undone(back, &format!("{what}, in {}", Files::name_of(path)));
    }
    // Somebody else changed the same lines. Only the File View can ask which one stays
    pub(super) fn show_clash(&mut self, path: &str) {
        if !self.files.opened.get(path).is_some_and(|f| f.clashes()) || self.files.find(path, &self.dock).is_some_and(|id| self.dock.sees(Pane::File(id))) { return }
        if self.box_here().is_some_and(|id| self.files.path(id) == path) { self.widen(); } else { self.open_file(path, None, false); }
    }
}
