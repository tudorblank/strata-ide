use std::collections::{HashMap, HashSet};

use indexmap::{IndexMap, IndexSet};
use serde::{Deserialize, Serialize};

use crate::draw::paint::{Rect, rect};
use crate::map::data::{Kind, Map, Tile};
use crate::map::draft::{Fit, Still};

// where everything is on the map. One unit is one pixel at 100%

pub const FONT: f64 = 13.0;
pub const LINE: f64 = 18.0;
pub const PAD: f64 = 12.0;
pub const TOP: f64 = PAD * 0.7; // above the first line of code
const COUNT: f64 = 44.0; // room on the right of a member, for how often it's used

pub type Id = usize;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum What { #[default] Folder, File, Type, Block, Tile, Member }

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Section { Consts, Members, Functions }
impl Section { pub fn word(self) -> &'static str { match self { Section::Consts => "consts", Section::Members => "members", Section::Functions => "functions" } } }

// Anything that's drawn: folders > files > types > blocks > tiles > members.
// A block is a colored part of a type, or of a file: its consts, its members, or functions
#[derive(Default, Clone)]
pub struct Box {
    pub what: What,
    pub name: String,
    pub note: String,
    pub x: f64, pub y: f64, pub w: f64, pub h: f64,
    pub k: f64, // how much bigger everything in this folder is drawn
    pub header: f64,
    code: f64, // how high it has to be for its code. It can be a bit higher
    pub parent: Option<Id>,
    pub children: Vec<Id>,
    pub members: Vec<Id>, // of a tile
    pub tile: usize, // for a tile and a member
    pub number: usize, // which member
    pub file: usize,
    pub section: Option<Section>,
    pub row: bool, // a member with a line of its own
    pub fresh: bool,
    pub off: bool, // all of it is switched off here
    pub opens: Option<f64>, // from this zoom on you see what's inside
    pub own: bool, // you moved something in here, or in something in here
    home: String, // what the memory calls it
    legible: f64, // from this zoom on you can read its name
    shelves: Vec<Vec<Vec<Id>>>, // what's in it, from top to bottom: columns next to each other, and each is a list
    shift: (f64, f64),
}

// Where something goes that you drag: next to that one. `line`: where that is on the map
pub struct Slot { pub next: Id, pub to: To, pub line: Rect }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum To { Above, Below, Left, Right } // to the left or the right of it: a column of its own

pub struct FolderArrow { pub from: String, pub to: String, pub times: usize }

#[derive(Default)]
pub struct Plan {
    pub boxes: Vec<Box>,
    pub folders: Vec<Id>,
    pub arrows: Vec<FolderArrow>,
    pub inside: Vec<(Id, Id, usize)>, // files of one folder that use each other
    pub w: f64, pub h: f64,
    pub tiles: Vec<Option<Id>>, // tile -> its box. A hidden test has none
    pub fits: HashMap<usize, Fit>, // tiles you're changing, or didn't save yet
    keys: Vec<String>,
    named: HashMap<String, Id>,
}

// which column everything was in the last time. You remember where things are, so they stay
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Memory {
    #[serde(default)] columns: HashMap<String, HashMap<String, usize>>,
    #[serde(default)] levels: HashMap<String, usize>,
    #[serde(default)] apart: HashMap<String, bool>, // files where a big type has a row of its own
    #[serde(default)] pub own: HashMap<String, Own>, // where you put things yourself: a box, and what's in it. "": the whole map. In a folder and in a file it's only their columns and their order
    #[serde(skip)] pub steady: bool, // you're writing: everything stays in its column
    #[serde(skip)] held: HashMap<String, String>, // what was just moved. The others make room for it
}

// what's in a box, in the units of that box
#[derive(Default, Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Own { pub header: f64, spots: HashMap<String, Spot> }
#[derive(Default, Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
struct Spot { x: f64, y: f64, w: f64, h: f64, k: f64 }

impl Own {
    // x, y, width, height and scale of everything in it
    pub fn rows(&self) -> impl Iterator<Item = (&str, [f64; 5])> { self.spots.iter().map(|(key, s)| (key.as_str(), [s.x, s.y, s.w, s.h, s.k])) }
    pub fn set(&mut self, key: &str, [x, y, w, h, k]: [f64; 5]) { self.spots.insert(key.into(), Spot { x, y, w, h, k }); }
}

impl Memory {
    // it comes from a file, and anything can be in a file
    pub fn check(&mut self) { check(&mut self.own); }
}
pub fn check(all: &mut HashMap<String, Own>) {
    for own in all.values_mut() {
        own.spots.retain(|_, s| [s.x, s.y, s.w, s.h].iter().all(|n| n.abs() < 1e8) && s.k > 1e-3 && s.k < 1e4);
        if !(0.0..1e5).contains(&own.header) { own.header = 0.0; }
    }
}

// how far what's in it stays from its left side, and from each other
fn pad(what: What) -> f64 { match what { What::Folder => 60.0, What::File => 18.0, What::Type => 0.0, _ => 10.0 } }
pub fn gap(what: What) -> f64 { match what { What::Folder => 80.0, What::File => 18.0, What::Type => 0.0, _ => 10.0 } }
const LABEL: f64 = 28.0; // the name of a block, on top of it
const MANY: usize = 60; // things next to and below each other. With more, it doesn't try every way anymore

impl Plan {
    pub fn new(map: &Map, char_width: f64, tests: bool, memory: &mut Memory, fits: HashMap<usize, Fit>) -> Self {
        let mut it = Self { tiles: vec![None; map.tiles.len()], fits, ..Default::default() };
        let mut files: Vec<Vec<usize>> = vec![Vec::new(); map.files.len()];
        for (id, tile) in map.tiles.iter().enumerate() { if !tile.test || tests { files[tile.file].push(id); } }

        let homes = const_homes(map);
        let mut folders: IndexMap<&str, (Id, Vec<Thing>)> = IndexMap::new();
        for (number, tiles) in files.iter().enumerate().filter(|(_, tiles)| !tiles.is_empty()) {
            let file = &map.files[number];
            let id = it.add(Box { what: What::File, name: file.name.clone(), note: file.note.clone(), file: number, ..Default::default() });
            let thing = it.fill_file(id, map, tiles, &homes, char_width, memory, &file.path);
            let folder = match folders.get_mut(file.folder.as_str()) {
                Some((folder, all)) => { all.push(thing); *folder }
                None => {
                    let note = map.folders.get(&file.folder).cloned().unwrap_or_default();
                    let folder = it.add(Box { what: What::Folder, name: file.folder.clone(), note, ..Default::default() });
                    folders.insert(&file.folder, (folder, vec![thing]));
                    folder
                }
            };
            it.boxes[folder].children.push(id);
        }
        it.folders = folders.values().map(|f| f.0).collect();
        for (id, files) in folders.into_values() { it.fill_folder(id, files, memory); }

        it.arrows = folder_arrows(map, tests);
        let start = map.tiles.iter().find(|t| t.kind == Kind::Fn && t.name == "main" && t.owner.is_none()).map(|t| map.files[t.file].folder.as_str());
        it.place_folders(start, memory);
        for id in it.folders.clone() { let (x, y) = (it.boxes[id].x, it.boxes[id].y); it.place(map, id, x, y, None, char_width); }
        it.inside = it.file_arrows(map);
        it.name_all(map);
        memory.held.clear();
        it
    }

    fn add(&mut self, one: Box) -> Id { self.boxes.push(one); self.boxes.len() - 1 }

    // What's in a file, from top to bottom: its consts, its types with everything they own, and its functions
    #[allow(clippy::too_many_arguments)]
    fn fill_file(&mut self, id: Id, map: &Map, tiles: &[usize], homes: &HashMap<usize, &str>, char_width: f64, memory: &mut Memory, path: &str) -> Thing {
        type Blocks = IndexMap<(Section, String), Vec<Id>>;
        let (mut consts, mut middle, mut functions) = (Vec::new(), Vec::new(), Vec::new());
        let mut types: IndexMap<&str, Blocks> = IndexMap::new();
        let mut order: Vec<Result<Id, &str>> = Vec::new(); // the types as they're written. One that has nothing is only its tile
        for &number in tiles {
            let tile = &map.tiles[number];
            let (w, h) = tile_size(tile, self.fits.get(&number), char_width);
            let own = self.add(Box { what: What::Tile, name: tile.name.clone(), tile: number, w, h, code: h, ..Default::default() });
            let constant = matches!(tile.kind, Kind::Const | Kind::Static);
            let Some(owner) = tile.owner.as_deref().or(homes.get(&number).copied()) else {
                match tile.kind { _ if constant => consts.push(own), Kind::Type => order.push(Ok(own)), _ => functions.push(own) }
                continue;
            };
            let blocks = types.entry(owner).or_insert_with(|| { order.push(Err(owner)); IndexMap::new() });
            let key = if constant { (Section::Consts, "consts".into()) }
                else if tile.block.is_none() && tile.kind.is_type() { (Section::Members, format!("{} {}", tile.kind.word(), tile.name)) }
                else if tile.block.is_none() && tile.kind == Kind::Impl { (Section::Functions, "short impls".into()) }
                else { (Section::Functions, tile.block.clone().unwrap_or_else(|| format!("impl {owner}"))) };
            blocks.entry(key).or_default().push(own);
        }
        for one in order {
            let child = match one {
                Ok(tile) => self.leaf(tile),
                Err(owner) => {
                    let Some(mut blocks) = types.shift_remove(owner) else { continue };
                    // nothing but itself: no sections needed
                    if let Some(((Section::Members, _), only)) = blocks.first() && blocks.len() == 1 && let [only] = only[..] { middle.push(self.leaf(only)); continue }
                    blocks.sort_by(|a, _, b, _| (a.0 as u8).cmp(&(b.0 as u8))); // the others stay as they're written
                    let of = self.add(Box { what: What::Type, name: owner.into(), ..Default::default() });
                    let key = format!("{path}/{owner}");
                    let mut shelves: Vec<Shelf> = Vec::new();
                    let mut last = None;
                    for ((section, name), list) in blocks {
                        let block = self.block(section, name, list, format!("{key}/"), char_width, memory);
                        match shelves.last_mut() { Some(now) if last == Some(section) => now.things.push(block), _ => shelves.push(Shelf { things: vec![block], pad: 0.0, top: 0.0, gap: 0.0 }) }
                        last = Some(section);
                    }
                    // The members of a type are on top. Hundreds of lines of them, and few functions? Then it's a thin tower, and they go next to each other
                    let good = |t: &Thing| t.free.iter().map(|w| (w.price(TYPE_SHAPE), w.w / w.h)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((0.0, 1.0));
                    let tower = self.thing(of, shelves, key.clone(), memory);
                    let (low, shape) = good(&tower);
                    if tower.shelves.len() < 2 || shape > 0.35 { tower } else {
                        let other = self.thing(of, vec![Shelf { things: tower.shelves.into_iter().flat_map(|s| s.things).collect(), pad: 0.0, top: 0.0, gap: 0.0 }], key.clone(), memory);
                        if good(&other).0 < low * 0.85 { other } else {
                            let mut shelves: Vec<Shelf> = Vec::new();
                            for thing in other.shelves.into_iter().flat_map(|s| s.things) {
                                let section = self.boxes[thing.id].section;
                                match shelves.last_mut() { Some(s) if s.things.last().is_some_and(|t| self.boxes[t.id].section == section) => s.things.push(thing), _ => shelves.push(Shelf { things: vec![thing], pad: 0.0, top: 0.0, gap: 0.0 }) }
                            }
                            self.thing(of, shelves, key, memory)
                        }
                    }
                }
            };
            middle.push(child);
        }
        let mut shelves = Vec::new();
        let up = format!("{path}/");
        if !consts.is_empty() { shelves.push(Shelf { things: vec![self.block(Section::Consts, "consts".into(), consts, up.clone(), char_width, memory)], pad: 0.0, top: 0.0, gap: 0.0 }); }
        let ids = self.sorted(middle.iter().map(|t| t.id).collect(), path, memory);
        middle.sort_by_key(|t| ids.iter().position(|&id| id == t.id));
        let row = |things: Vec<Thing>, first: bool| Shelf { things, pad: pad(What::File), top: if first { pad(What::File) } else { 0.0 }, gap: gap(What::File) };
        let (above, all) = (shelves.len(), middle.len());
        if !middle.is_empty() { shelves.push(row(middle, true)); }
        if !functions.is_empty() { shelves.push(Shelf { things: vec![self.block(Section::Functions, "functions".into(), functions, up, char_width, memory)], pad: 0.0, top: 0.0, gap: 0.0 }); }
        let mut file = self.thing(id, shelves, path.into(), memory);
        // One huge type next to a few small ones leaves a hole below those. Then it gets a row of its own, if that's better
        let size = |t: &Thing| best(&t.free, TYPE_SHAPE).map_or(0.0, |w| w.w * w.h);
        let huge = |t: &Thing, total: f64| size(t) > total * 0.3;
        let total = file.shelves.get(above).filter(|_| all > 1).map_or(0.0, |s| s.things.iter().map(size).sum::<f64>());
        if total > 0.0 && file.shelves[above].things.iter().any(|t| huge(t, total)) {
            let (free, kept) = (file.free.clone(), file.kept.clone());
            let mut rows: Vec<Shelf> = Vec::new();
            let mut alone = true;
            let below = file.shelves.split_off(above + 1);
            for thing in file.shelves.pop().into_iter().flat_map(|s| s.things) {
                let now = huge(&thing, total);
                match rows.last_mut() { Some(last) if !now && !alone => last.things.push(thing), _ => { let first = rows.is_empty(); rows.push(row(vec![thing], first)); } }
                alone = now;
            }
            let many = rows.len();
            file.shelves.extend(rows);
            file.shelves.extend(below);
            let other = self.thing(id, file.shelves, path.into(), memory);
            let price = |free: &[Way], kept: &[Way]| choose(free, kept).map_or(f64::MAX, |c| c.1.price(FILE_SHAPE));
            // it stays how it was, unless the other way is a lot better
            let less = match memory.apart.get(path) { None => 0.98, Some(true) => 1.15, Some(false) => 0.87 };
            let apart = match memory.apart.get(path) { Some(&before) if memory.steady => before, _ => price(&other.free, &other.kept) < price(&free, &kept) * less };
            memory.apart.insert(path.into(), apart);
            file = if apart { other } else {
                let mut shelves = other.shelves;
                let below = shelves.split_off(above + many);
                let things = shelves.split_off(above).into_iter().flat_map(|s| s.things).collect();
                shelves.push(row(things, true));
                shelves.extend(below);
                Thing { id, key: path.into(), shelves, free, kept }
            };
        }
        // what's around it picks its shape. But not a very odd one
        for ways in [&mut file.free, &mut file.kept] { let least = ways.iter().map(|w| w.price(FILE_SHAPE)).fold(f64::MAX, f64::min); ways.retain(|w| w.price(FILE_SHAPE) <= least * ODD); }
        file
    }

    // The files of a folder, in columns. Each file takes the shape that fills its column best, so there are no holes between them.
    // They stay where they were, unless that wastes too much room now
    fn fill_folder(&mut self, id: Id, files: Vec<Thing>, memory: &mut Memory) {
        let key = format!("{}/", self.boxes[id].name);
        let list: Vec<Id> = files.iter().map(|t| t.id).collect();
        let mine = self.yours(&list, &key, memory);
        let known = mine.clone().or_else(|| self.before(&list, memory.columns.get(&key)));
        let mut folder = Thing { id, key, shelves: vec![Shelf { things: files, pad: pad(What::Folder), top: 0.0, gap: gap(What::Folder) }], free: Vec::new(), kept: Vec::new() };
        let price = |w: &Way| cost(w.w, w.h, w.hole, FOLDER_SHAPE, 1.2); // on the whole map it's a card, so its shape matters more
        let mut best: Option<(bool, Way)> = None;
        // `kept`: also what's in the files stays in its column. Then the files may change inside, and last they can go to other columns
        for (kept, known) in [(true, known.clone()), (false, known.clone()), (false, None)] {
            if known.is_none() && mine.is_some() || best.is_some() && memory.steady { continue }
            let ways = Set::new(&folder.shelves[0], kept, known).shapes().into_iter().map(|s| { let head = (0.075 * (s.w * s.h).sqrt()).clamp(40.0, 150.0); Way { w: s.w, h: s.h + head, hole: s.hole, head, shelves: vec![s.columns] } });
            let Some(way) = ways.min_by(|a, b| price(a).total_cmp(&price(b))) else { continue };
            if best.as_ref().is_none_or(|b| price(&way) * WORTH < price(&b.1)) { best = Some((kept, way)); }
        }
        let Some((kept, way)) = best else { return };
        (folder.free, folder.kept) = (vec![way.clone()], vec![way.clone()]);
        self.arrange(&folder, &way, kept, memory);
    }

    // The same boxes, in the order you gave them
    fn sorted(&self, list: Vec<Id>, key: &str, memory: &Memory) -> Vec<Id> { match self.yours(&list, key, memory) { Some(columns) => columns.into_iter().flatten().map(|n| list[n]).collect(), None => list } }
    // Which columns you made of them. What's new goes below what's written above it.
    // It can also be a place from before that was only about the order: from left to right, and each column from top to bottom
    fn yours(&self, list: &[Id], key: &str, memory: &Memory) -> Option<Vec<Vec<usize>>> {
        let own = memory.own.get(key)?;
        let names = self.numbered(list);
        let spot = |n: usize| own.spots.get(&names[n]);
        let mut known: Vec<(usize, &Spot)> = (0..list.len()).filter_map(|n| Some((n, spot(n)?))).collect();
        known.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
        let (mut column, mut start) = (0, f64::MIN);
        let mut keyed: Vec<(usize, f64, usize)> = Vec::new();
        for (at, (n, s)) in known.iter().enumerate() {
            if at == 0 { start = s.x; } else if s.x > start + s.w * 0.5 { (column, start) = (column + 1, s.x); }
            keyed.push((column, s.y, *n));
        }
        keyed.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut columns: Vec<Vec<usize>> = vec![Vec::new(); column + 1];
        for (column, _, n) in keyed { columns[column].push(n); }
        for n in 0..list.len() {
            if spot(n).is_some() { continue }
            let above = n.checked_sub(1).and_then(|up| columns.iter().enumerate().find_map(|(c, list)| Some((c, list.iter().position(|&o| o == up)?))));
            let (column, at) = above.map_or((0, 0), |(c, at)| (c, at + 1));
            columns[column].insert(at, n);
        }
        columns.retain(|c| !c.is_empty());
        Some(columns)
    }
    // where it's written: its first piece of code
    fn written(&self, id: Id) -> usize { let one = &self.boxes[id]; if one.what == What::Tile { one.tile } else { one.children.iter().map(|&c| self.written(c)).min().unwrap_or(0) } }

    // something that has only one size
    fn leaf(&self, id: Id) -> Thing {
        let one = &self.boxes[id];
        let way = vec![Way { w: one.w, h: one.h, hole: 0.0, head: one.header, shelves: Vec::new() }];
        Thing { id, key: String::new(), shelves: Vec::new(), free: way.clone(), kept: way }
    }

    // a colored part of a type or a file, with these pieces of code in it
    fn block(&mut self, section: Section, name: String, list: Vec<Id>, up: String, char_width: f64, memory: &mut Memory) -> Thing {
        let least = if name == section.word() { letters(&name) + 1 } else { section.word().len() + letters(&name) + 3 } as f64 * char_width;
        let key = format!("{up}{name}");
        let id = self.add(Box { what: What::Block, section: Some(section), name, children: list.clone(), header: LABEL, ..Default::default() });
        let list = self.sorted(list, &key, memory);
        let (pad, gap) = (pad(What::Block), gap(What::Block));
        let whole = |c: Columns| Way { w: c.w.max(least) + pad * 2.0, h: c.h + LABEL + pad, hole: c.hole, head: LABEL, shelves: vec![c.columns.into_iter().map(|c| c.into_iter().map(|n| (n, 0)).collect()).collect()] };
        let kept = self.before(&list, memory.columns.get(&key)).map(|columns| vec![whole(self.columns(&list, columns, gap))]);
        let free = match &kept { Some(kept) if memory.steady => kept.clone(), _ => better(self.ways(&list, gap).into_iter().map(whole).collect()) };
        let kept = kept.unwrap_or_else(|| free.clone());
        let things = list.into_iter().map(|id| self.leaf(id)).collect();
        Thing { id, key, shelves: vec![Shelf { things, pad, top: 0.0, gap }], free, kept }
    }

    // A type or a file, filled from top to bottom with its sections. It can be narrow and high, or wide and low: what's around it picks one
    fn thing(&self, id: Id, shelves: Vec<Shelf>, key: String, memory: &Memory) -> Thing {
        let what = self.boxes[id].what;
        // its name needs some room too
        let least = letters(&self.boxes[id].name) as f64 * if what == What::File { 9.0 } else { 12.0 };
        let before = memory.columns.get(&key);
        let ways = |kept: bool| {
            let sets: Vec<Set> = shelves.iter().map(|s| {
                let known = before.filter(|_| kept).and_then(|b| self.before(&s.things.iter().map(|t| t.id).collect::<Vec<_>>(), Some(b)));
                Set::new(s, kept, known)
            }).collect();
            // each shelf on its own, from narrow to wide. Then all of them together, at every width one of them wants
            let shapes: Vec<Vec<Shape>> = sets.iter().map(Set::shapes).collect();
            let narrow = shapes.iter().filter_map(|s| s.first()).map(|s| s.w).fold(least, f64::max);
            let mut widths: Vec<f64> = shapes.iter().flatten().map(|s| s.w).filter(|&w| w > narrow).chain([narrow]).collect();
            widths.sort_by(f64::total_cmp);
            widths.dedup_by(|a, b| *a < *b + 6.0);
            better(widths.into_iter().map(|room| {
                // a bit higher is better than a hole: with fewer columns each one is wider, and next to code there's always some room
                let much = |s: &Shape| s.h * room + s.hole * HOLE;
                let fit: Vec<&Shape> = shapes.iter().filter_map(|s| s.iter().filter(|s| s.w <= room + 0.01).min_by(|a, b| much(a).total_cmp(&much(b)))).collect();
                let (w, h) = (fit.iter().map(|s| s.w).fold(least, f64::max), fit.iter().map(|s| s.h).sum::<f64>());
                let head = if what == What::File { (0.075 * (w * h).sqrt()).clamp(40.0, 150.0) } else { (0.05 * (w * h).sqrt()).clamp(34.0, 80.0) };
                Way { w, h: h + head, hole: fit.iter().map(|s| s.hole).sum(), head, shelves: fit.into_iter().map(|s| s.columns.clone()).collect() }
            }).collect())
        };
        let kept = ways(true);
        let free = if memory.steady && before.is_some() { kept.clone() } else { ways(false) };
        Thing { id, key, shelves, free, kept }
    }

    // Everything in it gets its place and its size. `kept`: which list the numbers in `way` are from
    fn arrange(&mut self, thing: &Thing, way: &Way, kept: bool, memory: &mut Memory) {
        let id = thing.id;
        if way.shelves.is_empty() { return } // a piece of code, or you did that yourself
        let (mut children, mut mine, mut placed) = (Vec::new(), Vec::new(), HashMap::new());
        let what = self.boxes[id].what;
        let file = what == What::File;
        // A small type next to a huge one stays small, or it looks important. And so does a small file in a folder
        let most = match what { What::Folder => 0.25, What::File => 0.6, _ => f64::MAX };
        let mut y = way.head;
        for (shelf, columns) in thing.shelves.iter().zip(&way.shelves) {
            let top = y + shelf.top;
            let (mut x, mut low) = (shelf.pad, top);
            let names = self.numbered(&shelf.things.iter().map(|t| t.id).collect::<Vec<_>>());
            let mut ids: Vec<Vec<Id>> = Vec::new();
            let mut ends = Vec::new();
            for (at, column) in columns.iter().enumerate() {
                let (mut y, mut wide) = (top, 0.0f64);
                for &(n, number) in column {
                    let one = &shelf.things[n];
                    if let Some(way) = one.ways(kept).get(number) { self.arrange(one, way, kept, memory); }
                    let b = &mut self.boxes[one.id];
                    (b.x, b.y) = (x, y);
                    y += b.h + shelf.gap;
                    wide = wide.max(b.w);
                    placed.insert(names[n].clone(), at);
                }
                x += wide + shelf.gap;
                low = low.max(y - shelf.gap);
                ends.push(y - shelf.gap);
                ids.push(column.iter().map(|&(n, _)| shelf.things[n].id).collect());
            }
            // what's next to something high gets higher too
            for (column, end) in ids.iter().zip(ends) { self.stretch(column, low - end, most); }
            self.spread(&ids, way.w - (x - shelf.gap + shelf.pad));
            // as it's written, wherever you put it
            let mut list: Vec<Id> = shelf.things.iter().map(|t| t.id).collect();
            if what != What::Folder && list.iter().all(|&c| self.boxes[c].what != What::Block) { list.sort_by_key(|&c| self.written(c)); }
            children.extend(list);
            mine.push(ids);
            y = low + shelf.pad;
        }
        // a file can have several rows of types
        if file { let key = |it: &Self, c: Id| (match it.boxes[c].section { Some(Section::Consts) => 0, None => 1, _ => 2 }, it.written(c)); children.sort_by_key(|&c| key(self, c)); }
        let one = &mut self.boxes[id];
        one.home.clone_from(&thing.key);
        one.own = memory.own.contains_key(&thing.key);
        (one.w, one.h, one.header, one.shelves, one.children) = (way.w, way.h, way.head, mine, children);
        memory.columns.insert(thing.key.clone(), placed);
    }

    // This column gets so much higher, and everything in it a part of that. `most`: but never more than so many times what's in it.
    // Code stays as high as it is: rows without anything look like something is missing. What's left is the color of what it's in
    fn stretch(&mut self, column: &[Id], by: f64, most: f64) {
        let high: f64 = column.iter().map(|&c| self.boxes[c].h).sum();
        if by < 0.01 || high <= 0.0 { return }
        let by = by.min(high * most);
        let mut moved = 0.0;
        for &id in column {
            let one = &mut self.boxes[id];
            let part = by * one.h / high;
            let part = if one.what == What::Tile { part.min(one.code + (one.code * SLACK).max(LINE / 2.0) - one.h).max(0.0) } else { part };
            one.y += moved;
            one.h += part;
            moved += part;
            if let Some(last) = one.shelves.last().cloned() { for column in last { self.stretch(&column, part, f64::MAX); } }
        }
    }

    // Top to bottom, then the next column, in the order it's written: with columns of many different heights
    fn ways(&self, list: &[Id], gap: f64) -> Vec<Columns> {
        let high: Vec<f64> = list.iter().map(|&c| self.boxes[c].h).collect();
        let tallest = high.iter().copied().fold(0.0, f64::max);
        let total: f64 = high.iter().map(|h| h + gap).sum();
        let mut tried: Vec<Vec<Vec<usize>>> = (0..=40).map(|i| {
            let limit = tallest + (total - tallest) * (f64::from(i) / 40.0).powi(2);
            let mut columns = vec![Vec::new()];
            let mut y = 0.0;
            for (n, h) in high.iter().enumerate() {
                if y > 0.0 && y + h > limit + 0.01 { columns.push(Vec::new()); y = 0.0; }
                if let Some(last) = columns.last_mut() { last.push(n); }
                y += h + gap;
            }
            columns
        }).collect();
        tried.dedup();
        tried.into_iter().map(|columns| self.columns(list, columns, gap)).collect()
    }
    fn columns(&self, list: &[Id], columns: Vec<Vec<usize>>, gap: f64) -> Columns {
        let size = |c: &Vec<usize>| c.iter().map(|&n| &self.boxes[list[n]]).fold((0.0f64, -gap), |(w, h), b| (w.max(b.w), h + b.h + gap));
        let sizes: Vec<(f64, f64)> = columns.iter().map(size).collect();
        let (w, h) = sizes.iter().fold((-gap, 0.0f64), |(w, h), c| (w + c.0 + gap, h.max(c.1)));
        Columns { columns, w, h, hole: sizes.iter().map(|c| c.0 * (h - c.1)).sum() }
    }
    // the columns everything was in the last time
    fn before(&self, list: &[Id], before: Option<&HashMap<String, usize>>) -> Option<Vec<Vec<usize>>> {
        let before = before?;
        let mut columns: Vec<Vec<usize>> = Vec::new();
        let mut column = 0; // something new goes below what's written above it
        for (n, name) in self.numbered(list).iter().enumerate() {
            column = before.get(name).copied().unwrap_or(column).min(list.len());
            if columns.len() <= column { columns.resize(column + 1, Vec::new()); }
            columns[column].push(n);
        }
        columns.retain(|c| !c.is_empty());
        Some(columns)
    }
    // You put this box there. A folder stays exactly where you let go of it. Anything else goes between two others, or gets a column of
    // its own: so what's around it always fits. It never leaves the box it's in, because that's where its code is
    pub fn put(&self, id: Id, to: (f64, f64), memory: &mut Memory) {
        memory.held.clear();
        let one = &self.boxes[id];
        let Some(up) = one.parent else { return self.put_folder(id, to, memory) };
        let b = &self.boxes[up];
        // the colored parts of a type or a file always fill all of it. So that one moves
        if one.what == What::Block { return self.put(up, (b.x + to.0 - one.x, b.y + to.1 - one.y), memory) }
        let Some(slot) = self.slot(id, to) else { return };
        let list: Vec<Id> = b.children.iter().copied().filter(|&c| self.boxes[c].what != What::Block).collect();
        let names = self.numbered(&list);
        let name = |id: Id| list.iter().position(|&c| c == id).map(|n| names[n].clone());
        let mut columns: Vec<Vec<Id>> = b.shelves.iter().flatten().map(|c| c.iter().copied().filter(|c| *c != id && list.contains(c)).collect()).collect();
        let Some((column, at)) = columns.iter().enumerate().find_map(|(c, list)| Some((c, list.iter().position(|&o| o == slot.next)?))) else { return };
        match slot.to { To::Above => columns[column].insert(at, id), To::Below => columns[column].insert(at + 1, id), To::Left => columns.insert(column, vec![id]), To::Right => columns.insert(column + 1, vec![id]) }
        columns.retain(|c| !c.is_empty());
        if b.what != What::Folder {
            // how many columns there are is up to what's in it
            if let Some(columns) = memory.columns.get_mut(&b.home) && let (Some(one), Some(next)) = (name(id), name(slot.next)) && let Some(&column) = columns.get(&next) { columns.insert(one, column); }
            columns = vec![columns.concat()];
        }
        let spots = columns.iter().enumerate().flat_map(|(x, list)| list.iter().enumerate().map(move |(y, &c)| (c, x, y))).filter_map(|(c, x, y)| Some((name(c)?, Spot { x: x as f64, y: y as f64, w: 1.0, h: 1.0, k: 1.0 }))).collect();
        memory.own.insert(b.home.clone(), Own { header: 0.0, spots });
    }
    fn put_folder(&self, id: Id, to: (f64, f64), memory: &mut Memory) {
        let own = memory.own.entry(String::new()).or_default();
        for (&folder, name) in self.folders.iter().zip(self.numbered(&self.folders)) {
            let b = &self.boxes[folder];
            if folder == id { memory.held.insert(String::new(), name.clone()); }
            let (x, y) = if folder == id { to } else { (b.x, b.y) };
            own.spots.insert(name, Spot { x, y, w: b.w, h: b.h, k: b.k });
        }
    }
    // Let go of it there: next to which one does it go? None: it's a folder, or it's alone, or it stays where it is
    pub fn slot(&self, id: Id, to: (f64, f64)) -> Option<Slot> {
        let one = &self.boxes[id];
        let up = one.parent.filter(|&u| one.what != What::Block && matches!(self.boxes[u].what, What::Folder | What::File | What::Block))?;
        // on its way down its lower edge counts, on its way up the upper one
        let (x, y) = (to.0 + one.w / 2.0, if to.1 > one.y { to.1 + one.h } else { to.1 });
        let middle = |c: Id| self.boxes[c].y + self.boxes[c].h / 2.0;
        let columns: Vec<&Vec<Id>> = self.boxes[up].shelves.iter().flatten().filter(|c| c.first().is_some_and(|&c| self.boxes[c].what != What::Block)).collect();
        let edges = |list: &[Id]| list.iter().map(|&c| { let b = &self.boxes[c]; rect(b.x, b.y, b.w, b.h) }).reduce(|a, b| { let (x, y) = (a.x.min(b.x), a.y.min(b.y)); rect(x, y, a.right().max(b.right()) - x, a.bottom().max(b.bottom()) - y) }).unwrap_or_default();
        let far = |list: &[Id]| { let r = edges(list); (r.x - x).max(x - r.right()).max(0.0).hypot((r.y - y).max(y - r.bottom()).max(0.0)) };
        let (number, column) = columns.iter().enumerate().min_by(|a, b| far(a.1).total_cmp(&far(b.1)))?;
        let (r, half) = (edges(column), gap(self.boxes[up].what) * one.k / 2.0);
        // in a folder it can also get a column of its own, at the side of another one
        if self.boxes[up].what == What::Folder {
            let side = if x < r.x + r.w * SIDE { Some(To::Left) } else if x > r.right() - r.w * SIDE { Some(To::Right) } else { None };
            if let Some(side) = side {
                let beside = |n: usize| columns.get(n).is_some_and(|c| **c == [id]);
                // it has one already, right there
                if beside(number) || (if side == To::Left { number > 0 && beside(number - 1) } else { beside(number + 1) }) { return None }
                let next = column.iter().copied().find(|&c| c != id)?;
                return Some(Slot { next, to: side, line: rect(if side == To::Left { r.x - half } else { r.right() + half }, r.y, 0.0, r.h) })
            }
        }
        let was = column.iter().position(|&c| c == id);
        let others: Vec<Id> = column.iter().copied().filter(|&c| c != id).collect();
        let at = others.iter().filter(|&&c| middle(c) < y).count();
        if was == Some(at) { return None }
        let (next, to) = match at.checked_sub(1) { Some(up) => (others[up], To::Below), None => (*others.first()?, To::Above) };
        let b = &self.boxes[next];
        Some(Slot { next, to, line: rect(b.x, if to == To::Below { b.y + b.h + half } else { b.y - half }, b.w, 0.0) })
    }

    // back to how Strata puts it
    pub fn let_go(&self, id: Id, memory: &mut Memory) {
        memory.held.clear();
        let mut todo = vec![id];
        while let Some(id) = todo.pop() {
            let home = &self.boxes[id].home;
            if memory.own.remove(home).is_some() { memory.columns.remove(home); }
            todo.extend(&self.boxes[id].children);
        }
    }

    fn widest(&self, column: &[Id]) -> f64 { column.iter().map(|&c| self.boxes[c].w).fold(0.0, f64::max) }

    // As wide as its column, and what's in it along with it: no holes next to a narrow one
    fn widen(&mut self, id: Id, w: f64) {
        let one = &mut self.boxes[id];
        let more = w - one.w;
        if more < 0.5 { return }
        one.w = w;
        for columns in one.shelves.clone() { self.spread(&columns, more); }
    }
    // these columns get so much more room together
    fn spread(&mut self, columns: &[Vec<Id>], more: f64) {
        let widths: Vec<f64> = columns.iter().map(|c| self.widest(c)).collect();
        let all = widths.iter().sum::<f64>().max(1.0);
        let mut moved = 0.0;
        for (column, wide) in columns.iter().zip(widths) {
            let part = more.max(0.0) * wide / all;
            for &child in column { self.boxes[child].x += moved; self.widen(child, wide + part); }
            moved += part;
        }
    }

    // a name for each, to find it again next time. Twice the same name: the second one gets a number
    fn numbered(&self, list: &[Id]) -> Vec<String> {
        let mut times: HashMap<String, usize> = HashMap::new();
        list.iter().map(|&id| {
            let one = &self.boxes[id];
            let what = match one.what { What::Folder => "folder", What::File => "file", What::Type => "type", What::Block => "block", What::Tile => "tile", What::Member => "member" };
            let name = format!("{what} {} {}", one.section.map_or("", Section::word), one.name);
            let n = times.entry(name.clone()).or_default();
            *n += 1;
            if *n > 1 { format!("{name} {}", *n - 1) } else { name }
        }).collect()
    }

    // which files of a folder use each other
    fn file_arrows(&self, map: &Map) -> Vec<(Id, Id, usize)> {
        let mut found: IndexMap<Id, IndexMap<Id, usize>> = IndexMap::new();
        let file = |tile: usize| self.tiles[tile].map(|id| self.file_of(id));
        for (id, tile) in map.tiles.iter().enumerate() {
            for link in &tile.links {
                let (Some(a), Some(b)) = (file(id), file(link.to)) else { continue };
                if a == b || self.boxes[a].parent != self.boxes[b].parent { continue }
                *found.entry(a).or_default().entry(b).or_default() += 1;
            }
        }
        found.into_iter().flat_map(|(from, list)| list.into_iter().map(move |(to, times)| (from, to, times))).collect()
    }

    pub fn file_of(&self, mut id: Id) -> Id {
        while self.boxes[id].what != What::File && let Some(up) = self.boxes[id].parent { id = up; }
        id
    }

    // who uses others goes above who is used, so the map reads from top to bottom
    fn place_folders(&mut self, start: Option<&str>, memory: &mut Memory) {
        let names: Vec<String> = self.folders.iter().map(|&f| self.boxes[f].name.clone()).collect();
        // how many steps from where the program starts
        let mut steps: IndexMap<&str, i64> = start.map(|s| (s, 0)).into_iter().collect();
        let mut at = 0;
        while let Some((&name, &step)) = steps.get_index(at) {
            at += 1;
            for a in self.arrows.iter().filter(|a| a.from == name) { steps.entry(&a.to).or_insert(step + 1); }
        }
        let step = |name: &str| steps.get(name).copied().unwrap_or(0);
        // two that use each other: the one closer to the start goes above. The same? Then the one that uses more
        let above = |a: &FolderArrow, b: &FolderArrow| (step(&a.from) - step(&a.to)).cmp(&0).then(b.times.cmp(&a.times)).then(a.from.cmp(&a.to)).is_gt();
        let two: HashMap<(&str, &str), &FolderArrow> = self.arrows.iter().map(|a| ((a.from.as_str(), a.to.as_str()), a)).collect();
        let known: Vec<&FolderArrow> = self.arrows.iter().filter(|a| !two.get(&(a.to.as_str(), a.from.as_str())).is_some_and(|b| above(a, b))).collect();
        let strong = untangled(&known, &names);

        let mut row = vec![0; names.len()];
        for _ in 0..names.len() {
            let mut moved = false;
            for &(from, to) in &strong {
                if row[to] <= row[from] && row[from] + 1 < names.len() { row[to] = row[from] + 1; moved = true; }
            }
            if !moved { break }
        }
        for (name, row) in names.iter().zip(&mut row) { *row = *memory.levels.entry(name.clone()).or_insert(*row); } // where it was
        let mut rows: std::collections::BTreeMap<usize, Vec<Id>> = Default::default();
        for (&folder, &row) in self.folders.iter().zip(&row) { rows.entry(row).or_default().push(folder); }
        // a very long row makes everything tiny: it goes on below
        let most = ((names.len() as f64 * 2.0).sqrt().ceil() as usize).max(6);
        let used: Vec<Vec<Id>> = rows.into_values().flat_map(|list| {
            let size = list.len().div_ceil(list.len().div_ceil(most));
            list.chunks(size).map(<[Id]>::to_vec).collect::<Vec<_>>()
        }).collect();
        if used.is_empty() { return }

        // A small folder still needs room for its name. It doesn't just get a bigger box: what's in it grows along, so a box
        // always fits its contents. Bigger boxes make the map bigger, so a few rounds. It never settles? Then they get less
        let own: Vec<(Id, f64, f64)> = self.folders.iter().map(|&f| (f, self.boxes[f].w, self.boxes[f].h)).collect();
        let wide = |boxes: &[Box], list: &[Id], gap: f64| list.iter().map(|&f| boxes[f].w + gap).sum::<f64>() - gap;
        let high = |boxes: &[Box], list: &[Id]| list.iter().map(|&f| boxes[f].h).fold(0.0, f64::max);
        let widest = |boxes: &[Box], gap: f64| used.iter().map(|list| wide(boxes, list, gap)).fold(0.0, f64::max);
        let (mut gap, mut part, mut settled, mut least) = (0.0, 1.0, false, (0.0, 0.0));
        while !settled && part > 0.05 {
            for &(f, w, h) in &own { self.boxes[f].w = w; self.boxes[f].h = h; }
            gap = 0.0;
            let mut before = 0.0;
            for _ in 0..14 {
                let width = widest(&self.boxes, gap);
                let height = used.iter().map(|list| high(&self.boxes, list) + gap).sum::<f64>() - gap;
                let screen = width.max(height * 1.4);
                settled = screen < before * 1.02;
                before = screen;
                gap = screen * 0.034 * part;
                for &(f, w, h) in &own {
                    least = (screen * 0.15 * part, screen * 0.072 * part);
                    let (a, b) = (least.0 / w, least.1 / h);
                    let k = a.max(b).min(1.6 * a.min(b)).max(1.0); // a very long one doesn't have to be as wide as the others
                    let one = &mut self.boxes[f];
                    one.k = k;
                    one.w = (w * k).max(least.0 * 0.7);
                    one.h = (h * k).max(least.1 * 0.7);
                }
                if settled { break }
            }
            part *= 0.85;
        }
        // you put them somewhere yourself? Then only the new ones go where there's room
        let mine = memory.own.get("").cloned();
        if let Some(mine) = &mine {
            for &(f, w, h) in &own {
                let one = &mut self.boxes[f];
                if let Some(s) = mine.spots.get(&format!("folder  {}", one.name)) { (one.k, one.w, one.h) = (s.k, (w * s.k).max(least.0 * 0.7), (h * s.k).max(least.1 * 0.7)); }
            }
        }
        for &(f, w, h) in &own { let one = &mut self.boxes[f]; one.shift = ((one.w - w * one.k) / 2.0, (one.h - h * one.k) / 2.0); }
        let width = widest(&self.boxes, gap);
        let mut y = 0.0;
        for list in &used {
            let mut x = (width - wide(&self.boxes, list, gap)) / 2.0;
            let tall = high(&self.boxes, list);
            for &f in list { let one = &mut self.boxes[f]; one.x = x; one.y = y + (tall - one.h) / 2.0; x += one.w + gap; }
            y += tall + gap;
        }
        (self.w, self.h) = (width, y - gap);
        let Some(mut mine) = mine else { return };
        let list = self.folders.clone();
        let names = self.numbered(&list);
        // one of them got bigger or smaller: the ones below it and next to it go along, and come back
        let known: Vec<Option<Spot>> = names.iter().map(|n| mine.spots.get(n).copied()).collect();
        let sizes: Vec<(f64, f64)> = list.iter().map(|&f| (self.boxes[f].w, self.boxes[f].h)).collect();
        let tops = follow(&known, &sizes.iter().map(|s| s.1).collect::<Vec<_>>());
        let turned: Vec<Option<Spot>> = known.iter().map(|s| s.map(|s| Spot { x: s.y, y: s.x, w: s.h, h: s.w, k: s.k })).collect();
        let lefts = follow(&turned, &sizes.iter().map(|s| s.0).collect::<Vec<_>>());
        let all: Vec<(Option<(f64, f64)>, f64, f64)> = (0..list.len()).map(|n| (known[n].map(|_| (lefts[n], tops[n])), sizes[n].0, sizes[n].1)).collect();
        let held = memory.held.get("").and_then(|name| names.iter().position(|n| n == name));
        let spots = settle(&all, held, gap * 0.5, (f64::MIN, f64::MIN));
        // the map starts at 0, 0
        let (left, top) = (spots.iter().map(|r| r.x).fold(f64::MAX, f64::min), spots.iter().map(|r| r.y).fold(f64::MAX, f64::min));
        for ((&f, name), r) in list.iter().zip(names).zip(&spots) {
            let one = &mut self.boxes[f];
            (one.x, one.y) = (r.x - left, r.y - top);
            mine.spots.insert(name, Spot { x: one.x, y: one.y, w: one.w, h: one.h, k: one.k });
        }
        (self.w, self.h) = (spots.iter().map(Rect::right).fold(0.0, f64::max) - left, spots.iter().map(Rect::bottom).fold(0.0, f64::max) - top);
        memory.own.insert(String::new(), mine);
    }

    // from "inside its parent" to "on the map"
    fn place(&mut self, map: &Map, id: Id, x: f64, y: f64, parent: Option<Id>, char_width: f64) {
        let k = parent.map(|p| self.boxes[p].k);
        let one = &mut self.boxes[id];
        (one.x, one.y, one.parent) = (x, y, parent);
        if let Some(k) = k { one.k = k; one.w *= k; one.h *= k; }
        one.header *= one.k;
        let long = letters(&one.name) as f64;
        if one.what == What::Tile {
            self.tiles[one.tile] = Some(id);
            one.fresh = map.tiles[one.tile].fresh();
            one.off = map.tiles[one.tile].off;
            one.legible = (5.0 / (0.75 * one.h)).max((long * 3.05 + 6.0) / one.w);
            let one = one.clone();
            let members = member_boxes(&one, id, &map.tiles[one.tile], self.fits.get(&one.tile), char_width);
            let first = self.boxes.len();
            self.boxes.extend(members);
            self.boxes[id].members = (first..self.boxes.len()).collect();
            return;
        }
        let (k, shift, children) = (one.k, one.shift, one.children.clone());
        for &child in &children {
            let (cx, cy) = (self.boxes[child].x, self.boxes[child].y);
            self.place(map, child, x + shift.0 + cx * k, y + shift.1 + cy * k, Some(id), char_width);
        }
        // it opens when you can read the names of most of what's inside, not at a fixed size
        let mut names: Vec<f64> = children.iter().flat_map(|&c| if self.boxes[c].what == What::Block { self.boxes[c].children.clone() } else { vec![c] }).map(|c| self.boxes[c].legible).collect();
        names.sort_by(f64::total_cmp);
        let fresh = children.iter().any(|&c| self.boxes[c].fresh);
        let mine = children.iter().any(|&c| self.boxes[c].own);
        let off = !children.is_empty() && children.iter().all(|&c| self.boxes[c].off);
        let one = &mut self.boxes[id];
        one.fresh = fresh;
        one.own |= mine;
        one.off = off;
        one.legible = (10.0 / one.h).max((long * 4.2 + 20.0) / one.w);
        let usual = if one.what == What::File { 262.0 } else { 106.0 } / (one.w * one.h).sqrt();
        let most = names.get((names.len() as f64 * 0.6) as usize).copied().unwrap_or(0.0);
        one.opens = Some((usual * 1.5).min((usual * 0.75).max(most)));
        // the parts of a file open together with it
        if one.what == What::File { for child in children { if self.boxes[child].what == What::Block { self.boxes[child].opens = None; } } }
    }

    // --- what a box is called, so we find it again in the next map

    fn name_all(&mut self, map: &Map) {
        let mut keys = vec![String::new(); self.boxes.len()];
        let mut todo: Vec<Id> = self.folders.iter().rev().copied().collect();
        while let Some(id) = todo.pop() {
            let one = &self.boxes[id];
            let up = one.parent.map(|p| keys[p].as_str()).unwrap_or_default();
            let key = match one.what {
                What::Member => {
                    let tile = &map.tiles[one.tile];
                    let inside = tile.members[one.number].inside.map(|i| format!("{}.", tile.members[i].name)).unwrap_or_default();
                    format!("{up}.{inside}{}", one.name)
                }
                What::Tile => { let tile = &map.tiles[one.tile]; format!("{}/{}/{}", map.files[tile.file].path, tile.block.as_deref().unwrap_or_default(), map.full(one.tile)) }
                What::File => map.files[one.file].path.clone(),
                _ if one.parent.is_some() => format!("{up}/{}", one.name),
                _ => one.name.clone(),
            };
            self.named.entry(key.clone()).or_insert(id);
            keys[id] = key;
            todo.extend(one.children.iter().chain(&one.members).rev());
        }
        self.keys = keys;
    }

    pub fn key(&self, id: Id) -> &str { self.keys.get(id).map_or("", String::as_str) }
    pub fn find(&self, key: &str) -> Option<Id> { self.named.get(key).copied() }

    // --- small questions

    pub fn is_tile(&self, id: Id) -> bool { self.boxes[id].what == What::Tile }
    pub fn is_member(&self, id: Id) -> bool { self.boxes[id].what == What::Member }
    pub fn member(&self, tile: usize, number: usize) -> Option<Id> { self.boxes[self.tiles[tile]?].members.get(number).copied() }

    // every box you can go to, from top to bottom
    pub fn in_order(&self) -> Vec<Id> {
        let (mut found, mut todo) = (Vec::new(), self.folders.iter().rev().copied().collect::<Vec<_>>());
        while let Some(id) = todo.pop() { found.push(id); let b = &self.boxes[id]; todo.extend(b.children.iter().chain(&b.members).rev()); }
        found
    }

    // it and everything above it
    pub fn up(&self, id: Id) -> impl Iterator<Item = Id> { std::iter::successors(Some(id), |&id| self.boxes[id].parent) }

    // every tile in it
    pub fn all(&self, id: Id) -> Vec<Id> {
        let (mut found, mut todo) = (Vec::new(), vec![id]);
        while let Some(id) = todo.pop() { if self.is_tile(id) { found.push(id); } else { todo.extend(self.boxes[id].children.iter().rev()); } }
        found
    }

    // `line`: the way the map has them. You're changing that one? Then where it is now
    pub fn y_of(&self, tile: Id, line: f64) -> f64 {
        let one = &self.boxes[tile];
        let line = self.fits.get(&one.tile).and_then(|f| f.lines.get(line as usize)).map_or(line, |now| now.0 as f64 + line.fract());
        one.y + (TOP + line * LINE) * one.k
    }
}

// Something you put somewhere got higher, or lower: what's below it goes along, so the space between them stays the same.
// Gives back where each one begins
fn follow(known: &[Option<Spot>], high: &[f64]) -> Vec<f64> {
    let mut out: Vec<f64> = known.iter().map(|s| s.map_or(0.0, |s| s.y)).collect();
    let mut order: Vec<(usize, Spot)> = known.iter().enumerate().filter_map(|(n, s)| Some((n, (*s)?))).collect();
    order.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
    for (at, (n, s)) in order.iter().enumerate() {
        let above = order[..at].iter().filter(|(_, o)| o.y + o.h <= s.y + 0.5 && o.x < s.x + s.w && s.x < o.x + o.w).max_by(|a, b| (a.1.y + a.1.h).total_cmp(&(b.1.y + b.1.h)));
        if let Some((up, o)) = above { out[*n] = out[*up] + high[*up] + s.y - o.y - o.h; }
    }
    out
}

// Nobody on top of somebody else. `first` keeps its place, the others do too if they can. If not, they go to the closest free
// spot, and rather down than aside: that keeps columns columns. No place yet? Then below the one before it
fn settle(all: &[(Option<(f64, f64)>, f64, f64)], first: Option<usize>, gap: f64, least: (f64, f64)) -> Vec<Rect> {
    let mut out = vec![Rect::default(); all.len()];
    let mut order: Vec<usize> = (0..all.len()).collect();
    let place = |n: usize| all[n].0.unwrap_or((f64::MAX, f64::MAX));
    order.sort_by(|&a, &b| (Some(b) == first).cmp(&(Some(a) == first)).then(place(a).1.total_cmp(&place(b).1)).then(place(a).0.total_cmp(&place(b).0)).then(a.cmp(&b)));
    let mut done: Vec<Rect> = Vec::with_capacity(all.len());
    // you can put them closer together than Strata does
    let near = gap * 0.4 - 0.01;
    for n in order {
        let (spot, w, h) = all[n];
        let above = || n.checked_sub(1).map_or((least.0.max(0.0), least.1.max(0.0)), |up| (out[up].x, out[up].bottom() + gap));
        let (x, y) = spot.unwrap_or_else(above);
        let mut r = rect(x.max(least.0), y.max(least.1), w, h);
        let free = |r: &Rect| !done.iter().any(|o| r.x < o.right() + near && o.x < r.right() + near && r.y < o.bottom() + near && o.y < r.bottom() + near);
        if !free(&r) {
            let mut tries: Vec<(f64, Rect)> = done.iter().flat_map(|o| [(r.x, o.bottom() + gap), (r.x, o.y - h - gap), (o.right() + gap, r.y), (o.x - w - gap, r.y)])
                .filter(|t| t.0 >= least.0 && t.1 >= least.1)
                .map(|(x, y)| ((x - r.x).abs() * 2.0 + (y - r.y).max((r.y - y) * 1.5), rect(x, y, w, h))).collect();
            tries.sort_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, better)) = tries.into_iter().find(|t| free(&t.1)) { r = better; }
        }
        done.push(r);
        out[n] = r;
    }
    out
}

// things in columns, and how big that is
struct Columns { columns: Vec<Vec<usize>>, w: f64, h: f64, hole: f64 }

const FILE_SHAPE: f64 = 1.35;
const TYPE_SHAPE: f64 = 1.3;
const FOLDER_SHAPE: f64 = 1.45;
const ODD: f64 = 1.3; // a file can be so much worse than its best shape, if that fills its folder
const SLACK: f64 = 0.1; // of the code: so much higher its box can be, if that makes it line up with the one next to it
const WORTH: f64 = 1.12; // so much better has another way to be, before things go to another column
const SIDE: f64 = 0.2; // of a column: let go of a file there, and it gets its own
const HEIGHTS: i32 = 26; // so many are tried for each type and each file

// One way to arrange what's in a box, and how big it is then. For each shelf its columns, and in there which thing, in which of its own ways
#[derive(Clone)]
struct Way { w: f64, h: f64, hole: f64, head: f64, shelves: Vec<Vec<Vec<(usize, usize)>>> }
impl Way { fn price(&self, shape: f64) -> f64 { cost(self.w, self.h, self.hole, shape, 0.6) } }

// A box that isn't arranged yet. `free`: every good way, from narrow to wide. `kept`: only those where everything stays in the column
// it was in the last time
struct Thing { id: Id, key: String, shelves: Vec<Shelf>, free: Vec<Way>, kept: Vec<Way> }
impl Thing { fn ways(&self, kept: bool) -> &[Way] { if kept { &self.kept } else { &self.free } } }

// a shelf that's arranged: its columns, with which thing in which of its ways
struct Shape { w: f64, h: f64, hole: f64, columns: Vec<Vec<(usize, usize)>> }

// what goes from one side to the other: the functions of a type, all types of a file
struct Shelf { things: Vec<Thing>, pad: f64, top: f64, gap: f64 } // `top`: how far it is from what's above it

// How much room it takes, and how odd its shape is. `hole`: how much of it is below a column that's shorter than the others. You see that
// right away, so it counts for more
const HOLE: f64 = 1.0;
fn cost(w: f64, h: f64, hole: f64, shape: f64, care: f64) -> f64 { (w * h + hole * HOLE) * (1.0 + care * (w / h / shape).ln().abs()) }

// from narrow to wide, and only when that makes it lower
fn better(mut ways: Vec<Way>) -> Vec<Way> {
    ways.sort_by(|a, b| a.w.total_cmp(&b.w).then(a.h.total_cmp(&b.h)));
    let mut low = f64::MAX;
    ways.retain(|w| { let better = w.h < low - 0.5; if better { low = w.h; } better });
    ways
}

fn best(ways: &[Way], shape: f64) -> Option<&Way> { ways.iter().min_by(|a, b| a.price(shape).total_cmp(&b.price(shape))) }
// How a file is arranged. Been here before? Then everything stays where it was (true), unless that got really ugly
fn choose(free: &[Way], kept: &[Way]) -> Option<(bool, Way)> {
    let (free, kept) = (best(free, FILE_SHAPE)?, best(kept, FILE_SHAPE)?);
    Some(if kept.price(FILE_SHAPE) < free.price(FILE_SHAPE) * WORTH { (true, kept.clone()) } else { (false, free.clone()) })
}

// The things of one shelf, and how high they are at each width. So it's quick to find how to fill a width with them
struct Set<'a> { ways: Vec<&'a [Way]>, known: Option<Vec<Vec<usize>>>, pad: f64, top: f64, gap: f64, widths: Vec<f64>, sums: Vec<Vec<f64>> }
const NEVER: f64 = 1e12; // doesn't fit

