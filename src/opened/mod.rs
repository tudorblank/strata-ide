use std::io::ErrorKind;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::edit::{Cursor, Cursors, Doc, How};
use crate::edit::buffer::{Buffer, Change};
use crate::edit::merge::together;
use crate::edit::pen::Pen;
use crate::map::world::World;
use crate::places;
use crate::text::Text;

// Every file you have open to write in, and the disk it comes from. This is the only part that changes your code, and only when you save.
// What it may never do is lose a letter: what you didn't save is in Strata's own folder a moment later, and a file that somebody
// else changed is never written over

const SOON: f64 = 700.0; // milliseconds until what you type is in the draft
const LATER: f64 = 8000.0; // it couldn't, so it tries again

pub struct File {
    pub path: String, // from the folder of the project
    pub doc: Doc,
    pub look: Option<Text>, // none: the map isn't there yet
    about: u64, // which version of the text that's about
    base: String, // exactly how it was on the disk, the last time we looked
    gone: bool, // it isn't there anymore
    clash: Option<String>, // somebody else changed the same lines. This is what they have
    dirty: bool, // it isn't what's on the disk
}

// what you didn't save
#[derive(Serialize, Deserialize)]
struct Draft { path: String, base: String, text: String }

#[derive(Default)]
pub struct Opened {
    list: Vec<File>,
    root: Option<PathBuf>, // none: there's only the map
    locked: bool, // nothing may be written in there
    drafts: Option<PathBuf>,
    due: Option<f64>, // when the drafts are written
    pub turns: u64, // another number: something in here isn't what it was
    pub said: Vec<(String, bool)>, // what you should know, and is it bad
}

fn name(path: &str) -> &str { path.rsplit('/').next().unwrap_or(path) }

impl File {
    fn new(path: &str, raw: String) -> Self { Self { path: path.into(), doc: Doc::new(Buffer::new(&raw)), look: None, about: 0, base: raw, gone: false, clash: None, dirty: false } }
    pub fn dirty(&self) -> bool { self.dirty }
    pub fn clashes(&self) -> bool { self.clash.is_some() }
    // Looks at all of it again. `same`: it's still the same map, so we know where its pieces went
    fn see(&mut self, world: &World, same: bool) {
        let mut look = Text::new(world, &self.path, &self.doc.text);
        if same && self.about != self.doc.version && let Some(old) = &mut self.look { for change in self.doc.fresh() { old.follow(change); } }
        if same && let Some(old) = &mut self.look { std::mem::swap(&mut look.spans, &mut old.spans); }
        (self.look, self.about) = (Some(look), self.doc.version);
    }
    fn check(&mut self) { self.dirty = self.gone || self.doc.text.raw() != self.base; }

    // the text is this now, by somebody else
    fn become_(&mut self, raw: &str, how: How, now: f64) {
        let text = self.doc.text.like(raw);
        let mut on = Cursors::one(Cursor::at(crate::edit::merge::turn(self.doc.text.all(), &text).0.first().map_or(0, |s| s.at)));
        Pen { doc: &mut self.doc, on: &mut on, now }.become_(&text, how);
    }

    // This is on the disk now. What's there to say about that?
    fn meet(&mut self, raw: String, now: f64) -> Option<(String, bool)> {
        if raw == self.base && !self.gone { self.clash = None; return None }
        self.gone = false;
        if raw == self.doc.text.raw() || !self.dirty {
            self.doc.text.end_like(&raw);
            self.become_(&raw, How::Outside, now);
            (self.base, self.clash) = (raw, None);
            self.check();
            return None
        }
        let all = |raw: &str| self.doc.text.like(raw);
        match together(&all(&self.base), self.doc.text.all(), &all(&raw)) {
            Some(both) => {
                self.become_(&both, How::Together, now);
                self.doc.text.end_like(&raw);
                (self.base, self.clash) = (raw, None);
                self.check();
                Some((format!("Somebody else changed {} too. Both are in there now, and it isn’t saved yet", name(&self.path)), false))
            }
            None if self.clash.as_ref() == Some(&raw) => None,
            None => { self.clash = Some(raw); Some((format!("Somebody else changed the same lines of {}. Choose which one stays", name(&self.path)), true)) }
        }
    }
}

