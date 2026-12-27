use super::*;

// You write in a piece of code right on the map: where the cursors are, and which place in it that is. What it says comes from
// whoever has the text

#[derive(Default)]
pub struct Carets {
    pub tile: usize,
    pub row: usize, // the one you're in
    pub marks: Vec<(usize, f64, f64, Color)>, // below the letters: a row, from which column, how many, and the color
    pub at: Vec<(usize, usize)>, // row and column
    pub main: (usize, usize),
    pub half: String, // a letter that isn't finished yet
    pub seen: bool, // they blink
}

// how it looked before the map changed
pub struct Seen { plan: Rc<Plan>, places: Vec<Rect>, open: Vec<Option<f64>>, aside: Vec<f64> }

impl View {
    // which row and column of this box that is. It can also be outside of it
    pub fn cell(&self, id: Id, x: f64, y: f64) -> (f64, f64) {
        let (r, zoom) = (self.rect(id), self.scale(id));
        (((y - r.y) / zoom - TOP) / LINE, ((x - r.x) / zoom - PAD) / self.char_width)
    }
    // and where that is on the screen, when nothing moves anymore
    pub fn spot(&self, id: Id, (row, column): (usize, usize)) -> Rect {
        let b = &self.plan.boxes[id];
        self.on_screen(b.x + (PAD + column as f64 * self.char_width) * b.k, b.y + (TOP + row as f64 * LINE) * b.k, 2.0 * b.k, LINE * b.k)
    }

    pub fn seen_now(&self) -> Seen { Seen { places: (0..self.plan.boxes.len()).map(|id| self.rect(id)).collect(), open: self.open.clone(), aside: self.aside.clone(), plan: self.plan.clone() } }
    // Everything glides from where you saw it to where it is now. Also when it was still on its way
    // `pen`: you write in that one, so it's as big as it has to be right away, and what's around it too. Or you'd write outside of it
    pub fn come_from(&mut self, before: &Seen, pen: Option<Id>, now: f64) {
        let plan = self.plan.clone();
        let grows: Vec<Id> = pen.into_iter().flat_map(|id| plan.up(id)).collect();
        let places = plan.boxes.iter().enumerate().map(|(id, b)| {
            let Some(old) = before.plan.find(plan.key(id)) else { return rect(b.x, b.y, b.w, b.h) };
            (self.open[id], self.aside[id], self.seen[id]) = (before.open[old], before.aside[old], self.frame);
            let (r, zoom) = (before.places[old], self.camera.zoom);
            let (x, y) = self.to_map(r.x, r.y);
            let (w, h) = (r.w / zoom, r.h / zoom);
            if grows.contains(&id) { rect(x, y, w.max(b.w), h.max(b.h)) } else { rect(x, y, w, h) }
        }).collect();
        (self.was, self.eased) = (Some((places, now)), 0.0);
    }

    // the cursors, on top of the letters
    pub(super) fn draw_carets(&self, p: &mut Painter, carets: &Carets, r: Rect, zoom: f64, alpha: f64) {
        let place = |(row, column): (usize, usize)| rect(r.x + (PAD + column as f64 * self.char_width) * zoom, r.y + (TOP + row as f64 * LINE) * zoom, 2.0 * zoom.max(0.75), LINE * zoom);
        if !carets.half.is_empty() {
            let (at, size) = (place(carets.main), FONT * zoom);
            let wide = p.wide(Font::Code, size, &carets.half);
            p.fill(rect(at.x, at.y, wide, at.h), 0.0, color(0x2B2B2B).part(alpha));
            p.text(at.x, at.y + at.h / 2.0, Font::Code, size, WHITE.part(alpha), &carets.half);
            p.fill(rect(at.x, at.bottom() - 2.0, wide, 1.0), 0.0, WHITE.part(alpha));
        } else if carets.seen { for &at in &carets.at { let at = place(at); p.fill(rect(at.x - at.w / 2.0, at.y + zoom, at.w, at.h - 2.0 * zoom), 0.0, ACCENT.part(alpha)); } }
    }
}
