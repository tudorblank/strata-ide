use std::collections::HashMap;
use std::ops::Range;

use crate::diff;
use crate::edit::buffer::{cells, columns, Buffer, Change};
use crate::map::code::{Brush, Open, Part, PLAIN};
use crate::map::draft;
use crate::map::draft::Draft;
use crate::map::world::World;

// How a file looks while you write in it: the colors of every line, and which piece of the map each one is. So a line knows its box, and
// a box its line. The map only knows what's saved. What you typed since then is colored here, and gets its links when you save

type Place = (usize, usize); // a tile, and a line of it

pub struct Text {
    pub file: Option<usize>, // of the map. None: it isn't on there, or not anymore
    pub wide: usize, // columns in its longest line, about
    rows: Vec<Row>,
    pub spans: Vec<Span>, // from top to bottom
    names: HashMap<String, usize>, // what this file talks about, and the color of that
    saved: Vec<Saved>,
}
// a line of the file on the map's side: which piece it is, how far it's further in than its box, and what was open before it
struct Saved { text: String, piece: Option<(Place, usize)>, open: Open }
// All of one tile, also what you typed in there. `lead`: so many columns further in than on the map
#[derive(Clone)]
pub struct Span { pub tile: usize, pub range: Range<usize>, lead: usize }
#[derive(Clone, Default)]
struct Row {
    was: Option<usize>, // the line it is on the map's side. None: you wrote it, or changed it
    piece: Option<Place>,
    shift: usize, // a box starts at the left, and in the file it's further in
    own: Option<Vec<Part>>, // colored here, and not by the map
    clean: Open, // what was open before this line when the map saw it
    open: Open, // and now
}

impl Row {
    fn is(&mut self, was: usize, saved: &Saved) { (self.was, self.piece, self.shift, self.clean) = (Some(was), saved.piece.map(|p| p.0), saved.piece.map_or(0, |p| p.1), saved.open.clone()); }
}

impl Text {
    pub fn new(world: &World, path: &str, now: &Buffer) -> Self {
        let map = &world.map;
        let file = map.files.iter().position(|f| f.path == path);
        // something in it can't be read right now? Then this is what the map's lines are about
        let saved = file.and_then(|n| match &map.files[n].late { Some(late) => Some(&late.text), None => world.texts.get(path) });
        let saved: Vec<String> = saved.map(|t| t.trim_start_matches('\u{feff}').lines().map(String::from).collect()).unwrap_or_default();
        let lines: Vec<String> = (0..now.lines()).map(|n| now.line(n).to_string()).collect();
        let mut pieces: Vec<Option<(Place, usize)>> = vec![None; saved.len()];
        let mut names = HashMap::new();
        for (id, tile) in map.tiles.iter().enumerate().filter(|(_, t)| Some(t.file) == file) {
            for part in world.parts(id).iter().flatten().filter(|p| p.link.is_some() && p.color != PLAIN) { names.insert(part.text.clone(), part.color); }
            for (n, code) in tile.code.iter().enumerate() {
                let at = (tile.line + n).saturating_sub(1);
                // only if it really is that line: next to something broken it can be another one
                let Some(space) = saved.get(at).and_then(|l| l.trim_end().strip_suffix(code.as_str())).filter(|s| s.trim().is_empty()) else { continue };
                pieces[at] = Some(((id, n), columns(space)));
            }
        }
        let mut it = Self { file, wide: lines.iter().map(|l| columns(l)).max().unwrap_or(0), spans: Vec::new(), rows: vec![Row::default(); lines.len()], names, saved: Vec::new() };
        let stay = diff::moved(&saved, &lines).0;
        it.spans = spans(world, file, &pieces, &stay, now);
        // what was open where, when all of this was saved
        let mut brush = Brush::default();
        it.saved = saved.into_iter().zip(pieces).map(|(text, piece)| { let open = brush.open.clone(); brush.line(&text); Saved { text, piece, open } }).collect();
        for (old, new) in stay { it.rows[new].is(old, &it.saved[old]); }
        it.color(world, now, 0, now.lines());
        it
    }