impl<'a> Set<'a> {
    fn new(shelf: &'a Shelf, kept: bool, known: Option<Vec<Vec<usize>>>) -> Self {
        let mut ways: Vec<&[Way]> = shelf.things.iter().map(|t| t.ways(kept)).collect();
        // too many to try everything: each only in its best way
        if ways.len() > MANY { for w in &mut ways { if let Some(best) = (0..w.len()).min_by(|&a, &b| w[a].price(TYPE_SHAPE).total_cmp(&w[b].price(TYPE_SHAPE))) { *w = &w[..=best]; } } }
        let mut widths: Vec<f64> = ways.iter().flat_map(|w| w.iter().map(|w| w.w)).collect();
        widths.sort_by(f64::total_cmp);
        widths.dedup_by(|a, b| (*a - *b).abs() < 1.0); // it keeps the first, and `at` forgives that much
        let sums = widths.iter().map(|&wide| {
            let mut sum = 0.0;
            std::iter::once(0.0).chain(ways.iter().map(|w| { sum += Self::at(w, wide).map_or(NEVER, |n| w[n].h) + shelf.gap; sum })).collect()
        }).collect();
        Self { ways, known, pad: shelf.pad, top: shelf.top, gap: shelf.gap, widths, sums }
    }
    // the lowest way that's this narrow
    fn at(ways: &[Way], wide: f64) -> Option<usize> { ways.iter().rposition(|w| w.w <= wide + 1.0) }
    // how narrow a column with all of these can be, if it may be this high
    fn column(&self, from: usize, to: usize, high: f64) -> Option<f64> { self.widths.get(self.widths.partition_point(|w| self.high(from, to, *w) > high)).copied() }
    fn high(&self, from: usize, to: usize, wide: f64) -> f64 { let sum = &self.sums[self.widths.partition_point(|w| *w < wide - 1e-9).min(self.sums.len() - 1)]; sum[to] - sum[from] - self.gap }

