use crate::dock::{Dock, Pane};
use crate::draw::fonts::Font;
use crate::draw::motion::ease;
use crate::draw::ink::{ACCENT, BRIGHT, COLORS, DARK, FAINT, FRESH, GONE, HOVER, TEXT};
use crate::draw::paint::{color, Color, curve, Painter, Point, Rect, rect, Side};
use crate::edit::{code as rust, find, Cursor, Cursors};
use crate::edit::buffer::{cells, columns, is_word, Buffer};
use crate::edit::pen::Pen;
use crate::map::world::World;
use crate::opened::Opened;
use crate::side::doc::{dim, flow, write};
use crate::text::Text;
use crate::ui::{Act, button, Scroll, Slide, Zones};
use crate::view::{End, View};
use crate::view::layout::{Id, What, FONT, LINE, PAD};

// The File View: whole files, and you can write in them. A file comes flying out of its box on the graph, and goes back into it.
// Is it next to the graph? Then yellow dots go from the line you're at to where that is, so you always know where you are

const FLY: f64 = 240.0; // milliseconds
const SCROLL: f64 = 60.0; // about a third of the time it takes to scroll to a line
const EDGES: f64 = 6.0; // above the first line, and below the last
const ABOVE: f64 = 6.0; // lines you see above the one you came for
const LINK: Color = color(0xFFE45C);
pub const GROUND: Color = color(0x121212);
const SWITCHED_OFF: f64 = 0.45;
pub(super) const CHOSEN: Color = color(0x3A6FB8); // what's selected
const ASKS: f64 = 38.0; // the bar that asks which version stays

pub(super) struct Open {
    pub(super) id: u64,
    pub(super) path: String, // what's in it is in `opened`
    pub(super) on: Cursors,
    pub(super) came: bool, // you came for that line, or did something there. No: you opened all of it
    pub(super) follow: bool, // the next picture has to show the cursor
    pub(super) slide: Slide,
    pub(super) across: f64,
    pub(super) goal: Option<f64>, // it's scrolling to there
    pub(super) out: f64, // 0: still in its box. 1: here
    pub(super) fresh: bool, // it comes out of its box, whatever else is open there
    pub(super) leaves: bool, // its tab is closed
    pub(super) used: u64, // the highest one is what you used last
    pub(super) frame: Rect,
    pub(super) tile: Option<usize>, // it has no tab: you write in this box on the map. Then the frame is the map
}

#[derive(Default)]
pub struct Files { pub(super) list: Vec<Open>, uses: u64, number: u64, pub opened: Opened }

// what's going on in the file you write in
#[derive(Default, Clone, Copy)]
pub struct Pencil<'a> {
    pub here: bool, // what you type goes in this one
    pub caret: bool, // it blinks, and now you see it
    pub jumps: bool, // Ctrl is down: a click on a name goes there
    pub half: &'a str, // a letter that isn't finished yet: ´ before the e, or half a word in Japanese
    pub found: &'a [std::ops::Range<usize>],
}

fn mix(a: f64, b: f64, t: f64) -> f64 { a + (b - a) * t }

fn high(file: &Buffer) -> f64 { file.lines() as f64 * LINE + EDGES * 2.0 }

impl Open {
    fn new(id: u64, path: String, used: u64) -> Self { Self { id, path, on: Cursors::default(), came: false, follow: false, slide: Slide::default(), across: 0.0, goal: None, out: 1.0, fresh: false, leaves: false, used, frame: Rect::default(), tile: None } }
    fn cursor_line(&self, text: &Buffer) -> usize { text.line_of(self.on.main().to) }
    // The line you're at: the one with the cursor, while you can see it. Or else the further you scroll, the lower on the screen: so
    // the first line and the last one get their turn too
    fn line(&self, text: &Buffer) -> usize {
        let body = self.frame.h.max(LINE);
        let y = |line: usize| EDGES + line as f64 * LINE - self.slide.at;
        let here = self.cursor_line(text);
        if self.came && y(here) > -LINE && y(here) < body { return here }
        let part = self.slide.at / (high(text) - body).max(1.0);
        (((self.slide.at + part.min(1.0) * body - EDGES) / LINE).max(0.0) as usize).min(text.lines() - 1)
    }
    // so that you see this line, and the cursor is there. It is already? Then nothing moves
    fn show(&mut self, text: &Buffer, line: usize) {
        let line = line.min(text.lines() - 1);
        if !self.came || self.cursor_line(text) != line { self.on = Cursors::one(Cursor::at(text.start(line) + text.indent(line).len())); }
        self.came = true;
        self.look_at(line);
    }
    fn look_at(&mut self, line: usize) {
        let (y, high) = (EDGES + line as f64 * LINE, self.frame.h);
        let at = self.goal.unwrap_or(self.slide.at);
        if y < at + LINE || y + LINE * 3.0 > at + high { self.goal = Some((y - (high * 0.25).min(LINE * ABOVE)).max(0.0)); }
    }
    // The cursor moved. One line further: the text goes one line too. Far away: it glides there
    fn keep_sight(&mut self, text: &Buffer, char: f64) {
        self.follow = false;
        let (at, line) = (self.on.main().to, self.cursor_line(text));
        let (y, high) = (EDGES + line as f64 * LINE, self.frame.h);
        let near = (LINE * 2.0).min((high - LINE).max(0.0) / 2.0);
        let (top, bottom) = (y - near, y + LINE + near - high);
        let now = self.goal.unwrap_or(self.slide.at);
        if now > top || now < bottom {
            let to = if now > top { top } else { bottom }.max(0.0);
            if (to - self.slide.at).abs() < high * 0.5 { (self.slide.at, self.goal) = (to, None); } else { self.goal = Some((y - high * 0.4).max(0.0)); }
        }
        let (x, wide) = (text.column(at) as f64 * char, (self.frame.w - gutter(text, char) - char * 3.0).max(char));
        self.across = self.across.min(x).max(x - wide);
    }
}

