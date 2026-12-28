use super::*;

// what the mouse and the keys do

impl App {
    pub(super) fn on_map(&self, x: f64, y: f64) -> Option<(f64, f64)> { let map = self.map_frame(); (self.sees_graph() && !self.search.open && map.has(x, y) && self.zones.at(x, y).is_none()).then_some((x - map.x, y - map.y)) }

    // a note is no reason not to zoom, and the box you write in isn't either
    fn over_note(&self, x: f64, y: f64) -> Option<(f64, f64)> { let map = self.map_frame(); (!self.search.open && self.zones.at(x, y).is_some_and(|z| matches!(z.act, Act::Note(_) | Act::NoteOff(_) | Act::NoteInk(..) | Act::NoteSize(..) | Act::Stop | Act::Widen) || matches!(z.act, Act::Write(id) if self.boxed == Some(id)))).then_some((x - map.x, y - map.y)) }

    pub fn moved(&mut self, x: f64, y: f64) {
        let (before, map) = (self.mouse.replace((x, y)), self.map_frame());
        match &mut self.down {
            Some(Down::Map { x: px, y: py, moved, camera, .. }) => {
                let (dx, dy) = (x - *px, y - *py);
                if !*moved && dx.hypot(dy) < 4.0 { return }
                *moved = true;
                (self.view.camera.x, self.view.camera.y) = (camera.x - dx / self.view.camera.zoom, camera.y - dy / self.view.camera.zoom);
                self.view.keep(false);
                return;
            }
            Some(Down::Box { id, x: px, y: py, grab, moved }) => {
                if !*moved && (x - *px).hypot(y - *py) < 4.0 { return }
                *moved = true;
                let (id, grab, b) = (*id, *grab, &self.view.plan.boxes[*id]);
                let (mx, my) = self.view.to_map(x - map.x, y - map.y);
                let to = self.view.snap(id, mx - grab.0, my - grab.1);
                self.view.moving = Some((id, to.0 - b.x, to.1 - b.y));
                return;
            }
            Some(Down::Note { note, x: px, y: py, grab, moved }) => {
                if !*moved && (x - *px).hypot(y - *py) < 4.0 { return }
                let (note, grab, first) = (*note, *grab, !std::mem::replace(moved, true));
                if first && self.writing.is_none() { self.yours.step(self.tests); }
                let (x, y) = (x - map.x - grab.0, y - map.y - grab.1);
                let ((mx, my), on) = (self.view.to_map(x, y), self.view.hit(x, y).at);
                let plan = &self.view.plan;
                self.yours.change_note(note, |one| { let k = one.spot(plan, note).k; one.stick(plan, on, mx, my, k); });
                return;
            }
            Some(Down::Size { note, edge, from, high, off, x: px, y: py, moved }) => {
                if !*moved && (x - *px).hypot(y - *py) < 3.0 { return }
                let (note, (ex, ey), mut to, high, off, first) = (*note, *edge, *from, *high, *off, !std::mem::replace(moved, true));
                if first && self.writing.is_none() { self.yours.step(self.tests); }
                let (mx, my) = self.view.to_map(x - map.x - off.0, y - map.y - off.1);
                match ex { -1 => to[0] = mx, 1 => to[2] = mx, _ => {} }
                match ey { -1 => to[1] = my, 1 => to[3] = my, _ => {} }
                // from now on this is the zoom where it's 100%: you see its text the way you'd write it here
                let zoom = self.view.camera.zoom;
                let wide = ((to[2] - to[0]) * zoom).clamp(LEAST.0, MOST_WIDE);
                let tall = if ey == 0 { high * zoom } else { ((to[3] - to[1]) * zoom).clamp(LEAST.1, 4000.0) };
                let left = if ex < 0 { to[2] - wide / zoom } else { to[0] };
                let plan = &self.view.plan;
                self.yours.change_note(note, |one| {
                    let on = one.spot(plan, note).on;
                    one.stick(plan, on, left, to[1], 1.0 / zoom);
                    (one.wide, one.high) = (wide, tall);
                });
                if ey < 0 { self.hang = Some((note, to[3])); }
                return;
            }
            Some(Down::Text { .. }) => return self.drag_text(x, y),
            Some(Down::Edge { split, number }) => { let (split, number) = (*split, *number); if let Some(down) = self.dock.edges.iter().find(|e| e.split == split && e.number == number).map(|e| e.down) { self.dock.drag(split, number, if down { y } else { x }); } return }
            Some(Down::Tab { x: px, y: py, moved, .. }) => { if (x - *px).hypot(y - *py) > 6.0 { *moved = true; } return }
            Some(Down::Bar(what, last)) => { let (what, by) = (*what, y - *last); *last = y; self.slide(what).drag(by); return }
            _ => {}
        }
        if before != self.mouse { self.rest(true); }
    }
    pub fn busy(&self) -> bool { self.down.is_some() } // a button is down that was pressed in here
    pub fn left(&mut self) { self.mouse = None; self.rest(false); }

