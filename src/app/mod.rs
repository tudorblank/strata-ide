mod bars;
pub mod desk;
mod hover;
mod in_box;
mod input;
mod notes;
mod offers;
mod typing;
pub mod window;
mod windows;

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use crate::dock::{Dock, Pane, Place as Room, Side, Spot};
use crate::git::Past;
use crate::draw::fonts::Font;
use crate::draw::ink::{ACCENT, DARK, DIM, EDGE, GONE, PANEL, TEXT};
use crate::draw::paint::{color, Painter, Rect, rect};
use crate::map::data::{Place, Since};
use crate::map::intro::Part;
use crate::map::world::World;
use crate::offers::Question;
use crate::problems::said::{Checked, Level};
use crate::reader::News;
use crate::side::block_view::Blocks;
use crate::side::doc::{dim, Doc, flow, Item, key_cap, sections, write};
use crate::opened::Opened;
use crate::side::file_view::{Files, Pencil};
use crate::side::find_bar::Finder;
use crate::side::panel::{Panel, starts_open};
use crate::side::small::{draw_peek, draw_tour, Found, Peek, Pick, Search};
use crate::side::strip::Strip;
use crate::side::tabs;
use crate::ui::{Act, Answer, button, Edge, Leaf, Point, Scroll, Sharing, Zone, Zones};
use crate::view::{Camera, Hit, View};
use crate::view::ask::{Data, Near};
use crate::view::layout::{Id, Plan, What};
use crate::view::question::{Ask, Mode};
use crate::yours::Yours;
use crate::yours::sticky::{draw, Note, tall, Writing, FAR, LEAST, MOST_WIDE, WIDE};

// everything the window knows, and what it does with a click, a key, or a newer map

pub const HEADER: f64 = 40.0;
const PANEL_WIDE: f64 = 360.0;
const LEAVES: f64 = 40.0; // the pages of the side bar, on top of it

// what only the computer can do
#[derive(Clone, PartialEq, Debug)]
pub enum Wish {
    Open { file: String, line: usize },
    Story { file: String, first: usize, last: usize },
    Copy(String),
    Since(Since),
    Looked(bool),
    Past, // which commits there are
    Explain(String), // the compiler's page about an error
    Again, // read the project once more
    Paste,
    Format { path: String, text: String }, // with rustfmt
    Offers(Arc<Question>), // what fits where you type
    More(Arc<Question>, serde_json::Value), // you took this one: what else does it need
    Meaning(Arc<Question>), // what the name there is
    Docs(Arc<Question>, String, serde_json::Value), // what's written about this suggestion
    Whole, // the whole screen, or a window again
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press { Char(char), Escape, Enter, Backspace, Delete, Left, Right, Up, Down, Home, End, PageUp, PageDown, Tab, F3, F5, F8, F11, F12 }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Button { Left, Middle, Right }
#[derive(Clone, Copy, Default, Debug)]
pub struct Held { pub ctrl: bool, pub shift: bool, pub alt: bool }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cursor { Arrow, Hand, Grab, Grabbing, Text, Size(Edge) }

#[derive(Clone)]
struct Here { camera: Camera, key: Option<String>, picked: Vec<String>, mode: Option<Mode>, graph: bool, file: Option<(String, usize)> } // did you see the graph, and which file were you in

struct Walk { name: String, at: usize, was: Here }

// a button that's down
enum Down { Text { id: u64, by: typing::By, from: std::ops::Range<usize>, start: (usize, usize), x: f64, y: f64, moved: bool }, Tab { pane: Pane, x: f64, y: f64, moved: bool }, Edge { split: u64, number: usize }, Map { x: f64, y: f64, moved: bool, camera: Camera, left: bool }, Zone(Zone), Bar(Scroll, f64), Box { id: Id, x: f64, y: f64, grab: (f64, f64), moved: bool }, Note { note: usize, x: f64, y: f64, grab: (f64, f64), moved: bool }, Size { note: usize, edge: Edge, from: [f64; 4], high: f64, off: (f64, f64), x: f64, y: f64, moved: bool } }

const SLOW: f64 = 500.0; // catching up takes longer than this: then it says so
const BIGGEST: f64 = 1.25; // a note, however close you are

type Lines = (String, usize, usize); // a file, the first line and the last
type Story = Vec<(u64, String)>; // commits: when, and what they say

pub struct App {
    pub view: View,
    pub ready: bool,
    pub mode: Option<Mode>,
    pub doc: Doc,
    pub strip: Strip,
    pub search: Search,
    dock: Dock,
    blocks: Blocks,
    files: Files,
    in_text: bool, // the keys are for the file you're in, and not for the map
    boxed: Option<u64>, // you write in a box on the map, and this is its text
    jump: Option<(f64, (usize, usize, Option<usize>))>, // you clicked on a name. When, and to where
    sketched: u64, // the map shows what's in the files since this turn
    wrote: bool, // you changed something in it, since you came here
    finder: Finder,
    offers: offers::Offers, // what fits where you type
    tapped_text: Option<(f64, usize, usize)>, // when, where, and how many times in a row
    touched: f64, // you typed something, or moved the cursor. It blinks from then on
    half: String, // a letter that isn't finished yet
    copied: Option<String>, // whole lines. Paste them, and they go above the one you're in
    asks: Option<Pane>, // it isn't saved, and you want to close it
    hint: Option<Rect>, // where the tab you drag would go
    stepped: f64, // when everything there moved the last time
    tapped: Option<(f64, Id)>, // the last box you clicked, and when
    tapped_tab: Option<(f64, Pane)>,
    opened: f64, // when a click opened a text
    walk: Option<Walk>,
    home: Option<Camera>, // where we were before the question
    history: Vec<Here>,
    ahead: Vec<Here>, // where we came back from
    pub tests: bool,
    pub yours: Yours,
    state: (String, bool), // at the top, and is it bad
    pub reading: bool,
    pub changed: bool, // you don't look at it, and the files are newer than the map
    updating: Option<f64>, // since when
    waiting: Option<Box<World>>, // it's newer, but you're in the middle of something
    pub trouble: Option<String>, // why it couldn't be read the last time
    checked: Checked, // what the compiler said the last time
    checking: Option<f64>, // it's looking again, since then
    explained: HashMap<String, Option<Vec<Part>>>, // none: we asked
    stories: HashMap<Lines, Option<Story>>,
    telling: Option<Lines>, // whose commits are at the end of the panel
    peek: Option<(Peek, f64, f64)>,
    due: Option<(f64, Peek, f64, f64)>, // shown when you rest there long enough
    hover: hover::Hover,
    pub zones: Zones,
    mouse: Option<(f64, f64)>,
    down: Option<Down>,
    pub wishes: Vec<Wish>,
    w: f64, h: f64,
    now: f64,
    last: Option<(Option<Id>, Option<Ask>, Option<(usize, usize)>, Leaf)>, // what the panel shows
    page: Option<(usize, usize)>, // an introduction that's completely open, and the piece we came for
    pub caret: Rect,
    leaf: Leaf,
    moving: bool, // dragging takes a box, not the map
    pub held: Held,
    writing: Option<Writing>,
    clicked: Option<(f64, f64)>, // in that note
    placed: HashMap<usize, Rect>, // where the notes are on the map, now
    hang: Option<(usize, f64)>, // you drag the top of that note, so its bottom has to stay there
    until: Option<f64>, // what it says at the top goes away then
    noted: bool, // there's something new in the project's notes, but you're in the middle of something
}

impl App {
    // `file`: where it's kept what you make. `root`: the project, if your notes may go in there
    pub fn new(char_width: f64, file: Option<PathBuf>, root: Option<PathBuf>) -> Self {
        let yours = Yours::open(file, root);
        let mut view = View::new(char_width);
        view.read = yours.read().iter().copied().collect();
        let (dock, files) = windows::from_last_time(&yours);
        Self {
            view, ready: false, mode: None, doc: Doc::default(), strip: Strip::default(), search: Search::default(), dock, blocks: Blocks::new(yours.pins().to_vec()), files, in_text: false, boxed: None, jump: None, sketched: 0, wrote: false, finder: Finder::default(), offers: offers::Offers::default(), tapped_text: None, touched: 0.0, half: String::new(), copied: None, asks: None, hint: None, stepped: 0.0, tapped: None, tapped_tab: None, opened: f64::MIN, walk: None, home: None,
            history: Vec::new(), ahead: Vec::new(), tests: false, yours, state: ("Reading the code…".into(), false), reading: true, changed: false, updating: None, waiting: None, trouble: None, checked: Checked::default(), checking: None, explained: HashMap::new(), stories: HashMap::new(), telling: None, peek: None, due: None, zones: Zones::default(),
            hover: hover::Hover::default(), mouse: None, down: None, wishes: Vec::new(), w: 1000.0, h: 700.0, now: 0.0, last: None, page: None, caret: Rect::default(),
            leaf: Leaf::Here, moving: false, held: Held::default(), writing: None, clicked: None, placed: HashMap::new(), hang: None, until: None, noted: false,
        }
    }

    // your code is in here. `locked`: nothing may be written there. `drafts`: where it keeps what you didn't save yet
    pub fn write_in(&mut self, root: PathBuf, locked: bool, drafts: Option<PathBuf>) { self.files.opened = Opened::new(root, locked, drafts); }
    // is there anything you'd lose
    pub fn unsaved(&self) -> bool { self.yours.pending() || self.files.opened.dirty() }
    pub fn unsaved_files(&self) -> Vec<String> { self.files.opened.unsaved() }