// A word in a file. `from` and `to`: bytes in that line
#[derive(Clone, PartialEq, Debug)]
pub struct Word { pub path: String, pub line: usize, pub from: usize, pub to: usize }

impl Word {
    // None: there's something else in that column, or nothing. A number isn't a word either
    fn at(path: &str, line: usize, text: &str, column: f64) -> Option<Self> {
        if column < 0.0 || column as usize >= columns(text) { return None }
        let text = Buffer::new(text);
        let mut now = 0;
        let (at, _) = text.all().char_indices().find(|(_, c)| { now += cells(*c, now); now > column as usize })?;
        if !text.after(at).is_some_and(is_word) { return None }
        let word = text.word(at);
        (!text.after(word.start)?.is_ascii_digit()).then(|| Self { path: path.into(), line, from: word.start, to: word.end })
    }
}

impl Files {
    pub(super) fn one(&self, id: u64) -> Option<&Open> { self.list.iter().find(|o| o.id == id) }
    pub(super) fn one_mut(&mut self, id: u64) -> Option<&mut Open> { self.list.iter_mut().find(|o| o.id == id) }
    pub(super) fn add(&mut self, path: String) -> &mut Open {
        self.number += 1;
        self.uses += 1;
        let at = self.list.len();
        self.list.push(Open::new(self.number, path, self.uses));
        &mut self.list[at]
    }
    fn text(&self, id: u64) -> Option<&Buffer> { Some(&self.opened.get(&self.one(id)?.path)?.doc.text) }

    // --- opening them. Which tab they're in, only the dock knows

    // `line` none: from its beginning. `flies`: you see where it comes from. None: there's no such file
    pub fn open(&mut self, view: &View, path: &str, line: Option<usize>, flies: bool) -> Option<u64> {
        if !self.opened.open(&view.world, path) { return None }
        let line = line.map(|l| self.now(path, l));
        let id = self.add(path.into()).id;
        let at = self.list.len() - 1;
        let (one, file) = (&mut self.list[at], self.opened.get(path)?);
        // it starts at its line, with a bit of what's above it
        if let Some(line) = line { one.show(&file.doc.text, line); one.goal = None; }
        one.slide.at = line.map_or(0.0, |l| l as f64 - ABOVE).max(0.0) * LINE;
        if flies { (one.out, one.fresh) = (0.0, true); }
        Some(id)
    }
    // from the last time. Its text comes later
    pub fn again(&mut self, path: &str, top: usize) -> u64 { let one = self.add(path.into()); one.goal = Some(top as f64 * LINE); one.id }
    // the same file once more, at the same line
    pub fn copy(&mut self, view: &View, id: u64) -> Option<u64> {
        let (path, on, came, slide) = self.one(id).map(|o| (o.path.clone(), o.on.clone(), o.came, o.slide))?;
        let copy = self.open(view, &path, None, false)?;
        if let Some(one) = self.one_mut(copy) { (one.on, one.came, one.slide) = (on, came, slide); }
        Some(copy)
    }
    // the one with this file you used last
    pub fn find(&self, path: &str, dock: &Dock) -> Option<u64> { self.list.iter().filter(|o| o.path == path && dock.home(Pane::File(o.id)).is_some()).max_by_key(|o| o.used).map(|o| o.id) }
    // how many tabs show it
    pub fn many(&self, path: &str, dock: &Dock) -> usize { self.list.iter().filter(|o| o.path == path && dock.home(Pane::File(o.id)).is_some()).count() }
    pub fn path(&self, id: u64) -> &str { self.one(id).map_or("", |o| &o.path) }
    pub fn dirty(&self, id: u64) -> bool { self.opened.get(self.path(id)).is_some_and(|f| f.dirty()) }
    pub fn used(&self, id: u64) -> u64 { self.one(id).map_or(0, |o| o.used) }
    pub fn using(&mut self, id: u64) { self.uses += 1; let uses = self.uses; if let Some(one) = self.one_mut(id) { one.used = uses; } }
    // for the next time: the first line you see
    pub fn top(&self, id: u64) -> Option<(String, usize)> { self.one(id).map(|o| (o.path.clone(), (o.goal.unwrap_or(o.slide.at) / LINE).round() as usize)) }
    // the line you're at, the way the map counts them: that only knows what's saved
    pub fn line(&self, id: u64) -> Option<(String, usize)> { let one = self.one(id)?; let file = self.opened.get(&one.path)?; let line = one.line(&file.doc.text); Some((one.path.clone(), file.look.as_ref().map_or(line, |l| l.saved(line)))) }
    // where a line of the saved file is now
    pub fn now(&self, path: &str, saved: usize) -> usize { self.opened.get(path).and_then(|f| f.look.as_ref()).map_or(saved, |l| l.now(saved)) }
    pub fn is_at(&self, id: u64, line: usize) -> bool { self.one(id).zip(self.text(id)).is_some_and(|(o, text)| o.came && o.cursor_line(text) == line) }
    pub fn show(&mut self, id: u64, line: usize) { if let Some(one) = self.list.iter_mut().find(|o| o.id == id) && let Some(file) = self.opened.get(&one.path) { one.show(&file.doc.text, line); } }
    // where you are in it, on the map
    pub fn piece(&self, id: u64) -> Option<(usize, usize)> { let one = self.one(id)?; let file = self.opened.get(&one.path)?; file.look.as_ref()?.near(one.line(&file.doc.text)) }
    // the piece of the line with the cursor. None: it's between two of them
    pub fn piece_here(&self, id: u64) -> Option<(usize, usize)> { let file = self.opened.get(self.path(id))?; file.look.as_ref()?.piece(self.one(id)?.cursor_line(&file.doc.text)) }
    // What's on its tab. A mod.rs says nothing without its folder, and neither do two files with the same name
    pub fn name(&self, id: u64) -> String {
        let Some(one) = self.one(id) else { return String::new() };
        let last = |path: &str| path.rsplit('/').next().unwrap_or_default().to_string();
        let own = last(&one.path);
        let twin = self.list.iter().any(|o| !o.leaves && o.path != one.path && last(&o.path) == own);
        if own != "mod.rs" && !twin { return own }
        one.path.rsplit('/').skip(1).find(|f| *f != "src").map_or(own.clone(), |folder| format!("{folder}/{own}"))
    }