    // the narrowest way to put them in columns this high
    fn split(&self, high: f64) -> Option<(f64, Vec<(Vec<usize>, f64)>)> {
        if let Some(known) = &self.known {
            let columns: Vec<(Vec<usize>, f64)> = known.iter().map(|list| {
                let all = |wide: f64| list.iter().map(|&n| Self::at(self.ways[n], wide).map_or(NEVER, |w| self.ways[n][w].h) + self.gap).sum::<f64>() - self.gap;
                Some((list.clone(), *self.widths.get(self.widths.partition_point(|&w| all(w) > high))?))
            }).collect::<Option<_>>()?;
            return Some((columns.iter().map(|c| c.1 + self.gap).sum::<f64>() - self.gap, columns))
        }
        let many = self.ways.len();
        let mut best: Vec<(f64, usize, f64)> = vec![(NEVER, 0, 0.0); many + 1]; // up to there: how wide, where its last column begins, and how wide that is
        best[0].0 = -self.gap;
        for to in 1..=many {
            for from in (0..to).rev() {
                let Some(wide) = self.column(from, to, high) else { break }; // even more of them won't fit either
                let all = best[from].0 + self.gap + wide;
                if all < best[to].0 { best[to] = (all, from, wide); }
            }
        }
        if best[many].0 >= NEVER { return None }
        let (mut columns, mut to) = (Vec::new(), many);
        while to > 0 { let (_, from, wide) = best[to]; columns.push(((from..to).collect(), wide)); to = from; }
        columns.reverse();
        Some((best[many].0, columns))
    }