    pub fn since(&self) -> Since { self.yours.since() }
    pub fn say(&mut self, words: String, bad: bool) { (self.state, self.until) = ((words, bad), None); }
    #[cfg(feature = "check")]
    pub fn at_top(&self) -> &str { &self.state.0 }
    fn say_short(&mut self, words: &str) { self.say(words.into(), false); self.until = Some(self.now + 1800.0); }
    // what whoever reads the project has to say
    pub fn news(&mut self, news: News) {
        match news {
            News::Reading(words) => { self.reading = true; self.say(words, false); }
            News::Updating => { self.updating.get_or_insert(self.now); }
            News::Sure => self.updating = None,
            News::Problem(why) => { (self.reading, self.changed, self.updating, self.trouble) = (false, false, None, Some(why)); if !self.ready { self.say(String::new(), false); } }
            News::Checking => { self.checking.get_or_insert(self.now); if self.ready { self.light(); } }
            News::Checked(found) => self.checked(*found),
            News::Explained(code, text) => { self.explained.insert(code, Some(crate::map::intro::read(&text))); if self.ready { self.light(); } }
            News::Changed(yes) => self.changed = yes,
            News::Formatted { path, was, now } => self.formatted(&path, &was, now),
            News::Offers(about, all) => self.offered(about, all),
            News::More(about, edits) => self.more_of_it(&about, edits),
            News::Meaning(about, meaning) => self.meant(&about, meaning),
            News::Docs(name, meaning) => self.offer_says(&name, meaning),
            News::Notes => { self.noted = true; self.catch_up(); }
            // same code, compared with something else. You asked for that
            News::Compared(world) => { if !self.reading { self.say(String::new(), false); } self.waiting = Some(world); self.catch_up(); }
            News::Past(list) => self.past(list),
            News::Story(key, list) => self.told(key, list),
            News::Ready(world) => {
                if std::mem::take(&mut self.reading) { self.say(String::new(), false); }
                (self.changed, self.updating, self.trouble) = (false, None, None);
                self.waiting = Some(world);
                self.catch_up();
                self.say_yours();
            }
        }
    }

    // The compiler is done. The one you're looking at can be gone now: that's good news
    fn checked(&mut self, found: Checked) {
        self.checking = None;
        self.checked = found;
        if !self.ready { return }
        let was = self.mode.as_ref().filter(|m| m.ask == Ask::Problem).map(|m| m.text.clone());
        self.view.set_problems(&self.checked);
        if self.view.hover.problem.is_some() || self.view.hover.badge.is_some() { self.view.hover = Hit::default(); self.hide(); }
        self.light();
        if was.is_some() && self.mode.is_none() && self.checked.ran { self.say_short("The compiler doesn’t say that anymore"); }
    }
    #[cfg(feature = "check")]
    pub fn checking(&self) -> bool { self.checking.is_some() }
    #[cfg(feature = "check")]
    pub fn heard(&self) -> bool { self.checked != Checked::default() }
    #[cfg(feature = "check")]
    pub fn say_problems(&self) -> String {
        let mut out = format!("ran: {}. {}{} left out\n", self.checked.ran, self.checked.trouble, self.checked.left.len());
        for found in &self.view.problems {
            out += &format!("{:?} {} {}\n", found.problem.level, found.problem.code.as_deref().unwrap_or("-"), found.problem.what);
            for (spot, at) in found.problem.spots.iter().zip(&found.at) {
                let place = match *at {
                    crate::problems::said::At::Line { tile, line, from, to } => format!("{} «{}»", self.view.world.map.full(tile), self.view.world.map.tiles[tile].code[line].chars().skip(from).take(to - from).collect::<String>()),
                    other => format!("{other:?}"),
                };
                out += &format!("    {}:{} {:?} {place}: {}\n", spot.file, spot.line, spot.moment, spot.words);
                let part = |text: &str, from: usize, to: usize| text.chars().skip(from).take(to - from).collect::<String>().trim_end().to_string();
                if let crate::problems::said::At::Line { tile, line, from, to } = *at && part(&spot.text, spot.from, spot.to) != part(&self.view.world.map.tiles[tile].code[line], from, to) { out += "    NOT THE SAME LETTERS\n"; }
            }
        }
        out
    }

    // The newest map, but not while you drag something or fly somewhere. It can wait for that
    fn catch_up(&mut self) {
        if self.ready && (self.busy() || self.view.flies()) { return }
        if let Some(world) = self.waiting.take() {
            let before = self.ready.then(|| self.view.seen_now());
            let place = self.box_place();
            self.arrange(Some(*world));
            if let Some(before) = before { self.view.come_from(&before, None, self.now); }
            if let Some(place) = place { self.stay_with(place); }
            if let Some(path) = self.box_here().map(|id| self.files.path(id).to_string()) { self.show_clash(&path); }
        }
        if self.ready && self.writing.is_none() && std::mem::take(&mut self.noted) { self.look_in(); }
    }

    pub fn title(&self) -> String { if self.ready { format!("{}{} – Strata IDE", if self.unsaved() { "● " } else { "" }, self.view.world.map.name) } else { "Strata IDE".into() } }

    // --- where everything goes

    fn doc_frame(&self) -> Rect { let r = self.panel_frame(); rect(r.x, r.y + LEAVES, r.w, (r.h - LEAVES).max(1.0)) }
    fn panel_frame(&self) -> Rect { let (_, panel) = self.sides(); rect(self.w - panel, HEADER, panel, self.h - HEADER) }
    fn strip_frame(&self) -> Rect { rect(0.0, HEADER, self.sides().0, self.h - HEADER) }

    fn fit(&mut self) { let map = self.map_frame(); if (map.w, map.h) != (self.view.w, self.view.h) { self.view.resize(map.w, map.h); } }
    pub fn resize(&mut self, w: f64, h: f64) {
        if (w, h) == (self.w, self.h) { return }
        // you saw the whole map? Then you still do
        let whole = self.sees_all();
        (self.w, self.h) = (w, h);
        self.lay();
        self.fit();
        if whole { self.view.camera = self.view.aim(None); }
    }
    fn sees_all(&self) -> bool { self.view.selected.is_none() && (self.view.camera.zoom / self.view.fit - 1.0).abs() < 0.01 }

    pub fn panel<'a>(&'a self, pinned: &'a dyn Fn(usize) -> bool) -> Panel<'a> { Panel { page: self.page, leaf: self.leaf(), checked: &self.checked, checking: self.checking.is_some(), explained: &self.explained, yours: &self.yours, places: Vec::new(), view: &self.view, tests: self.tests, pinned } }

    // the page you see. Nothing selected, and nothing asked? Then it's about the project
    fn leaf(&self) -> Leaf { if self.leaf == Leaf::Here && self.view.selected.is_none() && self.mode.is_none() { Leaf::Overview } else { self.leaf } }

    // --- choosing

    pub fn select(&mut self, id: Option<Id>, line: Option<usize>) { self.select_on(Leaf::Here, id, line); }
    fn select_on(&mut self, leaf: Leaf, id: Option<Id>, line: Option<usize>) {
        self.leave_box();
        (self.view.selected, self.view.target, self.mode, self.page, self.leaf) = (id, line, None, None, leaf);
        self.view.picked.clear();
        if let Some(id) = id { self.came_to(id, line); }
        self.light();
    }
    // you looked at this one: it's in your last places, and its file goes there if it's open
    fn came_to(&mut self, id: Id, line: Option<usize>) {
        let Some((tile, member)) = self.view.what(id) else { return };
        self.yours.been(self.view.plan.key(id).to_string(), line);
        self.files.follow(&self.view, tile, line.or(member.map(|m| self.view.world.map.tiles[tile].members[m].from.0)).unwrap_or(0));
    }

    // Ctrl and a click: this one too, or not anymore. What you had selected is the first one
    pub fn pick(&mut self, id: Id) {
        self.leave_box();
        let id = self.view.whole(id);
        let mut picked = std::mem::take(&mut self.view.picked);
        if picked.is_empty() { picked.extend(self.view.selected.map(|id| self.view.whole(id))); }
        let had = picked.iter().position(|&p| p == id);
        if let Some(at) = had { picked.remove(at); } else {
            // something in a box you picked: then you don't mean all of that box anymore, or nothing in it would step back
            picked.retain(|&p| !self.view.plan.up(id).any(|up| up == p));
            picked.push(id);
        }
        (self.view.selected, self.view.target, self.mode, self.page, self.leaf) = (picked.last().copied(), None, None, None, Leaf::Here);
        self.view.picked = picked;
        if had.is_none() { self.came_to(id, None); }
        self.light();
    }

    // lights up what's connected to the selected thing, or what `mode` asks for
    fn light(&mut self) {
        let view = &mut self.view;
        view.find_unread();
        view.about = None;
        view.lit.clear(); view.lines.clear(); view.found.clear(); view.trail.clear(); view.spread.clear();
        (view.chosen_arrow, view.pairs, view.quiet) = (None, None, self.mode.is_some());
        let mut near = None;
        let plain = self.mode.as_ref().is_none_or(|m| m.ask == Ask::Arrow);
        if plain { view.light_picked(); }
        if plain && let Some((tile, member)) = view.selected.and_then(|id| view.what(id)) {
            if !view.picked.is_empty() { if view.picked.len() == 1 { near = Some(Near::of(view, tile)); } }
            else if member.is_some() { if let Some(id) = view.selected { view.light_member(id); } } else { let n = Near::of(view, tile); view.light_tile(tile, &n); near = Some(n); }
        }
        let mut data = Data::None;
        if let Some(mode) = &self.mode {
            match view.ask(mode) { Some(answer) => data = answer, None => { self.mode = None; return self.light() } } // it's about something that's gone
        }
        self.mark(None);

        let mut strip = std::mem::take(&mut self.strip);
        strip.show(&self.view, &self.panel(&|_| false), self.mode.as_ref(), &data);
        self.strip = strip;
        self.fit();

        if self.view.lit.len() > 1 || self.mode.is_some() {
            let plan = self.view.plan.clone();
            for (&tile, &(step, _)) in &self.view.lit {
                if step == 0 && self.mode.is_none() { continue }
                for up in plan.tiles[tile].into_iter().flat_map(|id| plan.up(id)).skip(1) { *self.view.spread.entry(up).or_default() += 1; }
            }
        }

        let shown = if self.dock.sees(Pane::Blocks) { self.blocks.shown(&self.view) } else { Vec::new() }; // closed? Then P opens it again
        let places = self.yours.places().iter().filter_map(|p| Some((self.view.plan.find(&p.0)?, p.1))).filter(|p| self.view.what(p.0).is_some()).collect();
        let been = !self.yours.places().is_empty() && self.page.is_none();
        let items = if self.ready { Panel { places, ..self.panel(&|t| shown.contains(&t)) }.show(near.as_ref(), self.mode.as_ref(), &data) } else { Vec::new() };
        let items = sections(items, &|name| self.yours.fold(name).unwrap_or(starts_open(name) && !(been && name == "Start here")));
        // a tree stays where it is, whatever you click in it
        let last = Some((self.view.selected.filter(|_| self.leaf != Leaf::Folders), self.mode.as_ref().map(|m| m.ask), self.page, self.leaf()));
        self.doc.set(items, self.last == last); // the same thing again: don't jump to the top
        self.last = last;
        self.tell();
    }