    pub(super) fn slide(&mut self, what: Scroll) -> &mut crate::ui::Slide { match what { Scroll::Panel => &mut self.doc.slide, Scroll::Strip => &mut self.strip.slide, Scroll::Blocks => &mut self.blocks.slide, Scroll::File(id) => self.files.slide(id).unwrap_or(&mut self.blocks.slide), Scroll::Found => &mut self.search.slide, Scroll::Offers => match self.offers.list() { Some(list) => list.slide(), None => &mut self.blocks.slide } } }

    // the mouse is here now: what does it rest on? true: on something else than before
    pub(super) fn rest(&mut self, moved: bool) -> bool { let changed = self.rest_here(moved); self.rest_on_word(moved); changed }
    fn rest_here(&mut self, moved: bool) -> bool {
        let zone = self.mouse.and_then(|(x, y)| self.zones.at(x, y)).cloned();
        let (x, y) = self.mouse.unwrap_or_default();
        let changed = zone != self.zones.hot;
        if changed {
            // let go of the last one
            match self.zones.hot.as_ref().map_or(Point::None, |z| z.point) {
                Point::Tile(..) => self.point(None),
                Point::Card(_) | Point::Chip(_) => { self.point(None); self.view.trail = self.strip.light(None); }
                _ => {}
            }
            self.hide();
            self.hover.leave();
            self.zones.hot = zone.clone();
            if let Some(zone) = zone {
                match zone.point {
                    Point::Tile(tile, member) => self.point(Some((tile, member))),
                    Point::Code(tile, line) => self.due = Some((self.now + 220.0, Peek::Code { tile, line }, x, y)),
                    Point::Card(i) => {
                        self.view.trail = self.strip.light(Some(i));
                        let at = self.strip.beside(i, self.strip_frame());
                        self.rest_on(self.strip.card(i), at);
                    }
                    Point::Chip(id) => self.rest_on(Some(id), (zone.place.right(), zone.place.y)),
                    _ => {}
                }
                if !zone.tip.is_empty() && self.due.is_none() { self.due = Some((self.now + 600.0, Peek::Words(zone.tip), x, y)); }
            }
        }
        if moved && let Some(Point::Found(i)) = self.zones.hot.as_ref().map(|z| z.point) { self.search.chosen = i; }
        // what's under the mouse on the map
        let hit = self.mouse.and_then(|(x, y)| self.on_map(x, y)).map(|(x, y)| self.view.hit(x, y));
        if let Some(hit) = hit && hit != self.view.hover {
            self.view.hover = hit;
            self.hide();
            self.hover.leave();
            let link = self.view.link(&hit).copied();
            self.mark(link.map(|l| (l.to, l.member)).or_else(|| hit.member.and_then(|m| self.view.what(m))));
            if let Some(problem) = hit.problem.or_else(|| self.view.badges.iter().find(|b| Some(b.id) == hit.badge).and_then(|b| b.one)) {
                let words = self.view.problems[problem].problem.short().replace('`', "");
                self.due = Some((self.now + 220.0, Peek::Words(words), x, y));
            }
            else if let Some(l) = link { self.due = Some((self.now + 220.0, Peek::Code { tile: l.to, line: l.target }, x, y)); }
            else if let Some(tile) = hit.chip.and_then(|c| c.0).filter(|&id| self.view.plan.is_tile(id)).map(|id| self.view.plan.boxes[id].tile) { self.due = Some((self.now + 220.0, Peek::Code { tile, line: 0 }, x, y)); }
            else if let (Some(removed), Some(id)) = (hit.removed, hit.at) { self.peek = Some((Peek::Gone { tile: self.view.plan.boxes[id].tile, removed }, x, y)); }
            return true;
        }
        if hit.is_none() && self.zones.hot.as_ref().is_none_or(|z| matches!(z.point, Point::None | Point::Code(..) | Point::Found(_))) && self.view.hover != Hit::default() && self.strip.focus.is_none() { self.point(None); return true }
        changed
    }

