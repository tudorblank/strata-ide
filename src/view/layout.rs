use std::collections::{HashMap, HashSet};

use indexmap::{IndexMap, IndexSet};
use serde::{Deserialize, Serialize};

use crate::draw::paint::{Rect, rect};
use crate::map::data::{Kind, Map, Tile};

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
    pub parent: Option<Id>,
    pub children: Vec<Id>,
    pub members: Vec<Id>, // of a tile
    pub tile: usize, // for a tile and a member
    pub number: usize, // which member
    pub file: usize,
    pub section: Option<Section>,
    pub starts: (bool, bool), // of a block: what's on its left is another section, and what's above it
    pub row: bool, // a member with a line of its own
    pub fresh: bool,
    pub off: bool, // all of it is switched off here
    pub opens: Option<f64>, // from this zoom on you see what's inside
    pub own: bool, // you moved something in here, so what's in it stays where you put it
    home: String, // what the memory calls it
    legible: f64, // from this zoom on you can read its name
    shelves: Vec<Vec<Vec<Id>>>, // what's in it, from top to bottom: columns next to each other, and each is a list
    shift: (f64, f64),
}

pub struct FolderArrow { pub from: String, pub to: String, pub times: usize }

#[derive(Default)]
pub struct Plan {
    pub boxes: Vec<Box>,
    pub folders: Vec<Id>,
    pub arrows: Vec<FolderArrow>,
    pub inside: Vec<(Id, Id, usize)>, // files of one folder that use each other
    pub w: f64, pub h: f64,
    pub tiles: Vec<Option<Id>>, // tile -> its box. A hidden test has none
    keys: Vec<String>,
    named: HashMap<String, Id>,
}

