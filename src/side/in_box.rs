use std::collections::HashMap;
use std::ops::Range;

use crate::draw::ink::{ACCENT, BRIGHT, DARK, HOVER, TEXT};
use crate::draw::paint::{color, Painter, Rect, rect};
use crate::edit::{code as rust, Cursor, Cursors};
use crate::edit::buffer::Buffer;
use crate::edit::pen::Pen;
use crate::map::draft::Draft;
use crate::map::world::World;
use crate::side::file_view::{CHOSEN, Files, Open, Pencil};
use crate::text::{Span, Text};
use crate::ui::{Act, Point, Zones};
use crate::view::View;
use crate::view::layout::{Id, LINE, PAD, TOP};
use crate::view::writing::Carets;

// Writing in a piece of code right on the map. It's the same text as in the File View, with the same cursors and the same undo. Only it has
// no tab, and it can't go outside of its piece

// where a line and a column of the text are in the box, and the other way around
struct Piece<'a> { text: &'a Buffer, look: &'a Text, span: &'a Span, first: usize, last: usize }

impl Piece<'_> {
    fn lead(&self, line: usize) -> usize { self.look.lead(self.text, self.span, line) }
    fn cell(&self, at: usize) -> (usize, usize) { let line = self.text.line_of(at); (line.saturating_sub(self.first), self.text.column(at).saturating_sub(self.lead(line))) }
    // above it is its beginning, and below it its end
    fn place(&self, (row, column): (f64, f64)) -> usize {
        if row < 0.0 { return self.span.range.start }
        let line = self.first + row as usize;
        if line > self.last { return self.span.range.end }
        self.text.place(line, (column + 0.5).max(0.0) as usize + self.lead(line))
    }
}