    // the good ways to put them next to each other, from narrow to wide, with what's around it
    fn shapes(&self) -> Vec<Shape> {
        let first = |pick: fn(f64, f64) -> f64, from: f64| self.ways.iter().filter_map(|w| w.last()).map(|w| w.h).fold(from, pick);
        let (low, high) = (first(f64::max, 1.0), self.ways.iter().filter_map(|w| w.first()).map(|w| w.h + self.gap).sum::<f64>() + 1.0);
        let mut out: Vec<Shape> = (0..=HEIGHTS).filter_map(|i| {
            let (_, columns) = self.split(low * (high / low).max(1.0).powf(f64::from(i) / f64::from(HEIGHTS)) + 0.1)?;
            let columns: Vec<Vec<(usize, usize)>> = columns.iter().map(|(list, wide)| list.iter().filter_map(|&n| Some((n, Self::at(self.ways[n], *wide)?))).collect()).collect();
            let tall = |c: &Vec<(usize, usize)>| c.iter().map(|&(n, w)| self.ways[n][w].h + self.gap).sum::<f64>() - self.gap;
            let wide = |c: &Vec<(usize, usize)>| c.iter().map(|&(n, w)| self.ways[n][w].w).fold(0.0, f64::max);
            let high = columns.iter().map(tall).fold(0.0, f64::max);
            let hole = columns.iter().map(|c| wide(c) * (high - tall(c)) + c.iter().map(|&(n, w)| self.ways[n][w].hole).sum::<f64>()).sum();
            Some(Shape { w: columns.iter().map(|c| wide(c) + self.gap).sum::<f64>() - self.gap + self.pad * 2.0, h: high + self.top + self.pad, hole, columns })
        }).collect();
        out.sort_by(|a, b| a.w.total_cmp(&b.w).then(a.h.total_cmp(&b.h)));
        let mut low = f64::MAX;
        out.retain(|s| { let better = s.h < low - 0.5; if better { low = s.h; } better });
        out
    }
}