// which column everything was in the last time. You remember where things are, so they stay
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Memory {
    #[serde(default)] columns: HashMap<String, HashMap<String, usize>>,
    #[serde(default)] levels: HashMap<String, usize>,
    #[serde(default)] pub own: HashMap<String, Own>, // where you put things yourself: a box, and what's in it. "": the whole map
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
pub fn gap(what: What) -> f64 { match what { What::Folder => 130.0, What::File => 18.0, What::Type => 0.0, _ => 10.0 } }
const LABEL: f64 = 28.0; // the name of a block, on top of it
const MANY: usize = 60; // things next to and below each other. With more, it doesn't try every way anymore

impl Plan {
    pub fn new(map: &Map, char_width: f64, tests: bool, memory: &mut Memory) -> Self {
        let mut it = Self { tiles: vec![None; map.tiles.len()], ..Default::default() };
        let mut files: Vec<Vec<usize>> = vec![Vec::new(); map.files.len()];
        for (id, tile) in map.tiles.iter().enumerate() { if !tile.test || tests { files[tile.file].push(id); } }

        let homes = const_homes(map);
        let mut folders: IndexMap<&str, Id> = IndexMap::new();
        for (number, tiles) in files.iter().enumerate().filter(|(_, tiles)| !tiles.is_empty()) {
            let file = &map.files[number];
            let id = it.add(Box { what: What::File, name: file.name.clone(), note: file.note.clone(), file: number, ..Default::default() });
            it.fill_file(id, map, tiles, &homes, char_width, memory, &file.path);
            let folder = match folders.get(file.folder.as_str()) {
                Some(&folder) => folder,
                None => {
                    let note = map.folders.get(&file.folder).cloned().unwrap_or_default();
                    let folder = it.add(Box { what: What::Folder, name: file.folder.clone(), note, ..Default::default() });
                    folders.insert(&file.folder, folder);
                    folder
                }
            };
            it.boxes[folder].children.push(id);
        }
        it.folders = folders.values().copied().collect();
        for id in it.folders.clone() { let key = format!("{}/", it.boxes[id].name); it.pack(id, 1.45, memory, key); }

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
    fn fill_file(&mut self, id: Id, map: &Map, tiles: &[usize], homes: &HashMap<usize, &str>, char_width: f64, memory: &mut Memory, path: &str) {
        type Blocks = IndexMap<(Section, String), Vec<Id>>;
        let (mut consts, mut middle, mut functions) = (Vec::new(), Vec::new(), Vec::new());
        let mut types: IndexMap<&str, Blocks> = IndexMap::new();
        let mut order: Vec<Result<Id, &str>> = Vec::new(); // the types as they're written. One that has nothing is only its tile
        for &number in tiles {
            let tile = &map.tiles[number];
            let (w, h) = tile_size(tile, char_width);
            let own = self.add(Box { what: What::Tile, name: tile.name.clone(), tile: number, w, h, ..Default::default() });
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
                        match shelves.last_mut() { Some(now) if last == Some(section) => now.things.push(block), _ => shelves.push(Shelf { things: vec![block], pad: 0.0, gap: 0.0 }) }
                        last = Some(section);
                    }
                    // The members of a type are on top. Hundreds of lines of them, and few functions? Then it's a thin tower, and they go next to each other
                    let good = |t: &Thing| t.free.iter().map(|w| (w.price(TYPE_SHAPE), w.w / w.h)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((0.0, 1.0));
                    let tower = self.thing(of, shelves, key.clone(), memory);
                    let (low, shape) = good(&tower);
                    if tower.shelves.len() < 2 || shape > 0.35 { tower } else {
                        let other = self.thing(of, vec![Shelf { things: tower.shelves.into_iter().flat_map(|s| s.things).collect(), pad: 0.0, gap: 0.0 }], key.clone(), memory);
                        if good(&other).0 < low * 0.85 { other } else {
                            let mut shelves: Vec<Shelf> = Vec::new();
                            for thing in other.shelves.into_iter().flat_map(|s| s.things) {
                                let section = self.boxes[thing.id].section;
                                match shelves.last_mut() { Some(s) if s.things.last().is_some_and(|t| self.boxes[t.id].section == section) => s.things.push(thing), _ => shelves.push(Shelf { things: vec![thing], pad: 0.0, gap: 0.0 }) }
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
        if !consts.is_empty() { shelves.push(Shelf { things: vec![self.block(Section::Consts, "consts".into(), consts, up.clone(), char_width, memory)], pad: 0.0, gap: 0.0 }); }
        if !middle.is_empty() { shelves.push(Shelf { things: middle, pad: pad(What::File), gap: gap(What::File) }); }
        if !functions.is_empty() { shelves.push(Shelf { things: vec![self.block(Section::Functions, "functions".into(), functions, up, char_width, memory)], pad: 0.0, gap: 0.0 }); }
        let best = |ways: &[Way], shape: f64| ways.iter().min_by(|a, b| a.price(shape).total_cmp(&b.price(shape))).cloned();
        if !memory.own.contains_key(path) {
            let file = self.thing(id, shelves, path.into(), memory);
            let (Some(free), Some(kept)) = (best(&file.free, FILE_SHAPE), best(&file.kept, FILE_SHAPE)) else { return };
            // Been here before? Then everything stays where it was, unless that got really ugly
            let (from, way) = if kept.price(FILE_SHAPE) < free.price(FILE_SHAPE) * 1.35 { (true, kept) } else { (false, free) };
            return self.arrange(&file, &way, from, memory)
        }
        // you moved something in this file: then you put its parts where you want them, like everything else in it
        let mut list = Vec::new();
        for thing in shelves.into_iter().flat_map(|s| s.things) {
            if let Some(way) = best(&thing.kept, TYPE_SHAPE) { self.arrange(&thing, &way, true, memory); }
            self.boxes[thing.id].starts = (true, true);
            list.push(thing.id);
        }
        let names = self.numbered(&list);
        self.boxes[id].children.clone_from(&list);
        self.keep_own(id, &list, &names, memory, path, 0.0, 0.0);
    }

    // something that has only one size
    fn leaf(&self, id: Id) -> Thing {
        let one = &self.boxes[id];
        let way = vec![Way { w: one.w, h: one.h, head: one.header, shelves: Vec::new() }];
        Thing { id, key: String::new(), shelves: Vec::new(), free: way.clone(), kept: way }
    }

    // a colored part of a type or a file, with these pieces of code in it
    fn block(&mut self, section: Section, name: String, list: Vec<Id>, up: String, char_width: f64, memory: &mut Memory) -> Thing {
        let least = if name == section.word() { letters(&name) + 1 } else { section.word().len() + letters(&name) + 3 } as f64 * char_width;
        let key = format!("{up}{name}");
        let id = self.add(Box { what: What::Block, section: Some(section), name, children: list.clone(), header: LABEL, ..Default::default() });
        if memory.own.contains_key(&key) {
            let names = self.numbered(&list);
            self.keep_own(id, &list, &names, memory, &key, LABEL, least);
            return self.leaf(id);
        }
        let (pad, gap) = (pad(What::Block), gap(What::Block));
        let whole = |c: Columns| Way { w: c.w.max(least) + pad * 2.0, h: c.h + LABEL + pad, head: LABEL, shelves: vec![c.columns.into_iter().map(|c| c.into_iter().map(|n| (n, 0)).collect()).collect()] };
        let free = better(self.ways(&list, gap).into_iter().map(whole).collect());
        let kept = self.before(&list, memory.columns.get(&key)).map_or_else(|| free.clone(), |columns| vec![whole(self.columns(&list, columns, gap))]);
        let things = list.into_iter().map(|id| self.leaf(id)).collect();
        Thing { id, key, shelves: vec![Shelf { things, pad, gap }], free, kept }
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
                let fit: Vec<&Shape> = shapes.iter().filter_map(|s| s.iter().rfind(|s| s.w <= room + 0.01)).collect();
                let (w, h) = (fit.iter().map(|s| s.w).fold(least, f64::max), fit.iter().map(|s| s.h).sum::<f64>());
                let head = if what == What::File { (0.075 * (w * h).sqrt()).clamp(40.0, 150.0) } else { (0.06 * (w * h).sqrt()).clamp(46.0, 90.0) };
                Way { w, h: h + head, head, shelves: fit.into_iter().map(|s| s.columns.clone()).collect() }
            }).collect())
        };
        let (free, kept) = (ways(false), ways(true));
        Thing { id, key, shelves, free, kept }
    }

    // Everything in it gets its place and its size. `kept`: which list the numbers in `way` are from
    fn arrange(&mut self, thing: &Thing, way: &Way, kept: bool, memory: &mut Memory) {
        let id = thing.id;
        if way.shelves.is_empty() { return } // a piece of code, or you did that yourself
        let (mut children, mut mine, mut placed) = (Vec::new(), Vec::new(), HashMap::new());
        let block = self.boxes[id].what == What::Block;
        let mut y = way.head;
        for (shelf, columns) in thing.shelves.iter().zip(&way.shelves) {
            let top = y + if block { 0.0 } else { shelf.pad };
            let (mut x, mut low) = (shelf.pad, top);
            let names = self.numbered(&shelf.things.iter().map(|t| t.id).collect::<Vec<_>>());
            let mut ids: Vec<Vec<Id>> = Vec::new();
            let mut ends = Vec::new();
            let section = |it: &Self, column: &[(usize, usize)], at: usize| column.get(at).and_then(|c| it.boxes[shelf.things[c.0].id].section);
            for (at, column) in columns.iter().enumerate() {
                let (mut y, mut wide) = (top, 0.0f64);
                let left = at == 0 || section(self, &columns[at - 1], 0) != section(self, column, 0);
                for (place, &(n, number)) in column.iter().enumerate() {
                    let above = place == 0 || section(self, column, place) != section(self, column, place - 1);
                    let one = &shelf.things[n];
                    if let Some(way) = one.ways(kept).get(number) { self.arrange(one, way, kept, memory); }
                    let b = &mut self.boxes[one.id];
                    (b.x, b.y, b.starts) = (x, y, (left, above));
                    y += b.h + shelf.gap;
                    wide = wide.max(b.w);
                    placed.insert(names[n].clone(), at);
                }
                x += wide + shelf.gap;
                low = low.max(y - shelf.gap);
                ends.push(y - shelf.gap);
                ids.push(column.iter().map(|&(n, _)| shelf.things[n].id).collect());
            }
            // no holes: what's on the right of something high gets just as high
            if !block { for (column, end) in ids.iter().zip(ends) { self.stretch(column, low - end); } }
            self.spread(&ids, way.w - (x - shelf.gap + shelf.pad));
            children.extend(shelf.things.iter().map(|t| t.id)); // as it's written
            mine.push(ids);
            y = low + shelf.pad;
        }
        let one = &mut self.boxes[id];
        one.home.clone_from(&thing.key);
        (one.w, one.h, one.header, one.shelves, one.children) = (way.w, way.h, way.head, mine, children);
        memory.columns.insert(thing.key.clone(), placed);
    }

    // The last one in this column that can, gets so much higher. A small type next to a huge one stays small, or it looks important
    fn stretch(&mut self, column: &[Id], by: f64) {
        if by < 0.5 { return }
        let can = |b: &Box| b.what == What::Block || b.what == What::Type && by < b.h * 0.6;
        let Some(at) = column.iter().rposition(|&c| can(&self.boxes[c])) else { return };
        for &below in &column[at + 1..] { self.boxes[below].y += by; }
        let one = &mut self.boxes[column[at]];
        one.h += by;
        if one.what == What::Type && let Some(last) = one.shelves.last().cloned() { for column in last { self.stretch(&column, by); } }
    }

    // the files of a folder
    fn pack(&mut self, id: Id, shape: f64, memory: &mut Memory, key: String) {
        let list = self.boxes[id].children.clone();
        if list.is_empty() { return }
        let (gap, pad) = (gap(self.boxes[id].what), pad(self.boxes[id].what));
        let names = self.numbered(&list);
        if memory.own.contains_key(&key) { return self.keep_own(id, &list, &names, memory, &key, 0.0, 0.0) }
        // on the whole map a folder is a card, so its shape matters more
        let price = |way: &Columns| cost(way.w, way.h, shape, 1.2);
        let Some(mut best) = self.ways(&list, gap).into_iter().min_by(|a, b| price(a).total_cmp(&price(b))) else { return };
        if let Some(same) = self.before(&list, memory.columns.get(&key)).map(|columns| self.columns(&list, columns, gap)) && price(&same) < price(&best) * 1.35 { best = same; }
        remember(memory, &key, &names, &best.columns);
        let header = (0.075 * (best.w * best.h).sqrt()).clamp(40.0, 150.0);
        self.put_columns(&list, &best.columns, gap, (pad, header));
        let columns: Vec<Vec<Id>> = best.columns.iter().map(|c| c.iter().map(|&n| list[n]).collect()).collect();
        self.spread(&columns, 0.0);
        let one = &mut self.boxes[id];
        one.home = key;
        (one.header, one.w, one.h, one.shelves) = (header, best.w + pad * 2.0, best.h + header + pad, vec![columns]);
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
        let (w, h) = columns.iter().map(size).fold((-gap, 0.0f64), |(w, h), c| (w + c.0 + gap, h.max(c.1)));
        Columns { columns, w, h }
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
    fn put_columns(&mut self, list: &[Id], columns: &[Vec<usize>], gap: f64, from: (f64, f64)) {
        let mut x = from.0;
        for column in columns {
            let (mut y, mut wide) = (from.1, 0.0f64);
            for &n in column { let one = &mut self.boxes[list[n]]; (one.x, one.y) = (x, y); y += one.h + gap; wide = wide.max(one.w); }
            x += wide + gap;
        }
    }

    // You moved something in here: then everything in it stays where it is. What's new goes below what's written above it.
    // Something grew? Then the others make room
    #[allow(clippy::too_many_arguments)]
    fn keep_own(&mut self, id: Id, list: &[Id], names: &[String], memory: &mut Memory, key: &str, header: f64, least: f64) {
        let (gap, pad) = (gap(self.boxes[id].what), pad(self.boxes[id].what));
        self.boxes[id].home = key.into();
        let held = memory.held.get(key).and_then(|name| names.iter().position(|n| n == name));
        let Some(own) = memory.own.get_mut(key) else { return };
        if own.header <= 0.0 { own.header = if header > 0.0 { header } else { 40.0 }; }
        let known: Vec<Option<Spot>> = names.iter().map(|n| own.spots.get(n).copied()).collect();
        for (&child, spot) in list.iter().zip(&known) { if let Some(s) = spot { self.widen(child, s.w); } }
        let all: Vec<(Option<(f64, f64)>, f64, f64)> = list.iter().zip(&known).map(|(&c, s)| (s.map(|s| (s.x, s.y)), self.boxes[c].w, self.boxes[c].h)).collect();
        let spots = settle(&all, held, gap, (pad, own.header));
        for ((&child, name), r) in list.iter().zip(names).zip(&spots) {
            let one = &mut self.boxes[child];
            (one.x, one.y) = (r.x, r.y);
            own.spots.insert(name.clone(), Spot { x: r.x, y: r.y, w: r.w, h: r.h, k: 1.0 });
        }
        let one = &mut self.boxes[id];
        (one.own, one.header) = (true, own.header);
        one.w = spots.iter().map(Rect::right).fold(0.0, f64::max) + pad;
        one.h = spots.iter().map(Rect::bottom).fold(0.0, f64::max) + pad;
        self.widen(id, least + pad * 2.0);
    }

    // You put this box there. Writes it down, and where everything around it is: only what's in the way moves.
    // It never leaves the box it's in, because that's where its code is. That box grows along
    pub fn put(&self, id: Id, to: (f64, f64), memory: &mut Memory) {
        memory.held.clear();
        let (mut id, mut to) = (id, to);
        loop {
            let up = self.boxes[id].parent;
            // the parts of a type always fill all of it. So it moves along, and everything around it makes room
            if let Some(up) = up.filter(|&u| self.boxes[u].what == What::Type) {
                let (b, one) = (&self.boxes[up], &self.boxes[id]);
                (id, to) = (up, (b.x + to.0 - one.x, b.y + to.1 - one.y));
                continue;
            }
            let (list, key, x, y, k, edge) = match up {
                Some(up) => { let b = &self.boxes[up]; (&b.children, b.home.clone(), b.x, b.y, b.k, (pad(b.what), b.header / b.k)) }
                None => (&self.folders, String::new(), 0.0, 0.0, 1.0, (f64::MIN, f64::MIN)),
            };
            let own = memory.own.entry(key.clone()).or_default();
            own.header = edge.1.max(0.0);
            let (goal_x, goal_y) = ((to.0 - x) / k, (to.1 - y) / k);
            // over its left side, or its top: then it grows that way
            let (more_x, more_y) = ((edge.0 - goal_x).max(0.0), (edge.1 - goal_y).max(0.0));
            for (&child, name) in list.iter().zip(self.numbered(list)) {
                let b = &self.boxes[child];
                let (bx, by) = if child == id { (goal_x, goal_y) } else { ((b.x - x) / k, (b.y - y) / k) };
                if child == id { memory.held.insert(key.clone(), name.clone()); }
                own.spots.insert(name, Spot { x: bx + more_x, y: by + more_y, w: b.w / k, h: b.h / k, k: if up.is_some() { 1.0 } else { b.k } });
            }
            let Some(up) = up else { return };
            (id, to) = (up, (x - more_x * k, y - more_y * k));
        }
    }
    // back to how Strata puts it
    pub fn let_go(&self, id: Id, memory: &mut Memory) {
        memory.held.clear();
        let mut todo = vec![id];
        while let Some(id) = todo.pop() { memory.own.remove(&self.boxes[id].home); todo.extend(&self.boxes[id].children); }
    }

    fn widest(&self, column: &[Id]) -> f64 { column.iter().map(|&c| self.boxes[c].w).fold(0.0, f64::max) }

    // As wide as its column, and what's in it along with it: no holes next to a narrow one. A small file doesn't become
    // a huge empty one: it stops at one and a half times its size
    fn widen(&mut self, id: Id, mut w: f64) {
        let one = &mut self.boxes[id];
        if one.what == What::File { w = w.min(one.w * 1.5); }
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
        let (mut gap, mut part, mut settled) = (0.0, 1.0, false);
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
                    let least = (screen * 0.15 * part, screen * 0.072 * part);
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
                if let Some(s) = mine.spots.get(&format!("folder  {}", one.name)) { (one.k, one.w, one.h) = (s.k, (w * s.k).max(s.w), (h * s.k).max(s.h)); }
            }
        }
        for &(f, w, h) in own.iter().filter(|o| !self.boxes[o.0].own).collect::<Vec<_>>() { let one = &mut self.boxes[f]; one.shift = ((one.w - w * one.k) / 2.0, (one.h - h * one.k) / 2.0); }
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
        let all: Vec<(Option<(f64, f64)>, f64, f64)> = list.iter().zip(&names).map(|(&f, n)| (mine.spots.get(n).map(|s| (s.x, s.y)), self.boxes[f].w, self.boxes[f].h)).collect();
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
            let members = member_boxes(&one, id, &map.tiles[one.tile], char_width);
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
        let off = !children.is_empty() && children.iter().all(|&c| self.boxes[c].off);
        let one = &mut self.boxes[id];
        one.fresh = fresh;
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

    pub fn y_of(&self, tile: Id, line: f64) -> f64 { let one = &self.boxes[tile]; one.y + (TOP + line * LINE) * one.k }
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
struct Columns { columns: Vec<Vec<usize>>, w: f64, h: f64 }

const FILE_SHAPE: f64 = 1.35;
const TYPE_SHAPE: f64 = 1.3;
const HEIGHTS: i32 = 26; // so many are tried for each type and each file

// One way to arrange what's in a box, and how big it is then. For each shelf its columns, and in there which thing, in which of its own ways
#[derive(Clone)]
struct Way { w: f64, h: f64, head: f64, shelves: Vec<Vec<Vec<(usize, usize)>>> }
impl Way { fn price(&self, shape: f64) -> f64 { cost(self.w, self.h, shape, 0.6) } }

// A box that isn't arranged yet. `free`: every good way, from narrow to wide. `kept`: only those where everything stays in the column
// it was in the last time
struct Thing { id: Id, key: String, shelves: Vec<Shelf>, free: Vec<Way>, kept: Vec<Way> }
impl Thing { fn ways(&self, kept: bool) -> &[Way] { if kept { &self.kept } else { &self.free } } }

// a shelf that's arranged: its columns, with which thing in which of its ways
struct Shape { w: f64, h: f64, columns: Vec<Vec<(usize, usize)>> }

// what goes from one side to the other: the functions of a type, all types of a file
struct Shelf { things: Vec<Thing>, pad: f64, gap: f64 }

// how much room it takes, and how odd its shape is
fn cost(w: f64, h: f64, shape: f64, care: f64) -> f64 { w * h * (1.0 + care * (w / h / shape).ln().abs()) }

// from narrow to wide, and only when that makes it lower
fn better(mut ways: Vec<Way>) -> Vec<Way> {
    ways.sort_by(|a, b| a.w.total_cmp(&b.w).then(a.h.total_cmp(&b.h)));
    let mut low = f64::MAX;
    ways.retain(|w| { let better = w.h < low - 0.5; if better { low = w.h; } better });
    ways
}

// The things of one shelf, and how high they are at each width. So it's quick to find how to fill a width with them
struct Set<'a> { ways: Vec<&'a [Way]>, known: Option<Vec<Vec<usize>>>, pad: f64, gap: f64, widths: Vec<f64>, sums: Vec<Vec<f64>> }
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
        Self { ways, known, pad: shelf.pad, gap: shelf.gap, widths, sums }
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
            Some(Shape { w: columns.iter().map(|c| wide(c) + self.gap).sum::<f64>() - self.gap + self.pad * 2.0, h: columns.iter().map(tall).fold(0.0, f64::max) + self.pad * 2.0, columns })
        }).collect();
        out.sort_by(|a, b| a.w.total_cmp(&b.w).then(a.h.total_cmp(&b.h)));
        let mut low = f64::MAX;
        out.retain(|s| { let better = s.h < low - 0.5; if better { low = s.h; } better });
        out
    }
}