    // where it is on the map at once, and a moment later its code
    fn rest_on(&mut self, id: Option<Id>, (right, top): (f64, f64)) {
        let Some((tile, member)) = id.and_then(|id| self.view.what(id)) else { return };
        self.point(Some((tile, None)));
        let line = member.map_or(0, |m| self.view.world.map.tiles[tile].members[m].from.0);
        self.due = Some((self.now + 450.0, Peek::Code { tile, line }, right + 8.0, top - 10.0));
    }

    pub fn pressed(&mut self, x: f64, y: f64, button: Button) {
        let left = button == Button::Left;
        self.moved(x, y);
        self.hide();
        self.jump = None;
        if self.ready && !self.search.open && let Some(id) = self.dock.at(x, y).map(|p| p.id) { self.dock.focus = id; }
        let map = self.map_frame();
        let zone = self.zones.at(x, y).cloned();
        let mine = zone.as_ref().and_then(|z| match z.act { Act::Note(n) | Act::NoteOff(n) | Act::NoteInk(n, _) | Act::NoteSize(n, _) => Some(n), _ => None });
        if let Some(w) = &self.writing {
            if mine != Some(w.note) { self.written(); return } // a click next to it: done
            if matches!(zone.as_ref().map(|z| &z.act), Some(Act::Note(_))) && w.over(x - map.x, y - map.y) { self.clicked = Some((x - map.x, y - map.y)); return }
        }
        // in a text you write. Anywhere else, the keys are for the map again
        let text = zone.as_ref().map(|z| z.act.clone());
        if !matches!(text, Some(Act::Write(_) | Act::Offer(_) | Act::Seek(_) | Act::Drag(_) | Act::Stop | Act::Widen | Act::Stays(..) | Act::Edge(..) | Act::Save | Act::Undo(_))) && !self.just_opened() && button != Button::Middle { self.leave_box(); (self.in_text, self.finder.focus) = (false, false); }
        if let Some(zone) = zone {
            // the wheel and the middle button are for the map, also there
            if button == Button::Middle && matches!(zone.act, Act::Write(id) if self.boxed == Some(id)) { self.view.stop(); self.down = Some(Down::Map { x, y, moved: false, camera: self.view.camera, left }); return }
            if left && let Act::Write(id) = zone.act { return self.press_text(id, x, y) }
            if button == Button::Middle && let Act::Show(pane) = zone.act { self.down = Some(Down::Zone(Zone { act: Act::Off(pane), ..zone })); return }
            if left {
                self.down = Some(match zone.act {
                    Act::Drag(what) => Down::Bar(what, y),
                    Act::Edge(split, number) => Down::Edge { split, number },
                    Act::Show(pane) => Down::Tab { pane, x, y, moved: false },
                    Act::Note(note) => {
                        let Some(spot) = self.yours.notes().get(note).map(|n| n.spot(&self.view.plan, note)) else { return };
                        let at = self.view.to_screen(spot.x, spot.y);
                        Down::Note { note, x, y, grab: (x - map.x - at.0, y - map.y - at.1), moved: false }
                    }
                    Act::NoteSize(note, edge) => {
                        let (Some(r), Some(one)) = (self.placed.get(&note).copied(), self.yours.notes().get(note)) else { return };
                        let ((left, top), (right, bottom), zoom) = (self.view.to_map(r.x, r.y), self.view.to_map(r.right(), r.bottom()), self.view.camera.zoom);
                        let side = |which: i8, low: f64, high: f64| if which < 0 { low } else { high };
                        // how high you made it, without what its text needs
                        let high = if r.w > one.wide * FAR * 0.99 { one.high * r.w / one.wide / zoom } else { 0.0 };
                        Down::Size { note, edge, from: [left, top, right, bottom], high, off: (x - map.x - side(edge.0, r.x, r.right()), y - map.y - side(edge.1, r.y, r.bottom())), x, y, moved: false }
                    }
                    _ => Down::Zone(zone),
                });
            }
            return;
        }
        if left && (self.moving || self.held.shift) && let Some((sx, sy)) = self.on_map(x, y) && let Some(id) = self.view.grab_at(sx, sy) {
            self.view.stop();
            let ((mx, my), b) = (self.view.to_map(sx, sy), &self.view.plan.boxes[id]);
            self.down = Some(Down::Box { id, x, y, grab: (mx - b.x, my - b.y), moved: false });
            return;
        }
        if self.on_map(x, y).is_some() { self.view.stop(); self.down = Some(Down::Map { x, y, moved: false, camera: self.view.camera, left }); }
    }

