use super::*;

// the boxes: each step inside is clearly lighter, and code is dark again. Every box has a line around it, and a file and a type a bar with their name

// each step inside is clearly lighter, and code is dark again. Every box has a line around it, and a file and a type a bar with their name
pub(super) const GROUND: Color = color(0x090909);
const DOTS: Color = color(0x333333);
const GRID: f64 = 26.0; // this far from each other, up to twice that
const FOLDER: (u32, u32) = (0x191919, 0x5E5E5E);
const FILE: (u32, u32) = (0x272727, 0x747474);
pub(super) const TYPE: (u32, u32) = (0x353535, 0x686868);
const CODE: (u32, u32) = (0x0F0F0F, 0x505050);
const CONSTS: u32 = 0x3F2335; // the parts of a type and of a file
const MEMBERS: u32 = 0x353A20;
const FUNCTIONS: u32 = 0x202C40;
const SPLIT: Color = color(0x7E7E7E); // between two of those
const AROUND: Color = color(0xACACAC); // what's around the box you point at
const BESIDE: Color = color(0x8E8E8E); // and what's next to it

pub(super) const ASIDE: f64 = 0.5; // how much is left of a name that has nothing to do with it

const ROW: f64 = 1.18; // how far apart the rows of a name are

// default_types.rs -> default_, types.rs: a long name on several rows, none wider than `room` if that's possible
pub(super) fn rows(name: &str, room: f64, mut wide: impl FnMut(&str) -> f64) -> Vec<&str> {
    let letters: Vec<(usize, char)> = name.char_indices().collect();
    let cut = |w: &[(usize, char)]| -> Option<usize> {
        let ((a, before), (b, after)) = (w[0], w[1]);
        if matches!(before, '_' | '-' | '/' | ' ' | ':') && !matches!(after, '_' | ':') { return Some(b) }
        if after == '.' && a > 0 { return Some(b) }
        (before.is_lowercase() && after.is_uppercase()).then_some(b) // DirEntry
    };
    let cuts: Vec<usize> = letters.windows(2).filter_map(cut).chain([name.len()]).collect();
    let (mut out, mut from, mut last) = (Vec::new(), 0, 0);
    for to in cuts {
        if last > from && wide(&name[from..to]) > room { out.push(&name[from..last]); from = last; }
        last = to;
    }
    out.push(&name[from..]);
    out
}

fn section_color(section: Section) -> Color { match section { Section::Consts => COLORS[crate::map::code::VALUE], Section::Members => COLORS[crate::map::code::MEMBER], Section::Functions => COLORS[crate::map::code::FN] } }

pub fn wrap(p: &mut Painter, text: &str, font: Font, size: f64, room: f64, joint: &str) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split(joint) {
        let Some(last) = lines.last_mut() else { break };
        if last.is_empty() { last.push_str(word); continue }
        let next = format!("{last}{joint}{word}");
        if p.wide(font, size, &next) > room { lines.push(word.to_string()); } else { *last = next; }
    }
    lines
}