impl Files {
    fn piece_of(&self, one: &Open, tile: usize) -> Option<Piece<'_>> {
        let file = self.opened.get(&one.path)?;
        let (text, look) = (&file.doc.text, file.look.as_ref()?);
        let span = look.span(tile)?;
        Some(Piece { text, look, span, first: text.line_of(span.range.start), last: text.line_of(span.range.end) })
    }
    fn boxed(&self, id: u64) -> Option<(Id, Piece<'_>, &Open, usize)> { self.boxed_in(None, id) }
    fn boxed_in(&self, view: Option<&View>, id: u64) -> Option<(Id, Piece<'_>, &Open, usize)> {
        let one = self.one(id)?;
        let tile = one.tile?;
        let at = match view { Some(view) => view.plan.tiles.get(tile).copied().flatten()?, None => 0 };
        Some((at, self.piece_of(one, tile)?, one, tile))
    }
    pub fn tile(&self, id: u64) -> Option<usize> { self.one(id)?.tile }

    // You write in this one from now on. `at`: which row and column of its box. None: that can't be, `opened` said why. Or it isn't in its file
    // anymore
    pub fn write_in_box(&mut self, world: &World, tile: usize, at: (f64, f64)) -> Option<u64> {
        let path = world.map.files[world.map.tiles[tile].file].path.clone();
        if !self.opened.open(world, &path) { return None }
        let id = self.add(path).id;
        let (at, within) = match self.one(id).and_then(|one| self.piece_of(one, tile)) { Some(piece) => (piece.place(at), piece.span.range.clone()), None => { self.list.retain(|o| o.id != id); return None } };
        let one = self.one_mut(id)?;
        (one.tile, one.on) = (Some(tile), Cursors::one(Cursor::at(at)));
        one.on.within = Some(within);
        Some(id)
    }
    pub fn leave_box(&mut self, id: u64) { self.list.retain(|o| o.id != id || o.tile.is_none()); }
    // the same cursors, in another tab of this file
    pub fn take_over(&mut self, id: u64, on: Cursors) { if let Some(one) = self.one_mut(id) { (one.on, one.on.within, one.came, one.follow) = (on, None, true, true); } }
    // the text knows best where a piece is
    pub(super) fn stay_inside(&mut self, path: &str) {
        let Some(look) = self.opened.get(path).and_then(|f| f.look.as_ref()) else { return };
        for one in self.list.iter_mut().filter(|o| o.path == path) {
            let Some(span) = one.tile.and_then(|t| look.span(t)).filter(|s| Some(&s.range) != one.on.within.as_ref()) else { continue };
            one.on.within = Some(span.range.clone());
            let (list, main) = (one.on.list.clone(), one.on.main);
            one.on.set(list, main);
        }
    }
    // the map is another one: which tile is it now
    pub(super) fn find_tiles(&mut self) {
        let found: Vec<(u64, Option<(usize, Range<usize>)>)> = self.list.iter().filter(|o| o.tile.is_some()).map(|one| {
            let look = self.opened.get(&one.path).and_then(|f| f.look.as_ref());
            // everything in it can be gone, and then there are two pieces at this place: the one you were in begins where it began
            let from = one.on.within.as_ref().map(|r| r.start);
            let span = look.and_then(|l| l.spans.iter().find(|s| Some(s.range.start) == from).or_else(|| l.span_at(one.on.main().to)));
            (one.id, span.map(|s| (s.tile, s.range.clone())))
        }).collect();
        for (id, span) in found {
            let Some(one) = self.one_mut(id) else { continue };
            match span {
                Some((tile, range)) => { (one.tile, one.on.within) = (Some(tile), Some(range)); let (list, main) = (one.on.list.clone(), one.on.main); one.on.set(list, main); }
                None => self.leave_box(id),
            }
        }
    }

    // --- for the map

    // every piece that isn't on the map the way it is now
    pub fn drafts(&self, world: &World) -> HashMap<usize, Draft> {
        self.opened.all().filter_map(|f| Some((&f.doc.text, f.look.as_ref()?))).flat_map(|(text, look)| look.spans.iter().filter_map(|s| Some((s.tile, look.draft(world, text, s)?)))).collect()
    }
    pub(super) fn cell_in_box(&self, view: &View, id: u64, x: f64, y: f64) -> Option<(usize, usize)> {
        let (at, piece, one, _) = self.boxed_in(Some(view), id)?;
        let (row, column) = view.cell(at, x - one.frame.x, y - one.frame.y);
        let line = piece.first + row.max(0.0) as usize;
        Some((line.min(piece.last), (column + 0.5).max(0.0) as usize + piece.lead(line.min(piece.last))))
    }
    // a line of the file, and a column in it. Also where there's nothing
    pub(super) fn spot_of(&self, view: &View, id: u64, x: f64, y: f64) -> Option<(f64, f64)> {
        let (at, piece, one, _) = self.boxed_in(Some(view), id)?;
        let (row, column) = view.cell(at, x - one.frame.x, y - one.frame.y);
        let line = piece.first as f64 + row.floor();
        (row >= 0.0 && line <= piece.last as f64).then(|| (line, column.floor() + piece.lead(line as usize) as f64))
    }
    pub(super) fn place_in_box(&self, view: &View, id: u64, x: f64, y: f64) -> Option<usize> {
        let (at, piece, one, _) = self.boxed_in(Some(view), id)?;
        Some(piece.place(view.cell(at, x - one.frame.x, y - one.frame.y)))
    }
    // where the cursor is on the screen, on the map
    pub fn caret_in_box(&self, view: &View, id: u64) -> Option<Rect> { let (at, piece, one, _) = self.boxed_in(Some(view), id)?; Some(view.spot(at, piece.cell(one.on.main().to))) }
    // Did the cursor move since the last time? Then you want to see it
    pub fn moved_in_box(&mut self, id: u64) -> bool { self.one_mut(id).is_some_and(|o| std::mem::take(&mut o.follow)) }
    // the map is here
    pub fn sit(&mut self, id: u64, map: Rect) { if let Some(one) = self.one_mut(id) { one.frame = map; } }

    pub fn carets(&self, id: u64, pencil: &Pencil) -> Option<Carets> {
        let (_, piece, one, tile) = self.boxed(id)?;
        let (text, main) = (piece.text, one.on.main());
        let mut marks = Vec::new();
        let mut mark = |r: Range<usize>, ink| for line in text.line_of(r.start).max(piece.first)..=text.line_of(r.end).min(piece.last) {
            let (start, end) = (text.start(line).max(r.start), text.end(line).min(r.end));
            let (a, b) = (piece.cell(start.min(end)).1, piece.cell(end.max(start.min(end))).1);
            // the end of the line is selected too: you see a bit of it
            marks.push((line - piece.first, a as f64, (b - a) as f64 + if r.end > text.end(line) { 0.5 } else { 0.0 }, ink));
        };
        for c in one.on.list.iter().filter(|c| !c.empty()) { mark(c.range(), CHOSEN.part(0.55)); }
        // the bracket you're at, and the one that belongs to it
        if main.empty() {
            let pair = [Some(main.to), text.before(main.to).map(|c| main.to - c.len_utf8())].into_iter().flatten().filter(|&at| text.after(at).is_some_and(|c| rust::closes(c).or(rust::opens(c)).is_some())).find_map(|at| Some([at, rust::partner(text.all(), at)?]));
            for at in pair.into_iter().flatten().filter(|at| piece.span.range.contains(at)) { mark(at..at + 1, color(0xFFFFFF).part(0.2)); }
        }
        Some(Carets { tile, row: piece.cell(main.to).0, marks, at: one.on.list.iter().map(|c| piece.cell(c.to)).collect(), main: piece.cell(main.to), half: pencil.half.into(), seen: pencil.caret })
    }
    #[cfg(feature = "check")]
    pub(super) fn spot_in_box(&self, view: &View, id: u64, row: usize, column: usize) -> Option<(f64, f64)> { let (at, piece, one, _) = self.boxed_in(Some(view), id)?; let r = view.spot(at, (row.min(piece.last - piece.first + 1) - 1, column - 1)); Some((r.x + one.frame.x + 0.5, r.y + r.h / 2.0 + one.frame.y)) }
    #[cfg(feature = "check")]
    pub fn strange_box(&self, id: u64) -> Option<String> {
        let Some((_, piece, one, tile)) = self.boxed(id) else { return Some(format!("you write in a box that isn't there: {:?}", self.one(id).map(|o| (&o.path, o.tile)))) };
        (one.on.within.as_ref() != Some(&piece.span.range)).then(|| format!("{}: tile {tile} is {:?}, and you can write in {:?}", one.path, piece.span.range, one.on.within))
    }

    // --- and what's undone from the map

    // Undoes the last thing in this file, wherever it was. Gives back what that was, and where
    pub fn undo_in_place(&mut self, view: &View, path: &str, back: bool, now: f64) -> Option<(String, usize, Option<usize>)> {
        let mut on = Cursors::default();
        let name = Pen { doc: &mut self.opened.get_mut(path)?.doc, on: &mut on, now }.undo(back)?;
        self.moved(&view.world, path, None, now);
        let file = self.opened.get(path)?;
        let (look, at) = (file.look.as_ref()?, on.main().to);
        Some((name, look.saved(file.doc.text.line_of(at)), look.span_at(at).map(|s| s.tile)))
    }
    pub fn name_of(path: &str) -> &str { path.rsplit('/').next().unwrap_or(path) }
}

