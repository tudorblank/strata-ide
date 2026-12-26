use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, DefaultHasher, Hash, Hasher};
use std::io::ErrorKind;
use std::path::Path;

use crate::places;
use crate::view::layout::Own;
use crate::yours::sticky::Note;

// The `.strata` folder in a project: what you make there and others can see. It's the only thing Strata writes in a project.
//
// Each note is a file of its own. Git merges files, so two people only get in each other's way when they change the same note.
// One file with all of them went wrong in two of three merges we tried
//
// Anybody can have written what's in there. So it's only words and numbers, never something to run, and never outside this folder

const FIRST: &str = "strata note "; // and then a number. A newer Strata can write more than we know
const VERSION: u32 = 1;
const LONG: u64 = 200_000; // bytes of one note
const MANY: usize = 5000; // notes
const BIG: u64 = 20_000_000; // bytes, with where all boxes are

pub type Boxes = (HashMap<String, Own>, HashMap<String, Own>); // without the tests, and with them

#[derive(Clone, Default)]
pub struct Shared {
    pub notes: Vec<Note>,
    pub boxes: Option<Boxes>, // somebody shared where theirs are
    pub odd: HashSet<String>, // notes we can't read. We never touch those
}

// is that a real folder? A link could lead out of the project
fn folder(path: &Path) -> Result<bool, String> {
    match path.symlink_metadata() {
        Ok(about) if about.is_dir() => Ok(true),
        Ok(_) => Err(format!("{} isn’t a folder", path.display())),
        Err(why) if why.kind() == ErrorKind::NotFound => Ok(false),
        Err(why) => Err(format!("{}: {why}", path.display())),
    }
}

// Err: we don't know what's in there. That's something else than nothing
pub fn read(root: &Path) -> Result<Shared, String> {
    let mut it = Shared::default();
    if !root.is_dir() { return Err(format!("{} isn’t there anymore", root.display())) }
    let home = places::shared(root);
    if !folder(&home)? { return Ok(it) }
    if folder(&home.join("notes"))? {
        let trouble = |why: std::io::Error| format!("{}: {why}", home.join("notes").display());
        for file in std::fs::read_dir(home.join("notes")).map_err(trouble)? {
            let file = file.map_err(trouble)?;
            let name = file.file_name();
            let Some(id) = name.to_str().and_then(|n| n.strip_suffix(".txt")).filter(|id| fine(id)) else { continue };
            let about = file.metadata(); // of a link: about the link itself
            if about.as_ref().is_err_and(|why| why.kind() == ErrorKind::NotFound) { continue } // it's just gone
            let about = about.map_err(trouble)?;
            let bytes = if about.is_file() && about.len() <= LONG && it.notes.len() < MANY { std::fs::read(file.path()) } else { it.odd.insert(id.into()); continue };
            match bytes {
                Ok(bytes) => match String::from_utf8(bytes).ok().and_then(|text| from_text(id, &text)) { Some(note) => it.notes.push(note), None => { it.odd.insert(id.into()); } },
                Err(why) if why.kind() == ErrorKind::NotFound => {}
                Err(why) => return Err(trouble(why)),
            }
        }
    }
    it.notes.sort_by(|a, b| a.id.cmp(&b.id));
    let boxes = home.join("boxes.txt");
    if boxes.symlink_metadata().is_ok_and(|about| about.is_file() && about.len() <= BIG) {
        it.boxes = Some(from_rows(&String::from_utf8_lossy(&std::fs::read(&boxes).map_err(|why| format!("{}: {why}", boxes.display()))?)));
    }
    Ok(it)
}

// Only what's different from what's there now. true: this is the first time there's something in that folder
pub fn write(root: &Path, there: &Shared, notes: &[Note]) -> Result<bool, String> {
    let home = places::shared(root).join("notes");
    let new: Vec<&Note> = notes.iter().filter(|n| fine(&n.id) && !there.odd.contains(&n.id) && !there.notes.contains(n)).collect();
    let first = !new.is_empty() && !folder(&places::shared(root))?;
    if !new.is_empty() { ready(root)?; folder(&home)?; }
    for note in new {
        let file = home.join(format!("{}.txt", note.id));
        places::keep(&file, &to_text(note)).map_err(|why| format!("{}: {why}", file.display()))?;
    }
    for old in there.notes.iter().filter(|o| !notes.iter().any(|n| n.id == o.id)) { remove(&home.join(format!("{}.txt", old.id)))?; }
    tidy(root);
    Ok(first)
}
pub fn write_boxes(root: &Path, boxes: Option<&Boxes>) -> Result<(), String> {
    let file = places::shared(root).join("boxes.txt");
    match boxes {
        Some(boxes) => { ready(root)?; places::keep(&file, &to_rows(boxes)).map_err(|why| format!("{}: {why}", file.display())) }
        None => { remove(&file)?; tidy(root); Ok(()) }
    }
}