impl View {
    pub(super) fn draw_box(&mut self, p: &mut Painter, id: Id, alpha: f64) {
        let r = self.rect(id);
        if r.x > self.w || r.y > self.h || r.right() < 0.0 || r.bottom() < 0.0 || alpha < 0.01 { return }
        let plan = self.plan.clone();
        let b = &plan.boxes[id];
        if self.lift == 0 && self.moving.is_some_and(|m| m.0 == id) { return } // it's in your hand, and drawn on top of everything
        if b.what == What::Tile { p.layer = COVER + self.lift; self.draw_tile(p, id, r, alpha); return }

        let open = self.openness(id);
        p.layer = BOXES + self.lift;
        self.shape(p, id, r, alpha);
        if b.what == What::Folder && self.lines.is_empty() { self.file_arrows(p, id, open); }
        if open < 1.0 {
            p.layer = COVER + self.lift;
            self.shape(p, id, r, alpha * (1.0 - open));
            // nothing we asked about is in here: it steps back
            self.face(p, id, r, alpha * (1.0 - open) * self.away(id), open);
        }
        if open <= 0.0 { return }

        // its name on top
        p.layer = BOXES + self.lift;
        let (strip, scale) = (b.header * self.camera.zoom, self.scale(id));
        let folder = b.what == What::Folder;
        // the bar its name is on
        if matches!(b.what, What::File | What::Type) && strip >= 7.0 {
            let round = 8.0f64.min(10.0 * scale.max(0.25)).min(r.h / 3.0);
            p.inside(rect(r.x, r.y, r.w, strip * 0.92), |p| p.fill(rect(r.x, r.y, r.w, strip + round), round, color(0xFFFFFF).part(alpha * open * 0.085)));
        }
        p.layer = COVER + self.lift; // above the arrows of what you selected
        // a type is a part of its file, so its name is never as big as the file's
        let size = match b.what {
            What::Block => 12.0 * scale,
            What::Type => {
                let file = b.parent.map_or(strip, |up| plan.boxes[up].header * self.camera.zoom);
                (strip * 0.55).min(file * 0.36).min(15.0).max(if strip >= 9.0 { 8.0 } else { 0.0 })
            }
            _ => 22.0f64.min(strip * 0.5).max(if strip >= 8.5 { 10.5 } else { 0.0 }),
        };
        if size >= if folder { 11.0 } else { 6.0 } {
            let font = if folder || b.what == What::File { Font::UiBold } else { Font::CodeBold };
            let middle = r.y + strip / 2.0;
            // a small folder has empty space around its files: the name goes right above them
            let left = if folder { b.children.iter().map(|&c| self.rect(c).x).fold(f64::MAX, f64::min) } else { r.x + if b.what == What::File { 18.0 } else { 12.0 } * scale };
            let seen = alpha * open;
            match b.section {
                Some(section) => {
                    let after = left + p.wide(font, size, section.word()) + p.wide(font, size, " ");
                    p.squeezed(left, middle, Side::Left, font, size, r.w, section_color(section).part(seen), section.word());
                    if b.name != section.word() { p.text(after, middle, Font::Code, size, GREY.part(seen), &b.name); }
                }
                None => p.squeezed(left, middle, Side::Left, font, size, r.w, color(0xE7E7E7).part(seen), &b.name),
            }
            if !b.note.is_empty() && size >= 11.0 {
                let after = left + p.wide(font, size, &b.name) + 14.0;
                let small = (size * 0.8).min(13.0);
                if after + p.wide(Font::Ui, small, &b.note) < r.right() - 12.0 { p.text(after, middle + 1.0, Font::Ui, small, GREY.part(seen), &b.note); }
            }
        }
        // too small to read in there: on top of the box, always the same size
        if folder && size < 11.0 && r.w > 40.0 {
            p.layer = OVER + self.lift;
            p.squeezed(r.x + 1.0, r.y - 10.0, Side::Left, Font::UiBold, 12.5, r.w, color(0xE2E2E2).part(alpha * open * self.away(id)), &b.name);
        }
        for &child in &b.children { self.draw_box(p, child, alpha * open); }
    }

    fn fill_of(&self, id: Id) -> (u32, u32) {
        let b = &self.plan.boxes[id];
        match (b.what, b.section) { (What::Folder, _) => FOLDER, (What::File, _) => FILE, (_, Some(Section::Consts)) => (CONSTS, 0), (_, Some(Section::Members)) => (MEMBERS, 0), (_, Some(Section::Functions)) => (FUNCTIONS, 0), _ => TYPE }
    }

    // The dots on the ground. They're part of the map, so they move and zoom with it. Twice as big is the same picture again,
    // with the dots in between for the next one
    pub(super) fn dots(&self, p: &mut Painter) {
        let part = self.camera.zoom.log2().rem_euclid(1.0);
        if !part.is_finite() { return }
        let step = GRID * part.exp2();
        let from = self.to_screen(0.0, 0.0);
        p.grid(rect(0.0, 0.0, self.w, self.h), (from.0.rem_euclid(step), from.1.rem_euclid(step)), step, part, 1.1, DOTS);
    }