    // Colors the lines from here to there, and further, as long as that makes a difference: type /* and everything below is a comment
    fn color(&mut self, world: &World, now: &Buffer, from: usize, to: usize) {
        let mut brush = Brush::default();
        (brush.names, brush.open) = (Some(&self.names), self.rows.get(from).and_then(|r| r.open.clone()));
        for n in from..self.rows.len() {
            if n >= to && self.rows[n].open == brush.open { break }
            let (open, line) = (brush.open.clone(), now.line(n));
            let parts = brush.line(line);
            let row = &mut self.rows[n];
            row.own = None;
            // the map knows this one, with its links
            let known = row.piece.filter(|_| row.clean == open);
            if known.is_none() { row.own = Some(parts); }
            row.open = open;
            // a letter's number isn't always its column
            if line.chars().any(|c| cells(c, 0) != 1) {
                let cut = known.map_or(0, |(tile, n)| line.trim_end().chars().count() - world.map.tiles[tile].code[n].chars().count());
                let parts = match (row.own.take(), known) { (Some(own), _) => own, (None, Some((tile, n))) => world.parts(tile)[n].clone(), _ => Vec::new() };
                row.own = Some(spread(parts, line, cut));
            }
        }
    }

    // Lines you changed, that say what's saved again: then they're that line, with its links. Gives back from where to where that can be
    fn mend(&mut self, now: &Buffer, from: usize, to: usize) -> (usize, usize) {
        let new = |row: Option<&Row>| row.is_some_and(|r| r.was.is_none());
        let from = (0..from).rev().take_while(|&n| new(self.rows.get(n))).last().unwrap_or(from);
        let to = (to..self.rows.len()).take_while(|&n| new(self.rows.get(n))).last().map_or(to, |n| n + 1);
        let mut n = from;
        while n < to {
            if !new(self.rows.get(n)) { n += 1; continue }
            let end = (n..to).find(|&n| !new(self.rows.get(n))).unwrap_or(to);
            // what it can be is between the lines around it
            let above = n.checked_sub(1).and_then(|n| self.rows[n].was).map_or(0, |w| w + 1);
            let below = self.rows.get(end).and_then(|r| r.was).unwrap_or(self.saved.len());
            if above < below {
                let old: Vec<String> = self.saved[above..below].iter().map(|s| s.text.clone()).collect();
                let lines: Vec<String> = (n..end).map(|n| now.line(n).to_string()).collect();
                for (old, new) in diff::moved(&old, &lines).0 { self.rows[n + new].is(above + old, &self.saved[above + old]); }
            }
            n = end;
        }
        (from, to)
    }

    // you changed something
    pub fn change(&mut self, world: &World, now: &Buffer, change: &Change) {
        self.follow(change);
        let (Some(first), Some(last)) = (change.0.first(), change.0.last()) else { return };
        // `now` is how it is after that. Everything from the first change to the last counts as different
        let start = now.line_of(first.at);
        let ends = |new: bool| change.0.iter().map(|s| if new { &s.new } else { &s.old }).map(|t| t.matches('\n').count()).sum::<usize>();
        let (old, new) = (ends(false), ends(true));
        let end = now.line_of(change.follow(last.at + last.old.len(), true));
        let before = (end + old - new.min(end + old)).max(start); // the last one, before it changed
        let mut fresh = vec![Row::default(); end + 1 - start];
        // with many changes, most lines in between are still the same ones
        if let Some(row) = self.rows.get(start) { fresh[0].open.clone_from(&row.open); }
        if change.0.len() > 1 && old == 0 && new == 0 {
            let mut touched = change.0.iter().map(|s| now.line_of(change.follow(s.at, false))).peekable();
            for (n, row) in fresh.iter_mut().enumerate() { while touched.next_if(|&t| t < start + n).is_some() {} if touched.peek() != Some(&(start + n)) && let Some(old) = self.rows.get(start + n) { *row = old.clone(); } }
        }
        for line in start..=end { self.wide = self.wide.max(columns(now.line(line))); }
        let many = self.rows.len();
        self.rows.splice(start.min(many)..(before + 1).min(many), fresh);
        self.rows.resize(now.lines(), Row::default());
        let (from, to) = self.mend(now, start, end + 1);
        self.color(world, now, from, to);
    }