    // there's a newer map, and maybe newer texts. You go on reading at the same line
    pub fn renew(&mut self, world: &World, now: f64) {
        self.opened.renew(world, now);
        let paths: Vec<String> = self.list.iter().map(|o| o.path.clone()).collect();
        for path in paths { if self.opened.get(&path).is_some() { self.moved(world, &path, None, now); } else { self.opened.open(world, &path); } }
        self.find_tiles();
    }
    // Something changed in this file. Everybody who shows it goes on at the same letters. `by`: that one knows already
    pub(super) fn moved(&mut self, world: &World, path: &str, by: Option<u64>, now: f64) {
        let news = self.opened.changed(world, path, now);
        if news.is_empty() { return }
        for change in news {
            let Some(text) = self.opened.get(path).map(|f| &f.doc.text) else { return };
            for one in self.list.iter_mut().filter(|o| o.path == path && Some(o.id) != by) {
                // how many lines more there are above what you see
                let top = (one.slide.at / LINE) as usize;
                let lines = change.0.iter().take_while(|s| text.line_of(change.follow(s.at, false)) < top).map(|s| s.new.matches('\n').count() as f64 - s.old.matches('\n').count() as f64).sum::<f64>();
                (one.slide.at, one.goal) = ((one.slide.at + lines * LINE).max(0.0), one.goal.map(|g| (g + lines * LINE).max(0.0)));
                one.on.follow(&change);
            }
        }
        if let Some(text) = self.opened.get(path).map(|f| &f.doc.text) { for one in self.list.iter_mut().filter(|o| o.path == path && Some(o.id) != by) { one.on.fit(text); } }
        self.stay_inside(path);
    }
    // You chose something on the map, and its file is open: then that goes there too
    pub fn follow(&mut self, view: &View, tile: usize, line: usize) {
        let path = &view.world.map.files[view.world.map.tiles[tile].file].path;
        let Some(one) = self.list.iter_mut().filter(|o| !o.leaves && o.tile.is_none() && o.path == *path).max_by_key(|o| o.used) else { return };
        if let Some(file) = self.opened.get(path) && let Some(look) = &file.look { one.show(&file.doc.text, look.line_of(&view.world, (tile, line))); }
    }

    // --- writing in them

