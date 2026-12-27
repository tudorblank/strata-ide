use super::*;

// the bar on top, the tabs of the side bar, and what it says on top of the map

impl App {
    pub(super) fn is_type(&self) -> bool { self.view.selected.and_then(|id| self.view.what(id)).is_some_and(|w| self.view.world.map.tiles[w.0].kind.is_type()) }

    pub(super) fn draw_leaves(&self, p: &mut Painter, zones: &mut Zones, side: Rect) {
        if !self.ready { return }
        let bar = rect(side.x + 1.0, side.y, side.w - 1.0, LEAVES);
        p.fill(bar, 0.0, color(0x101010));
        p.fill(rect(bar.x, bar.bottom() - 1.0, bar.w, 1.0), 0.0, EDGE);
        let (now, changed) = (self.leaf(), self.view.changed().len());
        let errors = self.checked.list.iter().filter(|p| p.level == Level::Error).count();
        let here = if self.view.about.is_some() { "Problem" } else if self.mode.is_some() { "Answer" } else if self.view.picked.len() > 1 { "Selected" } else { match self.view.selected.map(|id| self.view.plan.boxes[id].what) {
            None => "", Some(What::Folder) => "Folder", Some(What::File) => "File", Some(What::Member) => "Member", Some(What::Tile) if self.view.start_of(self.view.selected.unwrap_or(0)).is_some() => "Function", Some(What::Tile) if self.is_type() => "Type", Some(What::Tile) => "Code", Some(_) => "Type",
        } };
        let numbered = |name: &str, n: usize| if n > 0 { format!("{name} {n}") } else { name.into() };
        let all = [(Leaf::Here, here.to_string()), (Leaf::Overview, "Overview".into()), (Leaf::Folders, "Folders".into()), (Leaf::Problems, numbered("Problems", errors)), (Leaf::Changes, numbered("Changes", changed)), (Leaf::Notes, numbered("Notes", self.yours.notes().len())), (Leaf::Help, "?".into())];
        let long: Vec<f64> = all.iter().map(|(_, name)| if name.is_empty() { 0.0 } else { p.wide(Font::UiMedium, 12.5, name) }).collect();
        let many = long.iter().filter(|w| **w > 0.0).count() as f64;
        // many of them, with long numbers: a bit smaller
        let part = ((bar.w - 16.0 - many * 11.0) / long.iter().sum::<f64>().max(1.0)).min(1.0);
        let long: Vec<f64> = long.into_iter().map(|w| w * part).collect();
        let gap = ((bar.w - 16.0 - long.iter().sum::<f64>()) / many.max(1.0)).clamp(11.0, 22.0);
        let mut x = bar.x + 8.0;
        for ((leaf, name), wide) in all.into_iter().zip(long) {
            if name.is_empty() { continue }
            let r = rect(x, bar.y, wide + gap, bar.h);
            let hot = zones.add(p, r, Act::Leaf(leaf), Point::None, if leaf == Leaf::Help { "Help" } else { "" });
            let on = leaf == now;
            if on { p.fill(rect(r.x + gap / 2.0 - 3.0, r.bottom() - 3.0, wide + 6.0, 3.0), 1.5, ACCENT); }
            p.text(x + gap / 2.0, bar.y + bar.h / 2.0, Font::UiMedium, 12.5 * part, if on { crate::draw::ink::BRIGHT } else if leaf == Leaf::Problems && errors > 0 { GONE } else if hot { TEXT } else { DIM }, &name);
            x += wide + gap;
        }
    }