    pub(super) fn shape(&self, p: &mut Painter, id: Id, r: Rect, alpha: f64) {
        let b = &self.plan.boxes[id];
        let (chosen, over) = (self.selected == Some(id), self.hover.at == Some(id));
        let round = |id: Id, r: Rect| 8.0f64.min(10.0 * self.scale(id).max(0.25)).min(r.h / 3.0);
        let (fill, line) = self.fill_of(id);
        // A part of something fills it from side to side: it's a piece of that shape, so also its corners are right. And a line above it
        if b.what == What::Block && let Some(up) = b.parent.filter(|&up| !self.plan.boxes[up].own) {
            let whole = self.rect(up);
            p.inside(r, |p| {
                p.fill(whole, round(up, whole), color(fill).part(alpha));
                let thick = (2.0 * self.scale(id)).clamp(0.5, 1.5);
                let ink = |other: bool| if other { SPLIT.part(alpha) } else { section_color(b.section.unwrap_or(Section::Functions)).part(alpha * 0.35) };
                p.fill(rect(r.x, r.y, r.w, thick), 0.0, ink(b.starts.1));
                if r.x > whole.x + 1.0 { p.fill(rect(r.x, r.y, thick, r.h), 0.0, ink(b.starts.0)); }
            });
            return;
        }
        let round = round(id, r);
        p.fill(r, round, color(fill).part(alpha));
        if self.grab == Some(id) { p.border(r, round, 2.0, ACCENT.part(alpha)); return }
        if b.what == What::Block { return p.border(r, round, 1.0, SPLIT.part(alpha * 0.6)) }
        let holds = self.quiet && self.spread.contains_key(&id) && b.what != What::Folder;
        let edge = if chosen { WHITE } else if b.fresh { FRESH.part(if self.unread.contains(&id) { 0.6 } else { 0.2 }) } else if self.around.contains(&id) { if over { WHITE.part(0.85) } else { AROUND } } else if holds || self.beside(id) { BESIDE } else { color(line) };
        // a tiny one doesn't need a thick line
        let thick: f64 = if chosen { 2.5 } else if self.around.contains(&id) { 1.75 } else { 1.25 };
        p.border(r, round, thick.min(r.h / 6.0).max(0.75), edge.part(alpha));
    }

    // next to the box you point at, so you see what you can choose from
    pub(super) fn beside(&self, id: Id) -> bool { let up = self.plan.boxes[id].parent; self.around.iter().find(|&&a| self.plan.boxes[a].what != What::Block).is_some_and(|&a| up.is_some() && self.plan.boxes[a].parent == up) }

