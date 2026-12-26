use crate::map::code::{plain, Part};
use crate::map::world::World;

// A whole file as text: every line exactly as it is on the disk, and for each line which piece of the map it is. So a line knows
// its box, and a box its line

const TAB: usize = 4;

type Place = (usize, usize); // a tile, and a line of it

pub struct Text {
    pub file: usize, // of the map
    pub wide: usize, // letters in its longest line
    lines: Vec<String>, // never empty
    rows: Vec<Row>,
}
// `shift`: a box starts at the left, and in the file it's further in. `own`: colored here, because the map doesn't have this line
struct Row { piece: Option<Place>, shift: usize, own: Option<Vec<Part>> }

impl Text {
    // None: that file isn't on the map
    pub fn new(world: &World, path: &str) -> Option<Self> {
        let map = &world.map;
        let file = map.files.iter().position(|f| f.path == path)?;
        // something in it can't be read right now? Then the map still has the old one, and this is what you're typing
        let whole = match &map.files[file].late { Some(late) => &late.text, None => world.texts.get(path)? };
        let mut lines: Vec<String> = whole.trim_start_matches('\u{feff}').lines().map(String::from).collect();
        if lines.is_empty() { lines.push(String::new()); }
        let mut rows: Vec<Row> = lines.iter().map(|_| Row { piece: None, shift: 0, own: None }).collect();
        for (id, tile) in map.tiles.iter().enumerate().filter(|(_, t)| t.file == file) {
            for (n, code) in tile.code.iter().enumerate() {
                let at = (tile.line + n).saturating_sub(1);
                // only if it really is that line: next to something broken it can be another one
                let Some(space) = lines.get(at).and_then(|l| l.trim_end().strip_suffix(code.as_str())).filter(|s| s.trim().is_empty()) else { continue };
                rows[at] = Row { piece: Some((id, n)), shift: columns(space, 0), own: None };
            }
        }
        // what's between the boxes: `use`, `mod`, `impl`, and comments. Together, because a comment can be more than one line
        let mut at = 0;
        while at < rows.len() {
            let many = rows[at..].iter().take_while(|r| r.piece.is_none()).count();
            for (n, parts) in plain(&lines[at..at + many]).into_iter().enumerate() { rows[at + n].own = Some(parts); }
            at += many.max(1);
        }
        for (row, line) in rows.iter_mut().zip(&lines).filter(|(_, l)| l.contains('\t')) {
            let cut = row.piece.map_or(0, |(tile, n)| line.trim_end().chars().count() - map.tiles[tile].code[n].chars().count());
            let parts = match (row.own.take(), row.piece) { (Some(own), _) => own, (None, Some((tile, n))) => world.parts(tile)[n].clone(), _ => Vec::new() };
            (row.own, row.shift) = (Some(spread(parts, line, cut)), 0);
        }
        Some(Self { file, wide: lines.iter().map(|l| columns(l, 0)).max().unwrap_or(0), lines, rows })
    }

    pub fn len(&self) -> usize { self.lines.len() }
    // its colored parts, and how many columns further to the right they are
    pub fn parts<'a>(&'a self, world: &'a World, line: usize) -> (usize, &'a [Part]) {
        let Some(row) = self.rows.get(line) else { return (0, &[]) };
        match (&row.own, row.piece) { (Some(own), _) => (row.shift, own), (None, Some((tile, n))) => (row.shift, &world.parts(tile)[n]), _ => (0, &[]) }
    }
    pub fn piece(&self, line: usize) -> Option<Place> { self.rows.get(line)?.piece }
    pub fn shift(&self, line: usize) -> usize { self.rows.get(line).map_or(0, |r| r.shift) }
    // A line between two boxes belongs to the next one: usually it's about that. After the last one, to the last one
    pub fn near(&self, line: usize) -> Option<Place> {
        let line = line.min(self.rows.len() - 1);
        self.rows[line..].iter().find_map(|r| r.piece).or_else(|| self.rows[..line].iter().rev().find_map(|r| r.piece))
    }
    pub fn line_of(&self, world: &World, (tile, line): Place) -> usize { (world.map.tiles[tile].line + line).saturating_sub(1).min(self.lines.len() - 1) }

    // where this line is in a newer text of the same file
    pub fn after(&self, newer: &Self, line: usize) -> usize {
        let (old, new) = (&self.lines, &newer.lines);
        let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        if line < start { return line }
        let end = old[start..].iter().rev().zip(new[start..].iter().rev()).take_while(|(a, b)| a == b).count();
        // below everything that changed, or in the middle of it
        if line >= old.len() - end { line + new.len() - old.len() } else { line.min(new.len() - end).min(new.len() - 1) }
    }
}