    // One line on top of the map: there's something in the code that can't be read yet, like when you're in the middle of typing it.
    // A click goes there
    pub(super) fn late(&self, p: &mut Painter, zones: &mut Zones, map: Rect) {
        let all = &self.view.world.map;
        let mut late = all.files.iter().enumerate().filter_map(|(n, f)| Some((n, f, f.late.as_ref()?)));
        let Some((number, file, one)) = late.next() else { return };
        let more = late.count();
        let more = if more > 0 { format!(" And {} more", crate::map::data::count(more, "file")) } else { String::new() };
        let words = p.cut(Font::Ui, 13.0, (map.w - 80.0).max(0.0), &format!("{}, line {}: {}.{more}", file.name, one.line, one.why));
        if words.is_empty() { return }
        let r = rect(map.x + (map.w - p.wide(Font::Ui, 13.0, &words) - 46.0) / 2.0, map.y + 12.0, p.wide(Font::Ui, 13.0, &words) + 46.0, 30.0);
        let tile = all.tiles.iter().enumerate().find_map(|(n, t)| self.view.plan.tiles[n].filter(|_| t.file == number && t.late));
        let act = tile.map_or(Act::None, |b| Act::Box(Some(b)));
        let hot = zones.add(p, r, act.clone(), Point::None, "This can’t be read yet, so that piece is still how it was before. Everything else is new");
        p.shadow(r, 8.0, 14.0, color(0).part(0.6));
        p.fill(r, 8.0, if hot && act != Act::None { crate::draw::ink::HOVER } else { crate::draw::ink::RAISED });
        p.border(r, 8.0, 1.0, GONE.part(0.7));
        p.dot(r.x + 17.0, r.y + 15.0, 3.5, GONE);
        p.text(r.x + 30.0, r.y + 15.0, Font::Ui, 13.0, TEXT, &words);
    }

    // on top of the map: it can't be read
    pub(super) fn warn(&self, p: &mut Painter, zones: &mut Zones, map: Rect) {
        if self.reading { return }
        if self.trouble.is_none() { return self.late(p, zones, map) }
        let (head, ink) = (if self.ready { "It can’t be read right now. This is the map from before." } else { "Strata can’t read this project." }, GONE);
        let button = "Try again";
        let wide = 560.0f64.min(map.w - 24.0).max(0.0);
        let mut why = self.trouble.as_ref().map(|why| flow(p, &[dim(why)], wide - 36.0)).unwrap_or_default();
        why.truncate(12);
        let high = 72.0 + if why.is_empty() { 0.0 } else { why.len() as f64 * 19.0 + 8.0 };
        let y = if self.ready { map.y + 14.0 } else { (map.y + map.h * 0.42 - high / 2.0).max(map.y + 14.0) };
        let r = rect(map.x + (map.w - wide) / 2.0, y, wide, high);
        p.shadow(rect(r.x, r.y + 6.0, r.w, r.h), 9.0, 24.0, color(0).part(0.7));
        let hot = zones.add(p, r, Act::Again, Point::None, "");
        p.fill(r, 9.0, if hot { crate::draw::ink::HOVER } else { crate::draw::ink::RAISED });
        p.border(r, 9.0, 1.5, ink);
        let middle = r.x + r.w / 2.0;
        p.squeezed(middle, r.y + 23.0, crate::draw::paint::Side::Middle, Font::UiBold, 13.5, r.w - 24.0, ink, head);
        write(p, &why, r.x + 18.0, r.y + 38.0, 19.0);
        p.squeezed(middle, r.bottom() - 23.0, crate::draw::paint::Side::Middle, Font::Ui, 13.5, r.w - 24.0, ACCENT, button);
    }

