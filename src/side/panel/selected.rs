use super::*;

// what you selected, and everything one step away from it

// how a type's functions are grouped, in this order
const GROUPS: [(&str, &str); 6] = [("new", "Makes one"), ("&mut self", "Can change it"), ("inside", "Could change something inside, even with &self"), ("&self", "Only looks at it"), ("self", "Uses it up"), ("", "Without one")];

pub(super) fn off(why: &str) -> String { format!("Switched off here{} So who uses it, and what it uses, isn’t known.", if why.is_empty() { ", for another system or an extra feature.".into() } else { format!(": {why}.") }) }

impl Panel<'_> {
    // what a type is made of, then what it can do
    pub(super) fn sections(&self, id: Id) -> Items {
        let mut items = Vec::new();
        let tiles: Vec<usize> = self.view.tiles_in(id);
        for &t in tiles.iter().filter(|&&t| !self.tile_of(t).members.is_empty()) {
            let tile = self.tile_of(t);
            items.push(head(if tile.kind == Kind::Trait { "What each one has to have" } else { "Members" }, Some(tile.members.iter().filter(|m| m.inside.is_none()).count()), COLORS[MEMBER]));
            items.extend((0..tile.members.len()).filter_map(|m| self.view.plan.member(t, m)).map(|m| Item::Row(self.member_row(m, self.view.plan.boxes[m].name.clone()))));
        }
        // like `const` in C++: does it only look, or can it change the thing?
        let main = tiles.iter().copied().find(|&t| self.tile_of(t).kind.is_type()).map(|t| self.tile_of(t));
        for (key, name) in GROUPS {
            let list: Vec<usize> = tiles.iter().copied().filter(|&t| self.tile_of(t).kind == Kind::Fn && self.grouped(t, main) == key).collect();
            if list.is_empty() { continue }
            items.push(head(name, Some(list.len()), COLORS[FN]));
            items.extend(list.into_iter().map(|t| {
                let tile = self.tile_of(t);
                let own = tile.gives.is_empty() || tile.gives == "Self" || main.is_some_and(|m| m.name == tile.gives);
                self.row(t, Some(tile.of_trait().unwrap_or_else(|| if own { String::new() } else { format!("→ {}", tile.gives) })))
            }));
        }
        let rest: Vec<usize> = tiles.into_iter().filter(|&t| matches!(self.tile_of(t).kind, Kind::Const | Kind::Static | Kind::Type)).collect();
        items.extend(self.list("Constants and names", &rest, |_| None));
        let macros: Vec<usize> = self.view.tiles_in(id).into_iter().filter(|&t| self.tile_of(t).kind == Kind::Macro).collect();
        if !macros.is_empty() { items.extend(self.list("Written by a macro", &macros, |_| None)); items.push(note("Only the macro knows which functions these are.")); }
        items
    }

    fn grouped(&self, id: usize, main: Option<&Tile>) -> &str {
        let tile = self.tile_of(id);
        if self.view.world.graph.sneaky.contains_key(&id) { return "inside" }
        if !tile.takes.is_empty() { return &tile.takes }
        if has_word(&tile.gives, "Self") || main.is_some_and(|m| has_word(&tile.gives, &m.name)) { "new" } else { "" }
    }

    // who has one, and how
    fn owned(&self, id: usize) -> Items {
        let owners = &self.view.world.graph.owners[id];
        let borrows = |how: u8| how == BORROW || how == LEND;
        [("Held by", false), ("Borrowed by", true)].into_iter().flat_map(|(name, borrowed)| {
            let part: Vec<_> = owners.iter().filter(|o| borrows(o.how) == borrowed).filter_map(|o| Some((o, self.view.plan.member(o.who, o.member)?))).collect();
            if part.is_empty() { return Vec::new() }
            let mut items = vec![head(name, Some(part.len()), DIM)];
            items.extend(long(part, 8, |(o, member)| {
                let words: Vec<&str> = [SHARED.get(o.how as usize).copied().unwrap_or_default(), if o.many { "many" } else { "" }].into_iter().filter(|w| !w.is_empty()).collect();
                vec![Item::Row(Row { small: words.join(", "), ..self.member_row(member, self.name(member)) })]
            }));
            items
        }).collect()
    }

    // which traits it has: from the project, from a library, and from #[derive]
    fn traits(&self, id: usize) -> Items {
        let map = &self.view.world.map;
        let mut blocks: IndexMap<String, Vec<usize>> = IndexMap::new();
        for (t, tile) in map.tiles.iter().enumerate().filter(|(_, t)| t.of == Some(id)) { if let Some(name) = tile.of_trait() { blocks.entry(name).or_default().push(t); } }
        let derives = &self.tile_of(id).derives;
        if blocks.is_empty() && derives.is_empty() { return Vec::new() }
        let mut items = vec![head("Traits it has", Some(blocks.len() + derives.len()), DIM)];
        for (name, tiles) in blocks {
            let own = map.arrows.iter().find(|a| a.implements() && tiles.contains(&a.to)).map(|a| a.from).filter(|&t| self.view.seen(t));
            items.push(own.map_or_else(|| Item::Row(Row::new(vec![plain(name)], "from a library", Act::None)), |t| self.row(t, None)));
        }
        if !derives.is_empty() { items.push(note(format!("derived: {}", derives.join(", ")))); }
        items
    }

    // `impl App` can be in any file, and a type can have another name: `type Row = Line<Cell>`. What it gets there, file by file
    fn elsewhere(&self, id: usize) -> Items {
        let (map, tile) = (&self.view.world.map, self.tile_of(id));
        let mut files: IndexMap<usize, Vec<usize>> = IndexMap::new();
        for (t, one) in map.tiles.iter().enumerate() {
            if one.of != Some(id) || (one.file == tile.file && one.owner.as_ref() == Some(&tile.name)) || !self.view.seen(t) || one.kind != Kind::Fn { continue }
            files.entry(one.file).or_default().push(t);
        }
        if files.is_empty() { return Vec::new() }
        let mut items = vec![head("And in other places", Some(files.values().map(Vec::len).sum()), COLORS[FN])];
        items.extend(long(files.into_iter().collect(), 12, |(file, list)| {
            let row = Row::new(vec![plain(format!("{}/{}", map.files[file].folder, map.files[file].name))], count(list.len(), "function"), Act::None);
            let inner = list.into_iter().map(|t| Item::Row(Row { inner: true, ..self.tile_row(t, Some(self.tile_of(t).of_trait().unwrap_or_default())) })).collect();
            vec![Item::Fold { row, inner, open: 0 }]
        }));
        items
    }

    // for a trait: the types that have it, and where those are made. That's how you add one
    fn havers(&self, id: usize) -> Items {
        let map = &self.view.world.map;
        let parts: Vec<usize> = map.arrows.iter().filter(|a| a.from == id && a.implements()).map(|a| a.to).collect();
        let types: IndexSet<usize> = parts.iter().filter_map(|&p| self.tile_of(p).of).filter(|&t| self.view.seen(t)).collect();
        if types.is_empty() { return self.list("Implemented by", &parts.into_iter().filter(|&p| self.view.seen(p)).collect::<Vec<_>>(), |_| None) }
        let makes = |t: usize| { let tile = self.tile_of(t); tile.kind == Kind::Fn && tile.takes.is_empty() && tile.of.is_some_and(|of| types.contains(&of) && self.grouped(t, Some(self.tile_of(of))) == "new") };
        let makers: std::collections::HashSet<usize> = (0..map.tiles.len()).filter(|&t| makes(t)).collect();
        let made: Vec<(usize, Vec<usize>)> = (0..map.tiles.len()).filter(|&t| self.view.seen(t) && !self.tile_of(t).test && !makers.contains(&t))
            .map(|t| (t, self.tile_of(t).links.iter().filter(|l| l.call && makers.contains(&l.to)).map(|l| l.line).collect::<Vec<_>>())).filter(|m| !m.1.is_empty()).collect();
        let mut items = self.list("Types that have it", &types.iter().copied().collect::<Vec<_>>(), |_| None);
        if !made.is_empty() {
            items.push(head("Where they’re made", None, DIM));
            items.extend(long(made, 6, |(t, lines)| self.with_lines(t, &lines, &|l| makers.contains(&l.to), &[])));
        }
        items
    }

    // where a function can stop halfway
    pub(super) fn stops(&self, id: usize) -> Items {
        [("Can crash here", CRASH), ("Gives up here, and says so", PASS)].into_iter().flat_map(|(name, kind)| {
            let list = self.fails(id, kind);
            if list.is_empty() { return Vec::new() }
            let mut items = vec![head(name, Some(list.len()), if kind == CRASH { GONE } else { DIM })];
            let lines: IndexSet<usize> = list.iter().map(|f| f.0).collect();
            items.extend(long(lines.into_iter().collect(), 6, |line| self.lines(id, &[line], NO_MARKS, &list).into_iter().map(Item::Row).collect()));
            items
        }).collect()
    }

    // a folder, a file, or a type that's defined somewhere else
    pub(super) fn area(&self, id: Id) -> Items {
        let (map, plan) = (&self.view.world.map, &self.view.plan);
        let b = &plan.boxes[id];
        if b.what == What::Type {
            let all = self.view.tiles_in(id);
            if let Some(&main) = all.iter().find(|&&t| self.tile_of(t).kind.is_type()) { return self.tile(main, &Near::of(self.view, main)) }
            let mut items = vec![code_title(&b.name), note("These are the functions it gets in this file.")];
            match all.iter().find_map(|&t| self.tile_of(t).of).filter(|&t| self.view.seen(t)) { Some(home) => items.extend(self.list("The type itself", &[home], |_| None)), None => items.push(note("The type itself isn’t defined in this project.")) }
            items.extend(self.sections(id));
            return items;
        }
        let mut items = vec![title(&b.name)];
        let pages = &map.pages;
        let page = if b.what == What::Folder { pages.iter().position(|p| p.home && p.folder.as_ref() == Some(&b.name)) } else if b.what == What::File { pages.iter().position(|p| p.file == Some(b.file)) } else { None };
        let words = page.map_or(Vec::new(), |n| self.words(n));
        // it's the first sentence of that? Then once is enough
        let first = page.and_then(|n| pages[n].parts.iter().find(|p| !matches!(p, Part::Title(_)))).map(Part::text).unwrap_or_default();
        if !b.note.is_empty() && !first.starts_with(b.note.trim_end_matches(" …")) { items.push(say(&b.note)); }
        items.extend(words);
        if b.what != What::Folder {
            if b.what == What::File {
                items.push(note(&map.files[b.file].path));
                items.push(Item::Tools(vec![Tool { text: "Open its file", tip: "The whole file, in the File View. Drag its tab to put it anywhere", act: Act::Text(id), key: "Enter" }]));
            }
            items.extend(self.list("Inside", &self.view.tiles_in(id), |t| Some(format!("line {}", t.line))));
            return items;
        }
        // a file with only a text has no place on the map
        for (n, page) in pages.iter().enumerate().filter(|(_, p)| !p.home && p.file.is_none() && p.folder.as_ref() == Some(&b.name)) {
            items.push(head(page.path.rsplit('/').next().unwrap_or_default(), None, DIM));
            items.extend(self.words(n));
        }
        for (name, uses) in [("Uses", true), ("Used by", false)] {
            let mut list: Vec<(&str, usize)> = plan.arrows.iter().filter(|a| if uses { &a.from } else { &a.to } == &b.name).map(|a| (if uses { a.to.as_str() } else { a.from.as_str() }, a.times)).collect();
            if list.is_empty() { continue }
            list.sort_by_key(|a| std::cmp::Reverse(a.1));
            items.push(head(name, None, DIM));
            items.extend(list.into_iter().filter_map(|(other, times)| Some(self.link_to(plan.folders.iter().copied().find(|&f| plan.boxes[f].name == other)?, other, count(times, "time")))));
        }
        let mut open: Vec<usize> = (0..map.tiles.len()).filter(|&t| { let tile = self.tile_of(t); self.view.seen(t) && tile.open && !tile.test && map.files[tile.file].folder == b.name && tile.owner.as_ref().is_none_or(|o| *o == tile.name) && tile.kind != Kind::Impl }).collect();
        if !open.is_empty() {
            items.push(head("Open to other folders", Some(open.len()), DIM));
            open.sort_by_key(|&t| !self.tile_of(t).kind.is_type());
            items.extend(long(open, 10, |t| vec![self.row(t, Some(self.tile_of(t).kind.about().split(':').next().unwrap_or_default().into()))]));
        }
        items.push(head("Files", Some(b.children.len()), DIM));
        items.extend(b.children.iter().map(|&f| self.link_to(f, &plan.boxes[f].name, count(self.view.tiles_in(f).len(), "piece"))));
        items
    }

    // the types a function uses, each with the members it touches
    fn touched(&self, near: &Near) -> Items {
        let types: IndexSet<usize> = near.uses.iter().copied().chain(near.members.keys().copied().filter(|&t| self.tile_of(t).kind != Kind::Trait)).collect();
        let mut items = vec![head("Uses", Some(types.len()), DIM)];
        for t in types {
            items.push(self.row(t, None));
            for &m in near.members.get(&t).into_iter().flatten() {
                let member = &self.tile_of(t).members[self.view.plan.boxes[m].number];
                let name = member.inside.map(|i| format!("{}.", self.tile_of(t).members[i].name)).unwrap_or_default() + &member.name;
                items.push(Item::Row(Row { inner: true, small: String::new(), ..self.member_row(m, name) }));
            }
        }
        items
    }

    pub(super) fn place(&self, id: usize, line: usize) -> Item {
        let tile = self.tile_of(id);
        Item::Place { text: format!("{}:{}", self.view.world.map.files[tile.file].path, tile.line + line), open: Act::Open(id, line), copied: false }
    }

    // where a member is used: first by its own type's functions, then by everyone else
    pub(super) fn member(&self, id: Id, t: usize, number: usize) -> Items {
        let (tile, view) = (self.tile_of(t), self.view);
        let member = &tile.members[number];
        let (first, last) = (member.from.0, member.to.0);
        let field = member.kind == Kind::Field;
        // the comment above it, but not the one above the whole type
        let top = tile.code.iter().position(|l| l.contains(&tile.name)).unwrap_or(0);
        let mut above = first;
        while above > 0 && above > top && tile.code[above - 1].trim_start().starts_with("//") { above -= 1; }
        let behind: String = tile.code[last].chars().skip(member.to.1).collect();
        let comment = tile.code[above..first].iter().map(String::as_str).chain([behind.as_str()]).map(|l| l.split_once("//").map_or("", |(_, l)| { let l = l.strip_prefix(['/', '!']).unwrap_or(l); l.strip_prefix(' ').unwrap_or(l) })).collect::<Vec<_>>().join(" ");
        let (total, changes) = view.uses[t][number];

        let mut items = vec![
            Item::Title(vec![span(view.world.map.before_member(t, number), Font::CodeBold, 15.0, COLORS[crate::map::code::TYPE]), span(&member.name, Font::Code, 15.0, COLORS[member_color(member)])], Act::Go { tile: t, line: None, member: None }),
            note(format!("{}{}", if member.kind == Kind::Fn { "function every type with this trait has" } else { member.kind.about() }, if member.ty.is_empty() { String::new() } else { format!(", {}", member.ty) })),
            self.place(t, first),
        ];
        if !comment.trim().is_empty() { items.push(say(comment.trim())); }
        if total > 0 {
            let mut tools = Vec::new();
            if field && changes > 0 { tools.push(Tool { text: "What can change it", tip: "Everything that can end up here", act: Act::Mode(Some(Mode::new(Ask::Up).changing(true))), key: "" }); }
            tools.push(Tool { text: if member.kind == Kind::Fn { "What leads here" } else { "What can use it" }, tip: "Everything that can end up here", act: Act::Mode(Some(Mode::new(Ask::Up))), key: "U" });
            tools.push(Tool { text: "A way here from…", tip: "Pick a function", act: Act::WayFrom(id), key: "" });
            if member.kind == Kind::Fn { tools.push(Tool { text: "What it sets off", tip: "Everything that can happen after it", act: Act::Mode(Some(Mode::new(Ask::Down))), key: "D" }); }
            items.push(Item::Tools(tools));
            if field { items.push(note(if changes > 0 { "A solid arrow changes or makes it, a dashed one only reads." } else { if view.world.graph.alive(&view.world.map, (t, number)) { "Its type can change on the inside, without &mut. Strata sees nobody do that here." } else { "Nothing changes it once it’s made." } })); }
        }
        if member.at.is_none() { items.push(note(format!("It has no name. Only uses like “.{}” are listed, not the ones by position: see who uses {}.", member.name, tile.name))); }
        if member.off || tile.off { items.push(note(off(&tile.why))); }
        else if member.at.is_some() && total == 0 { items.push(note(if self.tests { "Nothing uses it." } else { "Nothing uses it, except maybe tests. Press T to see them." })); }
        let inner: Vec<Id> = (0..tile.members.len()).filter(|&m| tile.members[m].inside == Some(number)).filter_map(|m| view.plan.member(t, m)).collect();
        if !inner.is_empty() {
            items.push(head("Members", Some(inner.len()), COLORS[MEMBER]));
            items.extend(inner.into_iter().map(|m| Item::Row(self.member_row(m, view.plan.boxes[m].name.clone()))));
        }
        let within = |l: &&Link| l.member.is_none() && l.line >= first && l.line <= last && (l.line > first || l.start >= member.from.1) && (l.line < last || l.end <= member.to.1);
        let types: IndexSet<usize> = tile.links.iter().filter(within).map(|l| l.to).filter(|&t| view.seen(t)).collect();
        items.extend(self.list(if field { "Its type" } else { "Types in it" }, &types.into_iter().collect::<Vec<_>>(), |_| None));
        let impls: Vec<usize> = view.world.map.arrows.iter().filter(|a| a.from == t && a.member == Some(number) && a.implements()).map(|a| a.to).filter(|&t| view.seen(t)).collect();
        items.extend(self.list("Implemented by", &impls, |_| None));

        // its own type first
        let own = |user: usize| user == t || self.tile_of(user).of == Some(t);
        let mut all: Vec<(usize, Vec<(usize, u8)>)> = view.uses_of(t, number).into_iter().collect();
        all.sort_by_key(|u| !own(u.0));
        let groups: &[(&str, Option<u8>, crate::draw::paint::Color)] = match member.kind {
            Kind::Field => &[("Changed by", Some(CHANGE), IN), ("Can be changed by", Some(MAY), IN), ("Made by", Some(MAKE), DIM), ("Read by", Some(READ), DIM)],
            Kind::Variant => &[("Made by", Some(MAKE), IN), ("Checked by", Some(READ), DIM)],
            _ => &[("Used by", None, DIM)],
        };
        for &(name, how, ink) in groups {
            let list: Vec<(usize, Vec<usize>)> = all.iter().map(|(user, uses)| { let mut lines: Vec<usize> = uses.iter().filter(|u| how.is_none_or(|h| u.1 == h)).map(|u| u.0).collect(); lines.sort_unstable(); (*user, lines) }).filter(|u| !u.1.is_empty()).collect();
            if list.is_empty() { continue }
            items.push(head(name, Some(list.iter().map(|u| u.1.len()).sum()), ink));
            items.extend(long(list, 12, |(user, lines)| {
                let mut rows = vec![self.row(user, own(user).then(|| "itself".into()))];
                rows.extend(self.lines(user, &lines, &|l| l.to == t && l.member == Some(number) && how.is_none_or(|h| l.how == Some(h)), &[]).into_iter().map(Item::Row));
                rows
            }));
        }
        items
    }

    pub(super) fn tile(&self, id: usize, near: &Near) -> Items {
        let (view, tile) = (self.view, self.tile_of(id));
        let Some(own_box) = view.plan.tiles[id] else { return Vec::new() };
        let (is_fn, is_type) = (tile.kind == Kind::Fn, tile.kind.is_type());
        let used = near.before() || !near.used_by.is_empty() || !near.through.is_empty() || !near.noted_by.is_empty();
        // its first paragraph. The rest is in the code
        let comment = tile.comment().into_iter().take_while(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
        let owner = tile.owner.as_deref().unwrap_or_default();
        // what it is, in one line
        let kind = match (view.world.graph.sneaky.get(&id), tile.takes) {
            (Some(inside), _) => format!("takes &self, but {inside} can change without &mut"),
            (_, "&self") if is_fn => format!("only looks at its {owner}"),
            (_, "&mut self") if is_fn => format!("can change its {owner}"),
            (_, "self") if is_fn => format!("uses up its {}", if owner.is_empty() { "value" } else { owner }),
            _ => tile.kind.about().into(),
        };
        // self: Pin<&mut Self>
        let own = tile.signature.split_once("self: ").filter(|(before, _)| before.ends_with(['(', ' '])).map(|(_, rest)| rest.split([',', ')']).next().unwrap_or_default().trim());
        let kind = match own { Some(own) => format!("{kind} (self: {own})"), None => kind };
        let open = if is_fn || tile.test { None } else if tile.open { Some("open to every folder".into()) } else { Some(format!("only inside {}", view.world.map.files[tile.file].folder)) };
        let about: Vec<String> = [Some(kind), tile.of_trait().map(|t| format!("from {t}")), open].into_iter().flatten().collect();

        let mut items = vec![code_title(view.world.map.full(id)), note(about.join(", ")), self.place(id, 0)];
        if tile.late && let Some(late) = &view.world.map.files[tile.file].late { items.push(Item::Text { spans: vec![span(format!("This can’t be read yet. Line {}: {}. So it’s still how it was before.", late.line, late.why), Font::Ui, 13.0, GONE)], above: 8.0, note: false, tip: String::new() }); }
        if !comment.is_empty() { items.push(say(comment)); }
        if !tile.note.is_empty() { items.push(Item::Text { spans: vec![plain(&tile.note)], above: 8.0, note: true, tip: String::new() }); }
        if tile.off { items.push(note(off(&tile.why))); }
        if !tile.gray.is_empty() { items.push(note(format!("Some of its lines are switched off here: {}.", tile.gray.iter().map(|g| g.2.as_str()).collect::<IndexSet<_>>().into_iter().collect::<Vec<_>>().join("; ")))); }
        if tile.derives.iter().any(|d| d == "Copy") { items.push(note("Copy: whoever gets one gets their own.")); }

        let holders: IndexSet<usize> = view.world.graph.owners[id].iter().map(|o| o.who).filter(|&t| view.seen(t)).collect();
        let mode = |ask| Act::Mode(Some(Mode::new(ask)));
        let mut tools = Vec::new();
        if is_type && tile.kind != Kind::Trait && (!tile.holds.is_empty() || !holders.is_empty()) { tools.push(Tool { text: "What it holds", tip: "What’s inside it, and who has one", act: mode(Ask::Holds), key: "D" }); }
        if used { tools.push(Tool { text: if is_fn { "What leads here" } else { "What can use it" }, tip: "Everything that can end up here", act: mode(Ask::Up), key: "U" }); }
        if is_fn && (near.after() || !near.notes.is_empty()) { tools.push(Tool { text: "What it sets off", tip: "Everything that can happen after it", act: mode(Ask::Down), key: "D" }); }
        if used { tools.push(Tool { text: "A way here from…", tip: "Pick a function", act: Act::WayFrom(own_box), key: "" }); }
        if is_fn && near.after() { tools.push(Tool { text: "A way to…", tip: "Pick a function, a type or a member", act: Act::WayTo(own_box), key: "W" }); }
        tools.push(Tool { text: "Open its file", tip: "The whole file, in the File View. Drag its tab to put it anywhere", act: Act::Text(own_box), key: "Enter" });
        tools.push(Tool { text: if (self.pinned)(id) { "Don’t keep it" } else { "Keep it open" }, tip: "In the Block View, while you go on", act: Act::Pin(id), key: "P" });
        if tile.fresh() { tools.push(Tool { text: if self.view.is_read(id) { "Not read after all" } else { "I’ve read this" }, tip: "The circle next to its name. It opens again when the code changes", act: Act::Read(id), key: "R" }); }
        items.push(Item::Tools(tools));

        items.extend(self.diff(tile));
        if is_type {
            items.extend(self.owned(id));
            if tile.kind != Kind::Trait { items.extend(self.traits(id)); }
            // the whole type: its members and all its functions in this file
            let whole = view.plan.up(own_box).find(|&b| view.plan.boxes[b].what == What::Type).unwrap_or(own_box);
            items.extend(self.sections(whole));
            items.extend(self.elsewhere(id));
            if tile.kind == Kind::Trait { items.extend(self.havers(id)); }
        }
        items.extend(self.stops(id));
        items.extend(self.list("Calls", &near.calls, |_| None));
        items.extend(self.list("Waits for, with .await", &near.waits, |_| None));
        items.extend(self.list("Makes another error, with ?", &near.errors, |_| None));
        for (t, why) in &near.notes { items.push(head(why, None, DIM)); items.push(self.row(*t, None)); }
        items.extend(if !near.members.is_empty() && tile.members.is_empty() { self.touched(near) } else { self.list("Uses", &near.uses, |_| None) });
        items.extend(self.list("Called by", &near.called_by, |_| None));
        items.extend(self.list("Waited for by, with .await", &near.waited_by, |_| None));
        items.extend(self.list("Called with a ? in", &near.errors_by, |_| None));
        for (t, why) in &near.noted_by { items.push(head(why, None, DIM)); items.push(self.row(*t, Some("comes from here".into()))); }
        for (member, tiles) in &near.through { items.extend(self.list(&format!("Called through {}", self.name(*member)), tiles, |_| None)); }
        if is_type {
            let others: Vec<usize> = near.used_by.iter().copied().filter(|&t| t != id && self.tile_of(t).of != Some(id) && !holders.contains(&t)).collect();
            items.extend(self.list("Also used by", &others, |_| None));
        } else { items.extend(self.list(if is_fn { "Passed on by" } else { "Used by" }, &near.used_by, |_| None)); }
        if !tile.test && is_fn { items.extend(self.test_list(&near.tests, None)); }
        items
    }
}