    pub fn released(&mut self, x: f64, y: f64) {
        match self.down.take() {
            Some(Down::Edge { .. }) => self.keep_windows(),
            // only a click: what's that on the map?
            Some(Down::Text { id, by: typing::By::Letter, moved: false, .. }) if !(self.held.shift || self.held.alt) => self.click_text(id),
            Some(Down::Tab { pane, moved: true, .. }) => self.drop_tab(pane, x, y),
            Some(Down::Tab { pane, .. }) => self.act(Act::Show(pane)),
            Some(Down::Zone(zone)) => if self.zones.at(x, y).is_some_and(|z| z.act == zone.act || matches!((&z.act, &zone.act), (Act::Show(a), Act::Off(b)) if a == b)) { self.act(zone.act); },
            Some(Down::Box { id, moved: true, .. }) => { if let Some((_, dx, dy)) = self.view.moving.take() { let b = &self.view.plan.boxes[id]; let to = (b.x + dx, b.y + dy); self.put(id, to.0, to.1); } }
            Some(Down::Note { note, moved: false, .. }) => self.act(Act::Note(note)),
            Some(Down::Note { .. } | Down::Size { .. }) => self.light(),
            Some(Down::Map { moved: false, left: true, .. } | Down::Box { .. }) => if let Some((x, y)) = self.on_map(x, y) { self.click_map(x, y); },
            _ => {}
        }
    }

