use super::*;

// the Problems page, and one problem

// the marks of a borrow, the way they look on the map
pub(super) fn marked(words: &str, bad: crate::draw::paint::Color) -> Vec<Span> {
    words.split_inclusive(['○', '✕', '●']).flat_map(|part| {
        let at = part.find(['○', '✕', '●']).unwrap_or(part.len());
        let (before, mark) = part.split_at(at);
        [plain(before), match mark { "✕" => span(mark, Font::Ui, 17.0, bad), _ => span(mark, Font::Ui, 13.0, BRIGHT) }]
    }).filter(|s| !s.text.is_empty()).collect()
}

impl Panel<'_> {
    pub(super) fn problems(&self) -> Items {
        let (checked, all) = (self.checked, &self.view.problems);
        let mut items = vec![title("Problems")];
        if !checked.trouble.is_empty() {
            items.push(say("The compiler can’t look at this code. Cargo says:"));
            items.push(text(vec![span(&checked.trouble, Font::Ui, 13.0, GONE)]));
        } else if checked.ran && all.is_empty() { items.push(say("The compiler has nothing to say about this code.")); }
        if self.checking { items.push(note(if checked.ran { "It’s looking again…" } else { "The compiler is looking at this code. The first time it also needs everything the code uses, and that can take minutes." })); }
        for (level, name, color) in [(Level::Error, "Errors", GONE), (Level::Warning, "Warnings", crate::draw::ink::WARN)] {
            let list: Vec<usize> = (0..all.len()).filter(|&n| all[n].problem.level == level).collect();
            if list.is_empty() { continue }
            items.push(head(name, Some(list.len()), color));
            let mut last = None;
            items.extend(long(list, 60, |n| {
                let file = all[n].problem.spots.first().map_or("", |s| s.file.as_str());
                let new = last != Some(file);
                last = Some(file);
                let above = new.then(|| Item::Text { spans: vec![dim(if file.is_empty() { "no file" } else { file })], above: 10.0, note: false, tip: String::new() });
                above.into_iter().chain([self.problem_row(n)]).collect()
            }));
        }
        if !checked.left.is_empty() { items.push(head("Not looked at", None, DIM)); items.extend(checked.left.iter().map(note)); }
        // it gives up on a package with mistakes, and on everything that uses it
        if all.iter().any(|f| f.problem.level == Level::Error) { items.push(note("There can be more behind these: some code is only looked at when these are gone.")); }
        if checked.ran { items.push(note("The compiler looks again each time you save. F8 goes to the next one.")); }
        items
    }

    fn problem_row(&self, number: usize) -> Item {
        let found = &self.view.problems[number];
        let one = &found.problem;
        // you changed that line, so maybe it's solved
        let old = matches!(found.at.first(), Some(At::Changed(_)));
        let words = with_code(&one.short()).into_iter().map(|s| if old { Span { ink: FAINT, ..s } } else { s }).collect();
        let point = match found.at.first() { Some(&(At::Line { tile, .. } | At::Tile(tile))) if self.view.seen(tile) => Point::Tile(tile, None), _ => Point::None };
        Item::Row(Row { lead: one.spots.first().map_or(String::new(), |s| s.line.to_string()), tip: one.short().replace('`', ""), point, ..Row::new(words, if old { "changed since" } else { "" }, Self::to_problem(one)) })
    }
    fn to_problem(one: &Problem) -> Act { Act::Mode(Some(Mode { text: one.key.clone(), ..Mode::new(Ask::Problem) })) }

    // of the box you selected
    pub(super) fn wrong_in(&self, id: Id) -> Items {
        let list = self.view.problems_in(id);
        let Some(&first) = list.first() else { return Vec::new() };
        let mut items = vec![head("What the compiler says", Some(list.len()), crate::view::marks::ink(self.view.problems[first].problem.level))];
        items.extend(long(list, 8, |n| vec![self.problem_row(n)]));
        items
    }

    // everything it's about, in the order you'd tell it
    pub(super) fn problem(&self, number: usize) -> Items {
        let found = &self.view.problems[number];
        let one = &found.problem;
        let bad = crate::view::marks::ink(one.level);
        let kind = if one.level == Level::Error { "Error" } else { "Warning" };
        let mut items = vec![Item::Title(with_code(&one.what).into_iter().map(|s| Span { font: if s.font == Font::Code { Font::CodeBold } else { Font::UiBold }, size: 15.0, ink: BRIGHT, ..s }).collect(), Act::None),
            text(vec![span(one.code.as_ref().map_or(kind.into(), |c| format!("{kind} {c}")), Font::Ui, 13.0, bad)]), back()];
        if let Some(story) = one.story() { items.push(text(marked(story, bad))); }
        if one.spots.iter().any(|s| !s.file.is_empty()) { items.push(head("What it’s about", None, DIM)); }
        let mut last = None;
        for row in one.in_rows() {
            let n = row[0];
            let (spot, at) = (&one.spots[n], found.at[n]);
            match at {
                At::Line { tile, line, .. } => {
                    if last.replace(tile) != Some(tile) { items.push(self.row(tile, Some(self.view.world.map.place(tile)))); }
                    items.extend(self.lines(tile, &[line], NO_MARKS, &row.iter().filter_map(|&n| match found.at[n] { At::Line { line, from, to, .. } => Some((line, from, to - from)), _ => None }).collect::<Vec<_>>()).into_iter().map(Item::Row));
                }
                _ => {
                    last = None;
                    let small = format!("{}:{}", spot.file, spot.line);
                    items.push(Item::Row(match at { At::Tile(tile) => Row { small, ..self.tile_row(tile, None) }, _ => Row { tip: small.clone(), ..Row::new(vec![dim(&small)], if matches!(at, At::Changed(_)) { "changed since" } else { "" }, self.view.box_of(at).map_or(Act::None, |id| Act::Box(Some(id)))) } }));
                    if !spot.text.trim().is_empty() { items.push(Item::Text { spans: vec![span(spot.text.trim(), Font::Code, 11.5, TEXT)], above: 0.0, note: false, tip: String::new() }); }
                }
            }
            for spot in row.iter().map(|&n| &one.spots[n]) {
                let words = if spot.words.is_empty() && spot.main { "here" } else { &spot.words };
                if words.is_empty() { continue }
                let mark = match spot.moment { Some(Moment::Start) => "○ ", Some(Moment::Trouble) => "✕ ", Some(Moment::Needed) => "● ", None => "" };
                items.push(Item::Text { spans: marked(mark, bad).into_iter().chain(with_code(words).into_iter().map(|s| Span { ink: if spot.main { bad } else { DIM }, ..s })).collect(), above: 0.0, note: false, tip: String::new() });
            }
        }
        if !one.hints.is_empty() {
            items.push(head("What it adds", None, DIM));
            for hint in &one.hints {
                items.push(Item::Text { spans: with_code(&hint.words), above: 8.0, note: false, tip: String::new() });
                if !hint.code.is_empty() { items.push(Item::Code(hint.code.iter().map(|l| (NEW, l.clone())).collect())); }
            }
        }
        items.push(head("More", None, DIM));
        if let Some(&At::Line { tile, line, .. }) = found.at.first() { items.push(self.place(tile, line)); }
        items.push(fold("Exactly what the compiler says", String::new(), vec![Item::Code(one.all.lines().map(|l| (TEXT, l.to_string())).collect())]));
        if let Some(code) = one.explained() && let Some(Some(parts)) = self.explained.get(code) && !parts.is_empty() { items.push(fold(format!("The long story of {code}"), String::new(), parts.iter().map(Self::part).collect())); }
        if self.view.problems.len() > 1 { items.push(wide(format!("The next problem ({} of {})", number + 1, self.view.problems.len()), Act::Problem(true))); }
        items
    }
}