// Consts that are only there for one type of their file: they're a part of it. A test can use them too, that doesn't count
fn const_homes(map: &Map) -> HashMap<usize, &str> {
    let free = |t: &Tile| t.owner.is_none() && matches!(t.kind, Kind::Const | Kind::Static);
    let mut users: IndexMap<usize, Vec<usize>> = map.tiles.iter().enumerate().filter(|(_, t)| free(t)).map(|(id, _)| (id, Vec::new())).collect();
    for (id, tile) in map.tiles.iter().enumerate() {
        for link in &tile.links { if link.to != id && (!tile.test || map.tiles[link.to].test) && let Some(list) = users.get_mut(&link.to) { list.push(id); } }
    }
    let mut homes: HashMap<usize, &str> = HashMap::new();
    // a const can be there for another const, and that one for a type
    loop {
        let before = homes.len();
        for (&id, list) in &users {
            if homes.contains_key(&id) { continue }
            let mut owners = list.iter().map(|&u| if map.tiles[u].file != map.tiles[id].file { None } else { map.tiles[u].owner.as_deref().or(homes.get(&u).copied()) });
            if let Some(Some(first)) = owners.next() && owners.all(|o| o == Some(first)) { homes.insert(id, first); }
        }
        if homes.len() == before { return homes }
    }
}