    // which commits wrote the selected thing. Git needs a moment
    fn tell(&mut self) {
        self.telling = None;
        if let Some(code) = self.view.about.and_then(|n| self.view.problems[n].problem.explained()).map(String::from) && !self.explained.contains_key(&code) {
            self.explained.insert(code.clone(), None);
            self.wishes.push(Wish::Explain(code));
        }
        if self.mode.is_some() || self.leaf() != Leaf::Here || self.view.picked.len() > 1 { return }
        let view = &self.view;
        let Some(id) = view.selected else { return };
        let tile = match view.plan.boxes[id].what {
            What::Tile => view.plan.boxes[id].tile,
            What::Type => match view.tiles_in(id).into_iter().find(|&t| view.world.map.tiles[t].kind.is_type()) { Some(main) => main, None => return },
            _ => return,
        };
        let tile = &view.world.map.tiles[tile];
        let key = (view.world.map.files[tile.file].path.clone(), tile.line, tile.line + tile.code.len() - 1);
        self.telling = Some(key.clone());
        match self.stories.get(&key) {
            Some(Some(list)) => { let rows = self.fold_story(list); self.doc.items.extend(rows); self.doc.changed(); }
            Some(None) => {}
            None => { self.wishes.push(Wish::Story { file: key.0.clone(), first: key.1, last: key.2 }); self.stories.insert(key, None); }
        }
    }
    fn fold_story(&self, list: &Story) -> Vec<Item> { sections(Panel::story(list), &|name| self.yours.fold(name).unwrap_or(starts_open(name))) }
    pub fn told(&mut self, key: Lines, list: Story) {
        if self.telling.as_ref() == Some(&key) && self.stories.get(&key).is_some_and(Option::is_none) { let rows = self.fold_story(&list); self.doc.items.extend(rows); self.doc.changed(); }
        self.stories.insert(key, Some(list));
    }

    // marks every use of one thing in the code
    fn mark(&mut self, what: Option<(usize, Option<usize>)>) { self.view.marks = what.or_else(|| self.view.selected.and_then(|id| self.view.what(id)).filter(|w| w.1.is_some())); }
    fn point(&mut self, tile: Option<(usize, Option<usize>)>) {
        self.view.hover = Hit { at: tile.and_then(|t| self.view.plan.tiles.get(t.0).copied().flatten()).map(|id| self.view.visible_box(id)), ..Default::default() };
        self.mark(tile.filter(|t| t.1.is_some()));
    }

    // --- going places

    fn here(&self) -> Here { Here { camera: self.view.camera, key: self.view.selected.map(|id| self.view.plan.key(id).to_string()), picked: self.view.picked.iter().map(|&id| self.view.plan.key(id).to_string()).collect(), mode: self.mode.clone(), graph: self.sees_graph(), file: self.reading_at() } }
    fn remember(&mut self) {
        self.history.push(self.here());
        if self.history.len() > 200 { self.history.remove(0); }
        self.ahead.clear();
    }
    fn hide(&mut self) { (self.peek, self.due) = (None, None); self.hover.stop(); }

    pub fn go(&mut self, tile: usize, line: Option<usize>, member: Option<usize>) {
        if tile >= self.view.plan.tiles.len() { return }
        if self.view.plan.tiles[tile].is_none() && !self.tests { self.switch_tests(); } // it was hidden
        let Some(id) = self.view.plan.tiles[tile] else { return };
        self.remember();
        self.hide();
        let reads = self.reads();
        match member.and_then(|m| self.view.plan.member(tile, m)) { Some(member) => self.select(Some(member), None), None => self.select(Some(id), line) }
        // a long one: make sure the line we came for is on screen
        let to = self.settled(|view| {
            let (b, mut to) = (&view.plan.boxes[id], view.aim(view.selected));
            if let Some(line) = line {
                let (y, half) = (b.y + line as f64 * crate::view::layout::LINE * b.k, view.h / 2.0 / to.zoom);
                if (y - to.y).abs() > half - 60.0 { to.y = y; }
            }
            to
        });
        self.fly(to);
        if reads { self.read_at(tile, line.unwrap_or(0)); }
    }

    pub fn go_box(&mut self, id: Option<Id>) {
        if let Some(id) = id && id >= self.view.plan.boxes.len() { return }
        if let Some((tile, Some(member))) = id.and_then(|id| self.view.what(id)) { let line = self.view.world.map.tiles[tile].members[member].from.0; return self.go(tile, Some(line), Some(member)) }
        // you're reading files, and don't see the graph. A folder or everything is only there, though
        if let Some(id) = id && !self.sees_graph() && !matches!(self.view.plan.boxes[id].what, What::Folder) { self.select(Some(id), None); let to = self.settled(|v| v.aim(Some(id))); self.fly(to); return self.open_text(id, false) }
        self.remember();
        self.hide();
        self.show_graph();
        self.select(id, None);
        let to = self.settled(|v| v.aim(id));
        self.fly(to);
    }

    // goes to what it's about, and opens the whole text there
    fn read_page(&mut self, number: usize, part: usize) {
        let world = self.view.world.clone();
        let Some(page) = world.map.pages.get(number) else { return };
        let plan = &self.view.plan;
        let folder = page.folder.as_ref().and_then(|name| plan.folders.iter().copied().find(|&f| plan.boxes[f].name == *name));
        let file = page.file.filter(|_| !page.home).and_then(|file| folder.and_then(|f| plan.boxes[f].children.iter().copied().find(|&c| plan.boxes[c].file == file)));
        if folder.is_none() && page.folder.is_some() { return } // hidden with the tests
        self.go_box(file.or(folder));
        self.page = Some((number, part));
        self.light();
    }

    // another way to look, that Back can undo
    pub fn set_mode(&mut self, next: Option<Mode>) {
        let Some(next) = next else {
            let Some(mode) = &self.mode else { return };
            let stay = mode.ask == Ask::Arrow;
            self.remember();
            self.hide();
            self.mode = None;
            self.light();
            if let Some(home) = self.home && !stay { self.fly(home); }
            return;
        };
        self.remember();
        self.hide();
        self.show_graph(); // the answer is on there
        if self.mode.is_none() { self.home = Some(self.view.camera); }
        self.leaf = Leaf::Here;
        if next.ask == Ask::Problem && !self.tests && self.view.problem(&next.text).is_some_and(|n| self.view.hidden(n)) { self.switch_tests(); }
        self.mode = Some(next);
        self.light();
        let to = match self.mode.as_ref().map(|m| m.ask) { None | Some(Ask::Arrow) => return, Some(Ask::Both) => Some(self.settled(|v| v.aim(None))), Some(Ask::Problem) => self.settled(|v| v.aim_problem()), _ => self.settled(|v| v.aim_lit()) };
        if let Some(to) = to { self.fly(to); }
    }

    // from the one you're looking at, or from the first one
    fn next_problem(&mut self, on: bool) {
        let many = self.view.problems.len();
        if many == 0 { return self.say_short(if self.checking.is_some() { "The compiler is still looking" } else if self.checked.ran { "The compiler has nothing to say" } else { "The compiler didn’t look at this code" }) }
        let next = match self.view.about { Some(now) => (now + if on { 1 } else { many - 1 }) % many, None => if on { 0 } else { many - 1 } };
        self.look_at(next);
    }
    fn look_at(&mut self, problem: usize) { let text = self.view.problems[problem].problem.key.clone(); self.set_mode(Some(Mode { text, ..Mode::new(Ask::Problem) })); }

    fn travel(&mut self, back: bool) {
        let Some(to) = (if back { self.history.pop() } else { self.ahead.pop() }) else { return };
        let here = self.here();
        if back { self.ahead.push(here); } else { self.history.push(here); }
        self.restore(to);
    }
    fn restore(&mut self, was: Here) {
        self.hide();
        if was.graph { self.show_graph(); }
        self.select(was.key.and_then(|k| self.view.plan.find(&k)), None);
        if let Some((path, line)) = was.file { self.open_file(&path, Some(line), false); } // after that: choosing something scrolls to it
        self.view.picked = was.picked.iter().filter_map(|k| self.view.plan.find(k)).collect();
        if !self.view.picked.is_empty() { self.view.selected = self.view.picked.last().copied(); }
        if was.mode.is_some() || !self.view.picked.is_empty() { self.mode = was.mode; self.light(); }
        self.fly(was.camera);
    }

    fn ask_way(&mut self, id: Id, from: bool) {
        let name = self.panel(&|_| false).name(id);
        let hint = if from { format!("Find a way to {name}, from which function?") } else { format!("Find a way from {name} to…") };
        self.start_search(hint, Some(if from { Pick::From(id) } else { Pick::To(id) }));
    }

    // --- the tour

    fn stop_at(&mut self) {
        let Some((name, at)) = self.walk.as_ref().map(|w| (w.name.clone(), w.at)) else { return };
        let world = self.view.world.clone();
        let Some(stop) = world.map.tours.iter().find(|t| t.name == name).and_then(|t| t.steps.get(at)) else { return };
        let plan = &self.view.plan;
        let id = match &stop.place {
            Place::Folder(name) => plan.folders.iter().copied().find(|&f| plan.boxes[f].name == *name),
            Place::File(file) => plan.folders.iter().flat_map(|&f| &plan.boxes[f].children).copied().find(|&f| plan.boxes[f].file == *file),
            Place::Tile(tile) => plan.tiles[*tile],
            Place::Member(tile, member) => plan.member(*tile, *member),
        };
        self.view.below = 170.0;
        self.hide();
        self.show_graph();
        self.select(id, None);
        let to = self.settled(|v| v.aim(id));
        self.fly(to);
    }
    fn walk_on(&mut self, on: bool) {
        let Some(walk) = &mut self.walk else { return };
        let last = self.view.world.map.tours.iter().find(|t| t.name == walk.name).map_or(0, |t| t.steps.len()).saturating_sub(1);
        if on && walk.at >= last { return self.end_walk(false) }
        walk.at = if on { walk.at + 1 } else { walk.at.saturating_sub(1) };
        self.stop_at();
    }
    // `back`: to where you were before it. Or else you stay here
    fn end_walk(&mut self, back: bool) {
        self.view.below = 0.0;
        if let Some(walk) = self.walk.take() && back { self.restore(walk.was); }
    }

