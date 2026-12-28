mod answers;
mod changes;
mod folders;
pub use folders::fold_name;
mod problems;
mod project;
mod selected;
use std::collections::HashMap;

use indexmap::{IndexMap, IndexSet};

use crate::draw::fonts::Font;
use crate::draw::ink::{BRIGHT, COLORS, DIM, FAINT, FRESH, GONE, IN, TEXT};
use crate::map::code::{kind_color, member_color, FN, MEMBER};
use crate::places::{System, SYSTEM};
use crate::map::data::{count, has_word, How, Kind, Link, Path, Place, Since, Tile, When, BORROW, CHANGE, CRASH, INDEX, LEND, MAKE, MAY, PASS, READ};
use crate::map::graph::Step;
use crate::map::intro::Part;
use crate::problems::said::{At, Checked, Level, Moment, Problem};
use crate::side::doc::{code_title, dim, head, Item, plain, Row, span, Span, text, title, Tool};
use crate::ui::{Act, Leaf, Point, Sharing};
use crate::view::View;
use crate::view::ask::{Data, is_change, Near, Words};
use crate::view::layout::{Id, What};
use crate::view::question::{Ask, Mode};
use crate::yours::Yours;

// the right side: what's selected, and everything one step away from it

pub struct Panel<'a> { pub view: &'a View, pub tests: bool, pub pinned: &'a dyn Fn(usize) -> bool, pub places: Vec<(Id, Option<usize>)>, pub page: Option<(usize, usize)>, pub leaf: Leaf, pub checked: &'a Checked, pub checking: bool, pub explained: &'a HashMap<String, Option<Vec<Part>>>, pub yours: &'a Yours }

pub const SHARED: [&str; 5] = ["", "shared", "only looks", "can change it", "doesn’t keep it"];

const LONG: usize = 8; // lines: an introduction that's worth a place in the list
const SHORT: usize = 9; // that many you see at once
type Keys = &'static [(&'static str, &'static str)];
// these are others on every system, like in VS Code
const LINUX: bool = matches!(SYSTEM, System::Linux);
const COPIES: &str = if LINUX { "Ctrl Shift Alt ↑ ↓" } else { "Shift Alt ↑ ↓" };
const BESIDE: &str = if LINUX { "Shift Alt ↑ ↓" } else { "Ctrl Alt ↑ ↓" };
const KEYS: [(&str, Keys); 7] = [
    ("Looking around", &[("Wheel", "zoom"), ("Drag", "move the map"), ("Click", "select it"), ("Click it again", "go there"), ("Ctrl Click", "select one more, or one less"), ("Click a file again", "open it"), ("Rest on a name", "its code, or what it is"), ("Click an arrow", "the lines behind it"), ("/", "search"), ("F", "the whole map"), ("T", "the tests too"), ("Esc", "let go"), ("Backspace", "back"), ("Shift Backspace", "forward")]),
    ("About what you selected", &[("Enter", "open its file"), ("U", "what leads here"), ("D", "what it sets off"), ("W", "a way to something"), ("P", "keep it in the Block View"), ("E", "open in your editor"), ("C", "read your change"), ("R", "I’ve read this one"), ("F8", "the next problem"), ("Shift F8", "the one before")]),
    ("Write", &[("Double click code", "write in it, on the map"), ("Wheel, writing", "scroll"), ("Ctrl Wheel", "zoom the map"), ("Click in a file", "write there"), ("Esc", "done writing"), ("Ctrl Click a name", "go to what it is"), ("F12", "the same, at the cursor"), ("Ctrl S", "save this file"), ("Ctrl Z", "undo"), ("Ctrl Shift Z", "or not after all"), ("Ctrl F", "find"), ("Ctrl H", "find and replace"), ("F3", "the next one"), ("Ctrl G", "go to a line"), ("Ctrl Shift I", "format it, with rustfmt")]),
    ("Write faster", &[("Ctrl Space, Ctrl I", "what fits here"), ("Tab or Enter", "take the suggestion"), ("Tab, Shift Tab", "further in, or back"), ("Alt ↑ ↓", "move the line"), (COPIES, "copy the line"), ("Ctrl Shift K", "take the line away"), ("Ctrl Enter", "a new line below"), ("Ctrl /", "a comment, or not"), ("Ctrl D", "the next same word too"), ("Ctrl Shift L", "all of them"), (BESIDE, "one more cursor"), ("Alt Click", "a cursor there too"), ("Shift Alt Drag", "a block of columns"), ("Shift Alt → ←", "select more, or less"), ("Ctrl Shift \\", "the other bracket")]),
    ("Tabs and views", &[("Drag a tab", "put it anywhere"), ("Drag an edge", "more room"), ("Double click a tab", "only that one"), ("Ctrl \\", "split a file"), ("Ctrl Tab", "the next one here"), ("Ctrl W", "close it"), ("Esc", "back to the graph")]),
    ("Make it yours", &[("N", "a note, at the mouse"), ("M", "move boxes, or stop"), ("Shift Drag", "move a box"), ("Ctrl Z", "undo the last thing"), ("Ctrl Shift Z", "or not after all"), ("Ctrl S", "save everything")]),
    ("Projects", &[("F5", "read all of it again"), ("Ctrl O", "open a folder"), ("Ctrl T", "a new tab"), ("Ctrl PageDown", "the next project"), ("Ctrl W", "close this one")]),
];
// These start closed. What you open or close yourself stays that way
const CLOSED: [&str; 16] = ["Commits that wrote it", "Tests that reach it", "Traits it has", "And in other places", "Also used by", "Constants and names", "Written by a macro", "Gives up here, and says so", "Switched off here", "Not on the map", "Notes to fix", "The map", "Only moved or renamed", "Only comments or layout", "Open to other folders", "Arrows that are gone"];
pub fn starts_open(name: &str) -> bool { !CLOSED.contains(&name) }