    fn click_map(&mut self, x: f64, y: f64) {
        if self.just_opened() { return } // the second half of a double click, on a map that already moved
        let hit = self.view.hit(x, y);
        if let Some(sign) = hit.sign { if let Some(to) = self.settled(|v| v.aim_sign(sign)) { self.remember(); self.fly(to); } return }
        if let Some(id) = hit.badge {
            // the only one in there? Then that's what you mean. Or else the box, with all of them on the right
            return match self.view.badges.iter().find(|b| b.id == id).and_then(|b| b.one) { Some(one) => self.look_at(one), None => self.select(Some(id), None) }
        }
        if let Some((to, _)) = hit.chip { if to.is_some() { self.go_box(to); } return }
        // one more, or one less. Next to everything it does nothing: a click that just misses shouldn't cost you what you picked
        if self.held.ctrl { self.tapped = None; if let Some(id) = hit.at { self.pick(id); } return }
        // code: twice, and you write there
        if let Some(id) = hit.at.filter(|&id| self.view.plan.is_tile(id)) && self.twice(Some(id)) { let at = self.cell_at(id, x, y); return self.write_here(id, Some(at)) }
        if let Some(l) = self.view.link(&hit).copied() { return self.soon(l.to, l.target, l.member) }
        if let Some((from, to)) = hit.arrow {
            // the end of an arrow: a line of code stands for its function
            let key = |end| match end { crate::view::End::Box(id) | crate::view::End::Line(id, _) => self.view.plan.key(id).to_string() };
            let mode = Mode::between(Ask::Arrow, &key(from), &key(to));
            return self.set_mode(Some(mode));
        }
        match (hit.member, hit.at) {
            (Some(member), _) => self.select(Some(member), None),
            (_, None) => self.select(None, None),
            // a file opens as text, next to where it is
            // you picked more than one: a click is only that one again
            (_, Some(id)) if !self.view.picked.is_empty() => self.select(Some(id), None),
            (_, Some(id)) if self.view.selected == Some(id) && self.view.plan.boxes[id].what == What::File => self.click_open(id),
            // the first click only selects it, and the map stays where it is. The next one goes there, unless you're already reading it
            (_, Some(id)) if self.view.selected == Some(id) && !(self.view.plan.is_tile(id) && self.view.openness(id) > 0.9) => self.go_box(Some(id)),
            (_, id) => self.select(id, None),
        }
    }

    // `dy`: how many pixels a text would move up. A touchpad can go sideways too
    pub fn wheel(&mut self, x: f64, y: f64, mut dx: f64, mut dy: f64, held: Held) {
        self.mouse = Some((x, y));
        if held.shift && dx == 0.0 { (dx, dy) = (dy, 0.0); }
        let over = |r: Rect| r.has(x, y);
        if self.search.open { self.search.slide.by(dy); }
        else if let Some(list) = self.offers.list().filter(|l| l.has(x, y)) { list.slide().by(dy); }
        else if over(self.panel_frame()) { let frame = self.doc_frame(); if dx.abs() > dy.abs() { self.doc.move_across(frame, y, dx); } else { self.doc.slide.by(dy); } }
        else if over(self.strip_frame()) { self.strip.slide.by(dy); }
        else if let Some(pane) = self.dock.at(x, y).map(|p| p.front()).filter(|p| self.ready && *p != Pane::Graph) {
            match pane {
                Pane::File(id) => if dx.abs() > dy.abs() { self.files.across(id, dx); } else if let Some(slide) = self.files.slide(id) { slide.by(dy); },
                _ => if dx.abs() > dy.abs() { self.blocks.move_across(x, y, dx); } else { self.blocks.slide.by(dy); }
            }
        }
        else if let Some((sx, sy)) = self.on_map(x, y).or_else(|| self.over_note(x, y)) {
            // you write in a box: then it scrolls, like in any editor. With Ctrl it's still the zoom
            if self.box_here().is_some() && !held.ctrl { self.view.land(); self.view.scroll(dx, dy); }
            else { self.view.stop(); self.view.zoom_at(sx, sy, (-dy.clamp(-240.0, 240.0) * 0.0018).exp()); }
            if matches!(self.down, Some(Down::Text { .. } | Down::Box { .. } | Down::Note { .. } | Down::Size { moved: true, .. })) { self.moved(x, y); } // what's in your hand stays there
        }
        self.hide();
    }
    pub fn pinch(&mut self, by: f64) { if let Some((x, y)) = self.mouse.and_then(|(x, y)| self.on_map(x, y).or_else(|| self.over_note(x, y))) { self.hide(); self.view.stop(); self.view.zoom_at(x, y, (1.0 + by).clamp(0.5, 2.0)); } }
    pub fn side_button(&mut self, back: bool) { if self.ready && !self.search.open { self.travel(back); } }