impl Opened {
    // `drafts`: where what you didn't save is kept. The last time could have ended badly: then it's still in there
    pub fn new(root: PathBuf, locked: bool, drafts: Option<PathBuf>) -> Self {
        let mut it = Self { root: Some(root), locked, drafts, ..Self::default() };
        let Some(file) = &it.drafts else { return it };
        let list: Vec<Draft> = match std::fs::read_to_string(file) {
            Err(why) if why.kind() == ErrorKind::NotFound => return it,
            Err(why) => { it.said.push((format!("Strata can’t read what you didn’t save the last time: {why}"), true)); it.drafts = None; return it }
            Ok(text) => match serde_json::from_str(&text) {
                Ok(list) => list,
                // never written over: it can still have your words in it
                Err(_) => {
                    let copy = file.with_extension("broken.json");
                    let kept = std::fs::rename(file, &copy).is_ok();
                    it.said.push((format!("Strata couldn’t read what you didn’t save the last time. That file is still there, as {}", if kept { copy.display() } else { file.display() }), true));
                    if !kept { it.drafts = None; }
                    return it
                }
            },
        };
        for draft in list {
            let mut one = File::new(&draft.path, draft.base);
            one.become_(&draft.text, How::Typed, 0.0);
            one.doc.pause();
            one.check();
            if one.dirty { it.list.push(one); }
        }
        if !it.list.is_empty() { it.said.push((format!("What you didn’t save the last time is still here: {}", it.unsaved().join(", ")), false)); }
        it
    }

    pub fn all(&self) -> impl Iterator<Item = &File> { self.list.iter() }
    pub fn get(&self, path: &str) -> Option<&File> { self.list.iter().find(|f| f.path == path) }
    pub fn get_mut(&mut self, path: &str) -> Option<&mut File> { self.list.iter_mut().find(|f| f.path == path) }
    pub fn dirty(&self) -> bool { self.list.iter().any(File::dirty) }
    pub fn unsaved(&self) -> Vec<String> { self.list.iter().filter(|f| f.dirty).map(|f| name(&f.path).to_string()).collect() }
    pub fn unsaved_paths(&self) -> Vec<String> { self.list.iter().filter(|f| f.dirty).map(|f| f.path.clone()).collect() }
    pub fn full(&self, path: &str) -> Option<PathBuf> { Some(self.root.as_ref()?.join(path)) }

    // the disk knows best. No disk, like in a test? Then what the map has
    fn load(&self, world: &World, path: &str) -> std::io::Result<String> {
        match self.full(path) {
            Some(full) => std::fs::read(full).and_then(|bytes| String::from_utf8(bytes).map_err(|_| std::io::Error::new(ErrorKind::InvalidData, "it isn’t text in UTF-8"))),
            None => {
                let late = world.map.files.iter().find(|f| f.path == path).and_then(|f| f.late.as_ref()).map(|l| l.text.clone());
                late.or_else(|| world.texts.get(path).cloned()).ok_or_else(|| ErrorKind::NotFound.into())
            }
        }
    }