// .strata, in shop
fn places_in(home: &std::path::Path) -> String { let name = |p: Option<&std::path::Path>| p.and_then(|p| p.file_name()).unwrap_or_default().to_string_lossy().into_owned(); format!("{}/{}", name(home.parent()), name(Some(home))) }

type Items = Vec<Item>;
pub type Marks<'a> = &'a dyn Fn(&Link) -> bool;
const NO_MARKS: Marks = &|_| false;

fn wide(words: impl Into<String>, act: Act) -> Item { Item::Wide { text: words.into(), act, on: false, tip: "" } }
fn back() -> Item { Item::Wide { text: "Back to normal".into(), act: Act::Mode(None), on: true, tip: "Esc" } }
fn fold(words: impl Into<String>, small: String, inner: Items) -> Item { Item::Fold { row: Row::new(vec![plain(words)], small, Act::None), inner, open: 0 } }
// what's between ` looks like code
pub(super) fn with_code(text: &str) -> Vec<Span> { text.split('`').enumerate().filter(|(_, s)| !s.is_empty()).map(|(i, s)| if i % 2 == 1 { span(s, Font::Code, 12.0, BRIGHT) } else { plain(s) }).collect() }
fn note(words: impl Into<String>) -> Item { text(vec![dim(words)]) }
fn say(words: impl Into<String>) -> Item { text(vec![plain(words)]) }

// a long list starts short, and the rest is only made when you ask for it
fn long<T>(list: Vec<T>, most: usize, mut make: impl FnMut(T) -> Items) -> Items {
    let short = list.len() <= most + 2;
    let mut list = list.into_iter();
    if short { return list.flat_map(make).collect() }
    let mut items: Items = list.by_ref().take(most).flat_map(&mut make).collect();
    let many = list.len();
    items.push(Item::More(format!("{many} more"), list.flat_map(make).collect()));
    items
}