    // Does something in this file, where its cursors are
    pub fn write<T>(&mut self, view: &View, id: u64, now: f64, what: impl FnOnce(&mut Pen) -> T) -> Option<T> {
        self.using(id);
        let one = self.list.iter_mut().find(|o| o.id == id)?;
        let path = one.path.clone();
        let done = what(&mut Pen { doc: &mut self.opened.get_mut(&path)?.doc, on: &mut one.on, now });
        (one.came, one.follow) = (true, true);
        self.moved(&view.world, &path, Some(id), now);
        Some(done)
    }
    pub fn save(&mut self, view: &View, path: &str, now: f64) -> Result<(), String> { let done = self.opened.save(&view.world, path, now); self.moved(&view.world, path, None, now); done }
    pub fn choose(&mut self, view: &View, id: u64, mine: bool, now: f64) { let path = self.path(id).to_string(); self.opened.choose(&view.world, &path, mine, now); self.moved(&view.world, &path, None, now); }
    // what the name at the cursor is: a tile, a line of it, and a member
    pub fn link(&self, view: &View, id: u64) -> Option<(usize, usize, Option<usize>)> {
        let (one, file) = (self.one(id)?, self.opened.get(self.path(id))?);
        let (text, look, at) = (&file.doc.text, file.look.as_ref()?, one.on.main().to);
        let line = text.line_of(at);
        let (shift, parts) = look.parts(&view.world, line);
        let column = text.column(at).checked_sub(shift)?;
        let link = parts.iter().filter(|p| p.at <= column && column <= p.at + columns(&p.text)).filter_map(|p| p.link).next_back()?;
        let link = view.world.map.tiles[look.piece(line)?.0].links[link];
        Some((link.to, link.target, link.member))
    }
    // the cursor doesn't have to be in view after this
    pub fn stay(&mut self, id: u64) { if let Some(one) = self.one_mut(id) { one.follow = false; } }
    pub fn cursors(&self, id: u64) -> Option<(&Buffer, &Cursors)> { Some((self.text(id)?, &self.one(id)?.on)) }
    // Which place in the text that is on the screen. true: it's on the numbers
    pub fn place(&self, view: &View, id: u64, x: f64, y: f64) -> Option<(usize, bool)> {
        let (one, text) = (self.one(id)?, self.text(id)?);
        if one.tile.is_some() { return self.place_in_box(view, id, x, y).map(|at| (at, false)) }
        let look = look(one, text, view.char_width);
        let line = ((y - look.top) / LINE).floor();
        if line < 0.0 { return Some((0, false)) }
        if line as usize >= text.lines() { return Some((text.all().len(), false)) }
        // the middle of a letter is where its second half begins
        let column = ((x - look.left) / view.char_width + 0.5).max(0.0);
        Some((text.place(line as usize, column as usize), x < one.frame.x + look.gutter - view.char_width))
    }
    // the same, as a line and a column, also where there's no text
    pub fn cell(&self, view: &View, id: u64, x: f64, y: f64) -> Option<(usize, usize)> {
        let (one, text) = (self.one(id)?, self.text(id)?);
        if one.tile.is_some() { return self.cell_in_box(view, id, x, y) }
        let look = look(one, text, view.char_width);
        Some((((y - look.top) / LINE).max(0.0) as usize, ((x - look.left) / view.char_width + 0.5).max(0.0) as usize))
    }
    // The word that's really there, and not only close to it: which line, and from where to where in that
    pub fn word(&self, view: &View, id: u64, x: f64, y: f64) -> Option<Word> {
        let (one, text) = (self.one(id)?, self.text(id)?);
        let (line, column) = if one.tile.is_some() { self.spot_of(view, id, x, y)? } else { let look = look(one, text, view.char_width); (((y - look.top) / LINE).floor(), ((x - look.left) / view.char_width).floor()) };
        if line < 0.0 || line as usize >= text.lines() { return None }
        Word::at(&one.path, line as usize, text.line(line as usize), column)
    }
    // The same in a box on the map that you only read. `cell`: which row and column of it
    pub fn word_on_map(&self, world: &World, tile: usize, (row, column): (f64, f64)) -> Option<Word> {
        let path = &world.map.files[world.map.tiles[tile].file].path;
        if row < 0.0 { return None }
        // you wrote in this file: then the map shows that
        if let Some(file) = self.opened.get(path) && let Some(look) = &file.look {
            let (text, span) = (&file.doc.text, look.span(tile)?);
            let line = text.line_of(span.range.start) + row as usize;
            if line > text.line_of(span.range.end) { return None }
            return Word::at(path, line, text.line(line), column.floor() + look.lead(text, span, line) as f64)
        }
        let one = &world.map.tiles[tile];
        let (line, code) = ((one.line + row as usize).checked_sub(1)?, one.code.get(row as usize)?);
        let whole = world.texts.get(path)?.trim_start_matches('\u{feff}').lines().nth(line)?;
        // the box begins at the left, the file doesn't. And if it's another line by now, we don't know
        let words = |text: &str| text.trim_start().trim_end().replace('\t', " ");
        if words(code) != words(whole) { return None }
        let indent = |text: &str| columns(&text[..text.len() - text.trim_start().len()]);
        Word::at(path, line, whole, column.floor() + indent(whole) as f64 - indent(code) as f64)
    }
    #[cfg(feature = "check")]
    pub fn spot(&self, view: &View, id: u64, line: usize, column: usize) -> Option<(f64, f64)> { let one = self.one(id)?; if one.tile.is_some() { return self.spot_in_box(view, id, line, column) } let look = look(one, self.text(id)?, view.char_width); Some((look.left + (column as f64 - 1.0) * view.char_width + 0.5, look.top + (line as f64 - 0.5) * LINE)) }
    #[cfg(feature = "check")]
    pub fn strange(&self, view: &View) -> Option<String> {
        self.list.iter().find_map(|one| {
            let file = self.opened.get(&one.path)?;
            let (text, look) = (&file.doc.text, file.look.as_ref()?);
            if !text.fine() { return Some(format!("{}: its lines aren't where it thinks", one.path)) }
            if let Some(c) = one.on.list.iter().find(|c| text.safe(c.from) != c.from || text.safe(c.to) != c.to) { return Some(format!("{}: {c:?} is nowhere", one.path)) }
            (0..text.lines()).find_map(|n| {
                let shown: String = look.parts(&view.world, n).1.iter().map(|p| p.text.replace(' ', "")).collect();
                let line = text.line(n).replace([' ', '\t'], "");
                (shown != line).then(|| format!("{}:{} is {line:?} and looks like {shown:?}", one.path, n + 1))
            })
        })
    }
    pub fn frame(&self, id: u64) -> Option<Rect> { self.one(id).map(|o| o.frame) }
    // how many lines you see at once
    pub fn screen(&self, id: u64) -> usize { self.one(id).map_or(1, |o| (o.frame.h / LINE) as usize).max(2) - 1 }

    // --- moving

    pub fn slide(&mut self, id: u64) -> Option<&mut Slide> { let one = self.one_mut(id)?; one.goal = None; Some(&mut one.slide) }
    pub fn across(&mut self, id: u64, by: f64) { if let Some(one) = self.one_mut(id) { one.across += by; } }
    pub fn page(&mut self, id: u64, screens: f64) {
        let Some(one) = self.one_mut(id) else { return };
        let most = (one.slide.high - one.frame.h).max(0.0);
        one.goal = Some((one.goal.unwrap_or(one.slide.at) + screens * one.frame.h * 0.9).clamp(0.0, most));
    }
    // it isn't all here yet, or on its way back
    pub fn flies(&self, pane: Pane) -> bool { matches!(pane, Pane::File(id) if self.one(id).is_some_and(|o| o.out < 1.0)) }
    // it's somewhere else now. Was it in its box? Then you see it come out
    pub fn fresh(&mut self, id: u64) { if let Some(one) = self.one_mut(id) && one.out < 1.0 { one.fresh = true; } }

