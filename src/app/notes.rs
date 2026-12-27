use super::*;

// writing, dragging and drawing sticky notes

impl App {
    #[cfg(feature = "check")]
    pub fn notes(&self) -> usize { self.yours.notes().len() }
    #[cfg(feature = "check")]
    pub fn strange_note(&self) -> Option<String> { self.yours.notes().iter().find(|n| !n.fine()).map(|n| format!("{n:?}")) }
    #[cfg(feature = "check")]
    pub fn say_notes(&self) -> String { self.yours.notes().iter().enumerate().map(|(i, n)| { let s = n.spot(&self.view.plan, i); let at = self.view.to_screen(s.x, s.y); format!("at {:.0} {:.0}, wide {:.0}, high {:.0}, {:.2} big here, pending {}: {}\n", at.0, at.1, n.wide, n.high, s.k * self.view.camera.zoom, self.yours.pending(), n.first()) }).collect() }

    pub(super) fn new_note(&mut self, (x, y): (f64, f64)) {
        if !self.ready { return }
        // nothing of the project can be read: then there's nothing it could stick to
        if self.view.plan.folders.is_empty() { return self.say_short("The map is empty, so there’s nothing to put a note on") }
        self.written();
        self.show_graph();
        self.yours.step(self.tests);
        let (mx, my) = self.view.to_map(x, y);
        let mut note = Note { wide: WIDE, ink: self.yours.notes().last().map_or(0, |n| n.ink), ..Note::default() };
        note.stick(&self.view.plan, self.view.hit(x, y).at, mx, my, 1.0 / self.view.camera.zoom);
        self.writing = Some(Writing::new(self.yours.add_note(note), ""));
        self.light();
    }
    pub(super) fn write_note(&mut self, number: usize) {
        if self.writing.as_ref().is_some_and(|w| w.note == number) { return }
        self.written();
        self.show_graph();
        let Some(note) = self.yours.notes().get(number) else { return };
        self.writing = Some(Writing::new(number, &note.text));
        let far = note.spot(&self.view.plan, number).k * self.view.camera.zoom < FAR;
        self.yours.step(self.tests);
        if far { self.go_note(number); }
    }
    // done with it. Nothing in it? Then it's gone
    pub fn written(&mut self) {
        let Some(writing) = self.writing.take() else { return };
        self.clicked = None;
        self.yours.wrote(writing.note);
        self.light();
    }
    pub(super) fn go_note(&mut self, number: usize) {
        let Some(note) = self.yours.notes().get(number) else { return };
        let (spot, half) = (note.spot(&self.view.plan, number), note.wide / 2.0);
        let zoom = (1.0 / spot.k).min(4.0);
        self.remember();
        self.hide();
        self.show_graph();
        self.fly(Camera { x: spot.x + half / zoom, y: spot.y + 60.0 / zoom, zoom });
    }
    // it's kept while you type
    pub(super) fn wrote(&mut self) {
        let Some(w) = &self.writing else { return };
        let text = w.line.typed();
        self.yours.change_note(w.note, |note| note.text = text);
    }

    pub(super) fn draw_notes(&mut self, p: &mut Painter, zones: &mut Zones) {
        if !self.ready { return }
        p.layer = 4;
        if let (Some(at), Some(w)) = (self.clicked.take(), &mut self.writing) { w.click(at, &mut |s| p.wide(Font::Ui, 1.0, s)); }
        let last = self.writing.as_ref().map(|w| w.note);
        self.placed.clear();
        if let Some((number, bottom)) = self.hang.take() && let Some(note) = self.yours.notes().get(number) {
            let spot = note.spot(&self.view.plan, number);
            if let Some(b) = spot.on.map(|id| &self.view.plan.boxes[id]) { let y = (bottom - tall(p, note) * spot.k - b.y) / b.k; self.yours.change_note(number, |n| n.y = y); }
        }
        // the one you're writing is on top
        for number in (0..self.yours.notes().len()).filter(|&n| Some(n) != last).chain(last) {
            let Some(note) = self.yours.notes().get(number) else { continue };
            let spot = note.spot(&self.view.plan, number);
            // on the box you're dragging? Then it's above that one
            p.layer = if self.view.moving.zip(spot.on).is_some_and(|(m, on)| self.view.plan.up(on).any(|u| u == m.0)) { 5 } else { 4 };
            let mut at = self.view.to_screen(spot.x, spot.y);
            // it moves along with its box, also while you drag that
            if let Some(id) = spot.on { let (r, b) = (self.view.rect(id), &self.view.plan.boxes[id]); let still = self.view.to_screen(b.x, b.y); at = (at.0 + r.x - still.0, at.1 + r.y - still.1); }
            let writing = self.writing.as_mut().filter(|w| w.note == number);
            if let Some(it) = draw(p, zones, note, number, at, (spot.k * self.view.camera.zoom).min(BIGGEST), writing) {
                self.placed.insert(number, it.place);
                if let Some(caret) = it.caret { self.caret = caret; }
            }
        }
    }
    pub(super) fn key_in_note(&mut self, key: Press, held: Held) {
        let Some(w) = &mut self.writing else { return };
        let word = held.ctrl || held.alt;
        match key {
            Press::Escape => return self.written(),
            Press::Enter => w.line.write("\n", true),
            Press::Backspace => w.line.erase(word),
            Press::Delete => w.line.delete(),
            Press::Left => w.line.move_to(w.line.cursor.saturating_sub(1)),
            Press::Right => w.line.move_to(w.line.cursor + 1),
            Press::Up | Press::Down => w.step(key == Press::Down),
            Press::Home | Press::End => w.edge(key == Press::End),
            Press::Char('a') if held.ctrl => w.line.all = !w.line.text.is_empty(),
            Press::Char('v') if held.ctrl => self.wishes.push(Wish::Paste),
            Press::Char('c') if held.ctrl => { let text = w.line.typed(); self.wishes.push(Wish::Copy(text)); }
            Press::Char('z') if held.ctrl => return self.undo(!held.shift),
            Press::Char('s') if held.ctrl => return self.act(Act::Save),
            _ => {}
        }
        self.wrote();
    }
}