    pub fn key(&mut self, key: Press, held: Held) {
        if key == Press::F11 { self.wishes.push(Wish::Whole); return }
        if key == Press::F5 { return self.act(Act::Again) }
        if key == Press::F8 && self.ready && !self.search.open && self.writing.is_none() { return self.next_problem(!held.shift) }
        if self.search.open { return self.key_in_search(key, held) }
        if self.writing.is_some() { return self.key_in_note(key, held) }
        if self.finds() { return self.key_in_find(key, held) }
        if self.key_in_offers(key, held) { return }
        if let Some(id) = self.pen() && self.key_in_text(id, key, held) { if key == Press::Backspace { self.offer_less(); } return }
        if held.ctrl && self.ready { match key { Press::Char('z') => return self.undo(!held.shift), Press::Char('y') => return self.undo(false), Press::Char('s') => return self.act(Act::Save), _ => {} } }
        if key == Press::Escape && matches!(self.down, Some(Down::Tab { .. })) { self.down = None; return }
        if key == Press::Escape && matches!(self.down, Some(Down::Box { .. })) { (self.down, self.view.moving) = (None, None); return } // it stays where it was
        if key == Press::Char('/') || (key == Press::Char('k') && held.ctrl) { return self.act(Act::Search) }
        if held.ctrl && key == Press::Char('\\') && let Pane::File(id) = self.dock.focused().front() { return self.split(id) }
        if held.ctrl || !self.ready { return }
        if !held.alt && self.key_in_file(key) { return }
        if key == Press::Escape && self.step_back() { return }
        let walking = self.walk.is_some() && !held.alt;
        match key {
            Press::Right | Press::Char(' ') if walking => return self.walk_on(true),
            Press::Left if walking => return self.walk_on(false),
            Press::Escape if walking => return self.end_walk(true),
            Press::Down | Press::Up if self.strip.open && !held.alt => {
                if let Some(card) = self.strip.step(key == Press::Down) { self.point_card(card); }
                return;
            }
            Press::Char(' ') if self.mode.as_ref().is_some_and(|m| m.ask == Ask::Read) && !held.alt => return self.read_on(),
            Press::Enter if self.strip.open && !held.alt => { if let Some(card) = self.strip.focus { self.act(Act::Card(card)); } return }
            _ => {}
        }
        let selected = self.view.selected;
        let what = selected.and_then(|id| self.view.what(id));
        let runs = selected.and_then(|id| self.view.start_of(id)).is_some();
        match key {
            Press::Backspace => self.travel(!held.shift),
            Press::Left if held.alt => self.travel(true),
            Press::Right if held.alt => self.travel(false),
            _ if held.alt => {}
            Press::Char('f') | Press::Home => self.go_box(None),
            Press::Char('t') => self.switch_tests(),
            Press::Enter => if let Some(id) = selected { self.open_text(id, true); },
            Press::Char('m') => self.act(Act::Moving),
            Press::Char('n') => { let at = self.mouse.and_then(|(x, y)| self.on_map(x, y)); if let Some(at) = at { self.new_note(at); } else { self.act(Act::NewNote); } }
            Press::Escape if self.moving && self.mode.is_none() && self.view.selected.is_none() => self.moving = false,
            Press::Char('p') => if let Some((tile, _)) = what { self.pin(tile); },
            Press::Char('e') => if let Some((tile, member)) = what { let line = self.view.target.unwrap_or_else(|| member.map_or(0, |m| self.view.world.map.tiles[tile].members[m].from.0)); self.open(tile, line); },
            Press::Char('c') if !self.view.changed().is_empty() => self.set_mode(Some(Mode::new(Ask::Read))),
            Press::Char('r') => if let Some(tile) = self.strip.focus.and_then(|c| self.strip.page(c)).or(what.map(|w| w.0)) { self.read(tile); },
            Press::Char('u') if what.is_some() => self.set_mode(Some(Mode::new(Ask::Up))),
            Press::Char('d') if runs => self.set_mode(Some(Mode::new(Ask::Down))),
            Press::Char('d') => if let Some((tile, None)) = what { let tile = &self.view.world.map.tiles[tile]; if !tile.members.is_empty() && tile.kind != crate::map::data::Kind::Trait { self.set_mode(Some(Mode::new(Ask::Holds))); } },
            Press::Char('w') if runs => if let Some(id) = selected { self.ask_way(id, false); },
            Press::Escape => { self.hide(); if self.mode.is_some() { self.set_mode(None); } else { self.select(None, None); } }
            Press::PageDown => self.doc.slide.by(self.h * 0.8),
            Press::PageUp => self.doc.slide.by(-self.h * 0.8),
            _ => {}
        }
    }

