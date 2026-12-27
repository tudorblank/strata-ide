use crate::draw::motion::ease;
use super::*;

// where you look at the map from, and how you fly from one place to another

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Camera { pub x: f64, pub y: f64, pub zoom: f64 } // the middle of the view, on the map

pub(super) struct Flight { from: Camera, to: Camera, start: f64, time: f64, way: Way, wide: f64 } // `wide`: the view, when it left. That can change on the way
pub(super) enum Way { Straight { w0: f64, sign: f64, long: f64 }, Arc { w0: f64, r0: f64, d: f64, long: f64 } }
const RHO: f64 = 1.3;

impl View {
    pub fn resize(&mut self, w: f64, h: f64) {
        (self.w, self.h) = (w.max(50.0), h.max(50.0));
        self.fit = self.fit_zoom();
        self.keep(false);
    }
    pub(super) fn fit_zoom(&self) -> f64 { if self.plan.w > 0.0 { ((self.w - 60.0).max(20.0) / self.plan.w).min((self.h - 60.0).max(20.0) / self.plan.h) } else { 1.0 } }

    pub fn to_map(&self, x: f64, y: f64) -> Point { let c = self.camera; ((x - self.w / 2.0) / c.zoom + c.x, (y - self.h / 2.0) / c.zoom + c.y) }
    pub fn to_screen(&self, x: f64, y: f64) -> Point { let c = self.camera; ((x - c.x) * c.zoom + self.w / 2.0, (y - c.y) * c.zoom + self.h / 2.0) }
    pub(super) fn on_screen(&self, x: f64, y: f64, w: f64, h: f64) -> Rect { let (sx, sy) = self.to_screen(x, y); rect(sx, sy, w * self.camera.zoom, h * self.camera.zoom) }

    pub fn zoom_at(&mut self, x: f64, y: f64, factor: f64) {
        let (mx, my) = self.to_map(x, y);
        // code never gets bigger than four times its size
        let over = self.plan.folders.iter().map(|&f| &self.plan.boxes[f]).find(|f| rect(f.x, f.y, f.w, f.h).has(mx, my));
        let most = (4.0 / over.map_or(1.0, |f| f.k)).max(self.fit * 2.0);
        let c = &mut self.camera;
        c.zoom = (self.fit * 0.6).max(if factor > 1.0 { c.zoom.max(most.min(c.zoom * factor)) } else { c.zoom * factor });
        c.x = mx - (x - self.w / 2.0) / c.zoom;
        c.y = my - (y - self.h / 2.0) / c.zoom;
        self.keep(factor > 1.0);
    }

    // so many pixels further, at the same zoom
    pub fn scroll(&mut self, dx: f64, dy: f64) {
        let c = &mut self.camera;
        (c.x, c.y) = (c.x + dx / c.zoom, c.y + dy / c.zoom);
        self.keep(false);
    }

    // never lost: the middle of the screen stays on the map, and zooming in never ends between two boxes
    pub fn keep(&mut self, zoomed: bool) {
        let plan = self.plan.clone();
        let c = &mut self.camera;
        c.x = c.x.min(plan.w).max(0.0);
        c.y = c.y.min(plan.h).max(0.0);
        if !zoomed { return }
        // the closest folder, in there the closest file... down to the code
        let mut list = &plan.folders;
        while !list.is_empty() {
            let mut best: Option<(f64, f64, f64, f64, Id)> = None;
            for &id in list {
                let b = &plan.boxes[id];
                // how far it has to come to be a fifth of the way in, or whole
                let (wide, high) = ((self.w * 0.2 / c.zoom).min(b.w), (self.h * 0.2 / c.zoom).min(b.h));
                let (half_w, half_h) = (self.w / 2.0 / c.zoom, self.h / 2.0 / c.zoom);
                let x = (b.x + wide - c.x - half_w).max(0.0) + (b.x + b.w - wide - c.x + half_w).min(0.0);
                let y = (b.y + high - c.y - half_h).max(0.0) + (b.y + b.h - high - c.y + half_h).min(0.0);
                let far = x.hypot(y);
                let middle = (b.x - c.x).max(0.0).max(c.x - b.x - b.w).hypot((b.y - c.y).max(0.0).max(c.y - b.y - b.h));
                if best.is_none_or(|o| far < o.0 || (far == o.0 && middle < o.1)) { best = Some((far, middle, x, y, id)); }
            }
            let Some((_, _, x, y, id)) = best else { return };
            c.x += x;
            c.y += y;
            list = &plan.boxes[id].children;
        }
    }

    // how to look at a box so it can be read
    pub fn aim(&self, id: Option<Id>) -> Camera {
        let (w, h) = (self.w, self.h - self.below);
        let plan = &*self.plan;
        let mut to = match id {
            None => Camera { x: plan.w / 2.0, y: plan.h / 2.0, zoom: self.fit },
            Some(id) => match plan.boxes[id].what {
                What::Member => { // the whole type, so you see who uses it
                    let tile = plan.boxes[id].parent.unwrap_or(id);
                    let block = plan.boxes[tile].parent.filter(|&p| plan.boxes[p].what == What::Block);
                    self.readable(block.and_then(|b| plan.boxes[b].parent).unwrap_or(tile), 0.8, 1.15, w, h)
                }
                What::Tile => self.readable(id, 0.8, 1.25, w, h),
                what => {
                    // a small folder has empty space around its files: look at the files
                    let b = &plan.boxes[id];
                    let all = self.around(&b.children);
                    let edge = if what == What::Folder { 60.0 } else { 20.0 } * b.k;
                    let (wide, high) = (all.w + edge * 2.0, all.bottom() - b.y + edge);
                    let mut zoom = ((w - 60.0).max(20.0) / wide).min((h - 60.0).max(20.0) / high).min(1.25 / b.k);
                    if what == What::Folder { zoom = zoom.max(self.fit * 1.7); }
                    Camera { x: all.x + all.w / 2.0, y: b.y + high / 2.0, zoom }
                }
            },
        };
        to.zoom = to.zoom.max(1e-6);
        to.y += self.below / 2.0 / to.zoom;
        to
    }