pub fn letters(text: &str) -> usize { text.chars().count() }

fn tile_size(tile: &Tile, fit: Option<&Fit>, char_width: f64) -> (f64, f64) {
    let (rows, longest) = fit.map_or_else(|| (tile.code.len(), tile.code.iter().map(|l| letters(l)).max().unwrap_or(0)), |f| (f.rows, f.wide));
    let longest = longest as f64;
    ((longest * char_width + PAD * 2.0).max(110.0) + if tile.members.is_empty() { 0.0 } else { COUNT }, rows as f64 * LINE + TOP * 2.0)
}

// a member gets the whole row, unless it shares its line with others: struct Id(u32), Pan { by: f32 }
fn member_boxes(up: &Box, parent: Id, tile: &Tile, fit: Option<&Fit>, char_width: f64) -> Vec<Box> {
    let own = tile.own_line();
    let row_of = |line: usize| fit.and_then(|f| f.lines.get(line)).map_or(line, |now| now.0) as f64;
    let still = |line: usize| fit.and_then(|f| f.lines.get(line)).map_or(Still::Same, |now| now.1);
    tile.members.iter().enumerate().map(|(number, m)| {
        let shares = m.inside.is_some() || m.from.0 == own || tile.members.iter().enumerate().any(|(o, other)| o != number && other.inside.is_none() && other.from.0 <= m.to.0 && other.to.0 >= m.from.0);
        let (row, one) = (!shares, m.from.0 == m.to.0);
        // you took it away, or it's somewhere in a line you're changing: nothing to see here, until you save
        let gone = if row { (m.from.0..=m.to.0).all(|line| still(line) == Still::Gone) } else { still(m.from.0) != Still::Same };
        Box {
            what: What::Member, name: m.name.clone(), tile: up.tile, number, row, parent: Some(parent), k: up.k,
            x: up.x + if row || !one { 0.0 } else { (PAD + m.from.1 as f64 * char_width - 3.0) * up.k },
            w: if gone { 0.0 } else if row || !one { up.w } else { (m.to.1.saturating_sub(m.from.1) as f64 * char_width + 6.0) * up.k },
            y: up.y + (TOP + row_of(m.from.0) * LINE) * up.k,
            h: if gone { 0.0 } else { (row_of(m.to.0) - row_of(m.from.0) + 1.0).max(1.0) * LINE * up.k },
            ..Default::default()
        }
    }).collect()
}