    fn key_in_search(&mut self, key: Press, held: Held) {
        let (before, end) = (self.search.typed(), self.search.line.text.len());
        match key {
            Press::Escape => self.search.open = false,
            Press::Down | Press::Up => self.search.step(key == Press::Down),
            Press::Enter => self.choose(self.search.chosen),
            Press::Backspace => self.search.line.erase(held.ctrl || held.alt),
            Press::Delete => self.search.line.delete(),
            Press::Left => self.search.line.move_to(if self.search.line.all { 0 } else { self.search.line.cursor.saturating_sub(1) }),
            Press::Right => self.search.line.move_to(if self.search.line.all { end } else { self.search.line.cursor + 1 }),
            Press::Home => self.search.line.move_to(0),
            Press::End => self.search.line.move_to(end),
            Press::Char('a') if held.ctrl => self.search.line.all = end > 0,
            Press::Char('v') if held.ctrl => self.wishes.push(Wish::Paste),
            Press::Char('c') if held.ctrl && end > 0 => self.wishes.push(Wish::Copy(before.clone())),
            _ => {}
        }
        if self.search.open && self.search.typed() != before { self.look(); }
    }

    pub fn cursor(&self) -> Cursor {
        if let Some(Down::Tab { moved: true, .. } | Down::Map { moved: true, .. } | Down::Box { moved: true, .. } | Down::Note { moved: true, .. }) = self.down { return Cursor::Grabbing }
        let Some((x, y)) = self.mouse else { return Cursor::Arrow };
        if let Some(Down::Size { edge, .. }) = self.down { return Cursor::Size(edge) }
        let edge = match (&self.down, self.zones.at(x, y).map(|z| &z.act)) { (Some(Down::Edge { split, number }), _) | (None, Some(Act::Edge(split, number))) => Some((*split, *number)), _ => None };
        if let Some((split, number)) = edge { return Cursor::Size(if self.dock.edges.iter().any(|e| e.split == split && e.number == number && e.down) { (0, 1) } else { (1, 0) }) }
        if self.down.is_none() && let Some(Act::NoteSize(_, edge)) = self.zones.at(x, y).map(|z| &z.act) { return Cursor::Size(*edge) }
        if matches!(self.zones.at(x, y).map(|z| &z.act), Some(Act::Note(_))) { let map = self.map_frame(); return if self.writing.as_ref().is_some_and(|w| w.over(x - map.x, y - map.y)) { Cursor::Text } else { Cursor::Grab } }
        if self.view.grab.is_some() { return Cursor::Grab }
        if let Some(zone) = self.zones.at(x, y) { return if self.search.open && zone.act == Act::None { Cursor::Text } else if matches!(zone.act, Act::Write(_) | Act::Seek(crate::ui::Seek::Field(_))) { Cursor::Text } else if matches!(zone.act, Act::None | Act::CloseSearch | Act::Drag(_) | Act::Show(_)) { Cursor::Arrow } else { Cursor::Hand } }
        if self.on_map(x, y).is_none() { return Cursor::Arrow }
        let hover = &self.view.hover;
        if hover.at.is_some() || hover.arrow.is_some() || hover.chip.is_some_and(|c| c.0.is_some()) { Cursor::Hand } else { Cursor::Grab }
    }
}
