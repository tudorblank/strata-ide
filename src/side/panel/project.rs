use super::*;

// the Project page, and what a project says about itself

impl Panel<'_> {
    pub(super) fn intro(&self) -> Items {
        let (map, plan) = (&self.view.world.map, &self.view.plan);
        let mut items = vec![title(&map.name)];
        // the README below often starts with the same words
        let readme = map.pages.iter().find(|p| p.folder.is_none()).and_then(|p| p.parts.iter().find(|p| !matches!(p, Part::Title(_)))).map(Part::text).unwrap_or_default();
        let same: String = map.about.chars().take(40).collect();
        if !map.about.is_empty() && (!self.places.is_empty() || !readme.starts_with(&same)) { items.push(say(&map.about)); }
        if !map.broken.is_empty() {
            items.push(head("Broken rules", Some(map.broken.len()), GONE));
            for r in &map.broken {
                items.push(self.arrow_row(&r.from, &r.to, plan.arrows.iter().find(|a| a.from == r.from && a.to == r.to).map_or(0, |a| a.times)));
                items.push(Item::Text { spans: vec![dim(&r.why)], above: 0.0, note: false, tip: String::new() });
            }
        }
        if !self.places.is_empty() { // to pick up where you stopped
            items.push(head("Where you were", None, DIM));
            items.extend(long(self.places.clone(), 5, |(id, line)| {
                if self.view.plan.is_member(id) { return vec![Item::Row(self.member_row(id, self.name(id)))] }
                let tile = plan.boxes[id].tile;
                match line { Some(line) if self.tile_of(tile).code.get(line).is_some_and(|l| !l.trim().is_empty()) => self.with_lines(tile, &[line], NO_MARKS, &[]), _ => vec![self.row(tile, None)] }
            }));
        }
        let begin = self.begin();
        if !begin.is_empty() { items.push(head("Start here", None, DIM)); items.extend(begin); }
        items.push(head("Folders", Some(plan.folders.len()), DIM));
        items.extend(long(plan.folders.clone(), 12, |f| vec![self.link_to(f, &plan.boxes[f].name, count(plan.boxes[f].children.len(), "file"))]));
        if !map.tours.is_empty() {
            items.push(head("Tours", Some(map.tours.len()), DIM));
            items.extend(map.tours.iter().enumerate().map(|(i, t)| Item::Row(Row::new(vec![plain(&t.name)], count(t.steps.len(), "stop"), Act::Tour(i)))));
        }
        items.push(head("Find problems", None, DIM));
        for (words, ask) in [("Where it can crash", Ask::Crash), ("What nothing uses", Ask::Unused), ("What only tests use", Ask::OnlyTests), ("Folders that use each other", Ask::Both)] { items.push(Item::Row(Row::new(vec![plain(words)], "", Act::Mode(Some(Mode::new(ask)))))); }
        if !map.problems.is_empty() { items.push(head("Notes to fix", Some(map.problems.len()), DIM)); items.extend(map.problems.iter().map(note)); }
        items.extend(self.switched_off());
        if !map.left.is_empty() {
            items.push(head("Not on the map", None, DIM));
            items.extend(long(map.left.iter().collect(), 4, |words| {
                let short = if words.chars().count() > 260 { words.chars().take(260).chain(" …".chars()).collect() } else { words.clone() };
                vec![Item::Text { spans: vec![dim(short)], above: 8.0, note: false, tip: words.clone() }]
            }));
        }
        items.push(head("The map", None, DIM));
        items.push(note("Everything stays in its place when the code changes. After a while that leaves holes. Tidy up starts over, also with the boxes you moved."));
        items.push(wide("Tidy up the map", Act::Tidy));
        items
    }

    // Where you could begin. Not what's important: nobody can know that
    fn begin(&self) -> Items {
        let (map, view) = (&self.view.world.map, self.view);
        let mut items = Vec::new();
        if let Some(readme) = map.pages.iter().position(|p| p.folder.is_none()) { items.extend(self.words(readme)); }
        let begin = &map.begin;
        let row = |t: usize| self.row(t, Some(map.place(t)));
        // they're all called `main`, so by their file
        let main = |t: usize| { let file = &map.files[self.tile_of(t).file]; Item::Row(Row { tip: file.note.clone(), point: Point::Tile(t, None), ..Row::new(vec![plain(file.path.rsplit('/').next().unwrap_or_default())], &file.folder, Act::Go { tile: t, line: None, member: None }) }) };
        if !begin.programs.is_empty() {
            items.push(Item::Text { spans: vec![dim(if begin.programs.len() == 1 { "The program starts in" } else { "The programs start in" })], above: 12.0, note: false, tip: String::new() });
            items.extend(long(begin.programs.clone(), 4, |t| vec![main(t)]));
        }
        let mut more = Vec::new();
        for (name, list) in &begin.gives {
            let rows: Items = list.iter().filter_map(|place| Some(match place {
                Place::Tile(t) => row(*t),
                Place::Folder(f) => self.link_to(view.plan.folders.iter().copied().find(|&b| view.plan.boxes[b].name == *f)?, f, "folder".into()),
                Place::File(f) => self.link_to(view.plan.folders.iter().flat_map(|&b| &view.plan.boxes[b].children).copied().find(|&b| view.plan.boxes[b].file == *f)?, &map.files[*f].name, "file".into()),
                Place::Member(..) => return None,
            })).collect();
            if !rows.is_empty() { more.push(fold(format!("What {name} gives to other projects"), rows.len().to_string(), rows)); }
        }
        // there's a program? Then its libraries aren't the first thing you want to know
        if !begin.programs.is_empty() && more.len() > 2 { more = vec![fold("What its libraries give to others", more.len().to_string(), more)]; }
        if !begin.examples.is_empty() { more.push(fold("Examples", begin.examples.len().to_string(), begin.examples.iter().map(|&t| main(t)).collect())); }
        // the longest ones first
        let mut pages: Vec<usize> = (0..map.pages.len()).filter(|&n| map.pages[n].folder.as_ref().is_some_and(|f| view.plan.folders.iter().any(|&b| view.plan.boxes[b].name == *f)) && map.pages[n].lines >= LONG).collect();
        pages.sort_by_key(|&n| std::cmp::Reverse(map.pages[n].lines));
        if !pages.is_empty() {
            let rows = pages.iter().map(|&n| { let page = &map.pages[n]; Item::Row(Row { tip: page.path.clone(), ..Row::new(vec![plain(page.folder.as_ref().filter(|_| page.home).unwrap_or(&page.path))], count(page.lines, "line"), Act::Page(n, 0)) }) }).collect();
            more.push(fold("What the code says about itself", pages.len().to_string(), rows));
        }
        let holders = |t: usize| view.world.graph.owners[t].iter().map(|o| o.who).filter(|&w| view.seen(w) && !self.tile_of(w).test).collect::<IndexSet<_>>().len();
        let mut held: Vec<(usize, usize)> = (0..map.tiles.len()).filter(|&t| self.tile_of(t).kind.is_type() && !self.tile_of(t).test && view.seen(t)).map(|t| (holders(t), t)).filter(|h| h.0 > 2).collect();
        held.sort_by_key(|h| std::cmp::Reverse(h.0));
        held.truncate(8);
        if !held.is_empty() { let rows: Items = held.iter().map(|&(n, t)| self.row(t, Some(format!("in {n} types")))).collect(); more.push(fold("Types that are inside many others", rows.len().to_string(), rows)); }
        if !more.is_empty() && !items.is_empty() { items.push(Item::Text { spans: vec![dim("More to look at")], above: 12.0, note: false, tip: String::new() }); }
        items.extend(more);
        items
    }

    // What the project says about itself. Only how it starts, unless you came for it
    pub(super) fn words(&self, number: usize) -> Items {
        let page = &self.view.world.map.pages[number];
        let came = self.page.filter(|p| p.0 == number).map(|p| p.1);
        let mut items: Items = Vec::new();
        let (mut shown, mut rest, mut left, mut titles) = (0, Vec::new(), 0, 0); // titles: how many it ends with
        let all = page.parts.iter().map(Part::lines).sum::<usize>() <= SHORT + 6;
        for (n, part) in page.parts.iter().enumerate() {
            if n == 0 && came.is_none() && matches!(part, Part::Title(_)) { continue } // that's its name
            let item = Self::part(part);
            if came == Some(n) { items.push(Item::Here); }
            if all || came.is_some() || shown == 0 || (rest.is_empty() && shown + part.lines() <= SHORT) { shown += part.lines(); items.push(item); titles = if matches!(part, Part::Title(_)) { titles + 1 } else { 0 }; } else { left += part.lines(); rest.push(item); }
        }
        // a title without its text says nothing
        while !rest.is_empty() && items.len() > 1 && titles > 0 { rest.splice(0..0, items.pop()); (left, titles) = (left + 1, titles - 1); }
        if !rest.is_empty() { items.push(Item::More(format!("About {left} more lines of {}", page.path.rsplit('/').next().unwrap_or(&page.path)), rest)); }
        items
    }

    pub(super) fn part(part: &Part) -> Item {
        match part {
            Part::Title(text) => Item::Text { spans: vec![span(text.replace('`', ""), Font::UiBold, 13.0, BRIGHT)], above: 16.0, note: false, tip: String::new() },
            Part::Text(text) => Item::Text { spans: with_code(text), above: 8.0, note: false, tip: String::new() },
            Part::Point(text) => Item::Text { spans: std::iter::once(dim("•  ")).chain(with_code(text)).collect(), above: 4.0, note: false, tip: String::new() },
            Part::Code(lines) => Item::Code(lines.iter().map(|l| (TEXT, l.clone())).collect()),
        }
    }

    // what doesn't count on this system, or without an extra feature
    fn switched_off(&self) -> Items {
        let map = &self.view.world.map;
        let mut found: IndexMap<&str, (Vec<usize>, &[String])> = IndexMap::new();
        for (why, files) in &map.off { found.entry(why).or_default().1 = files; }
        for t in (0..map.tiles.len()).filter(|&t| self.view.seen(t)) {
            let tile = self.tile_of(t);
            if tile.off { found.entry(&tile.why).or_default().0.push(t); }
            for (_, _, why) in &tile.gray { let list = &mut found.entry(why).or_default().0; if list.last() != Some(&t) { list.push(t); } }
        }
        if found.is_empty() { return Vec::new() }
        let mut found: Vec<_> = found.into_iter().collect();
        found.sort_by_key(|(_, (tiles, files))| std::cmp::Reverse(tiles.len() + files.len()));
        let mut items = vec![head("Switched off here", None, DIM), note("Gray on the map. A whole file that’s switched off isn’t on it.")];
        items.extend(long(found, 6, |(why, (tiles, files))| {
            let small = [(tiles.len(), "piece"), (files.len(), "file")].iter().filter(|n| n.0 > 0).map(|n| count(n.0, n.1)).collect::<Vec<_>>().join(", ");
            let mut inner = long(tiles, 12, |t| vec![self.row(t, (!self.tile_of(t).off).then(|| "some lines".into()))]);
            inner.extend(long(files.iter().collect(), 12, |f| vec![note(f)]));
            vec![fold(if why.is_empty() { "for another system or an extra feature".into() } else { why.to_string() }, small, inner)]
        }));
        items
    }
}