// how often each folder uses another
fn folder_arrows(map: &Map, tests: bool) -> Vec<FolderArrow> {
    let mut count: IndexMap<(&str, &str), usize> = IndexMap::new();
    let folder = |tile: &Tile| map.files[tile.file].folder.as_str();
    for a in &map.tiles {
        for b in a.links.iter().map(|l| &map.tiles[l.to]) {
            if (!tests && (a.test || b.test)) || folder(a) == folder(b) { continue }
            *count.entry((folder(a), folder(b))).or_default() += 1;
        }
    }
    count.into_iter().map(|((from, to), times)| FolderArrow { from: from.into(), to: to.into(), times }).collect()
}

// a uses b, b uses c, c uses a: nobody is on top. The arrows used most decide who goes above who. One that would close
// the circle doesn't count, and neither does one that only makes a taller tower of folders that all use each other
fn untangled(arrows: &[&FolderArrow], names: &[String]) -> Vec<(usize, usize)> {
    let at: HashMap<&str, usize> = names.iter().enumerate().map(|(i, n)| (n.as_str(), i)).collect();
    let known: Vec<(usize, usize, usize)> = arrows.iter().filter_map(|a| Some((*at.get(a.from.as_str())?, *at.get(a.to.as_str())?, a.times))).collect();
    let mut next = vec![Vec::new(); names.len()];
    for &(from, to, _) in &known { next[from].push(to); }
    let all: Vec<HashSet<usize>> = (0..names.len()).map(|n| reach(n, &next)).collect();
    let circle = |a: &(usize, usize, usize)| all[a.1].contains(&a.0);

    let (mut next, mut before) = (vec![Vec::new(); names.len()], vec![Vec::new(); names.len()]);
    let mut kept = Vec::new();
    let mut add = |(from, to): (usize, usize), next: &mut Vec<Vec<usize>>, before: &mut Vec<Vec<usize>>| { next[from].push(to); before[to].push(from); kept.push((from, to)); };
    for a in known.iter().filter(|a| !circle(a)) { add((a.0, a.1), &mut next, &mut before); }
    let mut seen = HashMap::new();
    let deepest = (0..names.len()).map(|n| deep(n, &next, &mut seen)).max().unwrap_or(0);
    let most = (((names.len() as f64 * 1.5).sqrt().ceil() as usize).saturating_sub(1)).max(deepest);
    let mut rest: Vec<_> = known.iter().filter(|a| circle(a)).collect();
    rest.sort_by_key(|a| std::cmp::Reverse(a.2));
    for &&(from, to, _) in &rest {
        if reach(to, &next).contains(&from) || deep(from, &before, &mut HashMap::new()) + 1 + deep(to, &next, &mut HashMap::new()) > most { continue }
        add((from, to), &mut next, &mut before);
    }
    kept
}

fn reach(from: usize, next: &[Vec<usize>]) -> HashSet<usize> {
    let mut seen: IndexSet<usize> = IndexSet::from([from]);
    let mut at = 0;
    while let Some(&here) = seen.get_index(at) { at += 1; seen.extend(next[here].iter().copied()); }
    seen.into_iter().collect()
}