    // false: it can't be read, and `said` knows why
    pub fn open(&mut self, world: &World, path: &str) -> bool {
        if let Some(one) = self.list.iter_mut().find(|f| f.path == path) { if one.look.is_none() { one.see(world, false); } return true }
        match self.load(world, path) {
            Ok(raw) => { let mut one = File::new(path, raw); one.see(world, false); self.list.push(one); self.turns += 1; true }
            Err(why) => { self.said.push((format!("Can’t open {}: {why}", name(path)), true)); false }
        }
    }
    // Where you did the last thing that can be undone, or done again, and when
    pub fn last(&self, back: bool) -> Option<(String, f64)> {
        let all = self.list.iter().filter_map(|f| Some((f.path.clone(), f.doc.when(back)?)));
        if back { all.max_by(|a, b| a.1.total_cmp(&b.1)) } else { all.min_by(|a, b| a.1.total_cmp(&b.1)) }
    }
    // Nobody shows these anymore. What isn't saved stays, and what you can still undo
    pub fn only(&mut self, seen: impl Fn(&str) -> bool) { self.list.retain(|f| f.dirty || seen(&f.path) || f.doc.when(true).is_some() || f.doc.when(false).is_some()); }

    // There's a newer map, so maybe there are newer files. What the map read can be older than what you saved a moment ago: so this
    // looks at the disk itself
    pub fn renew(&mut self, world: &World, now: f64) {
        for n in 0..self.list.len() {
            let found = self.load(world, &self.list[n].path);
            let one = &mut self.list[n];
            match found {
                Ok(raw) => { let said = one.meet(raw, now); self.said.extend(said); }
                Err(why) if why.kind() == ErrorKind::NotFound => { if !std::mem::replace(&mut one.gone, true) { self.said.push((format!("{} isn’t on the disk anymore. Save it, and it’s back", name(&one.path)), true)); } one.check(); }
                Err(_) => {}
            }
            let one = &mut self.list[n];
            one.see(world, false);
        }
        self.turns += 1;
        self.touch(now);
    }

    // Something changed in this one. Gives back what, so that others who show it can follow
    pub fn changed(&mut self, world: &World, path: &str, now: f64) -> Vec<Change> {
        let Some(one) = self.get_mut(path) else { return Vec::new() };
        if one.about != one.doc.version { match (&mut one.look, one.doc.fresh()) { (Some(look), [only]) => { look.change(world, &one.doc.text, only); one.about = one.doc.version; } _ => one.see(world, true) } }
        let news = one.doc.news();
        if news.is_empty() { return news }
        one.check();
        self.turns += 1;
        self.touch(now);
        news
    }

    // --- saving

    // Ok: what there is to say about it. Err: it couldn't, and nothing is lost
    pub fn save(&mut self, world: &World, path: &str, now: f64) -> Result<(), String> {
        let Some(at) = self.list.iter().position(|f| f.path == path) else { return Ok(()) };
        if !self.list[at].dirty { return Ok(()) }
        let short = name(path).to_string();
        let trouble = |why: String| format!("Can’t save {short}: {why}");
        let Some(full) = self.full(path).filter(|_| !self.locked) else { return Err(trouble("nothing is written in this project".into())) };
        // is it still what you started from?
        match self.load(world, path) {
            Ok(raw) => { let said = self.list[at].meet(raw, now); self.said.extend(said); }
            Err(why) if why.kind() == ErrorKind::NotFound => {}
            Err(why) => return Err(trouble(why.to_string())),
        }
        if self.list[at].clash.is_some() { return Err(format!("{short} isn’t saved: somebody else changed the same lines. Choose which one stays")) }
        // the net below it, before anything happens to the file
        self.due = Some(now);
        self.write_drafts(now).map_err(trouble)?;
        let raw = self.list[at].doc.text.raw();
        places::save_code(&full, raw.as_bytes()).map_err(|why| trouble(why.to_string()))?;
        let one = &mut self.list[at];
        (one.base, one.gone, one.dirty) = (raw, false, false);
        one.doc.pause();
        one.see(world, true);
        self.turns += 1;
        self.touch(now);
        Ok(())
    }
    // Both changed the same lines. `mine`: the other one goes when you save. Or theirs, and then yours is one Ctrl Z away
    pub fn choose(&mut self, world: &World, path: &str, mine: bool, now: f64) {
        let Some(one) = self.get_mut(path) else { return };
        let Some(raw) = one.clash.take() else { return };
        if !mine { one.become_(&raw, How::Outside, now); one.doc.text.end_like(&raw); }
        one.base = raw;
        one.check();
        one.see(world, true);
        self.turns += 1;
        self.touch(now);
    }
    // back to what's on the disk
    pub fn forget(&mut self, path: &str, now: f64) { self.list.retain(|f| f.path != path); self.turns += 1; self.touch(now); }
    pub fn forget_all(&mut self) { self.list.retain(|f| !f.dirty); self.due = Some(0.0); let _ = self.write_drafts(0.0); }