    // Where everybody is, without flying there
    pub fn rest(&mut self, dock: &Dock) {
        for one in self.list.iter_mut().filter(|o| o.tile.is_none()) { one.out = f64::from(u8::from(dock.home(Pane::File(one.id)).is_some_and(|p| p.front() == Pane::File(one.id)))); }
    }
    // One step of everything that's on its way. true: not there yet
    pub fn step(&mut self, past: f64, dock: &Dock) -> bool {
        let graph = dock.sees(Pane::Graph);
        let mut more = false;
        for one in self.list.iter_mut().filter(|o| o.tile.is_none()) {
            let pane = Pane::File(one.id);
            let place = dock.home(pane);
            one.leaves = place.is_none();
            let (goal, flies) = match place {
                None => (0.0, graph),
                // It comes out of its box if you just saw the graph there. Another file was in front of it? Then it's only another tab
                Some(p) if p.front() == pane => (1.0, one.fresh || p.before == Some(Pane::Graph)),
                Some(p) => (0.0, p.front() == Pane::Graph && graph),
            };
            if !flies { one.out = goal; } else if one.out != goal {
                one.out = if goal > one.out { (one.out + past / FLY).min(goal) } else { (one.out - past / FLY).max(goal) };
                more = true;
            }
            if one.out == goal { one.fresh = false; }
        }
        self.list.retain(|o| !o.leaves || o.out > 0.0);
        let list = &self.list;
        self.opened.only(|path| list.iter().any(|o| o.path == path));

        let near = 1.0 - (-past / SCROLL).exp();
        for one in &mut self.list {
            let Some(goal) = one.goal else { continue };
            let far = goal - one.slide.at;
            one.slide.at += far * near;
            if far.abs() < 0.5 || one.slide.high > 0.0 && goal > one.slide.high - one.slide.shown && one.slide.at >= one.slide.high - one.slide.shown { (one.slide.at, one.goal) = (goal, None); } else { more |= one.out > 0.0; }
        }
        more
    }

    // --- drawing

    // it's here, or on its way to here
    pub fn put(&mut self, id: u64, mut frame: Rect, char: f64) {
        let Some(one) = self.list.iter_mut().find(|o| o.id == id) else { return };
        let file = self.opened.get(&one.path);
        if file.is_some_and(|f| f.clashes()) { frame.y += ASKS; frame.h = (frame.h - ASKS).max(0.0); }
        one.frame = frame;
        let high = file.map_or(0.0, |f| high(&f.doc.text));
        if one.out >= 1.0 { one.slide.set(high, frame.h); } else { (one.slide.high, one.slide.shown) = (high, frame.h); }
        if one.follow && let Some(file) = file { one.keep_sight(&file.doc.text, char); one.slide.by(0.0); }
    }
    // `linked`: the dots start here. Gives back where the cursor is
    pub fn draw(&mut self, p: &mut Painter, zones: &mut Zones, view: &View, id: u64, linked: bool, pencil: &Pencil) -> Option<Rect> { let one = self.list.iter_mut().find(|o| o.id == id)?; settled(p, zones, view, &self.opened, one, linked, pencil) }
    // the ones on their way, on top of everything
    pub fn draw_flying(&self, p: &mut Painter, view: &View, map: Rect, all: Rect) { for one in self.list.iter().filter(|o| o.out > 0.0 && o.out < 1.0) { fly(p, view, &self.opened, one, map, all); } }

    // From each of these to where it is on the map. `main`: the one you're in
    pub fn draw_links(&self, p: &mut Painter, zones: &mut Zones, view: &View, map: Rect, seen: &[u64], main: Option<u64>) {
        if map.w < 60.0 || map.h < 60.0 { return }
        let main = main.filter(|m| seen.contains(m)).or_else(|| seen.iter().copied().max_by_key(|&id| self.used(id)));
        for one in seen.iter().filter_map(|&id| self.one(id)).filter(|o| o.out > 0.7 && o.frame.w > 40.0 && o.frame.h > LINE) {
            let Some(line) = self.text(one.id).map(|t| one.line(t)) else { continue };
            let Some(home) = home(view, &self.opened, one, map) else { continue };
            let y = one.frame.y + EDGES + (line as f64 + 0.5) * LINE - one.slide.at;
            p.inside(map, |p| link(p, zones, door(one.frame, y, map), &home, map, ease((one.out - 0.7) / 0.3), Some(one.id) == main));
        }
    }
}

// Where the dots come in from this file, and which way they go then
fn door(file: Rect, y: f64, map: Rect) -> (Point, Point) {
    let (x, y) = ((file.x + 24.0).clamp(map.x, map.right()), y.clamp(file.y, file.bottom()).clamp(map.y, map.bottom()));
    if file.x >= map.right() - 1.0 { ((map.right(), y), (-1.0, 0.0)) }
    else if file.right() <= map.x + 1.0 { ((map.x, y), (1.0, 0.0)) }
    else if file.y >= map.bottom() - 1.0 { ((x, map.bottom()), (0.0, -1.0)) }
    else { ((x, map.y), (0.0, 1.0)) }
}

// where a text comes from: the box you can see there, and the line in it if that's readable
struct Home { id: Id, place: Rect, line: Option<Rect>, code: Rect, scale: f64, piece: (usize, usize), folder: bool }

fn home(view: &View, opened: &Opened, one: &Open, map: Rect) -> Option<Home> {
    let file = opened.get(&one.path)?;
    let piece = file.look.as_ref()?.near(one.line(&file.doc.text))?;
    let id = view.plan.tiles[piece.0]?; // a test, and those are hidden
    let shown = view.visible_box(id);
    let moved = |r: Rect| rect(r.x + map.x, r.y + map.y, r.w, r.h);
    let code = moved(view.rect_of(End::Line(id, piece.1)));
    Some(Home { id, place: moved(view.rect(shown)), line: (shown == id && view.openness(id) > 0.5).then_some(code), code, scale: view.scale(id), piece, folder: view.plan.boxes[shown].what == What::Folder })
}