impl Panel<'_> {
    fn tile_of(&self, id: usize) -> &Tile { &self.view.world.map.tiles[id] }
    pub fn name(&self, id: Id) -> String {
        let (map, b) = (&self.view.world.map, &self.view.plan.boxes[id]);
        match b.what { What::Tile => map.full(b.tile), What::Member => map.member(b.tile, b.number), _ => b.name.clone() }
    }

    pub fn show(&self, near: Option<&Near>, mode: Option<&Mode>, data: &Data) -> Items {
        let selected = self.view.selected;
        match self.leaf {
            Leaf::Here => {}
            Leaf::Overview => return self.intro(),
            Leaf::Folders => return self.folders(),
            Leaf::Problems => return self.problems(),
            Leaf::Changes => return self.compared(),
            Leaf::Notes => return self.mine(),
            Leaf::Help => return Self::help(),
        }
        if let Some(mode) = mode { return self.answer(mode, data) }
        let Some(id) = selected else { return self.intro() };
        if self.view.picked.len() > 1 { return self.picked() }
        let mut items = match (self.view.what(id), near) {
            (Some((tile, Some(member))), _) => self.member(id, tile, member),
            (Some((tile, None)), Some(near)) => self.tile(tile, near),
            _ => self.area(id),
        };
        // what you did to it yourself
        let mut own = self.wrong_in(id);
        let key = self.view.plan.key(id);
        let notes: Vec<usize> = (0..self.yours.notes().len()).filter(|&n| self.yours.notes()[n].on.first().is_some_and(|k| k == key)).collect();
        if !notes.is_empty() { own.push(head("Your notes", Some(notes.len()), DIM)); own.extend(notes.into_iter().map(|n| self.my_note(n, false))); }
        if self.view.plan.boxes[id].own { items.insert(items.iter().position(|i| matches!(i, Item::Head { .. })).unwrap_or(items.len()), wide("Put its boxes back in Strata’s order", Act::LetGo(id))); }
        let at = items.iter().position(|i| matches!(i, Item::Head { .. })).unwrap_or(items.len());
        items.splice(at..at, own);
        items
    }

    // what you picked by hand
    fn picked(&self) -> Items {
        let (view, plan) = (self.view, &self.view.plan);
        let row = |id: Id| match view.what(id) {
            Some((tile, _)) => self.row(tile, None),
            None => self.link_to(id, &plan.boxes[id].name, plan.up(id).nth(1).map_or(String::new(), |up| plan.boxes[up].name.clone())),
        };
        let mut items = vec![title(format!("{} selected", view.picked.len())), note("Ctrl Click takes one more, or one less. Esc lets go of all of them."), head("On the map", None, DIM)];
        items.extend(long(view.picked.clone(), 40, |id| vec![row(id)]));
        items
    }

    fn my_note(&self, number: usize, place: bool) -> Item {
        let note = &self.yours.notes()[number];
        let spot = note.spot(&self.view.plan, number);
        let small = if !place { String::new() } else if spot.lost { "its code is gone, or hidden".into() } else { spot.on.map_or(String::new(), |id| self.name(id)) };
        Item::Row(Row { tip: note.text.clone(), ..Row::new(vec![span("■  ", Font::Ui, 13.0, note.paper()), plain(note.first())], small, Act::NoteGo(number)) })
    }

    fn mine(&self) -> Items {
        let mut items = vec![title("Your notes"), wide("New note", Act::NewNote)];
        items.push(note("N puts one where the mouse is. It sticks to the box below it. Drag it anywhere, and click it to write."));
        if !self.yours.notes().is_empty() {
            items.push(head("On the map", Some(self.yours.notes().len()), DIM));
            items.extend(long((0..self.yours.notes().len()).collect(), 60, |n| vec![self.my_note(n, true)]));
        }
        if self.yours.odd() > 0 { items.push(note(format!("{} in this project can’t be read by this Strata. Maybe a newer one wrote it. It’s left alone.", count(self.yours.odd(), "note")))); }
        items.push(head("Saving", None, DIM));
        items.push(if self.yours.pending() { text(vec![span("●  ", Font::Ui, 13.0, BRIGHT), plain("There’s something you haven’t saved yet.")]) } else { text(vec![plain("Everything is saved.")]) });
        if self.yours.pending() { items.push(wide("Save (Ctrl S)", Act::Save)); }
        if let Some(home) = self.yours.home() {
            items.push(Item::Text { spans: vec![dim("Notes are saved in the project, in "), plain(places_in(&home)), dim(". Everybody who has the project sees them. With git that’s after you commit that folder.")], above: 8.0, note: false, tip: home.display().to_string() });
        }
        items.push(head("Where your boxes are", None, DIM));
        items.push(note("The boxes you moved are for you alone, until you share them. Then everybody who didn’t move any sees them like you do."));
        if self.yours.shares() {
            items.push(say(if self.yours.follows() { "Your boxes are where the project has them." } else { "The project has them in another place than you." }));
            if !self.yours.follows() { items.push(wide("Put mine where the project has them", Act::Boxes(Sharing::Follow))); if self.yours.moved_any() { items.push(wide("Share mine instead", Act::Boxes(Sharing::Share))); } }
            items.push(wide("Stop sharing them", Act::Boxes(Sharing::Stop)));
        } else if self.yours.moved_any() { items.push(wide("Share where my boxes are", Act::Boxes(Sharing::Share))); }
        if !self.yours.place().is_empty() { items.push(Item::Text { spans: vec![dim("What’s only yours is in "), dim(self.yours.place())], above: 12.0, note: false, tip: String::new() }); }
        items
    }

    fn help() -> Items {
        let mut items = vec![title("Help"), note("Arrows go from who uses something to what it uses. Zoom in until you can read the code, and click any colored name to go to it."), Item::Legend];
        for (name, keys) in KEYS { items.push(head(name, None, DIM)); items.push(Item::Keys(keys)); }
        items
    }

    // --- rows

    fn row(&self, tile: usize, small: Option<String>) -> Item { Item::Row(self.tile_row(tile, small)) }
    fn tile_row(&self, id: usize, small: Option<String>) -> Row {
        let (map, tile) = (&self.view.world.map, self.tile_of(id));
        let mut row = Row::new(vec![span(map.full(id), Font::Code, 12.0, COLORS[kind_color(tile.kind)])], small.unwrap_or_else(|| map.place(id)), Act::Go { tile: id, line: None, member: None });
        row.fresh = tile.fresh().then(|| self.view.is_read(id));
        row.point = Point::Tile(id, None);
        row
    }
    fn rows(&self, tiles: &[usize], most: usize) -> Items { long(tiles.to_vec(), most, |t| vec![self.row(t, None)]) }

    fn list(&self, name: &str, tiles: &[usize], small: impl Fn(&Tile) -> Option<String>) -> Items {
        if tiles.is_empty() { return Vec::new() }
        let mut items = vec![head(name, Some(tiles.len()), DIM)];
        items.extend(tiles.iter().map(|&t| self.row(t, small(self.tile_of(t)))));
        items
    }

    // a step of a way: a function, or one function of a trait
    fn step(&self, step: Step) -> Row {
        let Some(id) = step.member.and_then(|m| self.view.plan.member(step.tile, m)) else { return self.tile_row(step.tile, None) };
        Row { small: "any of its types".into(), ..self.member_row(id, self.name(id)) }
    }

    // a member: its name, its type, how often it's used
    fn member_row(&self, id: Id, name: String) -> Row {
        let b = &self.view.plan.boxes[id];
        let member = &self.tile_of(b.tile).members[b.number];
        let mut spans = vec![span(name, Font::Code, 12.0, COLORS[member_color(member)])];
        if !member.ty.is_empty() { spans.push(span(format!(": {}", member.ty), Font::Code, 12.0, FAINT)); }
        let uses = self.view.uses[b.tile][b.number].0;
        let small = if member.off { "off here".into() } else if member.kind == Kind::Variant { self.view.world.graph.made(&self.view.world.map, (b.tile, b.number)) } else if uses > 0 { format!("{uses}×") } else if member.at.is_some() { "unused".into() } else { String::new() };
        let mut row = Row::new(spans, small, Act::Go { tile: b.tile, line: Some(member.from.0), member: Some(b.number) });
        (row.inner, row.point, row.tip) = (member.inside.is_some(), Point::Tile(b.tile, Some(b.number)), member.ty.clone());
        row
    }

    fn with_lines(&self, tile: usize, lines: &[usize], marks: Marks, places: &[(usize, usize, usize)]) -> Items {
        let mut items = vec![self.row(tile, None)];
        items.extend(self.lines(tile, lines, marks, places).into_iter().map(Item::Row));
        items
    }

    // some lines of a function. `marks`: which links in them to mark. Or `places`: line, column, length
    pub fn lines(&self, id: usize, lines: &[usize], marks: Marks, places: &[(usize, usize, usize)]) -> Vec<Row> {
        let tile = self.tile_of(id);
        let unique: IndexSet<usize> = lines.iter().copied().filter(|&l| l < tile.code.len()).collect();
        unique.into_iter().map(|line| {
            let parts = &self.view.world.parts(id)[line];
            let here: Vec<(usize, usize)> = places.iter().filter(|p| p.0 == line).map(|p| (p.1, p.1 + p.2)).collect();
            let link = |l: Option<usize>| l.map(|l| &tile.links[l]);
            // a long line starts a bit before the use, so you always see it
            let hit = here.first().map(|h| h.0).or(parts.iter().find(|p| link(p.link).is_some_and(marks)).map(|p| p.at)).unwrap_or(0);
            let indent = tile.code[line].chars().take_while(|c| c.is_whitespace()).count();
            let start = if hit > indent + 24 { hit - 16 } else { indent };
            let mut spans: Vec<Span> = Vec::new();
            if start > indent { spans.push(span("…", Font::Code, 11.5, COLORS[3])); }
            for part in parts {
                let letters: Vec<char> = part.text.chars().collect();
                let end = part.at + letters.len();
                // cut where a marked place starts and ends
                let mut cuts: Vec<usize> = [start, end].into_iter().chain(here.iter().flat_map(|h| [h.0, h.1])).filter(|&c| c > part.at && c <= end).collect();
                cuts.sort_unstable();
                cuts.dedup();
                let mut from = part.at;
                for to in cuts {
                    let link = link(part.link);
                    let marked = link.is_some_and(marks) || here.iter().any(|h| from >= h.0 && from < h.1);
                    if from >= start {
                        let strong = marked && link.is_some_and(Link::changes);
                        spans.push(Span { back: marked.then(|| if strong { IN.part(0.33) } else { COLORS[MEMBER].part(0.2) }), ..span(letters[from - part.at..to - part.at].iter().collect::<String>(), Font::Code, 11.5, COLORS[part.color]) });
                    }
                    from = to;
                }
            }
            if spans.is_empty() { spans.push(span("", Font::Code, 11.5, COLORS[0])); }
            let mut row = Row::new(spans, (tile.line + line).to_string(), Act::Go { tile: id, line: Some(line), member: None });
            (row.inner, row.point, row.tip) = (true, Point::Tile(id, None), tile.code[line].trim().to_string());
            row
        }).collect()
    }

    fn link_to(&self, id: Id, name: &str, small: String) -> Item { Item::Row(Row { fresh: self.view.plan.boxes[id].fresh.then(|| !self.view.unread.contains(&id)), ..Row::new(vec![plain(name)], small, Act::Box(Some(id))) }) }
}