    // --- the draft

    fn touch(&mut self, now: f64) { if self.drafts.is_some() { self.due.get_or_insert(now + SOON); } }
    pub fn due(&self) -> Option<f64> { self.due }
    pub fn write_drafts(&mut self, now: f64) -> Result<(), String> {
        if self.due.take().is_none() { return Ok(()) }
        let Some(file) = &self.drafts else { return Ok(()) };
        let list: Vec<Draft> = self.list.iter().filter(|f| f.dirty).map(|f| Draft { path: f.path.clone(), base: f.base.clone(), text: f.doc.text.raw() }).collect();
        if list.is_empty() && !file.exists() { return Ok(()) }
        let done = serde_json::to_string(&list).map_err(|e| e.to_string()).and_then(|text| places::keep(file, &text).map_err(|e| e.to_string()));
        done.map_err(|why| { self.due = Some(now + LATER); format!("Strata can’t keep what you type safe: {why}") })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Shop { root: PathBuf, drafts: PathBuf, world: World, on: Cursors }
    impl Shop {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("strata-opened-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            let it = Self { drafts: root.join("own/typed.json"), root, world: World::nothing(), on: Cursors::default() };
            it.put("a.rs", "one\ntwo\nthree\nfour\n");
            it
        }
        fn open(&self) -> Opened { let mut it = Opened::new(self.root.clone(), false, Some(self.drafts.clone())); assert!(it.open(&self.world, "a.rs")); it }
        fn put(&self, name: &str, text: &str) { std::fs::write(self.root.join(name), text).unwrap(); }
        fn disk(&self) -> String { std::fs::read_to_string(self.root.join("a.rs")).unwrap() }
        fn types(&mut self, it: &mut Opened, at: usize, words: &str) {
            self.on = Cursors::one(Cursor::at(at));
            Pen { doc: &mut it.get_mut("a.rs").unwrap().doc, on: &mut self.on, now: 0.0 }.write(words, How::Typed);
            it.changed(&self.world, "a.rs", 0.0);
        }
        fn all(&self, it: &Opened) -> String { it.get("a.rs").unwrap().doc.text.all().into() }
    }
    impl Drop for Shop { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); } }

    #[test]
    fn only_writes_when_you_save() {
        let mut shop = Shop::new("save");
        shop.put("a.rs", "\u{feff}one\r\ntwo\r\n");
        let mut it = shop.open();
        shop.types(&mut it, 3, "!");
        assert!(it.dirty() && shop.disk() == "\u{feff}one\r\ntwo\r\n");
        it.save(&shop.world, "a.rs", 0.0).unwrap();
        assert!(!it.dirty() && shop.disk() == "\u{feff}one!\r\ntwo\r\n");
        // back to how it was is a change now
        Pen { doc: &mut it.get_mut("a.rs").unwrap().doc, on: &mut shop.on, now: 0.0 }.undo(true);
        it.changed(&shop.world, "a.rs", 0.0);
        assert!(it.dirty());
        assert_eq!(std::fs::read_dir(&shop.root).unwrap().count(), 2, "nothing is left lying around");
        // it may not write here
        it.locked = true;
        assert!(it.save(&shop.world, "a.rs", 0.0).is_err() && it.dirty());
    }

    #[test]
    fn somebody_else_changes_it_too() {
        let mut shop = Shop::new("both");
        let mut it = shop.open();
        // you did nothing: then it's theirs, and that can be undone
        shop.put("a.rs", "zero\none\ntwo\nthree\nfour\n");
        it.renew(&shop.world, 0.0);
        assert!(!it.dirty() && shop.all(&it).starts_with("zero"));
        // other lines: both
        shop.types(&mut it, 0, "my ");
        shop.put("a.rs", "zero\none\ntwo\nthree\nfour\nfive\n");
        it.renew(&shop.world, 0.0);
        assert_eq!(shop.all(&it), "my zero\none\ntwo\nthree\nfour\nfive\n");
        // the same line: it asks, and until then nothing is written
        shop.put("a.rs", "their zero\none\n");
        assert!(it.save(&shop.world, "a.rs", 0.0).is_err() && it.get("a.rs").unwrap().clashes());
        it.renew(&shop.world, 0.0);
        assert!(it.save(&shop.world, "a.rs", 0.0).is_err() && shop.disk() == "their zero\none\n" && shop.all(&it).starts_with("my zero"));
        it.choose(&shop.world, "a.rs", false, 0.0);
        assert!(shop.all(&it) == "their zero\none\n" && !it.dirty());
        // yours is one step back, and then it can win
        Pen { doc: &mut it.get_mut("a.rs").unwrap().doc, on: &mut shop.on, now: 0.0 }.undo(true);
        it.changed(&shop.world, "a.rs", 0.0);
        it.save(&shop.world, "a.rs", 0.0).unwrap();
        assert!(shop.disk().starts_with("my zero"));
        // it's gone: your text stays, and saving brings it back
        std::fs::remove_file(shop.root.join("a.rs")).unwrap();
        it.renew(&shop.world, 0.0);
        assert!(it.dirty());
        it.save(&shop.world, "a.rs", 0.0).unwrap();
        assert!(shop.disk().starts_with("my zero") && !it.dirty());
    }

    #[test]
    fn what_you_typed_survives() {
        let mut shop = Shop::new("draft");
        let mut it = shop.open();
        shop.types(&mut it, 0, "ă");
        assert!(it.due().is_some());
        it.write_drafts(0.0).unwrap();
        drop(it); // it crashed
        shop.put("a.rs", "one\ntwo\nthree\nfour\nfive\n"); // and somebody went on
        let mut it = shop.open();
        assert_eq!((shop.all(&it).as_str(), it.unsaved()), ("ăone\ntwo\nthree\nfour\n", vec!["a.rs".to_string()]));
        it.renew(&shop.world, 0.0);
        assert_eq!(shop.all(&it), "ăone\ntwo\nthree\nfour\nfive\n");
        it.save(&shop.world, "a.rs", 0.0).unwrap();
        it.write_drafts(0.0).unwrap();
        assert!(!shop.open().dirty());
        // that file is broken: it isn't thrown away
        std::fs::write(&shop.drafts, "[{\"path\": \"a.rs\", ").unwrap();
        let it = shop.open();
        assert!(it.said[0].1 && shop.drafts.with_extension("broken.json").exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_file_stays_the_file_it_was() {
        use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
        let shop = Shop::new("kind");
        let (real, link, hard) = (shop.root.join("a.rs"), shop.root.join("link.rs"), shop.root.join("hard.rs"));
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o755)).unwrap();
        symlink("a.rs", &link).unwrap();
        places::save_code(&link, b"x").unwrap();
        assert!(link.is_symlink() && std::fs::read(&real).unwrap() == b"x" && real.metadata().unwrap().permissions().mode() & 0o777 == 0o755);
        // two names for one file: both have the new text
        std::fs::hard_link(&real, &hard).unwrap();
        places::save_code(&hard, b"y").unwrap();
        assert!(std::fs::read(&real).unwrap() == b"y" && real.metadata().unwrap().nlink() == 2);
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o444)).unwrap();
        assert!(places::save_code(&real, b"z").is_err() && std::fs::read(&real).unwrap() == b"y");
    }
}
