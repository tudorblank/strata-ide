use super::*;

// the Changes page, and what changed in one piece of code

impl Panel<'_> {
    // what's different, and from what
    pub(super) fn compared(&self) -> Items {
        let (map, choices) = (&self.view.world.map, &self.view.world.map.choices);
        let changed = self.view.changed();
        let read = changed.iter().filter(|&&t| self.view.is_read(t)).count();
        let mut items = vec![title("What changed"), say(format!("Changed {}", map.since)), note(if read > 0 { format!("{read} of {} read", changed.len()) } else { count(changed.len(), "piece") })];
        let mut list = Vec::new();
        if choices.git { list.push(("Last commit".to_string(), "What you changed since then. Nothing? Then what that one changed", Act::Since(Since::Commit), choices.since == Since::Commit)); }
        if let Some(name) = &choices.main { list.push((name.clone(), "Everything since this branch left it", Act::Since(Since::Main), choices.since == Since::Main)); }
        if choices.looked.is_some() { list.push(("Last look".into(), "Since you said you’ve seen it all. Works without git too", Act::Since(Since::Looked), choices.since == Since::Looked)); }
        if choices.git {
            let own = if let Since::At(_, name) = &choices.since { Some(name.clone()) } else { None };
            list.push((own.clone().unwrap_or("Another commit…".into()), "Any commit, branch or tag", Act::Past, own.is_some()));
        }
        if !list.is_empty() { items.push(Item::Choices(list)); }
        if !choices.trouble.is_empty() { items.push(note(&choices.trouble)); }
        if choices.since == Since::Looked && let Some(when) = choices.looked { items.push(note(format!("That was {}.", moment(when)))); }

        if changed.is_empty() { items.push(note("Nothing inside a function or a type.")); }
        else {
            items.push(wide("Read it, one after the other", Act::Mode(Some(Mode::new(Ask::Read)))));
            if changed.iter().any(|&t| !self.tile_of(t).test) { items.push(wide("What can this affect?", Act::Mode(Some(Mode::new(Ask::Impact))))); }
        }
        items.extend(self.hidden());
        let hidden = (0..map.tiles.len()).filter(|&t| !self.view.seen(t) && self.tile_of(t).fresh()).count();
        if hidden > 0 { items.push(note(format!("{} in the tests changed too. T shows them.", count(hidden, "piece")))); }
        if choices.since == Since::Looked {
            if !changed.is_empty() || !map.gone.is_empty() { items.push(Item::Wide { text: "I’ve seen it all".into(), act: Act::Looked(true), on: false, tip: "From now on, only what changes after this" }); }
            if let Some(when) = choices.undo { items.push(Item::Row(Row::new(vec![dim("That was too early: go back to")], moment(when), Act::Looked(false)))); }
        }
        for how in How::ALL.into_iter().filter(|h| !h.quiet()) {
            let some: Vec<usize> = changed.iter().copied().filter(|&t| self.tile_of(t).turn.as_ref().is_some_and(|t| t.how == how)).collect();
            if some.is_empty() { continue }
            items.push(head(how.of_many(), Some(some.len()), FRESH));
            items.extend(long(some, 8, |t| vec![self.row(t, self.tile_of(t).turn.as_ref().filter(|t| !t.also.is_empty()).map(|t| t.also.join(", ")))]));
        }
        items.extend(self.calm());
        items.extend(self.paths());
        items.extend(self.gone());
        items
    }

    pub(super) fn hidden(&self) -> Items {
        let files = &self.view.world.map.choices.hidden;
        if files.is_empty() { return Vec::new() }
        let more = files.len().saturating_sub(6);
        let words = files.iter().take(6).map(String::as_str).collect::<Vec<_>>().join(", ") + &if more > 0 { format!(" and {more} more") } else { String::new() };
        vec![Item::Text { spans: vec![dim(format!("Changed too, but not on the map, because it’s broken or nothing leads to it: {words}"))], above: 8.0, note: false, tip: files.join(", ") }]
    }

    // what still does the same
    pub(super) fn calm(&self) -> Items {
        let tiles = 0..self.view.world.map.tiles.len();
        [How::Moved, How::Looks].into_iter().flat_map(|how| {
            let some: Vec<usize> = tiles.clone().filter(|&t| self.view.seen(t) && self.tile_of(t).turn.as_ref().is_some_and(|t| t.how == how)).collect();
            if some.is_empty() { return Vec::new() }
            let small = |t: usize| self.tile_of(t).turn.as_ref().filter(|t| !t.also.is_empty()).map(|t| t.also.join(", "));
            let mut items = vec![head(how.of_many(), Some(some.len()), DIM)];
            items.extend(long(some, 40, |t| vec![self.row(t, small(t))]));
            items
        }).collect()
    }

    // folders that use another one now
    pub(super) fn paths(&self) -> Items {
        let plan = &self.view.plan;
        let all: Vec<&Path> = self.view.world.map.paths.iter().filter(|p| [&p.from, &p.to].iter().all(|n| !p.here || plan.folders.iter().any(|&f| plan.boxes[f].name == **n))).collect();
        let mut items = Vec::new();
        let (new, old): (Vec<&Path>, Vec<&Path>) = all.into_iter().partition(|p| p.here);
        if !new.is_empty() {
            let sure = new.iter().all(|p| p.sure);
            items.push(head(if sure { "New arrows between folders" } else { "Arrows that are only in new lines" }, Some(new.len()), DIM));
            if !sure { items.push(note("Strata wasn’t open at the old version, so it can’t say if these arrows were there before, in lines that are gone.")); }
            items.extend(long(new, 6, |p| vec![self.arrow_row(&p.from, &p.to, p.times)]));
        }
        if !old.is_empty() {
            items.push(head("Arrows that are gone", Some(old.len()), DIM));
            items.extend(long(old, 6, |p| vec![Item::Row(Row { gone: true, ..Row::new(vec![dim(format!("{} → {}", p.from, p.to))], count(p.times, "time"), Act::None) })]));
        }
        items
    }

    pub(super) fn gone(&self) -> Items {
        let map = &self.view.world.map;
        if map.gone.is_empty() { return Vec::new() }
        let mut items = vec![head("Gone", Some(map.gone.len()), DIM)];
        items.extend(long(map.gone.iter().collect(), 12, |g| {
            let name = match &g.owner { Some(owner) if *owner != g.name => format!("{owner}::{}", g.name), _ => g.name.clone() };
            let row = Row { gone: true, ..Row::new(vec![span(name, Font::Code, 12.0, COLORS[kind_color(g.kind)])], g.path.rsplit('/').next().unwrap_or_default(), Act::None) };
            let mut inner = vec![Item::Code(g.code.iter().map(|l| (OLD, l.clone())).collect())];
            if let Some((tile, much)) = g.like { inner.insert(0, note(format!("Maybe this one, with another name: {much} % the same."))); inner.insert(1, self.row(tile, None)); }
            vec![Item::Fold { row, inner, open: 0 }]
        }));
        items
    }

    // what was there before, and what's there now
    pub(super) fn diff(&self, tile: &Tile) -> Items {
        let Some(turn) = &tile.turn else { return Vec::new() };
        let mut items = vec![head(format!("Changed {}", self.view.world.map.since), None, if turn.how.quiet() { DIM } else { FRESH })];
        let words = turn.words(tile.kind);
        items.push(note(if turn.how == How::New && turn.also.is_empty() { "All of it is new.".into() } else { format!("{}{}.", words.chars().next().unwrap_or_default().to_uppercase(), words.chars().skip(1).collect::<String>()) }));
        if turn.how != How::New { let lines = Self::differs(tile); if !lines.is_empty() { items.push(Item::Code(lines)); } }
        items
    }
    pub fn differs(tile: &Tile) -> Vec<(crate::draw::paint::Color, String)> {
        let lines: std::collections::BTreeSet<usize> = tile.changed.iter().copied().chain(tile.removed.iter().map(|r| r.0)).collect();
        let (mut out, mut last) = (Vec::new(), None);
        for n in lines {
            if last.is_some_and(|l| l + 1 < n) { out.push((DIM, "  ⋯".to_string())); }
            for (_, gone) in tile.removed.iter().filter(|r| r.0 == n) { out.extend(gone.iter().map(|l| (OLD, format!("− {l}")))); }
            if tile.changed.contains(&n) { out.push((NEW, format!("+ {}", tile.code[n]))); }
            last = Some(n);
        }
        out
    }

    // which commits wrote it: often the only place that says why
    pub fn story(list: &[(u64, String)]) -> Items {
        if list.is_empty() { return Vec::new() }
        let mut items = vec![head("Commits that wrote it", Some(list.len()), DIM)];
        items.extend(long(list.iter().collect(), 5, |(when, words)| vec![Item::Row(Row { tip: words.clone(), ..Row::new(vec![plain(words)], ago(*when), Act::None) })]));
        items
    }
}