fn link(p: &mut Painter, zones: &mut Zones, (start, way): (Point, Point), home: &Home, map: Rect, much: f64, main: bool) {
    let ink = LINK.part(if main { much } else { much * 0.4 });
    let all = rect(map.x + 14.0, map.y + 14.0, map.w - 28.0, map.h - 28.0);
    let target = home.line.unwrap_or(home.place);
    let seen = target.both(&all);
    let on = seen.w > 0.0 && seen.h > 0.0;
    if !on && !main { return } // from every text to somewhere you can't see: that's only a mess
    // the side of it you come from
    let side = |way: f64, low: f64, long: f64| low + long * (1.0 - way) / 2.0;
    let end = if on { (side(way.0, seen.x, seen.w), side(way.1, seen.y, seen.h)) } else { ((target.x + target.w / 2.0).clamp(all.x, all.right()), (target.y + target.h / 2.0).clamp(all.y, all.bottom())) };
    if on {
        match home.line {
            Some(line) => p.fill(line, 0.0, ink.part(0.13)),
            None => p.border(rect(target.x - 2.0, target.y - 2.0, target.w + 4.0, target.h + 4.0), 7.0, 1.5, ink.part(if home.folder { 0.5 } else { 0.9 })),
        }
    }
    let far = ((start.0 - end.0) * way.0 + (start.1 - end.1) * way.1).abs() * 0.5 + 8.0;
    let before = ((end.0 - way.0 * far).clamp(map.x, map.right()), (end.1 - way.1 * far).clamp(map.y, map.bottom()));
    let points = curve(start, (start.0 + way.0 * far, start.1 + way.1 * far), before, end);
    p.path(&points, 6.0, DARK.part(0.55 * much), None); // or you'd lose it in the code
    dots(p, &points, 6.0, 1.35, ink);
    if on { p.dot(end.0, end.1, 6.0, DARK.part(much)); p.dot(end.0, end.1, 4.0, ink); return }
    // it's somewhere else: click, and you're there
    let r = rect(end.0 - 10.0, end.1 - 10.0, 20.0, 20.0);
    let hot = zones.add(p, r, Act::Box(Some(home.id)), crate::ui::Point::None, "It’s over there. Click to go to it");
    p.dot(end.0, end.1, 8.0, DARK.part(much));
    p.ring(end.0, end.1, if hot { 7.0 } else { 5.5 }, 2.0, ink);
}

fn dots(p: &mut Painter, points: &[Point], step: f64, radius: f64, ink: Color) {
    let mut left = step / 2.0; // until the next one
    for pair in points.windows(2) {
        let ((x, y), (dx, dy)) = (pair[0], (pair[1].0 - pair[0].0, pair[1].1 - pair[0].1));
        let long = dx.hypot(dy);
        let mut at = left;
        while at < long { p.dot(x + dx * at / long, y + dy * at / long, radius, ink); at += step; }
        left = at - long;
    }
}

// how the lines are drawn: how big, where the first letter is, and where the first line
struct Look { zoom: f64, left: f64, top: f64, gutter: f64 }

fn gutter(text: &Buffer, char: f64) -> f64 { (text.lines().to_string().len().max(3) as f64 + 3.0) * char }
fn look(one: &Open, text: &Buffer, char: f64) -> Look {
    let gutter = gutter(text, char);
    Look { zoom: 1.0, left: one.frame.x + gutter - one.across, top: one.frame.y + EDGES - one.slide.at, gutter }
}

// On its way from its box to its place, or back. The line you came for starts exactly where it is on the map, and just as big
fn fly(p: &mut Painter, view: &View, opened: &Opened, one: &Open, map: Rect, all: Rect) {
    let Some(file) = opened.get(&one.path) else { return };
    let (Some(text), buffer) = (&file.look, &file.doc.text) else { return };
    let (t, there) = (ease(one.out), look(one, buffer, view.char_width));
    let line = one.line(buffer) as f64;
    // you opened all of it? Then it's its whole box that grows
    let whole = view.plan.boxes.iter().position(|b| b.what == What::File && Some(b.file) == text.file).filter(|_| !one.came).map(|id| view.rect(view.visible_box(id))).map(|r| rect(r.x + map.x, r.y + map.y, r.w, r.h).both(&map)).filter(|r| r.w > 0.0 && r.h > 0.0);
    let from = home(view, opened, one, map);
    let (start, look) = match &from {
        Some(home) if let Some(start) = whole => {
            let zoom = mix(home.scale.min(1.0), 1.0, t);
            (start, Look { zoom, left: mix(start.x + PAD * zoom, there.left, t), top: mix(start.y, one.frame.y + EDGES, t) - one.slide.at * zoom, gutter: there.gutter * t })
        }
        Some(home) => {
            let zoom = mix(home.scale, 1.0, t);
            let shift = text.shift(text.line_of(&view.world, home.piece)) as f64 * view.char_width * home.scale;
            let (y, on) = (mix(home.code.y, there.top + line * LINE, t), home.place.both(&map));
            // out of view? Then it comes from that side
            let at = |low: f64, high: f64, side: f64, end: f64| ((low + high) / 2.0).clamp(side, end);
            let start = if on.w > 0.0 && on.h > 0.0 { on } else { rect(at(home.place.x, home.place.right(), map.x, map.right()), at(home.place.y, home.place.bottom(), map.y, map.bottom()), 0.0, 0.0) };
            (start, Look { zoom, left: mix(home.code.x + PAD * home.scale - shift, there.left, t), top: y - line * LINE * zoom, gutter: there.gutter * t })
        }
        None => (rect(one.frame.right(), one.frame.y, 0.0, one.frame.h), there),
    };
    let r = rect(mix(start.x, one.frame.x, t), mix(start.y, one.frame.y, t), mix(start.w, one.frame.w, t), mix(start.h, one.frame.h, t));
    p.inside(all, |p| {
        p.shadow(rect(r.x, r.y + 6.0, r.w, r.h), 6.0, 24.0, color(0).part(0.7));
        p.fill(r, 6.0 * (1.0 - t), GROUND);
        p.inside(r, |p| code(p, None, view, one, (buffer, text), r, &look, &Pencil::default()));
        p.edge(r, 6.0 * (1.0 - t), LINK.part(0.8 * (1.0 - t)));
    });
}