// how wide this is, if it starts in that column
fn columns(text: &str, from: usize) -> usize { text.chars().fold(from, |at, c| at + if c == '\t' { TAB - at % TAB } else { 1 }) - from }

// With tabs, a letter's number isn't its column. `cut`: that many letters of the line aren't in the parts
fn spread(parts: Vec<Part>, line: &str, cut: usize) -> Vec<Part> {
    let mut at = vec![0];
    for c in line.chars() { let last = at[at.len() - 1]; at.push(last + if c == '\t' { TAB - last % TAB } else { 1 }); }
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
    use crate::map::data::{tests::tile, File, Late, Map, Texts};

    const SHOP: &str = "use a::b;\n\n/* two\nlines */\nimpl Shop {\n    // opens it\n    fn open() {\n        one();\n    }\n\n    fn close() {}\n}\n";
    fn world(text: &str, late: Option<&str>, pieces: &[(usize, &str)]) -> World {
        let mut map = Map::default();
        let late = late.map(|text| Arc::new(Late { why: String::new(), line: 1, old: Vec::new(), shift: Vec::new(), text: text.into() }));
        map.files.push(File { path: "a.rs".into(), folder: "src".into(), name: "a.rs".into(), note: String::new(), late });
        for &(line, code) in pieces { let mut one = tile(code, None); one.line = line; map.tiles.push(one); }
        World::new(map.checked(), Arc::new(Texts::from([("a.rs".into(), text.into())])))
    }
    fn shown(text: &Text, world: &World) -> Vec<String> {
        (0..text.len()).map(|n| { let (shift, parts) = text.parts(world, n); parts.iter().fold(String::new(), |line, p| format!("{line:<0$}{1}", p.at + shift, p.text)) }).collect()
    }
    const OPEN: (usize, &str) = (6, "// opens it\nfn open() {\n    one();\n}");

    #[test]
    fn it_is_the_file_and_knows_its_boxes() {
        let world = world(SHOP, None, &[OPEN, (11, "fn close() {}")]);
        let text = Text::new(&world, "a.rs").unwrap();
        assert_eq!(shown(&text, &world), SHOP.lines().collect::<Vec<_>>());
        assert_eq!((text.piece(4), text.piece(5), text.piece(7), text.piece(10)), (None, Some((0, 0)), Some((0, 2)), Some((1, 0))));
        assert_eq!((text.near(0), text.near(9), text.near(11), text.near(999)), (Some((0, 0)), Some((1, 0)), Some((1, 0)), Some((1, 0))));
        assert_eq!((text.line_of(&world, (0, 2)), text.line_of(&world, (1, 0))), (7, 10));
        // a comment of two lines is one comment
        assert_eq!(text.parts(&world, 3).1[0].color, crate::map::code::COMMENT);
        assert!(Text::new(&world, "b.rs").is_none());
    }

    #[test]
    fn tabs_are_as_wide_as_they_look() {
        let code = "\tfn a() {\n\t\tone(\"x\ty\");\n\t}\n";
        let world = world(code, None, &[(1, "fn a() {\n\tone(\"x\ty\");\n}")]);
        let text = Text::new(&world, "a.rs").unwrap();
        assert_eq!(shown(&text, &world), ["    fn a() {", "        one(\"x  y\");", "    }"]);
        assert_eq!((text.piece(1), text.wide), (Some((0, 1)), 20));
    }

    // it doesn't parse: you see what you're typing, not how the map still has it
    #[test]
    fn broken_code_is_what_it_is() {
        let now = SHOP.replace("one();", "one(((");
        let world = world(SHOP, Some(&now), &[OPEN]);
        let text = Text::new(&world, "a.rs").unwrap();
        assert_eq!(shown(&text, &world), now.lines().collect::<Vec<_>>());
        assert_eq!((text.piece(6), text.piece(7), text.near(7)), (Some((0, 1)), None, Some((0, 3))));
    }

    #[test]
    fn a_line_stays_the_same_line() {
        let text = |t: &str| Text::new(&world(t, None, &[]), "a.rs").unwrap();
        let (old, longer, other) = (text("a\nb\nc\nd"), text("a\nx\ny\nb\nc\nd"), text("a\nq\nd"));
        assert_eq!((0..4).map(|n| old.after(&longer, n)).collect::<Vec<_>>(), [0, 3, 4, 5]);
        assert_eq!((0..6).map(|n| longer.after(&old, n)).collect::<Vec<_>>(), [0, 1, 1, 1, 2, 3]);
        assert_eq!((0..4).map(|n| old.after(&other, n)).collect::<Vec<_>>(), [0, 1, 2, 2]);
        let nothing = text("");
        assert_eq!((nothing.len(), old.after(&nothing, 3), nothing.after(&old, 0), nothing.near(5)), (1, 0, 0, None));
    }
}