    // --- a click

    pub fn act(&mut self, act: Act) {
        match act {
            Act::None | Act::Drag(_) => {}
            Act::Go { tile, line, member } => self.go(tile, line, member),
            Act::Box(id) => self.go_box(id),
            Act::Mode(mode) => self.set_mode(mode),
            Act::Look(mode) => { if self.mode.as_ref().is_some_and(|m| m.not != mode.not) { self.remember(); } self.mode = Some(mode); self.light(); }
            Act::WayTo(id) => self.ask_way(id, false),
            Act::WayFrom(id) => self.ask_way(id, true),
            Act::Pin(tile) => self.pin(tile),
            Act::Text(id) => self.open_text(id, true),
            Act::Write(_) => {}
            Act::Offer(n) => self.take_offer(Some(n)),
            Act::Seek(seek) => self.seek(seek),
            Act::Stop => self.stop_writing(),
            Act::Widen => self.widen(),
            Act::Stays(id, mine) => self.stays(id, mine),
            Act::Show(pane) => self.show_tab(pane),
            Act::Off(pane) => self.close(pane),
            Act::Grow(place) => self.grow(place),
            Act::Split(id) => self.split(id),
            Act::Edge(..) => {}
            Act::Tour(number) => {
                let Some(name) = self.view.world.map.tours.get(number).map(|t| t.name.clone()) else { return };
                let was = self.walk.take().map_or_else(|| self.here(), |w| w.was);
                self.walk = Some(Walk { name, at: 0, was });
                self.stop_at();
            }
            Act::TourGo(on) => self.walk_on(on),
            Act::TourLeave => self.end_walk(true),
            Act::TourStop => self.end_walk(false),
            Act::Tidy => { self.yours.tidy(self.tests); self.arrange(None); self.go_box(None); }
            Act::Open(tile, line) => self.open(tile, line),
            Act::Copy(text) => {
                for item in &mut self.doc.items { if let Item::Place { text: own, copied, .. } = item { *copied = *own == text; } }
                self.wishes.push(Wish::Copy(text));
            }
            Act::More(at) => self.doc.more(at),
            Act::Fold(at) => { self.doc.fold(at); if let Some((name, open)) = self.doc.section(at) { self.yours.set_fold(name, open); } }
            Act::Back => self.travel(true),
            Act::Forward => self.travel(false),
            Act::Search => self.start_search("A function, a type, a member, or words in the code…".into(), None),
            Act::Tests => self.switch_tests(),
            Act::Card(i) => if let Some(id) = self.strip.card(i) { self.go_box(Some(id)); },
            Act::Unfold(key) => { if let Some(mode) = &mut self.mode { if mode.opened.contains(&key) { mode.opened.retain(|k| *k != key); } else { mode.opened.push(key); } } self.light(); }
            Act::Choose(at) => self.choose(at),
            Act::CloseSearch => self.search.open = false,
            Act::Since(since) => self.compare(since),
            Act::Past => {
                self.start_search("A commit, a branch or a tag…".into(), Some(Pick::Past));
                if self.search.open { self.look(); self.wishes.push(Wish::Past); }
            }
            Act::Looked(yes) => { self.say("Comparing…".into(), false); self.wishes.push(Wish::Looked(yes)); }
            Act::Read(tile) => self.read(tile),
            Act::Page(page, part) => self.read_page(page, part),
            Act::Problem(on) => self.next_problem(on),
            Act::Leaf(leaf) => { self.leaf = leaf; self.page = None; self.light(); }
            Act::Moving => self.moving = !self.moving,
            Act::LetGo(id) => {
                if id >= self.view.plan.boxes.len() { return }
                let (old, before) = (self.view.plan.clone(), self.view.camera);
                self.yours.move_boxes(self.tests, |memory| old.let_go(id, memory));
                self.arrange(None);
                self.glide(&old, before);
            }
            // the second click opens it, like on the map. Or the first one, if that's what you're reading anyway
            Act::File(id) if self.view.plan.boxes.get(id).is_some_and(|b| b.what == What::File) && (self.view.selected == Some(id) || !self.sees_graph()) => { if self.view.selected != Some(id) { self.select_on(Leaf::Folders, Some(id), None); } self.open_text(id, false); }
            Act::File(id) => if id < self.view.plan.boxes.len() {
                self.remember();
                self.hide();
                self.show_graph();
                self.select_on(Leaf::Folders, Some(id), None);
                let to = self.settled(|v| v.aim(Some(id)));
                self.fly(to);
            },
            Act::Folder(path, open) => { self.yours.set_fold(crate::side::panel::fold_name(&path), open); self.light(); }
            Act::Boxes(what) => self.share(what),
            Act::Undo(back) => self.undo(back),
            Act::Save => { self.commit(); }
            Act::NewNote => { let at = (self.view.w / 2.0 - 100.0, self.view.h / 2.0 - 60.0); self.new_note(at); }
            Act::Note(number) => self.write_note(number),
            Act::NoteGo(number) => self.go_note(number),
            Act::NoteOff(number) => {
                let many = self.yours.notes().len();
                self.written();
                if number >= many || self.yours.notes().len() < many { return } // it was empty, so it's gone already
                self.yours.step(self.tests);
                self.yours.remove_note(number);
                self.light();
            }
            Act::NoteInk(number, ink) => if self.yours.notes().get(number).is_some_and(|n| n.ink != ink) {
                if self.writing.is_none() { self.yours.step(self.tests); }
                self.yours.change_note(number, |n| n.ink = ink);
                self.light();
            }
            Act::NoteSize(..) => {}
            Act::Again => if !self.reading { self.reading = true; self.say("Reading the code…".into(), false); self.wishes.push(Wish::Again); },
            Act::Pick | Act::Enter(_) | Act::Tab(_) | Act::Close(_) | Act::NewTab | Act::Answer(_) => {} // not mine, but the desk's
        }
    }

    // --- what you make yourself: notes, and boxes where you want them. See yours/

    // Saves everything: your code, and your project. false: it couldn't, and then it still waits
    pub fn commit(&mut self) -> bool {
        if !self.save_files() { return false }
        if !self.yours.pending() { return true } // only code, so nothing of Strata's own goes in the project
        let done = self.same_note(|app| app.yours.commit());
        let words = match &done { Ok(true) => "Saved. Your notes are in the project now, in .strata", _ => "Saved" };
        self.told_or(done.map(|_| ()), words)
    }
    fn told_or(&mut self, done: Result<(), String>, words: &str) -> bool {
        let fine = done.is_ok();
        match done { Ok(()) => { self.say(words.into(), false); self.until = Some(self.now + if words.len() > 20 { 7000.0 } else { 1800.0 }); } Err(why) => self.say(why, true) }
        self.say_yours();
        if self.ready { self.light(); }
        fine
    }
    // something `yours` wants you to know
    fn say_yours(&mut self) { if let Some((words, bad)) = self.yours.said() { self.say(words, bad); self.until = Some(self.now + if bad { 20_000.0 } else { 7000.0 }); } }

    // The notes can be others after this, or in another order. You go on writing in the same one
    fn same_note<T>(&mut self, change: impl FnOnce(&mut Self) -> T) -> T {
        let id = self.writing.as_ref().and_then(|w| self.yours.notes().get(w.note)).map(|n| n.id.clone());
        let done = change(self);
        if let (Some(id), Some(w)) = (id, &mut self.writing) {
            let (all, text) = (self.yours.notes(), w.line.typed());
            // yours can be the copy, when somebody else wrote in that one too
            match all.iter().position(|n| n.id == id && n.text == text).or_else(|| all.iter().position(|n| n.text == text)) { Some(at) => w.note = at, None => self.writing = None }
        }
        self.zones.clear(); // a button of a note knows its number
        done
    }

    // somebody else changed the notes in the project, or shared where the boxes are
    fn look_in(&mut self) {
        match self.same_note(|app| app.yours.look()) {
            Ok(came) => if came.boxes {
                let (old, before) = (self.view.plan.clone(), self.view.camera);
                self.arrange(None);
                self.glide(&old, before);
            } else if came.notes { self.light(); },
            Err(why) => self.say(format!("Strata can’t read the notes in this project. {why}"), true),
        }
        self.say_yours();
    }
    fn share(&mut self, what: Sharing) {
        if !self.ready { return }
        self.written();
        if what == Sharing::Follow {
            let (old, before) = (self.view.plan.clone(), self.view.camera);
            self.yours.follow(self.tests);
            self.arrange(None);
            return self.glide(&old, before);
        }
        let done = self.yours.share(what == Sharing::Share);
        self.told_or(done, if what == Sharing::Share { "Shared. It’s in the project now, in .strata" } else { "Not shared anymore. Nothing moves" });
    }
    // back to how you saved it. Only when it closes
    pub fn forget(&mut self) { self.writing = None; self.yours.forget(); self.files.opened.forget_all(); }

    fn undo(&mut self, back: bool) {
        if !self.ready { return }
        self.written();
        if self.undo_in_files(back) { return }
        let Some(shown) = self.yours.next_undo(back) else { return };
        self.show_graph(); // it's about boxes and notes, so you want to see that
        let notes = self.yours.notes().to_vec();
        if shown != self.tests { self.switch_tests(); }
        let moved = self.yours.undo(back);
        let now = self.yours.notes().len();
        self.say_undone(back, if moved { "where a box is" } else if (now > notes.len()) == back && now != notes.len() { "a note you took away" } else if now != notes.len() { "a new note" } else { "something in a note" });
        if !moved { return self.light() }
        let (old, before) = (self.view.plan.clone(), self.view.camera);
        self.arrange(None);
        self.glide(&old, before);
    }