    pub fn follow(&mut self, change: &Change) {
        let mut least = 0; // you changed the end of one and the beginning of the next at once? Then the first one has what's new
        for span in &mut self.spans {
            let start = change.follow(span.range.start, false).max(least);
            span.range = start..change.follow(span.range.end, true).max(start);
            least = span.range.end;
        }
    }

    // --- pieces

    pub fn span(&self, tile: usize) -> Option<&Span> { self.spans.iter().find(|s| s.tile == tile) }
    pub fn span_at(&self, at: usize) -> Option<&Span> { self.spans.iter().find(|s| s.range.start <= at && at <= s.range.end) }
    // How far this line is from where it is on the map. A box starts at the left. You put it behind another piece on the same line? Then
    // it begins there
    pub fn lead(&self, now: &Buffer, span: &Span, line: usize) -> usize {
        let from = if now.line_of(span.range.start) == line { now.column(span.range.start) } else { 0 };
        columns(now.indent(line)).min(span.lead).max(from)
    }
    // How this piece is now. None: exactly like it is on the map
    pub fn draft(&self, world: &World, now: &Buffer, span: &Span) -> Option<Draft> {
        let (first, last) = (now.line_of(span.range.start), now.line_of(span.range.end));
        let code = &world.map.tiles[span.tile].code;
        if last + 1 - first == code.len() && (first..=last).enumerate().all(|(n, line)| self.piece(line) == Some((span.tile, n))) { return None }
        let rows = (first..=last).map(|line| {
            let ((shift, parts), lead) = (self.parts(world, line), self.lead(now, span, line));
            // and maybe another one begins behind it
            let end = if line == last { now.column(span.range.end) } else { usize::MAX };
            let parts = parts.iter().filter_map(|p| {
                let at = p.at + shift;
                if at >= lead && at + columns(&p.text) <= end { return Some(Part { at: at - lead, ..p.clone() }) }
                let mut column = at;
                let text: String = p.text.chars().filter(|c| { let was = column; column += columns(c.encode_utf8(&mut [0; 4])); was >= lead && was < end }).collect();
                (!text.is_empty()).then(|| Part { at: at.saturating_sub(lead), text, ..p.clone() })
            }).collect();
            draft::Row { parts, known: self.piece(line).filter(|p| p.0 == span.tile).map(|p| p.1), lead }
        }).collect::<Vec<_>>();
        let wide = (first..=last).zip(&rows).map(|(line, row)| columns(now.line(line).trim_end()) - row.lead.min(columns(now.line(line).trim_end()))).max().unwrap_or(0);
        Some(Draft { rows, wide })
    }

    // its colored parts, and how many columns further to the right they are. The numbers in them are columns too
    pub fn parts<'a>(&'a self, world: &'a World, line: usize) -> (usize, &'a [Part]) {
        let Some(row) = self.rows.get(line) else { return (0, &[]) };
        match (&row.own, row.piece) { (Some(own), _) => (0, own), (None, Some((tile, n))) => (row.shift, &world.parts(tile)[n]), _ => (0, &[]) }
    }
    pub fn piece(&self, line: usize) -> Option<Place> { self.rows.get(line)?.piece }
    pub fn shift(&self, line: usize) -> usize { self.rows.get(line).map_or(0, |r| r.shift) }
    // A line between two boxes belongs to the next one: usually it's about that. After the last one, to the last one
    pub fn near(&self, line: usize) -> Option<Place> {
        let line = line.min(self.rows.len() - 1);
        self.rows[line..].iter().find_map(|r| r.piece).or_else(|| self.rows[..line].iter().rev().find_map(|r| r.piece))
    }
    // Where this line of the saved file is now. You changed that one? Then where it was
    pub fn now(&self, saved: usize) -> usize {
        let (mut best, mut far) = (saved, usize::MAX);
        for (n, was) in self.rows.iter().enumerate().filter_map(|(n, r)| Some((n, r.was?))) {
            if was.abs_diff(saved) < far { far = was.abs_diff(saved); best = (n + saved).saturating_sub(was); }
            if far == 0 { break }
        }
        best.min(self.rows.len() - 1)
    }
    // and the other way round
    pub fn saved(&self, now: usize) -> usize {
        let rows = &self.rows[..=now.min(self.rows.len() - 1)];
        rows.iter().enumerate().rev().find_map(|(n, r)| Some(r.was? + rows.len() - 1 - n)).unwrap_or(now)
    }
    pub fn line_of(&self, world: &World, (tile, line): Place) -> usize { self.now((world.map.tiles[tile].line + line).saturating_sub(1)) }
}