    // a closed box: what it's called and what it's for
    pub(super) fn face(&mut self, p: &mut Painter, id: Id, r: Rect, alpha: f64, open: f64) {
        let plan = self.plan.clone();
        let b = &plan.boxes[id];
        let code = matches!(b.what, What::Type | What::Block);
        let alpha = if b.off { alpha * GRAY } else { alpha };
        let room = r.w - 20.0f64.min(r.w * 0.2);
        if room < 16.0 || alpha < 0.004 { return }
        let font = if code { Font::CodeBold } else { Font::UiBold };
        let mut size = match b.what { What::Folder => 21.0, What::File => 15.0, What::Type => 13.0, _ => 12.0 };
        let mut name = b.name.as_str();
        // tokio/runtime: the package small, on top
        let lead = if b.what == What::Folder { name.rfind('/').map_or("", |at| &name[..at]) } else { "" };
        if !lead.is_empty() { name = &name[lead.len() + 1..]; }
        let mut wide = p.wide(font, size, name);
        // no room for its folder
        if size * room / wide.max(0.1) < 9.0 && let Some((_, last)) = name.rsplit_once('/') { name = last; wide = p.wide(font, size, name); }
        // still too long for one line: on two or three, if that makes it bigger
        let mut broken = vec![name];
        let high = r.h - if !lead.is_empty() && r.h > 34.0 { 20.0 } else { 6.0 };
        size = size.min(high / ROW);
        let most = size;
        size = size.min(most * room / wide.max(0.1));
        if size < 10.0 {
            for i in 1..20 {
                let tried = rows(name, wide * (1.0 - f64::from(i) * 0.04), |s| p.wide(font, most, s));
                let widest = tried.iter().map(|s| p.wide(font, most, s)).fold(0.1, f64::max);
                let fits = (most * room / widest).min(most.min(12.0)).min(high / (tried.len() as f64 * ROW));
                if tried.len() <= 4 && fits > size * 1.1 { (size, broken) = (fits, tried); }
            }
        }
        if size < 7.5 || size > r.h { return }
        let extra = (broken.len() - 1) as f64 * size * ROW;

        let mut lines: Vec<String> = Vec::new();
        if b.what == What::Type {
            if r.h > 44.0 && r.w > 96.0 {
                for section in [Section::Consts, Section::Members, Section::Functions] {
                    let tiles = b.children.iter().filter(|&&c| plan.boxes[c].section == Some(section)).flat_map(|&c| &plan.boxes[c].children);
                    let n: usize = tiles.map(|&t| if section == Section::Members { self.world.map.tiles[plan.boxes[t].tile].members.iter().filter(|m| m.inside.is_none()).count() } else { 1 }).sum();
                    if n > 0 { lines.push(format!("{n} {}", if n == 1 { &section.word()[..section.word().len() - 1] } else { section.word() })); }
                }
            }
        } else if !b.note.is_empty() {
            lines = wrap(p, &b.note, Font::Ui, 12.5, room.min(260.0), " ");
            if size * 1.4 + extra + lines.len() as f64 * 17.0 + if lead.is_empty() { 0.0 } else { 14.0 } > r.h - 12.0 { lines.clear(); }
            for line in &mut lines { *line = p.cut(Font::Ui, 12.5, room, line); }
        }
        if !lines.is_empty() && !lines.iter().any(|l| l.ends_with('…') || l.is_empty()) { self.told.insert(id); } else { self.told.remove(&id); }
        // and what's in it: its types, then its functions
        let mut names: Vec<(String, Color)> = Vec::new();
        if b.what == What::File && r.w > 130.0 && r.h > 96.0 {
            let kind = |c: Id| self.world.map.tiles[plan.boxes[c].tile].kind;
            let is_type = |c: Id| plan.boxes[c].what == What::Type;
            let mut all: Vec<Id> = b.children.iter().flat_map(|&c| if plan.boxes[c].what == What::Block { plan.boxes[c].children.clone() } else { vec![c] }).filter(|&c| is_type(c) || kind(c) == Kind::Fn || kind(c).is_type()).collect();
            let area = |c: Id| plan.boxes[c].w * plan.boxes[c].h;
            all.sort_by(|&a, &b| is_type(b).cmp(&is_type(a)).then(area(b).total_cmp(&area(a))));
            let most = 7.min(((r.h - 50.0 - extra - lines.len() as f64 * 17.0) / 16.0).floor().max(0.0) as usize);
            if most > 0 {
                let shown = if all.len() > most { most - 1 } else { most };
                names.extend(all.iter().take(shown).map(|&c| (plan.boxes[c].name.clone(), COLORS[if is_type(c) { crate::map::code::TYPE } else { kind_color(kind(c)) }])));
                if all.len() > names.len() && !names.is_empty() { names.push((format!("{} more", all.len() - names.len()), COLORS[3])); }
            }
        }
        let high = lines.len() as f64 * 17.0 + if names.is_empty() { 0.0 } else { names.len() as f64 * 16.0 + 8.0 };
        // how much of what's lit is in here
        if let Some(inside) = self.spread.get(&id) {
            let text = inside.to_string();
            let wide = p.wide(Font::UiBold, 11.5, &text) + 13.0;
            if wide + 12.0 < r.w && r.h > 30.0 { // on its corner, so it never covers the name
                let layer = std::mem::replace(&mut p.layer, OVER + self.lift);
                p.fill(rect(r.right() - wide + 5.0, r.y - 7.0, wide, 18.0), 9.0, color(0xE7E7E7).part(alpha));
                p.squeezed(r.right() + 5.0 - wide / 2.0, r.y + 2.5, Side::Middle, Font::UiBold, 11.5, wide, color(0x0E0E0E).part(alpha), &text);
                p.layer = layer;
            }
        }
        let middle = r.x + r.w / 2.0;
        let mut top = r.y + r.h / 2.0 - (high + extra) / 2.0;
        if !lead.is_empty() && r.h > 34.0 {
            top += 6.0;
            p.squeezed(middle, top - size / 2.0 - 9.0, Side::Middle, Font::UiMedium, 11.0, room, color(0x9B9B9B).part(alpha * (1.0 - open)), lead);
        }
        // while it opens, the name slides to where it will be
        let goal = if b.what == What::Folder { r.y - 10.0 } else { r.y + b.header * self.camera.zoom / 2.0 };
        let half = wide.min(room) / 2.0;
        let ink = b.section.map_or(if code { COLORS[crate::map::code::TYPE] } else { WHITE }, section_color);
        if let [_] = broken[..] { p.squeezed(middle + (r.x + half + 6.0 - middle) * open, top + (goal - top) * open, Side::Middle, font, size, f64::MAX, ink.part(alpha), name); }
        else { for (n, row) in broken.iter().enumerate() { p.squeezed(middle, top + n as f64 * size * ROW, Side::Middle, font, size, f64::MAX, ink.part(alpha), row); } }
        top += extra;
        top += size / 2.0 + 14.0;
        for line in &lines {
            let ink = if !code { color(0x9B9B9B) } else { section_color(if line.contains("const") { Section::Consts } else if line.contains("member") { Section::Members } else { Section::Functions }) };
            p.squeezed(middle, top, Side::Middle, Font::Ui, 12.5, f64::MAX, ink.part(alpha), line);
            top += 17.0;
        }
        top += 8.0;
        for (name, ink) in &names { p.squeezed(middle, top, Side::Middle, Font::Code, 11.5, room, ink.part(alpha), name); top += 16.0; }
    }