// The project has to be there: it's never made again because of a note
fn ready(root: &Path) -> Result<(), String> {
    let home = places::shared(root);
    if folder(&home)? { return Ok(()) }
    std::fs::create_dir(&home).map_err(|why| format!("{}: {why}", home.display()))
}
fn remove(file: &Path) -> Result<(), String> {
    match std::fs::remove_file(file) { Err(why) if why.kind() != ErrorKind::NotFound => Err(format!("{}: {why}", file.display())), _ => Ok(()) }
}
// nothing in there anymore? Then the folders go too. With something in it this does nothing
fn tidy(root: &Path) { let home = places::shared(root); let _ = std::fs::remove_dir(home.join("notes")); let _ = std::fs::remove_dir(home); }

// --- a note, as a file. You can read it, and git can too:
//
//   strata note 1
//   on src/cart.rs/Cart
//   on src/cart.rs
//   at 12 30
//   size 230 0
//   zoom 1
//   color 2
//
//   Everything from here on is the note

fn fine(id: &str) -> bool { (1..=40).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') }
pub fn new_id() -> String { format!("{:012x}", std::hash::RandomState::new().hash_one(std::time::SystemTime::now()) >> 16) }
// The same note changed in two ways: this is what one of them is called from then on. It's always the same for the same words
fn other_id(note: &Note) -> String { let mut hash = DefaultHasher::new(); (&note.id, &note.text).hash(&mut hash); format!("{:012x}", hash.finish() >> 16) }

fn to_text(note: &Note) -> String {
    let mut out = format!("{FIRST}{VERSION}\n");
    for key in note.on.iter().filter(|k| !k.contains('\n')) { out += &format!("on {key}\n"); }
    out + &format!("at {} {}\nsize {} {}\nzoom {}\ncolor {}\n\n{}\n", note.x, note.y, note.wide, note.high, note.k, note.ink, note.text)
}

// None: that's not a note, or a newer Strata wrote it
fn from_text(id: &str, text: &str) -> Option<Note> {
    let text = text.replace("\r\n", "\n"); // git on Windows
    let (first, mut rest) = text.split_once('\n')?;
    if first.strip_prefix(FIRST)?.trim().parse::<u32>().ok()? != VERSION { return None }
    let mut note = Note { id: id.into(), ..Note::default() };
    loop {
        let (line, after) = rest.split_once('\n').unwrap_or((rest, ""));
        rest = after;
        if line.trim().is_empty() { break }
        let (what, words) = line.split_once(' ').unwrap_or((line, ""));
        let mut numbers = words.split(' ').filter_map(|n| n.parse::<f64>().ok());
        let mut next = || numbers.next().unwrap_or(f64::NAN); // `repair` knows what to do with that
        match what {
            "on" => if !note.on.iter().any(|k| k == words) { note.on.push(words.into()); },
            "at" => (note.x, note.y) = (next(), next()),
            "size" => (note.wide, note.high) = (next(), next()),
            "zoom" => note.k = next(),
            "color" => note.ink = words.parse().unwrap_or(0),
            _ => {} // like <<<<<<<, when git couldn't merge it. The last one counts then
        }
    }
    note.text = rest.strip_suffix('\n').unwrap_or(rest).into();
    note.repair();
    Some(note)
}

// --- where boxes are. One on each line, always in the same order

fn to_rows(boxes: &Boxes) -> String {
    let short = |n: f64| serde_json::Number::from_f64(short(n)).unwrap_or(0.into());
    let mut rows = Vec::new();
    for (map, all) in [("map", &boxes.0), ("with tests", &boxes.1)] {
        for (key, own) in all {
            rows.push(serde_json::json!([map, key, short(own.header)]).to_string());
            rows.extend(own.rows().map(|(name, at)| serde_json::json!([map, key, name, at.map(short)]).to_string()));
        }
    }
    rows.sort();
    rows.iter().fold(String::from("strata boxes 1\n"), |out, row| out + row + "\n")
}
fn from_rows(text: &str) -> Boxes {
    let mut boxes = Boxes::default();
    if text.lines().next() != Some("strata boxes 1") { return boxes }
    // a line that's something else doesn't count, like those git puts around what it couldn't merge
    for row in text.lines().filter_map(|l| serde_json::from_str::<Vec<serde_json::Value>>(l).ok()) {
        let [Some(map), Some(key)] = [0, 1].map(|n| row.get(n).and_then(|v| v.as_str())) else { continue };
        let own = (if map == "map" { &mut boxes.0 } else { &mut boxes.1 }).entry(key.to_string()).or_default();
        match (&row[2..], row.get(2).and_then(|v| v.as_f64())) {
            ([_], Some(header)) => own.header = header,
            ([name, at], _) => if let (Some(name), Ok(at)) = (name.as_str(), serde_json::from_value(at.clone())) { own.set(name, at); },
            _ => {}
        }
    }
    crate::view::layout::check(&mut boxes.0);
    crate::view::layout::check(&mut boxes.1);
    boxes
}

// 12.583333333333334 -> 12.5833. Nobody sees the rest, and it's in every line git shows
pub fn short(n: f64) -> f64 { format!("{n:.5e}").parse().unwrap_or(n) }

// --- two people

// `base`: how the notes were when you last saw the project. Then you changed some, and somebody else did too. true: both of you wrote
// something else in the same note. Then you have both: nobody's words are ever thrown away
pub fn merge(base: &[Note], mine: &[Note], there: &Shared) -> (Vec<Note>, bool) {
    let find = |list: &[Note], id: &str| list.iter().find(|n| n.id == id).cloned();
    let (mut out, mut copies) = (Vec::new(), Vec::new());
    for m in mine {
        let (was, theirs) = (find(base, &m.id), find(&there.notes, &m.id));
        match (was, theirs) {
            // a file we can't read has that name now, so this one needs another
            _ if there.odd.contains(&m.id) => if find(base, &m.id).as_ref() != Some(m) { copies.push(Note { id: other_id(m), ..m.clone() }); },
            (Some(was), None) if was == *m => {} // they threw it away
            (_, None) => out.push(m.clone()),
            (Some(was), Some(t)) if was == *m => out.push(t),
            (was, Some(t)) if t.text == m.text || was.as_ref().is_some_and(|w| w.text == t.text) => out.push(m.clone()),
            (Some(was), Some(t)) if was.text == m.text => out.push(Note { text: t.text, ..m.clone() }), // you moved it, they wrote in it
            (_, Some(t)) => {
                out.push(t);
                let copy = Note { id: other_id(m), x: short(m.x + 24.0 * m.k), y: short(m.y + 24.0 * m.k), ..m.clone() };
                if !mine.iter().chain(&there.notes).any(|n| n.id == copy.id) { copies.push(copy); }
            }
        }
    }
    let clash = !copies.is_empty();
    // new ones, and those you threw away while they wrote something in it
    let more = there.notes.iter().filter(|t| !mine.iter().any(|m| m.id == t.id) && find(base, &t.id).as_ref() != Some(t));
    out.extend(more.cloned());
    out.extend(copies);
    (out, clash)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: &str, text: &str) -> Note { let mut n = Note { id: id.into(), text: text.into(), on: vec!["src/a b.rs/impl X for Y<'_>".into(), "src/a b.rs".into()], x: 12.5833, y: -30.0, k: 0.0123, wide: 230.0, high: 0.0, ink: 2 }; n.repair(); n }
    fn there(notes: &[Note]) -> Shared { Shared { notes: notes.to_vec(), ..Shared::default() } }
    fn place(name: &str) -> std::path::PathBuf { let p = std::env::temp_dir().join(format!("strata-shared-{name}-{}", std::process::id())); let _ = std::fs::remove_dir_all(&p); std::fs::create_dir_all(&p).unwrap(); p }

    #[test]
    fn a_note_survives_its_file() {
        for text in ["one", "", "two\nlines\n", "\n\nstarts empty", "strata note 1\non x\n\nin a note", "é 漢字 🦀\ttab", "<<<<<<< mine\n=======\n>>>>>>> yours", "  spaces  "] {
            let one = note("a1", text);
            assert_eq!(from_text("a1", &to_text(&one)), Some(one.clone()), "{text:?}");
            assert_eq!(from_text("a1", &to_text(&one).replace('\n', "\r\n")).map(|n| n.text), Some(text.to_string()), "Windows");
        }
        assert!(["", "hello", "strata note 2\non x\n\nnewer", "strata note x\n"].iter().all(|t| from_text("a", t).is_none()));
        // strange numbers, and what git leaves when it can't merge
        let odd = from_text("a", "strata note 1\nat NaN 1e300\nzoom -1\nwhat is this\n<<<<<<< x\nsize 300 0\n=======\nsize 400 0\n>>>>>>> y\ncolor 9999999999999999999999\n\nhi").unwrap();
        assert!(odd.text == "hi" && odd.x.is_finite() && odd.k == 1.0 && odd.wide == 400.0);
    }

    #[test]
    fn writes_only_what_changed() {
        let root = place("write");
        let (a, b) = (note("a", "one"), note("b", "two"));
        assert_eq!(write(&root, &Shared::default(), &[]), Ok(false));
        assert!(!places::shared(&root).exists()); // nothing to say, nothing in your project
        assert_eq!(write(&root, &Shared::default(), &[a.clone(), b.clone()]), Ok(true));
        let now = read(&root).unwrap();
        assert_eq!(now.notes, [a.clone(), b.clone()]);
        let time = |id: &str| places::shared(&root).join(format!("notes/{id}.txt")).metadata().unwrap().modified().unwrap();
        let before = time("b");
        std::thread::sleep(std::time::Duration::from_millis(20));
        let a = Note { text: "else".into(), ..a };
        assert_eq!(write(&root, &now, &[b.clone(), a.clone()]), Ok(false));
        assert_eq!(before, time("b"));
        // what we can't read isn't touched, also not when it's all thrown away
        std::fs::write(places::shared(&root).join("notes/c.txt"), "strata note 7\nfrom later").unwrap();
        std::fs::write(places::shared(&root).join("notes/README.md"), "mine").unwrap();
        let now = read(&root).unwrap();
        assert!(now.notes == [a, b] && now.odd.contains("c"));
        write(&root, &now, &[note("c", "not over that one")]).unwrap();
        assert_eq!(std::fs::read_to_string(places::shared(&root).join("notes/c.txt")).unwrap(), "strata note 7\nfrom later");
        for name in ["c.txt", "README.md"] { std::fs::remove_file(places::shared(&root).join("notes").join(name)).unwrap(); }
        write(&root, &read(&root).unwrap(), &[]).unwrap();
        assert!(!places::shared(&root).exists());
        // the project is gone: that's no reason to throw notes away, or to make it again
        std::fs::remove_dir_all(&root).unwrap();
        assert!(read(&root).is_err() && write(&root, &Shared::default(), &[note("a", "x")]).is_err() && !root.exists());
    }

    #[cfg(unix)]
    #[test]
    fn never_leaves_the_project() {
        let (root, away) = (place("link"), place("away"));
        std::fs::write(away.join("secret.txt"), "strata note 1\n\nsecret").unwrap();
        std::os::unix::fs::symlink(&away, places::shared(&root)).unwrap();
        assert!(read(&root).is_err() && write(&root, &Shared::default(), &[note("a", "x")]).is_err() && write_boxes(&root, Some(&Boxes::default())).is_err());
        std::fs::remove_file(places::shared(&root)).unwrap();
        std::fs::create_dir(places::shared(&root)).unwrap();
        std::os::unix::fs::symlink(&away, places::shared(&root).join("notes")).unwrap();
        assert!(read(&root).is_err() && write(&root, &Shared::default(), &[note("a", "x")]).is_err());
        std::fs::remove_file(places::shared(&root).join("notes")).unwrap();
        std::fs::create_dir(places::shared(&root).join("notes")).unwrap();
        std::os::unix::fs::symlink(away.join("secret.txt"), places::shared(&root).join("notes/s.txt")).unwrap();
        let it = read(&root).unwrap();
        assert!(it.notes.is_empty() && it.odd.contains("s"));
        assert_eq!(std::fs::read_dir(&away).unwrap().count(), 1);
        for p in [root, away] { std::fs::remove_dir_all(p).unwrap(); }
    }

    #[test]
    fn boxes_survive_their_file() {
        let root = place("boxes");
        let mut own = Own::default();
        own.header = 12.0;
        own.set("src/a \"b\".rs", [1.0, -2.5, 300.0, 40.0, 1.25]);
        own.set("x\ty", [0.0, 0.0, 1.0, 1.0, 1.0]);
        let boxes = (HashMap::from([(String::new(), own.clone())]), HashMap::from([("shop".to_string(), own)]));
        write_boxes(&root, Some(&boxes)).unwrap();
        assert!(read(&root).unwrap().boxes == Some(boxes.clone()));
        let text = to_rows(&boxes);
        assert_eq!(text, to_rows(&from_rows(&text)));
        let torn = text.replacen('\n', "\n<<<<<<< HEAD\n[1,2\n[\"map\"]\n[\"map\",\"\",\"far\",[1e99,0,1,1,1]]\n", 1);
        assert!(from_rows(&torn) == boxes);
        write_boxes(&root, None).unwrap();
        assert!(read(&root).unwrap().boxes.is_none() && !places::shared(&root).exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn two_people_and_one_note() {
        let (was, x, y) = (note("a", "was"), note("a", "mine"), note("a", "theirs"));
        let far = Note { x: 99.0, ..was.clone() };
        let one = |mine: &[Note], theirs: &[Note]| merge(std::slice::from_ref(&was), mine, &there(theirs));
        assert_eq!(one(&[x.clone()], &[was.clone()]), (vec![x.clone()], false));
        assert_eq!(one(&[was.clone()], &[y.clone()]), (vec![y.clone()], false));
        assert_eq!(one(&[was.clone()], &[]), (vec![], false)); // thrown away
        assert_eq!(one(&[], &[was.clone()]), (vec![], false));
        assert_eq!(one(&[x.clone()], &[]), (vec![x.clone()], false)); // but not if somebody wrote in it
        assert_eq!(one(&[], &[y.clone()]), (vec![y.clone()], false));
        assert_eq!(one(&[far.clone()], &[y.clone()]).0, [Note { x: 99.0, ..y.clone() }]);
        assert_eq!(one(&[x.clone()], &[far.clone()]).0, [x.clone()]);
        let (both, clash) = one(&[x], &[y]);
        assert!(clash && both.len() == 2 && both[0].text == "theirs" && both[1].text == "mine" && both[1].id != "a");
    }

    // Whatever two people do: words that somebody wrote are still there, and looking again changes nothing
    #[test]
    fn nobody_loses_a_word() {
        let mut seed = 7u64;
        let mut next = |n: u64| { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (seed >> 33) % n };
        for round in 0..3000 {
            let base: Vec<Note> = (0..next(5)).map(|n| note(&format!("n{n}"), &format!("base {n}"))).collect();
            let mut side = |who: &str| {
                let mut list = base.clone();
                for turn in 0..next(5) {
                    let at = next(6) as usize;
                    match next(4) {
                        0 => list.push(note(&format!("{who}{turn}"), &format!("{who} new {turn}"))),
                        1 if at < list.len() => { list.remove(at); }
                        2 if at < list.len() => list[at].text = format!("{who} wrote {turn}"),
                        _ if at < list.len() => list[at].x = next(50) as f64,
                        _ => {}
                    }
                }
                list
            };
            let (mine, theirs) = (side("x"), side("y"));
            let (all, clash) = merge(&base, &mine, &there(&theirs));
            for n in mine.iter().chain(&theirs).filter(|n| !base.iter().any(|b| b.text == n.text)) { assert!(all.iter().any(|a| a.text == n.text), "{round}: {} is gone", n.text); }
            let mut ids: Vec<&str> = all.iter().map(|n| n.id.as_str()).collect();
            ids.sort();
            ids.dedup();
            assert_eq!(ids.len(), all.len(), "{round}");
            // now you've seen theirs, and nothing happens again
            assert_eq!(merge(&theirs, &all, &there(&theirs)), (all.clone(), false), "{round}: {clash}");
        }
    }
}