// Where each tile of this file is in the text. You changed its first line, or its last? Then it goes up to what's around it
fn spans(world: &World, file: Option<usize>, pieces: &[Option<(Place, usize)>], stay: &[(usize, usize)], now: &Buffer) -> Vec<Span> {
    let map = &world.map;
    let Some(file) = file else { return Vec::new() };
    let mut tiles: Vec<usize> = (0..map.tiles.len()).filter(|&t| map.tiles[t].file == file).collect();
    tiles.sort_by_key(|&t| map.tiles[t].line);
    let (mut out, mut least) = (Vec::new(), 0);
    for tile in tiles {
        let (first, many) = (map.tiles[tile].line.saturating_sub(1), map.tiles[tile].code.len());
        // it can't be read now, so what's on the map isn't what's in the file
        let last = map.files[file].late.as_ref().map_or(first + many - 1, |late| late.saved(late.shown(first) + many - 1)).max(first);
        let (up, down) = (stay.partition_point(|s| s.0 < first), stay.partition_point(|s| s.0 <= last));
        let from = match stay.get(up) { Some(s) if s.0 == first => s.1, _ => up.checked_sub(1).map_or(0, |n| stay[n].1 + 1) }.max(least);
        let to = match down.checked_sub(1).map(|n| stay[n]) { Some(s) if s.0 == last => s.1, _ => match stay.get(down) { Some(s) => match s.1.checked_sub(1) { Some(to) => to, None => continue }, None => now.lines() - 1 } };
        if to < from || from >= now.lines() { continue }
        least = to + 1;
        let lead = pieces.iter().skip(first).take(last + 1 - first).flatten().filter(|p| p.0.0 == tile).map(|p| p.1).max().unwrap_or(0);
        out.push(Span { tile, range: now.start(from)..now.end(to), lead });
    }
    out
}