fn settled(p: &mut Painter, zones: &mut Zones, view: &View, opened: &Opened, one: &mut Open, linked: bool, pencil: &Pencil) -> Option<Rect> {
    let frame = one.frame;
    zones.block(p, frame);
    p.fill(frame, 0.0, GROUND);
    let Some((file, text)) = opened.get(&one.path).and_then(|f| Some((f, f.look.as_ref()?))) else {
        let lines = flow(p, &[dim(format!("{} isn’t there anymore.", one.path))], (frame.w - 40.0).max(60.0));
        p.inside(frame, |p| write(p, &lines, frame.x + 20.0, frame.y + 18.0, 19.0));
        return None
    };
    if file.clashes() { clash(p, zones, one, rect(frame.x, frame.y - ASKS, frame.w, ASKS)); }
    let buffer = &file.doc.text;
    one.across = one.across.min((text.wide as f64 + 4.0) * view.char_width + gutter(buffer, view.char_width) - frame.w).max(0.0);
    p.inside(frame, |p| {
        let look = look(one, buffer, view.char_width);
        zones.add(p, frame, Act::Write(one.id), crate::ui::Point::None, "");
        let caret = code(p, Some(&mut *zones), view, one, (buffer, text), frame, &look, pencil);
        if linked { p.fill(rect(frame.x, look.top + one.line(buffer) as f64 * LINE + 2.0, 3.0, LINE - 4.0), 1.5, LINK); }
        one.slide.draw(p, zones, frame, Scroll::File(one.id));
        caret
    })
}

// two people changed the same lines
fn clash(p: &mut Painter, zones: &mut Zones, one: &Open, r: Rect) {
    zones.block(p, r);
    p.inside(r, |p| {
        p.fill(r, 0.0, color(0x3A1D1D));
        let (middle, mut right) = (r.y + r.h / 2.0, r.right() - 10.0);
        for (words, mine, tip) in [("Take theirs", false, "What’s on the disk now. Yours is one Ctrl Z away"), ("Keep mine", true, "Theirs goes when you save")] {
            right -= p.wide(Font::Ui, 13.0, words) + 20.0;
            button(p, zones, right, middle, words, 10.0, BRIGHT, Some(HOVER), Act::Stays(one.id, mine), tip);
            right -= 6.0;
        }
        let words = p.cut(Font::Ui, 13.0, (right - r.x - 16.0).max(0.0), "Somebody else changed the same lines of this file. Which one stays?");
        p.text(r.x + 12.0, middle, Font::Ui, 13.0, TEXT, &words);
    });
}