// On top of the box you write in: a pen, and all of its file. `r`: the box, `map`: what you see of the map. Both on the map
pub fn draw_pen(p: &mut Painter, zones: &mut Zones, id: u64, r: Rect, map: Rect, unsaved: bool) {
    // everything in it is text to click in
    zones.add(p, r, Act::Write(id), Point::None, "");
    let (each, high) = (30.0, 26.0);
    let wide = each * 2.0 + if unsaved { 16.0 } else { 0.0 };
    let bar = rect((r.right() - wide).max(r.x).clamp(6.0, (map.w - wide - 6.0).max(6.0)).round(), (r.y - high - 6.0).clamp(6.0, (map.h - high - 6.0).max(6.0)).round(), wide, high);
    if r.right() < 0.0 || r.bottom() < 0.0 || r.x > map.w || r.y > map.h { return }
    zones.block(p, bar);
    p.shadow(rect(bar.x, bar.y + 3.0, bar.w, bar.h), 6.0, 14.0, color(0).part(0.7));
    p.fill(bar, 6.0, color(0x242424));
    let middle = bar.y + high / 2.0;
    if unsaved { p.dot(bar.x + 12.0, middle, 3.5, BRIGHT); }
    let mut tool = |p: &mut Painter, n: f64, act: Act, tip: &str| {
        let place = rect(bar.right() - each * n, bar.y, each, high);
        if zones.add(p, place, act, Point::None, tip) { p.fill(place, 6.0, HOVER); }
        (place.x + each / 2.0, middle)
    };
    let (x, y) = tool(p, 2.0, Act::Stop, "You’re writing in here. Click, or Esc, to stop. Ctrl S saves it");
    // a pen: from its tip to its end
    let at = |along: f64, side: f64| (x - 6.5 + (along + side) * std::f64::consts::FRAC_1_SQRT_2, y + 6.5 - (along - side) * std::f64::consts::FRAC_1_SQRT_2);
    p.path(&[at(0.0, 0.0), at(4.0, -2.3), at(17.0, -2.3), at(17.0, 2.3), at(4.0, 2.3), at(0.0, 0.0)], 1.4, ACCENT, None);
    p.path(&[at(13.5, -2.3), at(13.5, 2.3)], 1.4, ACCENT, None);
    // to every corner: bigger
    let (x, y) = tool(p, 1.0, Act::Widen, "The whole file, at the same place");
    for (dx, dy) in [(1.0, -1.0), (-1.0, 1.0)] {
        p.path(&[(x + dx * 1.5, y + dy * 1.5), (x + dx * 5.5, y + dy * 5.5)], 1.4, TEXT, None);
        p.path(&[(x + dx * 1.5, y + dy * 5.5), (x + dx * 5.5, y + dy * 5.5), (x + dx * 5.5, y + dy * 1.5)], 1.4, TEXT, None);
    }
    p.edge(bar, 6.0, DARK.part(0.6));
}

// so much room there has to be around the cursor
pub fn near(caret: Rect, map: Rect) -> (f64, f64) {
    let (side, up) = ((PAD * 5.0).min(map.w / 4.0), (TOP + LINE * 2.0).min(map.h / 4.0));
    let far = |from: f64, to: f64, room: f64, least: f64| if from < least { from - least } else if to > room - least { to - room + least } else { 0.0 };
    (far(caret.x, caret.right(), map.w, side), far(caret.y, caret.bottom(), map.h, up))
}
