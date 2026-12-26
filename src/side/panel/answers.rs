use super::*;

// the answer to what you asked

impl Panel<'_> {
    pub(super) fn answer(&self, mode: &Mode, data: &Data) -> Items {
        let selected = self.view.selected;
        match data {
            Data::None => Vec::new(),
            Data::Steps { .. } | Data::Holds { .. } if selected.is_none() => Vec::new(),
            Data::Steps { steps, starts, direct, changed } => self.steps(selected.unwrap_or(0), mode, steps, starts, *direct, changed),
            Data::Holds { inside, above } => {
                let id = selected.unwrap_or(0);
                let above = if *above > 0 { format!("{} above it", count(*above, "type")) } else { "and nothing keeps one".into() };
                let mut items = vec![code_title(self.name(id)), say(format!("{} inside it, {above}", count(*inside, "type"))), back(),
                    note("A solid line owns it: when the one above goes, this goes too. A dashed one shares it or only borrows it.")];
                items.extend(self.sections(id).into_iter().take(1 + self.tile_of(self.view.plan.boxes[id].tile).members.len()));
                items
            }
            Data::Way { a, b, found, all, back: other, can_change } => {
                let w = self.view.what(*b).unwrap_or((0, None));
                let ink = w.1.map_or(COLORS[kind_color(self.view.kind(w))], |m| COLORS[member_color(&self.tile_of(w.0).members[m])]);
                let mut items = vec![code_title(self.name(*a)), text(vec![plain("to "), span(self.name(*b), Font::Code, 13.0, ink)]), back()];
                if *can_change { items.push(wide(if mode.changing { "Show every way to it" } else { "Only ways that change it" }, Act::Look(mode.clone().changing(!mode.changing)))); }
                let Some(found) = found else {
                    items.push(say(if mode.changing { "No calls lead from there to something that changes it." } else if mode.not.is_empty() { "No calls lead there." } else { "No other way that calls lead to." }));
                    items.extend(self.refused(mode));
                    if *other { items.push(wide("There is one the other way around", Act::Look(Mode::between(Ask::Way, &mode.to, &mode.from)))); }
                    items.push(note("There can still be a way: a library that calls back, or a closure Strata lost on its way. If you know one, a note can add it: A::b -> C::d = why."));
                    return items;
                };
                let steps = found.way.len() - usize::from(w.1.is_none() && self.view.kind(w) == Kind::Fn);
                let map = &self.view.world.map;
                let not = self.view.refused(mode);
                let whens: Vec<&When> = found.way.windows(2).filter_map(|w| {
                    let via = self.view.world.graph.via(map, w[0], w[1], &not, found.later)?;
                    Some(via.needs(map))
                }).flatten().collect();
                let needs = whens.iter().filter(|w| w.decides()).count();
                items.push(say(format!("The shortest way: {}{}", count(steps, "step"), if needs > 0 { format!(", if {} true", if needs == 1 { "1 thing is".into() } else { format!("{needs} things are") }) } else { String::new() })));
                if !whens.is_empty() { items.push(note("What each step needs is above it. Click one to look for a way without it.")); }
                if found.later { items.push(note("Calls alone don’t lead there. This way goes through a closure or a function that’s handed over: dashed in the strip.")); }
                items.extend(self.refused(mode));
                if found.on.len() > found.way.len() {
                    items.push(wide(if *all { "Only light up the shortest".into() } else { format!("Light up every way ({} functions)", found.on.len()) }, Act::Look(Mode { all: Some(!all), ..mode.clone() })));
                    items.push(head("On some way", Some(found.on.len()), DIM));
                    let mut on: Vec<(Step, usize)> = found.on.iter().map(|(s, n)| (*s, *n)).collect();
                    on.sort_by_key(|s| s.1);
                    items.extend(long(on, 40, |(step, far)| { let mut row = self.step(step); row.lead = far.to_string(); vec![Item::Row(row)] }));
                }
                items
            }
            Data::Impact { changed, steps, tests } => {
                let mut items = vec![title("What your change can affect"), note(format!("Changed {}, and everything that leads to it.", self.view.world.map.since)), back(), head("Changed", Some(changed.len()), FRESH)];
                items.extend(self.rows(changed, 12));
                items.push(say(if steps.is_empty() { "Nothing else depends on it.".into() } else { format!("{} can feel it.", count(steps.len(), "function")) }));
                items.extend(self.test_list(tests, Some("No test gets to it.")));
                items
            }
            Data::Read(order) => {
                let all: Vec<usize> = order.tiles().collect();
                let read = all.iter().filter(|&&t| self.view.is_read(t)).count();
                let mut items = vec![title("Read your change"), note(format!("Changed {}.", self.view.world.map.since)), say(if read == all.len() { "You’ve read all of it.".into() } else { format!("{read} of {} read", all.len()) }), back()];
                items.push(note(if mode.turned { "What’s used comes first, then who uses it. What has to do with each other stays together." } else { "Who uses something comes first, then what it uses. What has to do with each other stays together." }));
                if order.round { items.push(note("Some of these use each other in a circle. Nobody is first there.")); }
                items.push(wide(if mode.turned { "Start with who uses it" } else { "Start with what’s used" }, Act::Look(Mode { turned: !mode.turned, opened: Vec::new(), ..mode.clone() })));
                items.push(head("How it goes", None, DIM));
                items.push(Item::Keys(&[("Space", "read it, on to the next"), ("R", "not read after all"), ("↓ ↑", "only look")]));
                items.push(note("The circle is for you. It means you understand this code, and it opens again when the code changes. Space shows the lines that are hidden first."));
                items.extend(self.hidden());
                items.extend(self.calm());
                items.extend(self.paths());
                items.extend(self.gone());
                items
            }
            Data::Text(found) => {
                let mut items = vec![title(format!("“{}”", mode.text)), note(format!("{} in {} of code", count(found.iter().map(|f| f.1.len()).sum(), "time"), count(found.len(), "piece"))), back()];
                items.extend(long(found.iter().collect(), 30, |(tile, hits)| self.with_lines(*tile, &hits.iter().map(|h| h.0).collect::<Vec<_>>(), NO_MARKS, hits)));
                items
            }
            Data::Crash(list) => {
                let mut items = vec![title("Where it can crash"), back()];
                for (name, kind, about) in [("Stops the program", CRASH, "If it ever gets there: unwrap, expect, panic! and assert!. In a constant it only stops the compiler."), ("Stops if there’s no such place", INDEX, "list[i] with an i that’s too big."), ("Gives the problem to its caller", PASS, "The ? sign. Nothing crashes here.")] {
                    let some: Words = list.iter().map(|&t| (t, self.fails(t, kind))).filter(|f| !f.1.is_empty()).collect();
                    if some.is_empty() { continue }
                    items.push(head(name, Some(some.iter().map(|f| f.1.len()).sum()), if kind == CRASH { GONE } else { DIM }));
                    items.push(note(about));
                    items.extend(long(some, 14, |(tile, at)| self.with_lines(tile, &at.iter().map(|h| h.0).collect::<Vec<_>>(), NO_MARKS, &at)));
                }
                items
            }
            Data::Problem(number) => self.problem(*number),
            Data::Pairs(pairs) => {
                let mut items = vec![title("Folders that use each other"), note("Neither can be understood, or used, without the other. Click one to see why."), back()];
                for &(a, b) in pairs {
                    let arrow = &self.view.plan.arrows[a];
                    items.push(head(format!("{} and {}", arrow.from, arrow.to), None, DIM));
                    for n in [a, b] { let arrow = &self.view.plan.arrows[n]; items.push(self.arrow_row(&arrow.from, &arrow.to, arrow.times)); }
                }
                items
            }
            Data::List(list, maybe) => {
                let mut items = vec![title(if mode.ask == Ask::Unused { "Nothing uses these" } else { "Only tests use these" }), note("A hint, not a verdict: a library can still use them, and what you just wrote may be waiting for its first use."), back()];
                if mode.ask == Ask::OnlyTests { items.push(note("Benchmarks, examples and build.rs count as tests here.")); }
                if *maybe > 0 { items.push(note(format!("Left out: {} with a name that’s also in a macro of this project. That macro may use them.", count(*maybe, "piece")))); }
                items.extend(long(list.clone(), 60, |(tile, member)| match member.and_then(|m| self.view.plan.member(tile, m)) {
                    None => vec![self.row(tile, None)],
                    Some(id) => vec![Item::Row(self.member_row(id, self.name(id)))],
                }));
                items
            }
            Data::Arrow { a, b, found } => {
                let words = format!("{} → {}", self.name(*a), self.name(*b));
                let (from, to) = (&self.view.plan.boxes[*a], &self.view.plan.boxes[*b]);
                let mut items = vec![if from.what == What::Folder { title(words) } else { code_title(words) }, note(format!("{} in {} of code", count(found.iter().map(|f| f.1.len()).sum(), "time"), count(found.len(), "piece")))];
                if let Some(rule) = self.view.world.map.broken.iter().find(|r| r.from == from.name && r.to == to.name) { items.push(text(vec![span(format!("This breaks a rule. {}", rule.why), Font::Ui, 13.0, GONE)])); }
                items.push(back());
                let inside: std::collections::HashSet<usize> = self.view.tiles_in(*b).into_iter().collect();
                let member = self.view.what(*b).and_then(|w| w.1);
                items.extend(long(found.iter().collect(), 25, |(tile, lines)| self.with_lines(*tile, lines, &|l| inside.contains(&l.to) && (member.is_none() || l.member == member), &[])));
                items
            }
        }
    }

    // what you said no to, and how to take that back
    fn refused(&self, mode: &Mode) -> Items {
        if mode.not.is_empty() { return Vec::new() }
        let mut items = vec![head("Not this way", Some(mode.not.len()), DIM)];
        items.extend(mode.not.iter().enumerate().map(|(i, (_, sign))| {
            let mut without = mode.clone();
            without.not.remove(i);
            let words = sign.split('\n').next().unwrap_or_default().trim();
            Item::Row(Row { tip: words.into(), ..Row::new(vec![span(words, Font::Code, 12.0, FAINT)], "allow it again", Act::Look(without)) })
        }));
        items
    }

    // everything that leads here, or that this one sets off
    pub(super) fn steps(&self, id: Id, mode: &Mode, steps: &crate::map::graph::Steps, starts: &[Step], direct: bool, changed: &[Id]) -> Items {
        let up = mode.ask == Ask::Up;
        let total = steps.values().filter(|&&n| direct || n > 0).count();
        let what = if mode.changing { "can change it" } else if up { "can lead here" } else { "it can set off" };
        let mut items = vec![code_title(self.name(id)), say(format!("Everything {}{what}: {}", if up { "that " } else { "" }, count(total, "function"))), back()];
        if let Some((tile, Some(member))) = self.view.what(id) && up && self.view.kind((tile, Some(member))) == Kind::Field && self.view.uses[tile][member].1 > 0 {
            items.push(wide(if mode.changing { "Show everything that uses it" } else { "Only what can change it" }, Act::Look(Mode::new(Ask::Up).changing(!mode.changing))));
        }
        if total == 0 { items.push(note(if !up { "It calls nothing in the project." } else if mode.changing { "Nothing in the project changes it." } else if self.view.start_of(id).is_some() { "Nothing in the project calls it by its name." } else { "Nothing in the project uses it." })); }
        // stored or passed on: who runs it then, the code doesn't say
        if up && let Some(step) = self.view.start_of(id) {
            let named: Vec<(Step, usize)> = self.view.world.graph.named(&self.view.world.map, step).filter(|(s, _)| self.view.seen(s.tile)).collect();
            if !named.is_empty() {
                items.push(head("Passed on by", Some(named.len()), DIM));
                items.push(note("These name it without calling it. It runs later, or never."));
                items.extend(long(named, 6, |(s, link)| self.with_lines(s.tile, &[self.tile_of(s.tile).links[link].line], &|l| l.to == step.tile && l.member == step.member, &[])));
            }
        }
        if up && let Some(step) = self.view.start_of(id) {
            let runners: Vec<(Step, usize)> = self.view.world.graph.runners(step).into_iter().filter(|(s, _)| self.view.seen(s.tile)).collect();
            if !runners.is_empty() {
                items.push(head("Runs it when it’s handed over", Some(runners.len()), DIM));
                items.push(note("By itself, or in a closure. These aren’t counted above."));
                items.extend(long(runners, 6, |(s, line)| self.with_lines(s.tile, &[line], NO_MARKS, &[])));
            }
        }
        if !starts.is_empty() && total > 0 {
            items.push(head("It can start at", Some(starts.len()), DIM));
            items.extend(long(starts.to_vec(), 6, |s| vec![Item::Row(self.step(s))]));
        }
        // code it runs that's written somewhere else
        if !up && let Some(step) = self.view.start_of(id) {
            let givers: Vec<(usize, usize)> = self.view.world.graph.givers(step).into_iter().filter(|g| self.view.seen(g.0)).collect();
            if !givers.is_empty() {
                items.push(head("It also runs what these give it", Some(givers.len()), DIM));
                items.push(note("Closures and functions they hand over. What’s in those isn’t counted above."));
                items.extend(long(givers, 6, |(tile, link)| vec![{ let mut row = self.row(tile, None); if let Item::Row(r) = &mut row { r.act = Act::Go { tile, line: Some(self.tile_of(tile).links[link].line), member: None }; } row }]));
            }
        }
        if !changed.is_empty() {
            items.push(head("It can end up changing", Some(changed.len()), COLORS[MEMBER]));
            let from = self.view.plan.key(id);
            items.extend(long(changed.to_vec(), 8, |m| {
                let mut row = self.member_row(m, self.name(m));
                row.act = Act::Mode(Some(Mode::between(Ask::Way, from, self.view.plan.key(m)).changing(true)));
                vec![Item::Row(row)]
            }));
        }
        items.push(note("It’s what can happen, not what always happens. What a library calls back isn’t in here, only in the notes."));
        items
    }

    pub(super) fn test_list(&self, tests: &[usize], none: Option<&str>) -> Items {
        if tests.is_empty() { return none.map_or(Vec::new(), |none| vec![head("Tests that reach it", Some(0), DIM), note(none)]) }
        let mut items = vec![head("Tests that reach it", Some(tests.len()), DIM)];
        items.extend(self.rows(tests, 5));
        items
    }

    pub(super) fn arrow_row(&self, from: &str, to: &str, times: usize) -> Item { Item::Row(Row::new(vec![plain(format!("{from} → {to}"))], count(times, "time"), Act::Mode(Some(Mode::between(Ask::Arrow, from, to))))) }

    pub(super) fn fails(&self, tile: usize, kind: u8) -> Vec<(usize, usize, usize)> { self.tile_of(tile).fails.iter().filter(|f| f.kind == kind).map(|f| (f.line, f.from, f.to.saturating_sub(f.from))).collect() }
}