// The lines you can see. `zones`: only when it stands still, there's something to click. Gives back where the cursor is
#[allow(clippy::too_many_arguments)]
fn code(p: &mut Painter, mut zones: Option<&mut Zones>, view: &View, one: &Open, (buffer, text): (&Buffer, &Text), frame: Rect, look: &Look, pencil: &Pencil) -> Option<Rect> {
    let (world, map) = (&view.world, &view.world.map);
    let (zoom, high, char) = (look.zoom, LINE * look.zoom, view.char_width * look.zoom);
    if FONT * zoom < 3.0 { return None } // nobody can read that
    let y = |line: usize| look.top + line as f64 * high;
    let first = (((frame.y - look.top) / high).floor().max(0.0) as usize).min(buffer.lines());
    let last = (((frame.bottom() - look.top) / high).ceil().max(0.0) as usize).clamp(first, buffer.lines());
    let numbers = frame.x + look.gutter - 2.0 * view.char_width;
    let body = rect(frame.x + look.gutter - view.char_width, frame.y, (frame.right() - frame.x - look.gutter + view.char_width).max(0.0), frame.h);
    let here = one.cursor_line(buffer);
    // below the letters: the line you're in, what's selected, and what you look for
    if one.came || pencil.here { p.fill(rect(frame.x, y(here), frame.w, high), 0.0, color(0xFFFFFF).part(if one.on.selects() { 0.035 } else { 0.06 })); }
    let (from, to) = (buffer.start(first), buffer.next(last.max(1) - 1));
    let part = |p: &mut Painter, r: &std::ops::Range<usize>, ink: Color, edge: Option<Color>| for line in buffer.line_of(r.start).max(first)..(buffer.line_of(r.end) + 1).min(last) {
        let (start, end) = (buffer.start(line).max(r.start), buffer.end(line).min(r.end));
        let (a, b) = (buffer.column(start.min(end)), buffer.column(end.max(start.min(end))));
        // the end of the line is selected too: you see a bit of it
        let more = if r.end > buffer.end(line) { 0.5 } else { 0.0 };
        let place = rect(look.left + a as f64 * char, y(line), ((b - a) as f64 + more) * char, high);
        p.fill(place, 0.0, ink);
        if let Some(edge) = edge { p.edge(place, 2.0, edge); }
    };
    let seen_part = |list: &[std::ops::Range<usize>]| { let a = list.partition_point(|r| r.end < from); a..a + list[a..].partition_point(|r| r.start <= to) };
    let main = one.on.main();
    p.inside(body, |p| {
        for r in &pencil.found[seen_part(pencil.found)] { let on = *r == main.range(); part(p, r, LINK.part(if on { 0.4 } else { 0.17 }), on.then_some(LINK)); }
        let chosen: Vec<std::ops::Range<usize>> = one.on.list.iter().filter(|c| !c.empty()).map(Cursor::range).collect();
        for r in &chosen[seen_part(&chosen)] { part(p, r, CHOSEN.part(if pencil.here { 0.55 } else { 0.35 }), None); }
        // the same word, somewhere else
        let word = &buffer.all()[main.range()];
        if pencil.found.is_empty() && word.len() > 1 && word.len() < 100 && !word.contains('\n') && word.trim().len() == word.len() {
            for r in find::find(&buffer.all()[from..to], word, true, false) { let r = from + r.start..from + r.end; if !chosen.contains(&r) { part(p, &r, color(0xFFFFFF).part(0.09), None); } }
        }
        // the bracket you're at, and the one that belongs to it
        if pencil.here && main.empty() {
            let at = [Some(main.to), buffer.before(main.to).map(|c| main.to - c.len_utf8())].into_iter().flatten().filter(|&at| buffer.after(at).is_some_and(|c| rust::closes(c).or(rust::opens(c)).is_some())).find_map(|at| Some([at, rust::partner(buffer.all(), at)?]));
            for at in at.into_iter().flatten() { part(p, &(at..at + 1), color(0xFFFFFF).part(0.1), Some(color(0x8A8A8A))); }
        }
    });
    let mut seen: Vec<usize> = Vec::new(); // pieces
    for line in first..last {
        let (row, piece) = (rect(frame.x, y(line), frame.w, high), text.piece(line));
        let mut alpha = 1.0;
        if let Some((tile, n)) = piece {
            if seen.last() != Some(&tile) { seen.push(tile); }
            let tile = &map.tiles[tile];
            if tile.changed.contains(&n) { p.fill(row, 0.0, FRESH.part(0.09)); p.fill(rect(row.x, row.y, 3.0, high), 0.0, FRESH); }
            if tile.off || tile.gray.iter().any(|g| g.0 <= n && n <= g.1) { alpha = SWITCHED_OFF; }
        }
        let (shift, parts) = text.parts(world, line);
        let middle = row.y + high / 2.0;
        // a long line goes below the numbers
        p.inside(rect(body.x, row.y, body.w, high), |p| for part in parts {
            let x = look.left + (shift + part.at) as f64 * char;
            if x > frame.right() { break }
            p.text(x, middle, Font::Code, FONT * zoom, COLORS[part.color].part(alpha), &part.text);
            let link = part.link.zip(piece).map(|(l, (tile, _))| map.tiles[tile].links[l]).filter(|l| view.seen(l.to));
            let (Some(link), Some(zones)) = (link, zones.as_mut()) else { continue };
            let r = rect(x, row.y, columns(&part.text) as f64 * char, high);
            // a click is for the cursor. With Ctrl it goes to what that is
            let act = if pencil.jumps { Act::Go { tile: link.to, line: Some(link.target), member: link.member } } else { Act::Write(one.id) };
            if zones.add(p, r, act, crate::ui::Point::Code(link.to, link.target), "") && pencil.jumps { p.fill(rect(r.x, middle + high * 0.36, r.w, 1.0), 0.0, COLORS[part.color]); }
        });
        if numbers > frame.x + 8.0 { p.squeezed(numbers, middle, Side::Right, Font::Code, 11.0, look.gutter, if (one.came || pencil.here) && here == line { TEXT } else { FAINT.part(0.6) }, &(line + 1).to_string()); }
    }
    for id in seen {
        let tile = &map.tiles[id];
        let top = text.now(tile.line.saturating_sub(1)); // its first line in the file
        for (n, _) in &tile.removed { p.fill(rect(frame.x, y(text.now((tile.line + n).saturating_sub(1))) - 2.0, 9.0, 4.0), 0.0, GONE); }
        // what the compiler says is about what's saved. You wrote in here since then? Then its places aren't right anymore
        let one_piece = (0..tile.code.len()).all(|n| text.piece(top + n) == Some((id, n)));
        // what the compiler says, the same as on the map
        let left = look.left + text.shift(top) as f64 * char - PAD * zoom;
        if one_piece { view.draw_mistakes(p, id, tile, rect(left, frame.y, frame.right() - left, frame.h), zoom, 1.0, (first.saturating_sub(top), last.saturating_sub(top).min(tile.code.len())), &|n| y(top + n)); }
    }
    if zones.is_none() { return None }

    // the cursors, on top of the letters
    let place = |at: usize| rect(look.left + buffer.column(at) as f64 * char, y(buffer.line_of(at)), 2.0, high);
    let caret = place(main.to);
    p.inside(body, |p| {
        if !pencil.here { return }
        if pencil.caret && pencil.half.is_empty() { for c in one.on.list.iter().filter(|c| c.to >= from && c.to <= to) { p.fill(rect(place(c.to).x - 1.0, place(c.to).y + 1.0, 2.0, high - 2.0), 0.0, ACCENT); } }
        if !pencil.half.is_empty() {
            let wide = p.wide(Font::Code, FONT, pencil.half);
            p.fill(rect(caret.x, caret.y, wide, high), 0.0, HOVER);
            p.text(caret.x, caret.y + high / 2.0, Font::Code, FONT, BRIGHT, pencil.half);
            p.fill(rect(caret.x, caret.y + high - 2.0, wide, 1.0), 0.0, BRIGHT);
        }
    });
    Some(caret)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_word_under_the_mouse() {
        let at = |text: &str, column: f64| Word::at("a.rs", 3, text, column).map(|w| text[w.from..w.to].to_string());
        let line = "\tlet ă漢b = call_me(12, a1);"; // a tab is as wide as four letters, and 漢 as two
        let tab = columns("\t") as f64;
        assert_eq!((at(line, 0.0), at(line, tab - 0.1)), (None, None));
        assert_eq!((at(line, tab), at(line, tab + 2.9), at(line, tab + 3.0)), (Some("let".into()), Some("let".into()), None));
        for column in 4..8 { assert_eq!(at(line, tab + column as f64), Some("ă漢b".into())); }
        assert_eq!((at(line, tab + 8.0), at(line, tab + 11.0), at(line, tab + 18.0)), (None, Some("call_me".into()), None));
        // a number is no name, and there's nothing in front of the line or behind it
        assert_eq!((at(line, tab + 19.0), at(line, tab + 23.0)), (None, Some("a1".into())));
        assert_eq!((at(line, -1.0), at(line, 99.0), at("", 0.0)), (None, None, None));
    }
}