    // everything goes to its new place, so you see what moved
    fn glide(&mut self, old: &Plan, before: Camera) {
        // most of what you saw stays where it was. The middle one of all the steps they took says how far the map went
        let new = &self.view.plan;
        let (w, h) = (self.view.w / 2.0 / before.zoom, self.view.h / 2.0 / before.zoom);
        let seen = old.boxes.iter().enumerate().filter(|(_, b)| b.x < before.x + w && b.x + b.w > before.x - w && b.y < before.y + h && b.y + b.h > before.y - h);
        let (mut x, mut y): (Vec<f64>, Vec<f64>) = seen.filter_map(|(id, b)| new.find(old.key(id)).map(|n| (new.boxes[n].x - b.x, new.boxes[n].y - b.y))).unzip();
        let middle = |list: &mut Vec<f64>| { list.sort_by(f64::total_cmp); list.get(list.len() / 2).copied() };
        if let (Some(dx), Some(dy)) = (middle(&mut x), middle(&mut y)) { self.view.camera = Camera { x: before.x + dx, y: before.y + dy, zoom: before.zoom }; }
        self.view.keep(false);
        let c = self.view.camera;
        self.view.glide(old, (c.x - before.x, c.y - before.y), None, self.now);
    }

    // you let go of a box
    fn put(&mut self, id: Id, x: f64, y: f64) {
        let (old, before) = (self.view.plan.clone(), self.view.camera);
        self.yours.move_boxes(self.tests, |memory| old.put(id, (x, y), memory));
        self.arrange(None);
        let Some(new) = self.view.plan.find(old.key(id)) else { return };
        let (plan, was) = (&self.view.plan, &old.boxes[id]);
        // It slides into its place, and what it's in stays where it was: its file, or the folder of a file. A folder is exactly where you let go of it
        let around = |plan: &Plan, id: Id| if plan.boxes[id].what == What::File { plan.boxes[id].parent.unwrap_or(id) } else { plan.file_of(id) };
        let by = if was.parent.is_some() { let (a, b) = (&old.boxes[around(&old, id)], &plan.boxes[around(plan, new)]); (b.x - a.x, b.y - a.y) } else { (plan.boxes[new].x - x, plan.boxes[new].y - y) };
        self.view.camera = Camera { x: before.x + by.0, y: before.y + by.1, zoom: before.zoom };
        self.view.keep(false);
        self.view.glide(&old, by, Some((id, x - was.x, y - was.y)), self.now);
    }

    #[cfg(feature = "check")]
    pub fn places_from(&mut self, file: PathBuf) { self.yours = Yours::open(Some(file), None); self.arrange(None); self.view.camera = self.view.aim(None); }
    #[cfg(feature = "check")]
    pub fn put_by(&mut self, id: Id, x: f64, y: f64) { let b = &self.view.plan.boxes[id]; let to = (b.x + x, b.y + y); self.put(id, to.0, to.1); }

    pub fn typing(&self) -> bool { self.search.open || self.writing.is_some() || self.finds() || self.pen().is_some() }

    fn compare(&mut self, since: Since) {
        self.yours.compare_with(since.clone());
        self.say("Comparing…".into(), false);
        self.wishes.push(Wish::Since(since));
    }
    pub fn past(&mut self, list: Vec<Past>) { if self.search.open && self.search.pick == Some(Pick::Past) { self.search.past = Some(list); self.look(); } }

    // you understand this change, or you don't after all. It counts for this code: change it, and it's open again
    fn read(&mut self, tile: usize) {
        let Some(turn) = self.view.world.map.tiles.get(tile).and_then(|t| t.turn.as_ref()).filter(|t| !t.how.quiet()) else { return };
        let (mark, read) = (turn.mark, !self.view.read.contains(&turn.mark));
        if read { self.view.read.insert(mark); } else { self.view.read.remove(&mark); }
        for old in self.yours.set_read(mark, read) { self.view.read.remove(&old); }
        self.light();
    }
    // the strip with your change is open: this one is done, on to the next. Not all of it was there? Then that comes first
    fn read_on(&mut self) {
        let Some(card) = self.strip.focus.or_else(|| self.strip.unread(0)) else { return };
        self.strip.focus = Some(card);
        if let Some(key) = self.strip.hides(card) { return self.act(Act::Unfold(key)) }
        if let Some(tile) = self.strip.page(card).filter(|&t| !self.view.is_read(t)) { self.read(tile); }
        if let Some(next) = self.strip.unread(card) { self.strip.look_at(next); self.point_card(next); }
    }
    fn point_card(&mut self, card: usize) { self.view.trail = self.strip.light(Some(card)); let tile = self.strip.card(card).and_then(|id| self.view.what(id)).map(|w| (w.0, None)); self.point(tile); }

    fn open(&mut self, tile: usize, line: usize) {
        let map = &self.view.world.map;
        if let Some(tile) = map.tiles.get(tile) { self.wishes.push(Wish::Open { file: map.files[tile.file].path.clone(), line: tile.line + line }); }
    }

    fn switch_tests(&mut self) {
        self.tests = !self.tests;
        if !self.ready { return }
        let whole = self.sees_all();
        self.arrange(None);
        if whole { self.view.camera = self.view.aim(None); }
    }

    fn start_search(&mut self, hint: String, pick: Option<Pick>) {
        if !self.ready { return }
        self.hide();
        self.written();
        self.search.start(hint, pick);
    }
    fn look(&mut self) {
        let mut search = std::mem::take(&mut self.search);
        search.look(&self.view, &self.panel(&|_| false), self.yours.notes());
        self.search = search;
    }
    pub fn typed(&mut self, words: &str) {
        if self.search.open { self.search.line.write(words, false); self.look(); }
        else if let Some(w) = &mut self.writing { w.line.write(words, true); self.wrote(); }
        else if self.finds() { self.typed_in_find(words); }
        else if let Some(id) = self.pen() { self.edit(id, |p| p.typed(words)); self.offer(words); }
    }
    fn choose(&mut self, at: usize) {
        let Some(found) = self.search.found(at).filter(|f| *f != Found::Nothing) else { return };
        self.search.open = false;
        let key = |id: Id| self.view.plan.key(id).to_string();
        match (self.search.pick, found) {
            (Some(Pick::To(from)), Found::Box(id)) => { let mode = Mode::between(Ask::Way, &key(from), &key(id)); self.set_mode(Some(mode)); }
            (Some(Pick::From(to)), Found::Box(id)) => { let mode = Mode::between(Ask::Way, &key(id), &key(to)); self.set_mode(Some(mode)); }
            (_, Found::Since(since)) => self.compare(since),
            (_, Found::Page(page, part)) => self.read_page(page, part),
            (_, Found::Note(number)) => self.go_note(number),
            (_, Found::Box(id)) => self.go_box(Some(id)),
            (_, Found::Words) => { let text = self.search.typed().trim().to_string(); self.set_mode(Some(Mode { text, ..Mode::new(Ask::Text) })); }
            (_, Found::Line(tile, line)) => self.go(tile, Some(line), None),
            (_, Found::Nothing) => {}
        }
    }

    // --- the map itself. Lays everything out again, and stays where you were looking. `fresh`: a newer one

    pub fn arrange(&mut self, fresh: Option<World>) { self.lay_again(fresh, self.boxed.is_some()); }
    // `steady`: you're writing, so nothing goes to another column
    fn lay_again(&mut self, fresh: Option<World>, steady: bool) {
        let first = !self.ready;
        // What you look at stays where it is: what you chose, if you can see it. Or else what's in the middle, and what that's in
        let whole = !first && self.sees_all();
        let chosen = self.view.selected.filter(|&id| { let r = self.view.rect(id); r.right() > 0.0 && r.x < self.view.w && r.bottom() > 0.0 && r.y < self.view.h });
        let old = if first { None } else { chosen.or_else(|| self.view.hit(self.view.w / 2.0, self.view.h / 2.0).at) };
        let wrote = self.boxed.and_then(|id| self.files.tile(id)).and_then(|t| self.view.plan.tiles[t]);
        let was: Vec<(String, f64, f64, f64)> = old.into_iter().flat_map(|id| self.view.plan.up(id)).map(|id| { let b = &self.view.plan.boxes[id]; (self.view.plan.key(id).to_string(), b.x, b.y, b.k) }).collect();
        let selected = self.view.selected.map(|id| self.view.plan.key(id).to_string());
        let picked: Vec<String> = self.view.picked.iter().map(|&id| self.view.plan.key(id).to_string()).collect();
        let picking = self.search.pick.and_then(|p| match p { Pick::To(id) | Pick::From(id) => Some((p, self.view.plan.key(id).to_string())), Pick::Past => None });
        let newer = fresh.is_some();
        let world = fresh.map_or_else(|| self.view.world.clone(), Rc::new);
        if newer { self.stories.clear(); self.files.renew(&world, self.now); }
        let (drafts, fits) = Self::fits(&world, &self.files);
        self.sketched = self.files.opened.turns;
        // with tests it's another map, so it has its own memory
        let (wide, tests) = (self.view.char_width, self.tests);
        let plan = self.yours.lay_out(tests, |memory| { memory.steady = steady; let plan = Plan::new(&world.map, wide, tests, memory, fits); memory.steady = false; plan });
        // you write in it: it can have another name now, but it's still that one
        let pen = self.boxed.and_then(|id| self.files.tile(id)).and_then(|t| plan.tiles[t]);
        // an introduction you have open: its number can be another one now
        if newer && let Some((number, part)) = self.page {
            let same = |a: &crate::map::data::Page, b: &crate::map::data::Page| a.path == b.path && a.folder == b.folder;
            let old = self.view.world.map.pages.get(number);
            self.page = old.and_then(|old| world.map.pages.iter().position(|p| same(p, old))).map(|n| (n, part.min(world.map.pages[n].parts.len().saturating_sub(1))));
        }
        self.view.stop();
        self.view.show(world, Rc::new(plan));
        self.view.drafts = drafts;
        self.view.set_problems(&self.checked);
        if newer { self.say_opened(); }
        self.ready = true;
        if first {
            self.lay();
            self.dock.jump();
            // you didn't save these the last time
            for path in self.files.opened.unsaved_paths() { if self.files.find(&path, &self.dock).is_none() { self.open_file(&path, None, false); } }
            self.in_text = false;
        }
        self.last = None;
        // whatever the mouse was on had numbers from the old map
        self.zones.clear();
        if matches!(self.down, Some(Down::Zone(_) | Down::Box { .. })) { self.down = None; }
        self.hide();
        self.fit();
        if first || (whole && chosen.is_none()) { self.view.camera = self.view.aim(None); }
        else {
            // the smallest one that's still there. It can have another scale now, and then you'd see it bigger or smaller
            if let Some((now, x, y, k)) = was.into_iter().enumerate().find_map(|(n, (key, x, y, k))| Some((pen.filter(|_| n == 0 && old == wrote).or_else(|| self.view.plan.find(&key))?, x, y, k))) {
                let b = &self.view.plan.boxes[now];
                let (c, by) = (&mut self.view.camera, b.k / k);
                (c.x, c.y, c.zoom) = (b.x + (c.x - x) * by, b.y + (c.y - y) * by, c.zoom / by);
            }
            self.view.keep(false);
            self.view.picked = picked.iter().filter_map(|k| self.view.plan.find(k)).collect();
            self.view.selected = pen.or(self.view.picked.last().copied()).or_else(|| selected.and_then(|k| self.view.plan.find(&k)));
        }
        let top = self.doc.slide.at;
        self.light();
        self.doc.slide.at = if first { 0.0 } else { top };
        if self.search.open {
            // the same words, in the new code
            match picking.map(|(p, key)| (p, self.view.plan.find(&key))) {
                Some((_, None)) => self.search.open = false,
                Some((Pick::To(_), Some(id))) => self.search.pick = Some(Pick::To(id)),
                Some((Pick::From(_), Some(id))) => self.search.pick = Some(Pick::From(id)),
                _ => {}
            }
            self.look();
        }
        // the notes or the code changed: same tour, new text
        if let Some(walk) = &mut self.walk {
            match self.view.world.map.tours.iter().find(|t| t.name == walk.name) { Some(tour) => walk.at = walk.at.min(tour.steps.len() - 1), None => self.end_walk(false) }
        }
    }