fn remember(memory: &mut Memory, key: &str, names: &[String], columns: &[Vec<usize>]) {
    memory.columns.insert(key.into(), columns.iter().enumerate().flat_map(|(at, column)| column.iter().map(move |&n| (names[n].clone(), at))).collect());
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

fn tile_size(tile: &Tile, char_width: f64) -> (f64, f64) {
    let longest = tile.code.iter().map(|l| letters(l)).max().unwrap_or(0) as f64;
    ((longest * char_width + PAD * 2.0).max(110.0) + if tile.members.is_empty() { 0.0 } else { COUNT }, tile.code.len() as f64 * LINE + TOP * 2.0)
}

// a member gets the whole row, unless it shares its line with others: struct Id(u32), Pan { by: f32 }
fn member_boxes(up: &Box, parent: Id, tile: &Tile, char_width: f64) -> Vec<Box> {
    let own = tile.own_line();
    tile.members.iter().enumerate().map(|(number, m)| {
        let shares = m.inside.is_some() || m.from.0 == own || tile.members.iter().enumerate().any(|(o, other)| o != number && other.inside.is_none() && other.from.0 <= m.to.0 && other.to.0 >= m.from.0);
        let (row, one) = (!shares, m.from.0 == m.to.0);
        Box {
            what: What::Member, name: m.name.clone(), tile: up.tile, number, row, parent: Some(parent), k: up.k,
            x: up.x + if row || !one { 0.0 } else { (PAD + m.from.1 as f64 * char_width - 3.0) * up.k },
            w: if row || !one { up.w } else { (m.to.1.saturating_sub(m.from.1) as f64 * char_width + 6.0) * up.k },
            y: up.y + (TOP + m.from.0 as f64 * LINE) * up.k,
            h: (m.to.0 - m.from.0 + 1) as f64 * LINE * up.k,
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
        let plan = Plan::new(&map, 8.0, false, &mut Memory::default());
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
        let first = places(&Plan::new(&map, 8.0, false, &mut memory));
        assert_eq!(first, places(&Plan::new(&map, 8.0, false, &mut memory)));
        // a function you put somewhere else stays there, and all of them are still in their block
        let plan = Plan::new(&map, 8.0, false, &mut memory);
        let id = plan.tiles[3].unwrap();
        plan.put(id, (plan.boxes[id].x + 25.0, plan.boxes[id].y + 300.0), &mut memory);
        let plan = Plan::new(&map, 8.0, false, &mut memory);
        let block = plan.boxes[plan.tiles[3].unwrap()].parent.unwrap();
        let r = |id: Id| { let b = &plan.boxes[id]; rect(b.x, b.y, b.w, b.h) };
        let inside: Vec<Rect> = plan.boxes[block].children.iter().map(|&c| r(c)).collect();
        assert!(plan.boxes[block].own && inside.len() == 3 && apart(&inside));
        let all = r(block);
        assert!(inside.iter().all(|i| i.x >= all.x - 0.01 && i.y >= all.y - 0.01 && i.right() <= all.right() + 0.01 && i.bottom() <= all.bottom() + 0.01), "{all:?} {inside:?}");
    }
}