const OLD: crate::draw::paint::Color = crate::draw::paint::color(0xE39A9A);
pub const NEW: crate::draw::paint::Color = crate::draw::paint::color(0xA9CDA0);

// just now, 5 minutes ago, 3 hours ago
fn moment(when: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_secs());
    match now.saturating_sub(when) / 60 { 0 => "just now".into(), m @ 1..60 => format!("{} ago", count(m as usize, "minute")), m @ 60..1440 => format!("{} ago", count(m as usize / 60, "hour")), _ => ago(when) }
}
pub fn ago(when: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_secs());
    let days = now.saturating_sub(when) / 86400;
    let round = |by: f64| (days as f64 / by).round() as usize;
    match days { 0 => "today".into(), 1..45 => format!("{} ago", count(days as usize, "day")), 45..700 => format!("{} ago", count(round(30.0), "month")), _ => format!("{} ago", count(round(365.0), "year")) }
}

// lines that say where one step gets to the next
impl Panel<'_> {
    pub fn line_between(&self, from: usize, to: usize, line: usize, member: Option<usize>, changing: bool) -> Vec<Row> {
        self.lines(from, &[line], &|l| l.to == to && (member.is_none() || l.member == member) && (!changing || l.how.is_some_and(is_change)), &[])
    }
}