    // --- drawing. true: draw again, something still moves

    // what time it is. Before every click and key too: or what starts to move then, starts when the last picture was made
    pub fn tick(&mut self, now: f64) { (self.now, self.yours.now) = (now, now); }

    pub fn paint(&mut self, p: &mut Painter, now: f64) -> bool {
        self.tick(now);
        self.catch_up();
        let mut more = self.step_windows();
        if let Some((when, ..)) = self.due && now >= when && let Some((_, peek, x, y)) = self.due.take() { self.peek = Some((peek, x, y)); }
        self.step_hover();
        let mut zones = std::mem::take(&mut self.zones);
        zones.all.clear();
        let map = self.map_frame();
        let can = self.down.is_none() && (self.moving || self.held.shift) && self.writing.is_none();
        self.view.grab = match &self.down { Some(Down::Box { id, .. }) => Some(*id), _ => self.mouse.filter(|_| can).and_then(|(x, y)| self.on_map(x, y)).and_then(|(x, y)| self.view.grab_at(x, y)) };
        more |= self.draw_windows(p, &mut zones, now);
        if !self.ready && self.trouble.is_none() {
            let words = p.cut(Font::Ui, 14.0, map.w - 40.0, &self.state.0);
            p.squeezed(map.x + map.w / 2.0, map.y + map.h / 2.0, crate::draw::paint::Side::Middle, Font::Ui, 14.0, map.w, if self.state.1 { GONE } else { DIM }, &words);
        }

        let (steps, side) = (self.strip_frame(), self.panel_frame());
        zones.block(p, side);
        p.fill(side, 0.0, PANEL);
        p.fill(rect(side.x, side.y, 1.0, side.h), 0.0, EDGE);
        let page = self.doc_frame();
        self.doc.draw(p, &mut zones, page);
        self.draw_leaves(p, &mut zones, side);
        if self.strip.open {
            let mut strip = std::mem::take(&mut self.strip);
            strip.draw(p, &mut zones, &self.view, &self.panel(&|_| false), steps);
            self.strip = strip;
        }
        self.draw_header(p, &mut zones);
        self.warn(p, &mut zones, if self.sees_graph() { map } else { self.area() });
        if self.sees_graph() && let Some(walk) = &self.walk && let Some(tour) = self.view.world.map.tours.iter().find(|t| t.name == walk.name) { draw_tour(p, &mut zones, tour, walk.at, map); }

        p.layer = 6;
        self.step_offers();
        self.draw_offers(p, &mut zones);
        if self.search.open { self.caret = self.search.draw(p, &mut zones, self.w, self.h); }
        p.layer = 7;
        if let Some((peek, x, y)) = &self.peek { draw_peek(p, &self.view.world, self.view.char_width, peek, *x, *y, (self.w, self.h)); }
        self.zones = zones;
        // things moved under the mouse
        if self.down.is_none() { more |= self.rest(false); }
        self.tend(now);
        more
    }

    // also when nobody sees it
    pub fn tend(&mut self, now: f64) {
        self.tick(now);
        self.catch_up();
        if self.until.is_some_and(|t| now >= t) { (self.until, self.state) = (None, Default::default()); }
        if self.yours.due().is_some_and(|t| now > t) { self.save(); }
        if self.files.opened.due().is_some_and(|t| now > t) && let Err(why) = self.files.opened.write_drafts(now) { self.say(why, true); }
    }

    // when something has to happen, even if nobody touches anything
    pub fn next(&self) -> Option<f64> { [self.due.as_ref().map(|d| d.0), self.hover.due(), self.offers.due(), self.yours.due().map(|t| t + 50.0), self.files.opened.due().map(|t| t + 20.0), self.next_blink(), self.jump.as_ref().map(|j| j.0), self.until, self.updating.map(|t| t + SLOW + 1.0).filter(|&t| t > self.now)].into_iter().flatten().reduce(f64::min) }

    // false: it couldn't, and it tries again in a moment
    pub fn save(&mut self) -> bool { self.keep_windows(); let _ = self.files.opened.write_drafts(self.now); match self.yours.write() { Ok(()) => true, Err(why) => { self.say(why, true); false } } }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::data::Map;

    // a shop with some folders, and functions with so many lines
    fn shop(lines: &[usize]) -> Box<World> {
        let mut map = Map::default();
        for (n, &many) in lines.iter().enumerate() {
            map.folders.insert(format!("shelf{n}"), String::new());
            map.files.push(crate::map::data::File { path: format!("src/shelf{n}/a.rs"), folder: format!("shelf{n}"), name: "a.rs".into(), note: String::new(), late: None });
            let mut tile = crate::map::data::tests::tile(&format!("fn sell{n}() {{\n{}}}", "    cart();\n".repeat(many)), None);
            (tile.file, tile.name) = (n, format!("sell{n}"));
            map.tiles.push(tile);
        }
        Box::new(World::new(map.checked(), Default::default()))
    }

    #[test]
    fn a_new_map_doesnt_move_what_you_look_at() {
        let mut app = App::new(8.0, None, None);
        app.resize(1600.0, 900.0);
        app.news(News::Ready(shop(&[5, 5, 5, 5])));
        let id = app.view.plan.tiles[2].unwrap();
        (app.view.selected, app.view.camera) = (Some(id), app.view.aim(Some(id)));
        let before = app.view.rect(id);
        // everything around it grows
        app.news(News::Updating);
        app.news(News::Ready(shop(&[90, 5, 5, 60, 40])));
        let id = app.view.plan.tiles[2].unwrap();
        let after = app.view.rect(id);
        assert_eq!(app.view.selected, Some(id));
        for (a, b) in [(before.x, after.x), (before.y, after.y), (before.w, after.w), (before.h, after.h)] { assert!((a - b).abs() < 0.5, "{before:?} {after:?}"); }
        assert!(app.updating.is_none() && !app.yours.pending());
        // you saw all of it? Then you still do
        (app.view.selected, app.view.camera) = (None, app.view.aim(None));
        app.news(News::Ready(shop(&[5, 5])));
        assert!(app.sees_all());
    }

    #[test]
    fn a_new_map_waits_until_you_let_go() {
        let mut app = App::new(8.0, None, None);
        app.resize(1600.0, 900.0);
        app.news(News::Ready(shop(&[5, 5])));
        let map = app.map_frame();
        app.pressed(map.x + 5.0, map.bottom() - 5.0, Button::Left);
        assert!(app.busy());
        app.news(News::Ready(shop(&[5, 5, 5])));
        app.news(News::Ready(shop(&[5, 5, 5, 5]))); // only the last one counts
        assert_eq!(app.view.world.map.tiles.len(), 2);
        app.released(map.x + 5.0, map.bottom() - 5.0);
        app.tend(10.0);
        assert_eq!(app.view.world.map.tiles.len(), 4);
        // it can't be read: the map stays, and it says why. Fine again: that's gone
        app.news(News::Problem("Cargo.toml: no".into()));
        assert!(app.trouble.is_some() && app.view.world.map.tiles.len() == 4);
        app.news(News::Ready(shop(&[5])));
        assert!(app.trouble.is_none() && app.waiting.is_none());
    }

    // until nothing moves
    fn settle(app: &mut App) { for _ in 0..200 { let now = app.now + 16.0; app.tick(now); let more = app.step_windows(); if !more { break } } assert_eq!(app.dock.wrong(), None); }
    // the files, each at the first line you see, place by place
    fn files(app: &App) -> Vec<Vec<(String, usize)>> { app.dock.places().iter().map(|p| p.panes.iter().filter_map(|pane| match pane { Pane::File(id) => app.files.top(*id), _ => None }).collect()).collect() }