// how many are below it, or above it. There are no circles in these ways
fn deep(from: usize, ways: &[Vec<usize>], seen: &mut HashMap<usize, usize>) -> usize {
    if let Some(&known) = seen.get(&from) { return known }
    let most = ways[from].iter().map(|&n| 1 + deep(n, ways, seen)).max().unwrap_or(0);
    seen.insert(from, most);
    most
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apart(all: &[Rect]) -> bool { all.iter().enumerate().all(|(i, a)| all[i + 1..].iter().all(|b| { let both = a.both(b); both.w <= 0.0 || both.h <= 0.0 })) }

    #[test]
    fn the_others_make_room() {
        let column = |n: usize| (Some((10.0, 40.0 + n as f64 * 60.0)), 100.0, 50.0);
        // the last one is put on top of the second one
        let all = [column(0), column(1), column(2), (Some((12.0, 95.0)), 100.0, 50.0)];
        let out = settle(&all, Some(3), 10.0, (10.0, 40.0));
        assert_eq!((out[3].x, out[3].y), (12.0, 95.0));
        assert_eq!((out[0].x, out[0].y), (10.0, 40.0));
        assert!(out[1].y > out[3].y && out[2].y > out[1].y, "{out:?}");
        assert!(apart(&out) && out.iter().all(|r| r.x >= 10.0 && r.y >= 40.0));
    }

    #[test]
    fn nothing_moves_without_a_reason() {
        let all: Vec<_> = (0..40).map(|n| (Some((10.0 + (n % 5) as f64 * 110.0, 40.0 + (n / 5) as f64 * 60.0)), 100.0, 50.0)).collect();
        let out = settle(&all, None, 10.0, (10.0, 40.0));
        assert!(out.iter().zip(&all).all(|(r, a)| Some((r.x, r.y)) == a.0));
        // new ones find a place, also when there's no old one at all
        let new = vec![(None, 100.0, 50.0); 30];
        assert!(apart(&settle(&new, None, 10.0, (10.0, 40.0))) && apart(&settle(&new, None, 10.0, (f64::MIN, f64::MIN))));
        // everything on one spot
        let heap = vec![(Some((0.0, 0.0)), 100.0, 50.0); 60];
        assert!(apart(&settle(&heap, Some(7), 10.0, (10.0, 40.0))));
    }

    #[test]
    fn a_strange_file_does_no_harm() {
        let mut memory: Memory = serde_json::from_str(r#"{"own":{"a":{"header":-4,"spots":{"x":{"x":1e300,"k":1},"y":{"x":5,"y":6,"w":7,"h":8,"k":1},"z":{"k":0}}}}}"#).unwrap();
        memory.check();
        assert_eq!(memory.own["a"].spots.keys().collect::<Vec<_>>(), ["y"]);
        assert_eq!(memory.own["a"].header, 0.0);
    }

    // a file with a cart, an order, and some things of their own. LIMIT is only for the cart, RATE is for both
    fn shop() -> Map {
        use crate::map::data::{tests::tile, By, File, Link};
        let mut map = Map::default();
        map.folders.insert("shop".into(), String::new());
        map.files.push(File { path: "src/shop.rs".into(), folder: "shop".into(), name: "shop.rs".into(), note: String::new(), late: None });
        let body = |lines: usize| format!("fn a() {{\n{}}}", "    let one_more_thing = 1;\n".repeat(lines));
        let mut add = |kind, name: &str, owner: Option<&str>, block: Option<&str>, lines| { let mut one = tile(&body(lines), block); (one.kind, one.name, one.owner) = (kind, name.into(), owner.map(String::from)); map.tiles.push(one); };
        add(Kind::Fn, "main", None, None, 12);
        add(Kind::Struct, "Cart", Some("Cart"), None, 6);
        for (n, name) in ["add", "sum", "clear"].into_iter().enumerate() { add(Kind::Fn, name, Some("Cart"), Some("impl Cart"), 4 + n * 9); }
        add(Kind::Const, "LIMIT", None, None, 0);
        add(Kind::Struct, "Order", Some("Order"), None, 3);
        add(Kind::Fn, "send", Some("Order"), Some("impl Order"), 15);
        add(Kind::Const, "RATE", None, None, 0);
        add(Kind::Struct, "Empty", Some("Empty"), None, 1);
        for (from, to) in [(2, 5), (3, 8), (7, 8)] { map.tiles[from].links.push(Link { line: 0, start: 0, end: 1, to, target: 0, member: None, how: None, call: false, by: By::Call, when: None, later: None, waits: false, fails: false, done: (0, 0) }); }
        map.checked()
    }
    fn named(plan: &Plan, up: Id) -> Vec<(What, Option<Section>, &str)> { plan.boxes[up].children.iter().map(|&c| { let b = &plan.boxes[c]; (b.what, b.section, b.name.as_str()) }).collect() }

    #[test]
    fn a_file_is_divided_in_sections() {
        let map = shop();
        let plan = Plan::new(&map, 8.0, false, &mut Memory::default(), HashMap::new());
        let file = plan.find("src/shop.rs").unwrap();
        // consts on top, then the types, then what belongs to nobody. A type with nothing but itself needs no box around it
        assert_eq!(named(&plan, file), [(What::Block, Some(Section::Consts), "consts"), (What::Type, None, "Cart"), (What::Type, None, "Order"), (What::Tile, None, "Empty"), (What::Block, Some(Section::Functions), "functions")]);
        let cart = plan.boxes[file].children[1];
        assert_eq!(plan.boxes[cart].children.iter().map(|&c| plan.boxes[c].section).collect::<Vec<_>>(), [Some(Section::Consts), Some(Section::Members), Some(Section::Functions)]);
        // the const only the cart uses is in there, the one they share isn't
        let up = |tile: usize| { let block = plan.boxes[plan.tiles[tile].unwrap()].parent.unwrap(); plan.boxes[block].parent.unwrap() };
        assert_eq!((up(5), up(8)), (cart, file));
        // the parts of a type are against each other: together they're all of it, below its name
        for &id in &plan.boxes[file].children {
            let b = &plan.boxes[id];
            if b.what != What::Type { continue }
            let inside: f64 = b.children.iter().map(|&c| plan.boxes[c].w * plan.boxes[c].h).sum();
            let room = b.w * (b.h - b.header * b.k);
            assert!((inside - room).abs() < room * 0.01, "{}: {inside} of {room}", b.name);
        }
    }

    #[test]
    fn it_looks_the_same_the_next_time() {
        let (map, mut memory) = (shop(), Memory::default());
        let places = |plan: &Plan| plan.in_order().into_iter().map(|id| { let b = &plan.boxes[id]; (plan.key(id).to_string(), [b.x, b.y, b.w, b.h].map(|v| (v * 100.0).round())) }).collect::<Vec<_>>();
        let first = places(&Plan::new(&map, 8.0, false, &mut memory, HashMap::new()));
        assert_eq!(first, places(&Plan::new(&map, 8.0, false, &mut memory, HashMap::new())));
    }

    fn area(plan: &Plan, id: Id) -> Rect { let b = &plan.boxes[id]; rect(b.x, b.y, b.w, b.h) }
    // Every colored part: its columns are as wide as it is, with no holes between two pieces of code. And each piece is as high as its code
    fn full(plan: &Plan) {
        for (id, b) in plan.boxes.iter().enumerate().filter(|(_, b)| b.what == What::Block) {
            let (all, k) = (area(plan, id), b.k);
            for column in b.shelves.iter().flatten() {
                assert!(column.windows(2).all(|two| (area(plan, two[1]).y - area(plan, two[0]).bottom() - 10.0 * k).abs() < 0.1), "{}: {all:?}", b.name);
                for one in column.iter().map(|&c| &plan.boxes[c]) { assert!(one.h >= one.code * k - 0.1 && one.h <= (one.code + (one.code * SLACK).max(LINE / 2.0)) * k + 0.1, "{}: {} for {}", one.name, one.h, one.code * k); }
                assert!(area(plan, *column.last().unwrap()).bottom() <= all.bottom() - 10.0 * k + 0.1, "{}: {all:?}", b.name);
            }
            let right = b.children.iter().map(|&c| area(plan, c).right()).fold(0.0, f64::max);
            assert!((all.right() - right - 10.0 * k).abs() < 0.1, "{}: {all:?} {right}", b.name);
        }
    }

    // while you write, what you're in gets bigger and smaller along with it: its part, its type, its file and its folder
    #[test]
    fn everything_around_it_fits_again() {
        let (map, mut memory) = (shop(), Memory::default());
        Plan::new(&map, 8.0, false, &mut memory, HashMap::new());
        memory.steady = true;
        let mut plan = |rows: usize| Plan::new(&map, 8.0, false, &mut memory, if rows == 0 { HashMap::new() } else { HashMap::from([(4, Fit { rows, wide: 30, lines: (0..map.tiles[4].code.len()).map(|n| (n, Still::Same)).collect() })]) });
        let high = |plan: &Plan| plan.up(plan.tiles[4].unwrap()).map(|id| plan.boxes[id].h / plan.boxes[id].k).collect::<Vec<_>>();
        let (before, bigger, smaller, after) = (plan(0), plan(70), plan(3), plan(0));
        let (was, big, small) = (high(&before), high(&bigger), high(&smaller));
        assert!(was.len() == 5 && was.iter().zip(&big).all(|(a, b)| b > a), "{was:?} {big:?}");
        assert!(was.iter().zip(&small).all(|(a, b)| b <= a) && small[0] < was[0], "{was:?} {small:?}");
        for plan in [&before, &bigger, &smaller] { full(plan); }
        // and it's all exactly where it was
        for id in before.in_order() { assert_eq!(area(&before, id), area(&after, after.find(before.key(id)).unwrap()), "{}", before.key(id)); }
        // nothing went to another column
        let columns = |plan: &Plan| { let block = plan.boxes[plan.tiles[4].unwrap()].parent.unwrap(); plan.boxes[block].shelves.iter().flatten().map(Vec::len).collect::<Vec<_>>() };
        assert_eq!(columns(&before), columns(&bigger));
    }

    #[test]
    fn a_folder_makes_room_and_the_others_come_back() {
        let mut map = shop();
        for n in 0..5 {
            map.folders.insert(format!("more{n}"), String::new());
            map.files.push(crate::map::data::File { path: format!("src/more{n}/a.rs"), folder: format!("more{n}"), name: "a.rs".into(), note: String::new(), late: None });
            let mut one = map.tiles[0].clone();
            (one.file, one.name) = (n + 1, format!("f{n}"));
            map.tiles.push(one);
        }
        let (map, mut memory) = (map.checked(), Memory::default());
        Plan::new(&map, 8.0, false, &mut memory, HashMap::new());
        memory.steady = true;
        let mut plan = |rows: usize| Plan::new(&map, 8.0, false, &mut memory, if rows == 0 { HashMap::new() } else { HashMap::from([(0, Fit { rows, wide: 30, lines: (0..map.tiles[0].code.len()).map(|n| (n, Still::Same)).collect() })]) });
        let (before, bigger, after) = (plan(0), plan(300), plan(0));
        let folders = |plan: &Plan| plan.folders.iter().map(|&f| area(plan, f)).collect::<Vec<_>>();
        assert!(apart(&folders(&bigger)) && folders(&before) != folders(&bigger));
        for (a, b) in folders(&before).iter().zip(folders(&after)) { assert!((a.x - b.x).abs() < 0.1 && (a.y - b.y).abs() < 0.1 && (a.h - b.h).abs() < 0.1, "{a:?} {b:?}"); }
    }

    #[test]
    fn moving_a_function_changes_the_order_and_leaves_no_hole() {
        let (map, mut memory) = (shop(), Memory::default());
        let plan = Plan::new(&map, 8.0, false, &mut memory, HashMap::new());
        full(&plan);
        // `clear` goes up, above the first one of its column
        let tiles = |plan: &Plan| { let block = plan.boxes[plan.tiles[2].unwrap()].parent.unwrap(); plan.boxes[block].shelves.iter().flatten().flatten().map(|&c| plan.boxes[c].name.clone()).collect::<Vec<_>>() };
        assert_eq!(tiles(&plan), ["add", "sum", "clear"]);
        let (first, last) = (plan.tiles[2].unwrap(), plan.tiles[4].unwrap());
        let to = (plan.boxes[first].x, plan.boxes[first].y - 5.0);
        assert!(plan.slot(last, to).is_some_and(|s| s.next == first && s.to == To::Above));
        plan.put(last, to, &mut memory);
        let plan = Plan::new(&map, 8.0, false, &mut memory, HashMap::new());
        assert_eq!(tiles(&plan), ["clear", "add", "sum"]);
        full(&plan);
        let block = plan.boxes[plan.tiles[2].unwrap()].parent.unwrap();
        assert!(plan.boxes[block].own && apart(&plan.boxes[block].children.iter().map(|&c| area(&plan, c)).collect::<Vec<_>>()));
        // only a little: it was only a shaky hand
        assert!(plan.slot(last, (plan.boxes[last].x + 9.0, plan.boxes[last].y + 6.0)).is_none());
        // the folder and the map don't get stuck because of that, and it all goes back
        assert_eq!(memory.own.keys().collect::<Vec<_>>(), ["src/shop.rs/Cart/impl Cart"]);
        plan.let_go(plan.find("src/shop.rs").unwrap(), &mut memory);
        assert_eq!(tiles(&Plan::new(&map, 8.0, false, &mut memory, HashMap::new())), ["add", "sum", "clear"]);
    }

    #[test]
    fn an_old_place_is_only_an_order_now() {
        // a function got shorter after somebody moved one a little: there was a hole below it, and the others stuck out on the right
        let mut memory: Memory = serde_json::from_str(r#"{"own":{"src/shop.rs/Cart/impl Cart":{"header":28.0,"spots":{
            "tile  sum":{"x":37.2,"y":28.0,"w":835.0,"h":34.8,"k":1.0},"tile  clear":{"x":10.0,"y":547.2,"w":835.0,"h":304.8,"k":1.0},"tile  add":{"x":10.0,"y":340.4,"w":835.0,"h":196.8,"k":1.0}}}}}"#).unwrap();
        let map = shop();
        let plan = Plan::new(&map, 8.0, false, &mut memory, HashMap::new());
        full(&plan);
        let block = plan.boxes[plan.tiles[2].unwrap()].parent.unwrap();
        assert_eq!(plan.boxes[block].shelves.iter().flatten().flatten().map(|&c| plan.boxes[c].name.as_str()).collect::<Vec<_>>(), ["sum", "add", "clear"]);
    }

    #[test]
    fn what_is_below_goes_along() {
        let spot = |x: f64, y: f64, h: f64| Some(Spot { x, y, w: 100.0, h, k: 1.0 });
        let known = [spot(0.0, 0.0, 50.0), spot(0.0, 80.0, 50.0), spot(200.0, 90.0, 50.0), None, spot(10.0, 140.0, 20.0)];
        // the first one is 30 lower now, and the second one 10 higher. The one next to them doesn't care
        assert_eq!(follow(&known, &[20.0, 60.0, 50.0, 9.0, 20.0]), [0.0, 50.0, 90.0, 0.0, 120.0]);
    }
}