    // on the map: what's around all of these
    pub(super) fn around(&self, ids: &[Id]) -> Rect {
        let all = ids.iter().map(|&i| &self.plan.boxes[i]);
        let (x, y) = (all.clone().map(|b| b.x).fold(f64::MAX, f64::min), all.clone().map(|b| b.y).fold(f64::MAX, f64::min));
        rect(x, y, all.clone().map(|b| b.x + b.w).fold(f64::MIN, f64::max) - x, all.map(|b| b.y + b.h).fold(f64::MIN, f64::max) - y)
    }

    // big enough to read. Doesn't fit? Then its top left corner
    fn readable(&self, id: Id, least: f64, most: f64, w: f64, h: f64) -> Camera {
        let b = &self.plan.boxes[id];
        let zoom = (most / b.k).min((least / b.k).max(((w - 80.0) / b.w).min((h - 80.0) / b.h)));
        let (wide, high) = (b.w * zoom > w - 80.0, b.h * zoom > h - 80.0);
        Camera { zoom, x: if wide { b.x + (w / 2.0 - 40.0) / zoom } else { b.x + b.w / 2.0 }, y: if high { b.y + (h / 2.0 - 40.0) / zoom } else { b.y + b.h / 2.0 } }
    }

    // so that all of these are on screen
    pub fn aim_all(&self, ids: &[Id]) -> Camera {
        let k = |ids: &[Id]| ids.iter().map(|&i| self.plan.boxes[i].k).fold((f64::MAX, 0.0f64), |(a, b), k| (a.min(k), b.max(k)));
        let look = |ids: &[Id]| {
            let all = self.around(ids);
            Camera { x: all.x + all.w / 2.0, y: all.y + all.h / 2.0, zoom: ((self.w - 80.0).max(20.0) / all.w).min((self.h - 80.0).max(20.0) / all.h).min(1.25 / k(ids).1) }
        };
        let aim = look(ids);
        if aim.zoom * k(ids).0 >= 0.4 { return aim }
        // that far out you only see files, so then those have to fit
        look(&ids.iter().map(|&i| self.plan.file_of(i)).collect::<Vec<_>>())
    }

    // out, across and in again, so you see where you're going (van Wijk's smooth zoom)
    pub fn fly(&mut self, to: Camera, now: f64) {
        // it can be from an older, bigger map
        let to = Camera { x: to.x.min(self.plan.w).max(0.0), y: to.y.min(self.plan.h).max(0.0), ..to };
        let from = self.camera;
        let (w0, w1) = (self.w / from.zoom, self.w / to.zoom);
        let d = (to.x - from.x).hypot(to.y - from.y);
        let way = if d < 1e-3 * w0 {
            Way::Straight { w0, sign: if w1 < w0 { -1.0 } else { 1.0 }, long: (w1 / w0).ln().abs() / RHO }
        } else {
            let b = |w: f64, sign: f64| (w1 * w1 - w0 * w0 + sign * RHO.powi(4) * d * d) / (2.0 * w * RHO * RHO * d);
            let r = |b: f64| -b.asinh();
            let (r0, r1) = (r(b(w0, 1.0)), r(b(w1, -1.0)));
            Way::Arc { w0, r0, d, long: (r1 - r0) / RHO }
        };
        let long = match way { Way::Straight { long, .. } | Way::Arc { long, .. } => long };
        if !long.is_finite() { self.camera = to; self.flight = None; return }
        self.flight = Some(Flight { from, to, start: now, time: (150.0 + long * 80.0).min(360.0), way, wide: self.w });
    }

    pub fn stop(&mut self) { self.flight = None; }
    // it's there at once
    pub fn land(&mut self) { if let Some(f) = self.flight.take() { self.camera = f.to; } }
    pub fn flies(&self) -> bool { self.flight.is_some() }

    pub(super) fn flying(&mut self, now: f64) -> bool {
        let Some(f) = &self.flight else { return false };
        let t = ((now - f.start) / f.time).clamp(0.0, 1.0);
        if t >= 1.0 { self.camera = f.to; self.flight = None; return false }
        let eased = ease(t);
        let (u, w) = match f.way {
            Way::Straight { w0, sign, long } => (0.0, w0 * (sign * RHO * eased * long).exp()),
            Way::Arc { w0, r0, d, long } => {
                let s = eased * long;
                (w0 / (RHO * RHO) * (r0.cosh() * (RHO * s + r0).tanh() - r0.sinh()) / d, w0 * r0.cosh() / (RHO * s + r0).cosh())
            }
        };
        self.camera = Camera { x: f.from.x + (f.to.x - f.from.x) * u, y: f.from.y + (f.to.y - f.from.y) * u, zoom: f.wide / w };
        true
    }
}