    #[test]
    fn a_file_comes_out_of_its_box_and_goes_anywhere() {
        let mut app = App::new(8.0, None, None);
        app.resize(1600.0, 900.0);
        let texts = |lines: &[usize]| {
            let world = shop(lines);
            let texts = world.map.files.iter().zip(&world.map.tiles).map(|(f, t)| (f.path.clone(), t.code.join("\n"))).collect();
            Box::new(World::new(world.map, std::sync::Arc::new(texts)))
        };
        app.news(News::Ready(texts(&[90, 5, 5, 5, 5, 5])));
        let (all, id) = (app.map_frame(), |app: &App, n: usize| app.view.plan.tiles[n].unwrap());
        let name = |n: usize| format!("src/shelf{n}/a.rs");
        // it opens at the line you were at, in front of the graph, and takes all of its room
        app.select(Some(id(&app, 0)), Some(40));
        app.act(Act::Text(id(&app, 0)));
        settle(&mut app);
        assert!(!app.sees_graph() && files(&app) == [[(name(0), 34)]] && app.dock.graph().frame == all);
        // Esc, and there's the graph again, with the tab next to it. Then Back and Forward know it too
        assert!(app.step_back() && !app.step_back() && app.sees_graph());
        settle(&mut app);
        app.act(Act::Show(app.dock.graph().panes[1]));
        settle(&mut app);
        assert!(!app.sees_graph());
        // you're reading, so a name you click opens there too, in a tab
        app.act(Act::Go { tile: 1, line: None, member: None });
        settle(&mut app);
        assert_eq!(files(&app), [[(name(0), 34), (name(1), 0)]]);
        app.travel(true);
        assert_eq!(app.reading_at().unwrap().0, name(0));
        // on the left, and what was behind it gets the rest
        let first = app.dock.graph().panes[1];
        app.drop_tab(first, all.x + 20.0, all.y + 400.0);
        settle(&mut app);
        // the other file is still in front of the graph, so now you see both. Esc: the graph is next to it
        assert!(!app.sees_graph() && app.dock.shown().len() == 2 && app.step_back());
        settle(&mut app);
        assert!(app.sees_graph() && (app.map_frame().x - all.x - all.w / 2.0).abs() < 1.0 && (app.view.w - all.w / 2.0).abs() < 1.0);
        // the next one goes to the files, and where you go on the map doesn't depend on what moves meanwhile
        app.act(Act::Text(id(&app, 2)));
        assert_eq!(files(&app)[0].iter().map(|f| f.0.clone()).collect::<Vec<_>>(), [name(0), name(2)]);
        // once more: only that one. And a question about the map brings the graph back
        app.act(Act::Text(id(&app, 2)));
        settle(&mut app);
        assert!(!app.sees_graph() && app.dock.covers().is_some());
        app.set_mode(Some(Mode { text: "cart".into(), ..Mode::new(Ask::Text) }));
        assert!(app.sees_graph());
        app.set_mode(None);
        // twice the same file, and a newer text: you go on reading at the same line
        let Pane::File(number) = first else { panic!() };
        app.show(first);
        app.split(number);
        settle(&mut app);
        let mut newer = texts(&[90, 5, 5, 5, 5, 5]);
        std::sync::Arc::make_mut(&mut newer.texts).entry(name(0)).and_modify(|t| t.insert_str(0, "// one\n// two\n"));
        newer.map.tiles[0].line = 3;
        app.view.stop();
        app.news(News::Ready(newer));
        assert_eq!(files(&app)[1], [(name(0), 36)]);
        // the Block View comes next to the graph. Close it, and P only brings it back
        for _ in 0..2 { app.pin(3); settle(&mut app); assert!(app.dock.sees(Pane::Blocks) && app.blocks.keys.len() == 1); app.close(Pane::Blocks); }
        app.pin(3);
        app.pin(3);
        assert!(app.dock.home(Pane::Blocks).is_none() && app.blocks.keys.is_empty());
        // it all closes, and then it looks like it did
        for _ in 0..4 { if let Some(pane) = app.dock.places().iter().flat_map(|p| &p.panes).copied().find(|p| *p != Pane::Graph) { app.act(Act::Off(pane)); settle(&mut app); } }
        assert!(app.map_frame() == all && !app.close_tab());
        app.act(Act::Off(Pane::File(77)));
        app.press_text(77, 10.0, 10.0);
        app.act(Act::Stays(77, true));
        app.act(Act::Split(5));
    }