    pub(super) fn draw_header(&mut self, p: &mut Painter, zones: &mut Zones) {
        let bar = rect(0.0, 0.0, self.w, HEADER);
        zones.block(p, bar);
        p.fill(bar, 0.0, PANEL);
        p.fill(rect(0.0, HEADER - 1.0, self.w, 1.0), 0.0, EDGE);
        let middle = 19.5;
        let mut x = 10.0;
        for (sign, act, tip, can) in [("←", Act::Back, "Back (Backspace)", !self.history.is_empty()), ("→", Act::Forward, "Forward (Shift + Backspace)", !self.ahead.is_empty())] {
            x += button(p, zones, x, middle, sign, 7.0, if can { TEXT } else { TEXT.part(0.35) }, None, if can { act } else { Act::None }, tip) + 4.0;
        }
        x += button(p, zones, x, middle, "Whole map", 9.0, TEXT, None, Act::Box(None), "The whole map (F)") + 4.0;

        // from the right
        let mut right = self.w - 10.0;
        let wide = p.wide(Font::Ui, 13.0, "Search") + 18.0 + 24.0;
        right -= wide;
        let r = rect(right, middle - 13.75, wide, 27.5);
        if zones.add(p, r, Act::Search, Point::None, "") { p.fill(r, 5.0, crate::draw::ink::HOVER); }
        p.text(right + 9.0, middle, Font::Ui, 13.0, TEXT, "Search");
        key_cap(p, r.right() - 7.0, middle, "/");
        let wide = p.wide(Font::Ui, 13.0, "Note") + 18.0;
        right -= wide + 4.0;
        button(p, zones, right, middle, "Note", 9.0, TEXT, None, Act::NewNote, "A sticky note on the map (N)");
        if self.unsaved() {
            let wide = p.wide(Font::Ui, 13.0, "Save") + 22.0;
            right -= wide + 6.0;
            let r = rect(right, middle - 12.5, wide, 25.0);
            let over = zones.add(p, r, Act::Save, Point::None, "There’s something you didn’t save yet: code, notes, or moved boxes (Ctrl S on the map saves it all)");
            p.fill(r, 5.0, if over { color(0xA5C4F8) } else { ACCENT });
            p.text(right + 11.0, middle, Font::Ui, 13.0, DARK, "Save");
        }
        if self.yours.can_undo() || self.files.opened.last(true).is_some() {
            right -= p.wide(Font::Ui, 13.0, "Undo") + 22.0;
            button(p, zones, right, middle, "Undo", 9.0, TEXT, None, Act::Undo(true), "Undo the last thing you did, wherever that was (Ctrl Z)");
        }
        for (name, act, tip, on) in [("Tests", Act::Tests, "Show the tests, benchmarks and examples too (T)", self.tests), ("Move boxes", Act::Moving, "Drag boxes instead of the map (M). Or hold Shift while you drag", self.moving)] {
        let wide = p.wide(Font::Ui, 13.0, name) + 18.0 + 19.0;
        right -= wide + 4.0;
        let r = rect(right, middle - 13.75, wide, 27.5);
        let over = zones.add(p, r, act, Point::None, tip);
        let tick = rect(right + 9.0, middle - 6.5, 13.0, 13.0);
        if on {
            p.fill(tick, 2.5, ACCENT);
            p.path(&[(tick.x + 3.0, tick.y + 6.8), (tick.x + 5.4, tick.y + 9.2), (tick.x + 10.0, tick.y + 3.8)], 1.8, DARK, None);
        } else { p.fill(tick, 2.5, color(0x2B2B2B)); p.edge(tick, 2.5, color(if over { 0x9B9B9B } else { 0x757575 })); }
        p.text(right + 28.0, middle, Font::Ui, 13.0, TEXT, name);
        }

        let slow = self.updating.is_some_and(|t| self.now > t + SLOW);
        if self.ready && (slow || !self.state.0.is_empty()) {
            let words = p.cut(Font::Ui, 13.0, self.w * 0.45, if self.state.0.is_empty() { "Catching up…" } else { &self.state.0 });
            let wide = p.wide(Font::Ui, 13.0, &words);
            right -= wide + 14.0;
            p.text(right, middle, Font::Ui, 13.0, if self.state.1 { GONE } else { DIM }, &words);
            if self.state.1 { zones.add(p, rect(right, 6.0, wide, 27.0), Act::None, Point::None, &self.state.0); }
        }
        if !self.ready { return }
        // the path: what's selected, if you can see it. Or else what's in the middle
        x += 8.0;
        for (i, id) in self.crumbs().into_iter().enumerate() {
            let name = self.view.plan.boxes[id].name.clone();
            if x + p.wide(Font::Ui, 13.0, &name) + 24.0 > right { break }
            if i > 0 { x += p.text(x, middle, Font::Ui, 13.0, color(0x5E5E5E), "/"); }
            x += button(p, zones, x, middle, &name, 6.0, TEXT, None, Act::Box(Some(id)), "");
        }
    }

    pub fn crumbs(&self) -> Vec<Id> {
        let (view, plan) = (&self.view, &self.view.plan);
        let mut at = view.selected.filter(|&id| { let r = view.rect(id); self.mode.is_some() || !(r.x > view.w || r.y > view.h || r.right() < 0.0 || r.bottom() < 0.0) });
        if at.is_none() { at = view.hit(view.w / 2.0, view.h / 2.0).at.filter(|&id| plan.boxes[id].what != What::Folder || view.openness(id) >= 0.5); } // far out: you see everything
        let mut list: Vec<Id> = Vec::new();
        for id in at.into_iter().flat_map(|id| plan.up(id)) {
            let b = &plan.boxes[id];
            if b.what == What::Block || (b.what == What::Type && list.last().is_some_and(|&l| plan.boxes[l].name == b.name)) { continue }
            list.push(id);
        }
        list.reverse();
        list
    }
}