// From letters to columns. `cut`: that many letters of the line aren't in the parts
fn spread(parts: Vec<Part>, line: &str, cut: usize) -> Vec<Part> {
    let mut at = vec![0];
    for c in line.chars() { let last = at[at.len() - 1]; at.push(last + cells(c, last)); }
    let column = |n: usize| at[(n + cut).min(at.len() - 1)];
    parts.into_iter().map(|part| {
        let text = part.text.chars().enumerate().map(|(n, c)| if c == '\t' { " ".repeat(column(part.at + n + 1) - column(part.at + n)) } else { c.into() }).collect();
        Part { at: column(part.at), text, ..part }
    }).collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::edit::{Cursors, Doc};
    use crate::edit::pen::Pen;
    use crate::map::code::COMMENT;
    use crate::map::data::{tests::tile, File, Late, Map, Texts};

    const SHOP: &str = "use a::b;\n\n/* two\nlines */\nimpl Shop {\n    // opens it\n    fn open() {\n        one();\n    }\n\n    fn close() {}\n}";
    fn world(text: &str, late: Option<&str>, pieces: &[(usize, &str)]) -> World {
        let mut map = Map::default();
        let late = late.map(|text| Arc::new(Late { why: String::new(), line: 1, old: Vec::new(), shift: Vec::new(), text: text.into() }));
        map.files.push(File { path: "a.rs".into(), folder: "src".into(), name: "a.rs".into(), note: String::new(), late });
        for &(line, code) in pieces { let mut one = tile(code, None); one.line = line; map.tiles.push(one); }
        World::new(map.checked(), Arc::new(Texts::from([("a.rs".into(), text.into())])))
    }
    fn shown(text: &Text, world: &World) -> Vec<String> {
        (0..text.rows.len()).map(|n| { let (shift, parts) = text.parts(world, n); parts.iter().fold(String::new(), |line, p| format!("{line:<0$}{1}", p.at + shift, p.text)) }).collect()
    }
    fn text(world: &World, now: &str) -> Text { Text::new(world, "a.rs", &Buffer::new(now)) }
    const OPEN: (usize, &str) = (6, "// opens it\nfn open() {\n    one();\n}");

    #[test]
    fn it_is_the_file_and_knows_its_boxes() {
        let world = world(SHOP, None, &[OPEN, (11, "fn close() {}")]);
        let it = text(&world, SHOP);
        assert_eq!(shown(&it, &world), SHOP.lines().collect::<Vec<_>>());
        assert_eq!((it.piece(4), it.piece(5), it.piece(7), it.piece(10)), (None, Some((0, 0)), Some((0, 2)), Some((1, 0))));
        assert_eq!((it.near(0), it.near(9), it.near(11), it.near(999)), (Some((0, 0)), Some((1, 0)), Some((1, 0)), Some((1, 0))));
        assert_eq!((it.line_of(&world, (0, 2)), it.line_of(&world, (1, 0))), (7, 10));
        // a comment of two lines is one comment
        assert_eq!(it.parts(&world, 3).1[0].color, COMMENT);
        assert!(Text::new(&world, "b.rs", &Buffer::new("a")).file.is_none());
    }

    #[test]
    fn tabs_and_wide_letters_are_as_wide_as_they_look() {
        let code = "\tfn a() {\n\t\tone(\"x\ty\");\n\t}";
        let world = world(code, None, &[(1, "fn a() {\n\tone(\"x\ty\");\n}")]);
        let it = text(&world, code);
        assert_eq!(shown(&it, &world), ["    fn a() {", "        one(\"x  y\");", "    }"]);
        assert_eq!((it.piece(1), it.wide), (Some((0, 1)), 20));
        assert_eq!(text(&world, "let 漢 = 1;").parts(&world, 0).1.last().unwrap().at, 10);
    }

    // it doesn't parse: you see what's there, not how the map still has it
    #[test]
    fn broken_code_is_what_it_is() {
        let now = SHOP.replace("one();", "one(((");
        let world = world(SHOP, Some(&now), &[OPEN]);
        let it = text(&world, &now);
        assert_eq!(shown(&it, &world), now.lines().collect::<Vec<_>>());
        assert_eq!((it.piece(6), it.piece(7), it.near(7)), (Some((0, 1)), None, Some((0, 3))));
    }

    #[test]
    fn what_you_didnt_save_yet_still_knows_its_boxes() {
        let world = world(SHOP, None, &[OPEN, (11, "fn close() {}")]);
        let it = text(&world, &format!("// new\n{}", SHOP.replace("one();", "two();")));
        assert_eq!((it.piece(7), it.piece(8), it.near(8), it.piece(9), it.piece(11)), (Some((0, 1)), None, Some((0, 3)), Some((0, 3)), Some((1, 0))));
        assert_eq!((it.now(6), it.now(7), it.line_of(&world, (1, 0))), (7, 8, 11));
    }

    #[test]
    fn a_piece_is_shown_the_way_it_is_now() {
        let world = world(SHOP, None, &[OPEN, (11, "fn close() {}")]);
        let it = text(&world, SHOP);
        assert!(it.spans.len() == 2 && it.spans.iter().all(|s| it.draft(&world, &Buffer::new(SHOP), s).is_none()));
        let now = SHOP.replace("one();", "two();\n\n  x");
        let (it, now) = (text(&world, &now), Buffer::new(&now));
        let draft = it.draft(&world, &now, &it.spans[0]).unwrap();
        let rows: Vec<(String, Option<usize>)> = draft.rows.iter().map(|r| (r.parts.iter().fold(String::new(), |l, p| format!("{l:<0$}{1}", p.at, p.text)), r.known)).collect();
        assert_eq!(rows, [("// opens it".into(), Some(0)), ("fn open() {".into(), Some(1)), ("    two();".into(), None), (String::new(), None), ("x".into(), None), ("}".into(), Some(3))]);
        assert!(draft.wide == 11 && it.draft(&world, &now, &it.spans[1]).is_none());
    }

    #[test]
    fn it_is_what_it_was_again() {
        let world = world(SHOP, None, &[OPEN, (11, "fn close() {}")]);
        let (mut doc, mut on, mut it) = (Doc::new(Buffer::new(SHOP)), Cursors::default(), text(&world, SHOP));
        let mut tell = |doc: &mut Doc, on: &mut Cursors, what: &dyn Fn(&mut Pen)| { what(&mut Pen { doc, on, now: 0.0 }); for change in doc.news() { it.change(&world, &doc.text, &change); } it.draft(&world, &doc.text, &it.spans[0]).map(|d| d.rows.iter().map(|r| r.known).collect::<Vec<_>>()) };
        let end = SHOP.find("one();").unwrap() + 6;
        // a new line behind `one();`, and that one is still the same
        assert_eq!(tell(&mut doc, &mut on, &|p| { p.put(end, end); p.enter(); }), Some(vec![Some(0), Some(1), Some(2), None, Some(3)]));
        assert_eq!(tell(&mut doc, &mut on, &|p| { p.undo(true); }), None);
        assert_eq!(tell(&mut doc, &mut on, &|p| { p.put(end, end); p.typed("x"); }), Some(vec![Some(0), Some(1), None, Some(3)]));
        assert_eq!(tell(&mut doc, &mut on, &|p| p.erase(false)), None);
    }

    // Whatever you type, wherever: the same colors as when all of it is colored again
    #[test]
    fn typing_only_colors_what_is_different() {
        let world = world(SHOP, None, &[OPEN, (11, "fn close() {}")]);
        let words = ["/*", "*/", "\"", "x", "\n", "// ", "fn b() {\n    c\n}\n", "ă\t"];
        let mut state = 99u64;
        let mut next = |most: usize| { state ^= state << 13; state ^= state >> 7; state ^= state << 17; (state >> 20) as usize % most.max(1) };
        for round in 0..150 {
            let (mut doc, mut on) = (Doc::new(Buffer::new(SHOP)), Cursors::default());
            let mut it = text(&world, SHOP);
            for step in 0..25 {
                let long = doc.text.all().len();
                let (a, b) = (doc.text.safe(next(long + 1)), doc.text.safe(next(long + 1)));
                let mut p = Pen { doc: &mut doc, on: &mut on, now: 0.0 };
                match next(9) { 0 => p.put(a, (b).min(a + 30)), 1 => p.add(a, a), 2 => p.erase(false), 3 => p.move_lines(true), 4 => p.comment(), 5 => { p.undo(next(3) > 0); } _ => { p.put(a, a); p.write(words[next(words.len())], crate::edit::How::Typed); } }
                on.fit(&doc.text);
                // one at a time, the way they happened
                let news = doc.news();
                let mut before = doc.text.clone();
                for change in news.iter().rev() { before.apply(&change.back()); }
                for change in &news { before.apply(change); it.change(&world, &before, change); }
                assert_eq!(shown(&it, &world), shown(&text(&world, doc.text.all()), &world), "round {round}, step {step}");
                // on the map each piece is exactly what's written there
                assert!(it.spans.len() == 2 && it.spans[0].range.end <= it.spans[1].range.start, "{:?}", it.spans.iter().map(|s| s.range.clone()).collect::<Vec<_>>());
                for span in &it.spans {
                    let Some(draft) = it.draft(&world, &doc.text, span) else { continue };
                    let words = |t: &str| t.replace([' ', '\t'], "");
                    let on_map: Vec<String> = draft.rows.iter().map(|r| words(&r.parts.iter().map(|p| p.text.as_str()).collect::<String>())).collect();
                    assert_eq!(on_map, doc.text.all()[span.range.clone()].split('\n').map(words).collect::<Vec<_>>(), "round {round}, step {step}");
                }
                let colors = |it: &Text| (0..it.rows.len()).map(|n| { let (_, parts) = it.parts(&world, n); let mut out: Vec<usize> = Vec::new(); for p in parts { out.extend(std::iter::repeat_n(p.color, p.text.chars().count())); } out }).collect::<Vec<_>>();
                let (one, two) = (colors(&it), colors(&text(&world, doc.text.all())));
                for (n, (a, b)) in one.iter().zip(&two).enumerate() { if a != b { assert!(it.rows[n].was != text(&world, doc.text.all()).rows[n].was || it.rows[n].piece.is_none(), "round {round}, step {step}, line {n} {:?}:\n{a:?}\n{b:?}", doc.text.line(n)); } }
            }
        }
    }
}