    #[test]
    fn what_you_didnt_save_is_there_the_next_time() {
        let root = std::env::temp_dir().join(format!("strata-drafts-{}", std::process::id()));
        let world = || shop(&[5, 5]);
        let path = world().map.files[0].path.clone();
        std::fs::create_dir_all(root.join(&path).parent().unwrap()).unwrap();
        std::fs::write(root.join(&path), "fn a() {}\n").unwrap();
        let start = || {
            let mut app = App::new(8.0, None, None);
            app.write_in(root.clone(), false, Some(root.join("typed.json")));
            app.resize(1600.0, 900.0);
            app.news(News::Ready(world()));
            settle(&mut app);
            app
        };
        let mut app = start();
        assert!(!app.unsaved());
        app.open_file(&path, None, false);
        settle(&mut app);
        app.typed("// new\n");
        app.tend(app.now + 60_000.0);
        drop(app); // no goodbye: like when the power goes out
        assert_eq!(std::fs::read_to_string(root.join(&path)).unwrap(), "fn a() {}\n");
        let mut app = start();
        assert!(root.join("typed.json").exists(), "nothing was kept");
        assert!(app.unsaved(), "{:?}", app.state.0);
        assert!(app.files.find(&path, &app.dock).is_some(), "no tab");
        assert!(app.pen().is_none(), "typing");
        assert!(app.commit());
        assert_eq!(std::fs::read_to_string(root.join(&path)).unwrap(), "// new\nfn a() {}\n");
        app.tend(app.now + 60_000.0);
        assert!(!start().unsaved());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn you_can_write_in_a_file() {
        let mut app = App::new(8.0, None, None);
        app.resize(1600.0, 900.0);
        let mut world = shop(&[5, 5]);
        world.texts = std::sync::Arc::new(world.map.files.iter().zip(&world.map.tiles).map(|(f, t)| (f.path.clone(), t.code.join("\n"))).collect());
        app.news(News::Ready(world));
        let id = app.view.plan.tiles[0].unwrap();
        let text = |app: &App| app.files.cursors(app.pen().unwrap()).unwrap().0.all().to_string();
        let key = |app: &mut App, c: char, shift: bool| app.key(Press::Char(c), Held { ctrl: true, shift, alt: false });
        // on the map a letter is a shortcut, and in a file it's a letter
        app.typed("x");
        app.act(Act::Text(id));
        settle(&mut app);
        let was = text(&app);
        app.key(Press::Char('m'), Held::default());
        app.typed("m");
        assert!(text(&app) == format!("m{was}") && app.unsaved() && !app.moving);
        // the last tab of it asks first
        let pane = app.dock.focused().front();
        app.close(pane);
        assert!(app.asks().is_some() && app.dock.home(pane).is_some());
        app.answered(Answer::Stay);
        // twice the same file: it's one text
        let Pane::File(number) = pane else { panic!() };
        app.split(number);
        let Pane::File(other) = app.dock.focused().front() else { panic!() };
        app.show(Pane::File(other));
        app.key(Press::Enter, Held::default());
        assert_eq!(app.files.cursors(number).unwrap().0.all(), app.files.cursors(other).unwrap().0.all());
        // it says what it undid
        key(&mut app, 'z', false);
        key(&mut app, 'z', false);
        assert!(text(&app) == was && app.state.0.contains("typed “m”, in a.rs") || app.state.0.contains("typed “m”"), "{:?}", app.state.0);
        assert!(!app.unsaved());
        key(&mut app, 'z', true);
        assert!(app.unsaved());
        // from the map, Ctrl Z is about the last thing you did anywhere
        app.show_graph();
        app.in_text = false;
        app.tick(app.now + 100.0);
        app.new_note((100.0, 100.0));
        app.typed("why");
        app.written();
        key(&mut app, 'z', false);
        assert!(app.yours.notes().is_empty() && app.unsaved());
        key(&mut app, 'z', false);
        assert!(!app.unsaved() && app.pen().is_some());
        // find, and change all of them
        key(&mut app, 'f', false);
        app.typed("cart");
        assert_eq!((app.finder.found.len(), app.files.cursors(app.file_here().unwrap()).unwrap().1.main().range().len()), (5, 4));
        app.key(Press::Char('h'), Held { ctrl: true, ..Held::default() });
        app.typed("shop");
        app.seek(crate::ui::Seek::All);
        app.key(Press::Escape, Held::default());
        assert_eq!(text(&app), was.replace("cart", "shop"));
    }

    #[test]
    fn no_note_on_an_empty_map() {
        let mut app = App::new(8.0, None, None);
        app.resize(1600.0, 900.0);
        app.news(News::Ready(shop(&[])));
        app.act(Act::NewNote);
        assert!(app.yours.notes().is_empty() && app.writing.is_none() && !app.state.0.is_empty());
        app.news(News::Ready(shop(&[5])));
        app.act(Act::NewNote);
        assert!(app.yours.notes().len() == 1 && !app.yours.notes()[0].on.is_empty());
    }

    #[test]
    fn ctrl_and_a_click_picks_more_than_one() {
        let mut app = App::new(8.0, None, None);
        app.resize(1600.0, 900.0);
        let mut world = shop(&[4, 4, 4, 4]);
        // the first one uses the second one and the fourth one
        for to in [1, 3] { let link = crate::map::data::Link { line: 1, start: 4, end: 8, to, target: 0, member: None, how: None, call: true, by: crate::map::data::By::Call, when: None, later: None, waits: false, fails: false, done: (1, 8) }; world.map.tiles[0].links.push(link); }
        let map = std::mem::take(&mut world.map);
        app.news(News::Ready(Box::new(World::new(map.checked(), Default::default()))));
        settle(&mut app);
        // so close that you see the code of all four
        let ids: Vec<Id> = (0..4).map(|n| app.view.plan.tiles[n].unwrap()).collect();
        let click = |app: &mut App, id: Id, ctrl: bool| {
            let (map, r) = (app.map_frame(), app.view.rect(id));
            let (x, y) = (map.x + r.x + r.w / 2.0, map.y + r.y + r.h / 2.0);
            app.held = Held { ctrl, ..Held::default() };
            app.now += 1000.0;
            app.pressed(x, y, Button::Left);
            app.released(x, y);
            app.held = Held::default();
            app.now += 1000.0;
        };
        // the mouse stays on what you clicked, and still only what you picked is clear
        let clear = |app: &mut App| {
            let (mut p, mut now) = (Painter::new(crate::draw::fonts::Fonts::new().unwrap()), app.now);
            for _ in 0..40 { now += 16.0; app.view.paint(&mut p, now); }
            app.now = now;
            let seen: Vec<usize> = (0..4).filter(|&n| { let id = app.view.visible_box(app.view.plan.tiles[n].unwrap()); app.view.part(id) == 1.0 }).collect();
            seen
        };
        assert_eq!(clear(&mut app), [0, 1, 2, 3]);
        click(&mut app, ids[0], false);
        let first = app.view.selected.unwrap();
        assert!(app.view.picked.is_empty() && app.view.whole(first) == first);
        let boxes: Vec<Id> = ids.iter().map(|&id| app.view.visible_box(id)).collect();
        click(&mut app, ids[1], true);
        click(&mut app, ids[2], true);
        assert_eq!(app.view.picked, boxes[..3]);
        assert_eq!(app.view.selected, Some(boxes[2]));
        assert_eq!(clear(&mut app), [0, 1, 2]);
        // only the arrow between two of them, not the one to the fourth
        assert_eq!(app.view.lines.len(), 1);
        // not this one after all: it steps back at once, and what's left stays
        click(&mut app, ids[1], true);
        assert_eq!(app.view.picked, [boxes[0], boxes[2]]);
        assert_eq!(clear(&mut app), [0, 2]);
        assert!(app.view.lines.is_empty());
        // all of a folder, and then something in it: the folder gives way
        let folder = app.view.plan.up(ids[3]).last().unwrap();
        app.pick(folder);
        app.pick(ids[3]);
        assert_eq!(app.view.picked, [boxes[0], boxes[2], ids[3]]);
        app.pick(ids[3]);
        // next to everything: nothing happens
        let map = app.map_frame();
        app.held.ctrl = true;
        app.pressed(map.x + 3.0, map.bottom() - 3.0, Button::Left);
        app.released(map.x + 3.0, map.bottom() - 3.0);
        app.held.ctrl = false;
        assert_eq!(app.view.picked.len(), 2);
        // you go somewhere else, and back
        app.go(3, None, None);
        assert!(app.view.picked.is_empty());
        app.key(Press::Backspace, Held::default());
        app.view.land();
        settle(&mut app);
        assert_eq!(app.view.picked, [boxes[0], boxes[2]]);
        // a newer map still has them
        app.arrange(None);
        assert_eq!(app.view.picked.len(), 2);
        assert_eq!(app.view.selected, app.view.picked.last().copied());
        // a plain click is only that one, and doesn't go there
        let was = app.view.camera;
        click(&mut app, ids[2], false);
        assert!(app.view.picked.is_empty() && app.view.selected == Some(boxes[2]) && !app.view.flies() && app.view.camera.zoom == was.zoom);
        // the only one, once more: nothing is selected, so nothing is dimmed
        click(&mut app, ids[2], true);
        assert!(app.view.picked.is_empty() && app.view.selected.is_none());
        assert_eq!(clear(&mut app), [0, 1, 2, 3]);
    }

    #[test]
    fn the_wheel_scrolls_while_you_write() {
        let mut app = App::new(8.0, None, None);
        app.resize(1600.0, 900.0);
        let mut world = shop(&[90, 90, 90]);
        world.texts = std::sync::Arc::new(world.map.files.iter().zip(&world.map.tiles).map(|(f, t)| (f.path.clone(), t.code.join("\n"))).collect());
        app.news(News::Ready(world));
        settle(&mut app);
        let still = |app: &mut App| { settle(app); app.view.land(); settle(app); };
        let (ctrl, shift) = (Held { ctrl: true, ..Held::default() }, Held { shift: true, ..Held::default() });
        let same = |a: f64, b: f64| (a - b).abs() < 1e-6;
        let id = app.view.plan.tiles[1].unwrap();
        app.view.camera = app.view.aim(Some(id));
        app.write_here(id, Some((3.0, 4.0)));
        still(&mut app);
        // as far as in a file, and just as big
        let was = app.view.camera;
        app.wheel(600.0, 500.0, 0.0, 240.0, Held::default());
        still(&mut app);
        let now = app.view.camera;
        assert!(now.zoom == was.zoom && same(now.x, was.x) && same((now.y - was.y) * was.zoom, 240.0), "{was:?} {now:?}");
        // to the side
        app.wheel(600.0, 500.0, 0.0, 60.0, shift);
        assert!(app.view.camera.zoom == was.zoom && same((app.view.camera.x - now.x) * was.zoom, 60.0) && app.view.camera.y == now.y);
        // it stays there, until you type: then you see your cursor again
        for _ in 0..5 { app.wheel(600.0, 500.0, 0.0, 240.0, Held::default()); }
        still(&mut app);
        let seen = |app: &App| { let r = app.files.caret_in_box(&app.view, app.pen().unwrap()).unwrap(); r.y > 0.0 && r.bottom() < app.view.h };
        assert!(!seen(&app));
        app.typed("x");
        still(&mut app);
        assert!(seen(&app) && app.view.camera.zoom == was.zoom);
        // with Ctrl it zooms, and you're still writing
        app.wheel(600.0, 500.0, 0.0, -120.0, ctrl);
        assert!(app.view.camera.zoom > was.zoom && app.pen().is_some());
        // so far away that it's only bars: typing brings you back to where you can read it
        for _ in 0..12 { app.wheel(600.0, 500.0, 0.0, 240.0, ctrl); }
        still(&mut app);
        assert!(app.view.openness(app.view.plan.tiles[1].unwrap()) < 0.5 && app.pen().is_some());
        app.typed("y");
        still(&mut app);
        assert!(seen(&app) && app.view.openness(app.view.plan.tiles[1].unwrap()) > 0.9);
        // you're done, so it zooms like before
        app.key(Press::Escape, Held::default());
        still(&mut app);
        let was = app.view.camera.zoom;
        app.wheel(600.0, 500.0, 0.0, 120.0, Held::default());
        assert!(app.pen().is_none() && app.view.camera.zoom < was);
    }

    #[test]
    fn you_can_write_in_a_box_on_the_map() {
        let mut app = App::new(8.0, None, None);
        app.resize(1600.0, 900.0);
        let mut world = shop(&[5, 5, 90, 90, 90, 90, 90, 90]); // big enough to see the whole map from further away
        world.texts = std::sync::Arc::new(world.map.files.iter().zip(&world.map.tiles).map(|(f, t)| (f.path.clone(), t.code.join("\n"))).collect());
        app.news(News::Ready(world));
        settle(&mut app);
        let at = |app: &App, row: f64| { let (id, map) = (app.view.plan.tiles[0].unwrap(), app.map_frame()); let r = app.view.spot(id, (0, 6)); (r.x + map.x, r.y + map.y + r.h * (row + 0.5)) };
        let high = |app: &App| app.view.plan.boxes[app.view.plan.tiles[0].unwrap()].h;
        let click = |app: &mut App, (x, y): (f64, f64)| { app.pressed(x, y, Button::Left); app.released(x, y); app.tick(app.now + 90.0); };
        let still = |app: &mut App| { settle(app); app.view.land(); settle(app); };
        // close enough to read it
        let id = app.view.plan.tiles[0].unwrap();
        app.view.camera = app.view.aim(Some(id));
        // one click selects, and a second one right after it: you write there
        let place = at(&app, 2.0);
        click(&mut app, place);
        assert!(app.view.selected == Some(id) && app.pen().is_none());
        click(&mut app, place);
        let pen = app.pen().expect("not writing");
        assert!(app.sees_graph() && app.files.cursors(pen).unwrap().0.line_of(app.files.cursors(pen).unwrap().1.main().to) == 2);
        // its box gets higher, and what you typed is there
        let was = high(&app);
        for _ in 0..12 { app.key(Press::Enter, Held::default()); }
        app.typed("milk");
        still(&mut app);
        assert!(high(&app) > was + 100.0 && app.view.drafts[&0].rows.len() == 19 && app.unsaved());
        assert!(app.view.drafts[&0].rows.iter().any(|r| r.parts.iter().any(|p| p.text.contains("milk"))));
        // all of it, and gone: nothing outside of the box is
        app.key(Press::Char('a'), Held { ctrl: true, ..Held::default() });
        app.key(Press::Backspace, Held::default());
        still(&mut app);
        assert!(high(&app) < was && app.pen().is_some());
        app.key(Press::Char('z'), Held { ctrl: true, ..Held::default() });
        // Esc: you're done here, and it's still on the map, not saved
        app.key(Press::Escape, Held::default()); // from selected to only a cursor
        app.key(Press::Escape, Held::default());
        still(&mut app);
        assert!(app.pen().is_none() && app.boxed.is_none() && app.sees_graph() && app.unsaved() && high(&app) > was + 100.0);
        // Ctrl Z on the map: it's undone there, and no file opens for that
        for _ in 0..30 { app.key(Press::Char('z'), Held { ctrl: true, ..Held::default() }); still(&mut app); }
        assert!(!app.unsaved() && app.view.drafts.is_empty() && app.sees_graph() && files(&app).concat().is_empty());
        assert!((high(&app) - was).abs() < 0.1);
        // to the whole file, with the same cursor
        app.write_here(app.view.plan.tiles[0].unwrap(), Some((3.0, 4.0)));
        still(&mut app);
        app.typed("x");
        let on = app.files.cursors(app.pen().unwrap()).unwrap().1.main().to;
        app.act(Act::Widen);
        settle(&mut app);
        let pen = app.pen().unwrap();
        assert!(app.boxed.is_none() && !app.sees_graph() && app.files.tile(pen).is_none() && app.files.cursors(pen).unwrap().1.main().to == on);
        // somewhere else is somewhere else
        app.show_graph();
        settle(&mut app);
        app.write_here(app.view.plan.tiles[0].unwrap(), None);
        still(&mut app);
        app.write_here(app.view.plan.tiles[1].unwrap(), None);
        assert_eq!(app.files.tile(app.pen().unwrap()), Some(1));
        app.go(0, None, None);
        assert!(app.pen().is_none() && app.boxed.is_none());
        // its file is broken, and nothing of it is on the map: then you go on in the whole file, at the same letter
        still(&mut app);
        app.write_here(app.view.plan.tiles[0].unwrap(), Some((2.0, 3.0)));
        still(&mut app);
        let on = app.files.cursors(app.pen().unwrap()).unwrap().1.main().to;
        let mut broken = shop(&[5]);
        broken.map.tiles.clear();
        broken.texts = app.view.world.texts.clone();
        app.news(News::Ready(broken));
        settle(&mut app);
        let pen = app.pen().expect("thrown out");
        assert!(app.boxed.is_none() && !app.sees_graph() && app.files.cursors(pen).unwrap().1.main().to == on);
    }
}
