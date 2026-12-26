use std::collections::BTreeMap;

use super::*;

// the Folders page: your files, in the folders they're really in. A click goes to its box on the map, and the arrow opens a folder

const FEW: usize = 40; // files: then all folders start open

#[derive(Default)]
struct Folder { folders: BTreeMap<String, Folder>, files: Vec<(String, usize)> } // name and file, by name

fn tree<'a>(paths: impl Iterator<Item = &'a str>) -> Folder {
    let mut top = Folder::default();
    for (number, path) in paths.enumerate() {
        let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
        let mut at = &mut top;
        for part in folders.split('/').filter(|p| !p.is_empty()) { at = at.folders.entry(part.into()).or_default(); }
        at.files.push((name.into(), number));
    }
    top.sort();
    top
}
impl Folder {
    fn sort(&mut self) { self.files.sort(); for folder in self.folders.values_mut() { folder.sort(); } }
    fn all(&self) -> Vec<usize> { self.files.iter().map(|f| f.1).chain(self.folders.values().flat_map(Folder::all)).collect() }
}

// how it's remembered that you opened or closed it. No section has a name like that
pub fn fold_name(path: &str) -> String { format!("{path}/") }

impl Panel<'_> {
    pub(super) fn folders(&self) -> Items {
        let map = &self.view.world.map;
        let mut boxes = vec![None; map.files.len()];
        for &id in self.view.plan.folders.iter().flat_map(|&f| &self.view.plan.boxes[f].children) { let b = &self.view.plan.boxes[id]; if b.what == What::File { boxes[b.file] = Some(id); } }
        let here = self.view.selected.and_then(|id| self.view.plan.up(id).find(|&u| matches!(self.view.plan.boxes[u].what, What::File | What::Folder)));
        let top = tree(map.files.iter().map(|f| f.path.as_str()));
        let mut items = vec![title("Folders"), note(format!("{}. The gray ones aren’t on the map now.", count(map.files.len(), "file")))];
        if boxes.iter().all(Option::is_some) { items[1] = note(count(map.files.len(), "file")); }
        self.inside(&top, "", 0, &boxes, here, &mut items);
        items
    }

    fn inside(&self, folder: &Folder, path: &str, deep: usize, boxes: &[Option<Id>], here: Option<Id>, items: &mut Items) {
        for (name, mut inner) in &folder.folders {
            // only one folder in it, and nothing else: that's one line
            let (mut name, mut full) = (name.clone(), format!("{path}{name}"));
            while let Some((next, deeper)) = inner.folders.first_key_value().filter(|_| inner.folders.len() == 1 && inner.files.is_empty()) { name += &format!("/{next}"); full += &format!("/{next}"); inner = deeper; }
            let all = inner.all();
            let home = self.home_of(inner, boxes);
            // what you selected is in there? Then you see it, unless you closed it yourself
            let open = self.yours.fold(&fold_name(&full)).unwrap_or(boxes.len() <= FEW || deep == 0 && folder.folders.len() <= 4 || here.is_some_and(|h| home == Some(h) || all.iter().any(|&f| boxes[f] == Some(h))));
            let row = self.with_wrong(Row::new(vec![plain(name)], if open { String::new() } else { count(all.len(), "file") }, home.map_or(Act::Folder(full.clone(), !open), Act::File)), &all, boxes);
            items.push(Item::Branch { row, deep, turn: Some((open, Act::Folder(full.clone(), !open))), here: home.is_some() && home == here });
            if open { self.inside(inner, &format!("{full}/"), deep + 1, boxes, here, items); }
        }
        for (name, file) in &folder.files {
            let row = match boxes[*file] {
                Some(id) => Row { tip: self.view.world.map.files[*file].note.clone(), ..Row::new(vec![plain(name)], "", Act::File(id)) },
                None => Row { tip: "Tests or examples. T shows them on the map".into(), ..Row::new(vec![span(name, Font::Ui, 13.0, FAINT)], "", Act::None) },
            };
            items.push(Item::Branch { row: self.with_wrong(row, &[*file], boxes), deep, turn: None, here: here.is_some() && here == boxes[*file] });
        }
    }

    // The box on the map with most of the files right in this folder. src/ has another name there: that of its package
    fn home_of(&self, folder: &Folder, boxes: &[Option<Id>]) -> Option<Id> {
        let mut found: BTreeMap<Id, usize> = BTreeMap::new();
        for id in folder.files.iter().filter_map(|f| boxes[f.1]) { if let Some(up) = self.view.plan.up(id).find(|&u| self.view.plan.boxes[u].what == What::Folder) { *found.entry(up).or_default() += 1; } }
        found.into_iter().max_by_key(|f| f.1).map(|f| f.0)
    }

    // how many errors are in there, and did something change?
    fn with_wrong(&self, mut row: Row, files: &[usize], boxes: &[Option<Id>]) -> Row {
        let list: Vec<Id> = files.iter().filter_map(|&f| boxes[f]).collect();
        let mut wrong: Vec<usize> = list.iter().flat_map(|&id| self.view.problems_in(id)).filter(|&n| self.view.problems[n].problem.level == Level::Error).collect();
        wrong.sort_unstable();
        wrong.dedup(); // one error can be in more files
        if !wrong.is_empty() { row.spans.push(span(format!("  {}", wrong.len()), Font::UiBold, 12.0, GONE)); }
        let fresh: Vec<Id> = list.into_iter().filter(|&id| self.view.plan.boxes[id].fresh).collect();
        row.fresh = (!fresh.is_empty()).then(|| fresh.iter().all(|id| !self.view.unread.contains(id)));
        row
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_in_their_folders() {
        let top = tree(["src/shop/till.rs", "build.rs", "src/main.rs", "src/shop/cart.rs", "crates/a/src/lib.rs"].into_iter());
        assert_eq!(top.files, [("build.rs".to_string(), 1)]);
        assert_eq!(top.folders.keys().collect::<Vec<_>>(), ["crates", "src"]);
        assert_eq!(top.folders["src"].folders["shop"].files, [("cart.rs".to_string(), 3), ("till.rs".to_string(), 0)]);
        assert_eq!(top.folders["src"].all(), [2, 3, 0]);
    }
}
