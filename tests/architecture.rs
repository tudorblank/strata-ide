// Who may know whom. A part only knows the ones it has here, so nothing goes round in circles, and each one can be
// understood without what's above it. Does this test fail? Then the new `use` goes the wrong way. Usually something small lies too high:
// move that down, or give only the value that's needed. Only add a name here if you'd also draw that arrow on a whiteboard

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const MAY_KNOW: [(&str, &[&str]); 23] = [
    // these know nobody
    ("places", &[]),
    ("diff", &[]),
    ("map", &[]),
    ("draw", &[]),
    // what fits where you type, and which one comes first
    ("offers", &[]),
    // writing in a text: cursors, undo, and what each key does
    ("edit", &["diff"]),
    // how a file looks, and which line is which piece of the map
    ("text", &["diff", "map", "edit"]),
    // the files you have open, and what's on the disk. The only one that writes code
    ("opened", &["places", "map", "edit", "text"]),
    // where windows and tabs go
    ("dock", &["draw"]),
    // where a project comes from
    ("git", &["map"]),
    ("editor", &["places"]),
    ("format", &["places"]),
    ("read", &["places", "diff", "map", "git", "offers"]),
    ("changes", &["places", "diff", "map", "git", "read"]),
    ("problems", &["places", "map"]),
    ("reader", &["places", "map", "git", "offers", "read", "changes", "problems"]),
    // what you see of it
    ("view", &["map", "draw", "problems"]),
    ("ui", &["map", "draw", "view", "dock"]),
    ("yours", &["places", "map", "draw", "view", "ui", "dock"]),
    ("side", &["places", "map", "git", "draw", "offers", "problems", "view", "ui", "yours", "edit", "text", "opened", "dock"]),
    // and the ones that connect it all
    ("app", &["places", "map", "git", "offers", "editor", "format", "read", "changes", "problems", "reader", "draw", "view", "ui", "yours", "edit", "opened", "side", "dock"]),
    ("check", &["places", "map", "git", "format", "read", "changes", "problems", "reader", "draw", "view", "ui", "side", "edit", "text", "opened", "app", "dock"]),
    ("main", &["app", "read", "check"]),
];

fn source() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("src") }

fn files(folder: &Path, found: &mut Vec<PathBuf>) {
    for path in std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()) {
        if path.is_dir() { files(&path, found); } else if path.extension().is_some_and(|e| e == "rs") { found.push(path); }
    }
}

// src/read/syntax/when.rs -> read, src/ui.rs -> ui
fn part(file: &Path) -> String { file.strip_prefix(source()).unwrap().iter().next().unwrap().to_str().unwrap().trim_end_matches(".rs").into() }

// every part this code names: crate::map::data, and crate::{map, ui::Act}
fn known(code: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let name = |text: &str| text.trim_start().chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect::<String>();
    for line in code.lines().map(|l| l.split("//").next().unwrap()).collect::<Vec<_>>().join("\n").split("crate::").skip(1) {
        let Some(list) = line.strip_prefix('{') else { found.insert(name(line)); continue };
        let (mut depth, mut start) = (0, true);
        for (at, c) in list.char_indices() {
            if start && depth == 0 && !c.is_whitespace() { found.insert(name(&list[at..])); start = false; }
            match c { '{' => depth += 1, '}' if depth == 0 => break, '}' => depth -= 1, ',' if depth == 0 => start = true, _ => {} }
        }
    }
    found.remove("");
    found
}

#[test]
fn nobody_knows_more_than_they_may() {
    let mut all = Vec::new();
    files(&source(), &mut all);
    assert!(all.len() > 30, "that can't be all of them");
    let mut wrong = Vec::new();
    for file in &all {
        let own = part(file);
        let Some((_, may)) = MAY_KNOW.iter().find(|(name, _)| *name == own) else { wrong.push(format!("{own} isn't in the list")); continue };
        for other in known(&std::fs::read_to_string(file).unwrap()) {
            if other != own && !may.contains(&other.as_str()) { wrong.push(format!("{} knows {other}", file.strip_prefix(source()).unwrap().display())); }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// each one only knows those above it, so there can't be a circle
#[test]
fn the_list_goes_one_way() {
    for (n, (name, may)) in MAY_KNOW.iter().enumerate() {
        for other in *may {
            let place = MAY_KNOW.iter().position(|(o, _)| o == other).unwrap();
            assert!(place < n, "{name} may not know {other}: that one comes later");
        }
    }
}

// or the first test would be fine because it's blind
#[test]
fn it_sees_every_way_to_name_a_part() {
    let code = "use crate::map::data;\nuse crate::{ui::{Act, Leaf}, view, read::{self}};\nlet a = crate::git::head(); // crate::app\nuse serde::X;\nuse crate::{\n    side,\n    draw::ink,\n};";
    assert_eq!(known(code).into_iter().collect::<Vec<_>>(), ["draw", "git", "map", "read", "side", "ui", "view"]);
}