    fn draw_tile(&mut self, p: &mut Painter, id: Id, r: Rect, mut alpha: f64) {
        let (plan, world) = (self.plan.clone(), self.world.clone());
        let b = &plan.boxes[id];
        let tile = &world.map.tiles[b.tile];
        let (zoom, open) = (self.scale(id), self.openness(id));
        let lit = self.lit.get(&b.tile).copied();
        let (chosen, over) = (self.selected == Some(id), self.hover.at == Some(id));
        let whole = alpha;
        // looking at one thing from far away: the rest steps back
        if self.lit.len() > 1 && lit.is_none() { alpha *= if self.quiet { ASIDE } else { ASIDE + (1.0 - ASIDE) * open }; }

        let round = 6.0f64.min(6.0 * zoom + 1.0).min(r.h / 3.0);
        // it steps back, but the arrows behind it shouldn't come through
        if alpha < whole && let Some(up) = b.parent { p.fill(r, round, color(self.fill_of(up).0).part(whole * 0.75)); }
        p.fill(r, round, color(CODE.0).part(alpha));
        let edge = if chosen { Some(WHITE) } else if let Some((_, side)) = lit { Some(side) } else if tile.late || self.wrong(b.tile) { Some(GONE) } else if b.fresh { Some(if self.unread.contains(&id) { FRESH } else { FRESH.part(0.35) }) } else if self.grab == Some(id) { Some(ACCENT) } else if over { Some(WHITE.part(0.85)) } else if self.beside(id) { Some(BESIDE) } else if r.h > 5.0 { Some(color(CODE.1)) } else { None };
        if let Some(edge) = edge { p.border(r, round, if chosen { 2.5 } else if over || lit.is_some() || self.grab == Some(id) { 1.75 } else { 1.0 }, edge.part(alpha)); }

        if tile.off { alpha *= GRAY; }
        let ink = COLORS[kind_color(tile.kind)];
        let closed = alpha * (1.0 - open);
        if open < 1.0 && !self.name_members(p, id, r, closed) && !self.summary(p, id, r, closed, ink) { // only its name
            let size = 13.0f64.min(r.h * 0.75).min((r.w - 6.0) / (letters(&tile.name).max(1) as f64 * 0.61));
            if size >= 7.0 { p.squeezed(r.x + r.w / 2.0, r.y + r.h / 2.0, Side::Middle, Font::CodeMedium, size, f64::MAX, ink.part(closed), &tile.name); }
            else if r.h > 2.0 { p.fill(rect(r.x + r.w * 0.15, r.y + r.h / 2.0 - 0.5, r.w * 0.7, 1.0), 0.0, ink.part(alpha * 0.45)); }
        }
        if open <= 0.0 { return }
        let alpha = alpha * open;
        p.inside(r, |p| self.draw_code(p, id, r, zoom, alpha, chosen, over));
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_code(&self, p: &mut Painter, id: Id, r: Rect, zoom: f64, alpha: f64, chosen: bool, over: bool) {
        let b = &self.plan.boxes[id];
        let tile = &self.world.map.tiles[b.tile];
        let (line, char, left, top) = (LINE * zoom, self.char_width * zoom, r.x + PAD * zoom, r.y + TOP * zoom);
        let first = (-top / line).floor().max(0.0) as usize;
        let last = (((self.h - top) / line).ceil().max(0.0) as usize).min(tile.code.len());
        let y = |n: usize| top + n as f64 * line;
        for &n in tile.changed.iter().filter(|&&n| n >= first && n < last) {
            p.fill(rect(r.x, y(n), r.w, line), 0.0, FRESH.part(alpha * 0.09));
            p.fill(rect(r.x, y(n), 3.0 * zoom, line), 0.0, FRESH.part(alpha));
        }
        // a red edge where lines were taken away. Rest on it to read them
        for (n, _) in &tile.removed { p.fill(rect(r.x, y(*n) - 2.5 * zoom, 9.0 * zoom, 5.0 * zoom), 0.0, GONE.part(alpha)); }
        let mark = |n: usize, column: usize, long: usize| rect(left + column as f64 * char - 2.0 * zoom, y(n) + line * 0.06, long as f64 * char + 4.0 * zoom, line * 0.88);
        for &(n, column, long) in self.found.get(&b.tile).into_iter().flatten().filter(|f| f.0 >= first && f.0 < last) { p.fill(mark(n, column, long), 3.0 * zoom, color(0xFFFFFF).part(alpha * 0.22)); }
        if chosen && let Some(target) = self.target { p.fill(rect(r.x, y(target), r.w, line), 0.0, color(0xFFFFFF).part(0.1)); }
        // far away it's only still here because it fades out: nobody sees these letters, and there can be hundreds of thousands
        if FONT * zoom < 3.0 { return }
        for &m in &b.members { self.draw_member(p, m, alpha); }
        let parts = self.world.parts(b.tile);
        // why it's gray, on the right of its first line, if there's room
        let whole = if tile.off { vec![(0, 0, tile.why.clone())] } else { Vec::new() };
        for (n, _, why) in tile.gray.iter().chain(&whole).filter(|g| g.0 >= first && g.0 < last && !g.2.is_empty()) {
            let size = 11.0 * zoom;
            let used = left + letters(&tile.code[*n]) as f64 * char + 20.0 * zoom;
            if used + p.wide(Font::Ui, size, why) < r.right() { p.squeezed(r.right() - 8.0 * zoom, y(*n) + line / 2.0, Side::Right, Font::Ui, size, r.w, WHITE.part(if tile.off { alpha } else { alpha * GRAY }), why); }
        }
        let told = self.told_lines(b.tile);
        for (n, parts) in parts.iter().enumerate().take(last).skip(first) {
            let alpha = if told.as_ref().is_some_and(|t| !t.contains(&n)) { alpha * 0.5 } else { alpha };
            let alpha = if tile.gray.iter().any(|g| g.0 <= n && n <= g.1) { alpha * GRAY } else { alpha };
            let middle = y(n) + line / 2.0;
            for part in parts {
                let link = part.link.map(|l| &tile.links[l]);
                if let Some(l) = link && self.marks == Some((l.to, l.member)) {
                    let (ink, much) = if l.changes() { (IN, 0.42) } else { (COLORS[part.color], 0.24) };
                    p.fill(mark(n, part.at, letters(&part.text)), 3.0 * zoom, ink.part(alpha * much));
                }
                let x = left + part.at as f64 * char;
                p.text(x, middle, Font::Code, FONT * zoom, COLORS[part.color].part(alpha), &part.text);
                if part.link.is_some() && over && part.link == self.hover.link { p.fill(rect(x, middle + line * 0.36, letters(&part.text) as f64 * char, zoom.max(1.0)), 0.0, COLORS[part.color].part(alpha)); }
            }
        }
        self.draw_mistakes(p, b.tile, tile, r, zoom, alpha, (first, last), &y);
    }

    // a member in the code: a row with how often it's used and a dot, where its arrows end
    fn draw_member(&self, p: &mut Painter, id: Id, alpha: f64) {
        let (b, zoom, r) = (&self.plan.boxes[id], self.scale(id), self.rect(id));
        if r.y > self.h || r.bottom() < 0.0 { return }
        let member = &self.world.map.tiles[b.tile].members[b.number];
        let ink = COLORS[member_color(member)];
        let much = if self.selected == Some(id) { 0.26 } else if self.marks == Some((b.tile, Some(b.number))) { 0.18 } else if member.inside.is_none() { 0.075 } else { 0.05 };
        let (gap, side) = (zoom.max(0.5), if b.row { 4.0 * zoom } else { 0.0 });
        p.fill(rect(r.x + side, r.y + gap / 2.0, r.w - side * 2.0, r.h - gap), 4.0 * zoom, ink.part(alpha * much));
        if !b.row { return }
        let (uses, changes) = self.uses[b.tile][b.number];
        if uses == 0 && member.at.is_none() { return } // no name: we can't tell
        let middle = r.y + LINE * zoom / 2.0;
        let seen = ink.part(alpha * if uses > 0 { 1.0 } else { 0.35 });
        // full: something changes it. A ring: it stays the way it was made
        if member.kind == Kind::Field && changes == 0 { p.ring(r.right() - 13.0 * zoom, middle, 2.9 * zoom, 1.1 * zoom, seen); } else { p.dot(r.right() - 13.0 * zoom, middle, 3.4 * zoom, seen); }
        p.squeezed(r.right() - 21.0 * zoom, middle, Side::Right, Font::Code, 11.0 * zoom, f64::MAX, ink.part(alpha * 0.75), &uses.to_string());
    }

    // too far away for code, close enough for a list: the type's name, then its members.
    // As many columns as make the text biggest
    fn name_members(&self, p: &mut Painter, id: Id, r: Rect, alpha: f64) -> bool {
        let b = &self.plan.boxes[id];
        let tile = &self.world.map.tiles[b.tile];
        let list: Vec<_> = tile.members.iter().filter(|m| m.inside.is_none()).collect();
        if list.is_empty() { return false }
        let left = r.x + 12.0f64.min(r.w * 0.06);
        let room = r.right() - 4.0 - left;
        let longest = list.iter().map(|m| letters(&m.name)).max().unwrap_or(0) as f64;
        let (mut size, mut rows, mut row, mut wide) = (0.0, 1, 0.0, 0.0);
        for columns in 1..=4 {
            let many = list.len().div_ceil(columns);
            let (high, each) = ((r.h - 4.0) / (many as f64 + 1.0), room / columns as f64);
            let fits = 12.0f64.min(high * 0.8).min(each / ((longest + 1.5) * 0.61));
            if fits > size + 0.4 { (size, rows, row, wide) = (fits, many, high, each); }
        }
        if size < 7.0 { return false }
        p.squeezed(left, r.y + 2.0 + row / 2.0, Side::Left, Font::CodeBold, size, r.w - 10.0, COLORS[kind_color(tile.kind)].part(alpha), &tile.name);
        for (i, m) in list.iter().enumerate() {
            let (middle, start) = (r.y + 2.0 + ((i % rows) as f64 + 1.5) * row, left + 6.0 + (i / rows) as f64 * wide);
            let name = if m.ty.is_empty() { m.name.clone() } else { format!("{}: ", m.name) };
            let after = start + letters(&name) as f64 * size * 0.6;
            let fits = ((start + wide - 10.0 - after) / (size * 0.6)).floor();
            let typed = !m.ty.is_empty() && fits > 3.0;
            p.text(start, middle, Font::Code, size, COLORS[member_color(m)].part(alpha), if typed { &name } else { &m.name });
            if typed {
                let ty = if letters(&m.ty) as f64 > fits { m.ty.chars().take(fits as usize - 1).chain(['…']).collect() } else { m.ty.clone() };
                p.text(after, middle, Font::Code, size, COLORS[3].part(alpha), &ty);
            }
        }
        true
    }

    // Too far away for code: what it's called, what it takes, what it's for and what it calls.
    // Under that the shape of the code, so you recognize it when you come closer
    fn summary(&self, p: &mut Painter, id: Id, r: Rect, alpha: f64, ink: Color) -> bool {
        if r.w < 84.0 || r.h < 34.0 { return false }
        let tile = &self.world.map.tiles[self.plan.boxes[id].tile];
        let (zoom, left, room) = (self.scale(id), r.x + 8.0, r.w - 16.0);
        let about = self.world.about(self.plan.boxes[id].tile);
        let (size, high) = (11.5, 16.0);
        let name = 13.0f64.min(room / (letters(&tile.name).max(1) as f64 * 0.61));
        if name < 7.0 { return false }
        // the name stays on screen while you see any of it
        let top = r.y.max(4.0).min(r.bottom() - 34.0);
        let after = left + p.text(left, top + 14.0, Font::CodeBold, name, ink.part(alpha), &tile.name) + 9.0;
        if tile.takes == "&mut self" && after < r.right() - 8.0 { p.dot(after, top + 14.0, 3.0, IN.part(alpha)); }
        let mut at = top + 31.0;
        // with types if there's room for them, or only the names
        let full = about.args.join(", ") + &about.gives;
        let long = about.args.iter().any(|a| p.wide(Font::Code, size, a) > room) || p.wide(Font::Code, size, &full) > room * 2.0;
        let brief = || about.args.iter().map(|a| format!("{}{}", if a.contains(": &mut ") { "&mut " } else { "" }, a.split(':').next().unwrap_or_default())).collect::<Vec<_>>().join(", ") + &about.gives;
        let takes = if long { brief() } else { full };
        for (text, font, size, ink, most, joint) in [(&takes, Font::Code, size, COLORS[0], 3, ", "), (&about.says, Font::Ui, 12.0, color(0xC4C4C4), 3, " "), (&about.calls, Font::Code, size, COLORS[4], 4, ", ")] {
            if text.is_empty() { continue }
            let mut lines = wrap(p, text, font, size, room, joint);
            if lines.len() > most { lines.truncate(most); if let Some(last) = lines.last_mut() { last.push_str(" …"); } }
            if at + lines.len() as f64 * high > r.bottom() - 2.0 { continue }
            for line in &lines { let line = p.cut(font, size, room, line); p.text(left, at, font, size, ink.part(alpha), &line); at += high; }
            at += 3.0;
        }
        let (line, char) = (LINE * zoom, self.char_width * zoom);
        if line < 2.0 { return true }
        let start = r.y + TOP * zoom;
        for (n, &(indent, long)) in about.shape.iter().enumerate().skip(((at - start) / line).ceil().max(0.0) as usize) {
            let row = start + n as f64 * line;
            if row > self.h { break }
            if long > 2 { p.fill(rect(r.x + PAD * zoom + indent as f64 * char, row + line * 0.25, (long as f64 * char).min(r.w), (line * 0.5).max(1.0)), 0.0, color(0xFFFFFF).part(alpha * 0.085)); }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn long_names_break() {
        let rows = |name, room: usize| super::rows(name, room as f64, |s| s.chars().count() as f64).join("|");
        assert_eq!(rows("default_types.rs", 10), "default_|types.rs");
        assert_eq!(rows("tokio-stream", 7), "tokio-|stream");
        assert_eq!(rows("IncrementalIgnoreOptions", 13), "Incremental|IgnoreOptions");
        assert_eq!(rows("flags", 2), "flags");
        assert_eq!(rows("__é_ß", 1), "__|é_|ß");
        assert_eq!(rows("", 1), "");
    }
}
