use std::ops::Range;

use serde_json::Value;

// What could come next while you type: which ones fit, which one comes first, and what's written when you take one.
// Who found them, and how they look, isn't known in here

// "What fits here?" With the texts as they are now, because nobody else has seen what you didn't save
#[derive(Default, PartialEq, Debug)]
pub struct Question {
    pub number: u64, // a later one has a higher number
    pub path: String,
    pub line: usize,
    pub byte: usize, // in that line
    pub texts: Vec<(String, String)>, // this file, and everything else that isn't saved
    pub wanted: bool, // you asked for it with a key. Then it also says when there's nothing
}

impl Question {
    pub fn text(&self) -> &str { self.texts.iter().find(|t| t.0 == self.path).map_or("", |t| &t.1) }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Word, Function, Type, Value, Field, Module, Other }

#[derive(Clone, PartialEq, Debug)]
pub struct Offer {
    pub name: String,
    pub tail: String, // behind its name: (…)
    pub about: String, // its type, or how it's called
    pub from: Option<String>, // it isn't in this file yet. Take it, and this gets a `use`
    pub word: String, // what you type to find it
    pub kind: Kind,
    pub new: String, // what's written
    pub stops: bool, // there are places like $0 in that
    pub left: usize, // it also takes the place of so many bytes before the word: `fn ne`
    pub order: String, // how well it fits, says rust-analyzer. The smallest comes first
    pub old: bool, // you shouldn't use it anymore
    pub also: Vec<Edit>, // and this changes with it, somewhere else
    pub rest: Value, // to ask for its `use` line. Null: that's all there is
}

// This part of the file becomes that. Lines, and bytes in them
#[derive(Clone, PartialEq, Debug)]
pub struct Edit { pub from: (usize, usize), pub to: (usize, usize), pub new: String }

const PART: u32 = 3;
const FAR: u32 = 5;

// Is that what you're typing? The smaller the better. None: no
pub fn fits(word: &str, typed: &str) -> Option<u32> {
    if typed.is_empty() { return Some(0) }
    if word == typed { return Some(0) }
    if word.starts_with(typed) { return Some(1) }
    let small = |c: char| c.to_lowercase().next().unwrap_or(c);
    let (all, wants): (Vec<char>, Vec<char>) = (word.chars().collect(), typed.chars().map(small).collect());
    let low: Vec<char> = all.iter().map(|&c| small(c)).collect();
    if low.starts_with(&wants) { return Some(2) }
    // where a part of a name begins: unwrap_or, HashMap
    let begins = |n: usize| { let c = all[n]; c.is_alphanumeric() && n.checked_sub(1).is_none_or(|b| { let b = all[b]; !b.is_alphanumeric() || c.is_uppercase() && !b.is_uppercase() || c.is_numeric() != b.is_numeric() }) };
    if parts(&low, &wants, &begins) { return Some(PART) }
    if wants.len() > 1 && low.windows(wants.len()).any(|w| w == wants) { return Some(4) }
    // a letter forgotten here and there, but it begins where a part begins
    let first = (0..low.len()).find(|&n| begins(n) && low[n] == wants[0])?;
    let mut rest = low[first..].iter();
    wants.iter().all(|c| rest.any(|o| o == c)).then_some(FAR)
}

// the beginnings of its parts: `uor` is unwrap_or, and `hama` is HashMap
fn parts(all: &[char], wants: &[char], begins: &impl Fn(usize) -> bool) -> bool {
    // how much of `wants` can be done when we're at this letter
    let mut can = vec![false; wants.len() + 1];
    can[0] = true;
    let mut on = vec![false; wants.len() + 1]; // the same, and the letter before this one was the last of it
    for (n, &c) in all.iter().enumerate() {
        let mut next = vec![false; wants.len() + 1];
        for done in 0..wants.len() { if wants[done] == c && (on[done] || begins(n) && can[done]) { next[done + 1] = true; } }
        for (can, &next) in can.iter_mut().zip(&next) { *can |= next; }
        on = next;
    }
    can[wants.len()]
}

// Which of them to show, the best one first. `before`: the line up to the word you're typing
pub fn choose(all: &[Offer], before: &str, typed: &str) -> Vec<usize> {
    let mut found: Vec<(u32, usize)> = all.iter().enumerate().filter_map(|(n, offer)| {
        let whole = before.get(before.len().checked_sub(offer.left)?..)?;
        Some((if whole.is_empty() { fits(&offer.word, typed) } else { fits(&offer.word, &format!("{whole}{typed}")) }?, n))
    }).collect();
    // far-fetched ones, only if there's nothing better
    if found.iter().any(|f| f.0 <= PART) { found.retain(|f| f.0 < FAR); }
    found.sort_by(|a, b| { let (x, y) = (&all[a.1], &all[b.1]); a.0.cmp(&b.0).then_with(|| x.old.cmp(&y.old)).then_with(|| x.order.cmp(&y.order)).then_with(|| x.name.to_lowercase().cmp(&y.name.to_lowercase())) });
    found.into_iter().map(|f| f.1).collect()
}

// What it writes, and what's selected in that afterwards: the first place you have to fill in. `indent`: of the line you're in,
// `unit`: how this file moves things to the right
pub fn fill(offer: &Offer, indent: &str, unit: &str) -> (String, Range<usize>) {
    let mut lines = offer.new.split('\n');
    let mut text = lines.next().unwrap_or_default().to_string();
    for line in lines {
        let words = line.trim_start_matches(' ');
        let deep = line.len() - words.len();
        text += &format!("\n{indent}{}{}{words}", unit.repeat(deep / 4), " ".repeat(deep % 4));
    }
    if !offer.stops { let end = text.len(); return (text, end..end) }
    let letters: Vec<char> = text.chars().collect();
    let (mut out, mut stops) = (String::new(), Vec::new());
    write(&letters, &mut 0, false, &mut out, &mut stops);
    // the first one, and $0 is the last
    let stop = stops.iter().filter(|s| s.0 > 0).min_by_key(|s| s.0).or(stops.first()).map_or(out.len()..out.len(), |s| s.1.clone());
    (out, stop)
}

// $1, ${1}, ${1:what's there until you write something}, ${1|one,of,these|}, and \$ is only a $
fn write(all: &[char], at: &mut usize, inside: bool, out: &mut String, stops: &mut Vec<(usize, Range<usize>)>) {
    let number = |at: &mut usize| { let mut n = None; while let Some(d) = all.get(*at).and_then(|c| c.to_digit(10)) { n = Some(n.unwrap_or(0usize).saturating_mul(10).saturating_add(d as usize)); *at += 1; } n };
    while let Some(&c) = all.get(*at) {
        *at += 1;
        match c {
            '\\' => if let Some(&c) = all.get(*at) { if !"$}\\".contains(c) { out.push('\\'); } out.push(c); *at += 1; } else { out.push(c) },
            '}' if inside => return,
            '$' => {
                let (from, start) = (*at, out.len());
                let open = all.get(*at) == Some(&'{');
                if open { *at += 1; }
                let Some(n) = number(at) else { *at = from; out.push('$'); continue };
                if open {
                    match all.get(*at) {
                        Some(':') => { *at += 1; write(all, at, true, out, stops); }
                        Some('|') => {
                            *at += 1;
                            while let Some(&c) = all.get(*at).filter(|c| !",|".contains(**c)) { out.push(c); *at += 1; }
                            while let Some(&c) = all.get(*at) { *at += 1; if c == '}' { break } }
                        }
                        _ => *at += 1,
                    }
                }
                stops.push((n, start..out.len()));
            }
            c => out.push(c),
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn offer(name: &str, order: &str) -> Offer { Offer { name: name.into(), tail: String::new(), about: String::new(), from: None, word: name.into(), kind: Kind::Function, new: name.into(), stops: false, left: 0, order: order.into(), old: false, also: Vec::new(), rest: Value::Null } }

    #[test]
    fn what_you_type_finds_a_name() {
        let how = |word, typed| fits(word, typed);
        assert_eq!((how("map", ""), how("map", "map"), how("map_or", "map"), how("HashMap", "hash")), (Some(0), Some(0), Some(1), Some(2)));
        for (word, typed) in [("unwrap_or", "uo"), ("unwrap_or", "unor"), ("HashMap", "hm"), ("HashMap", "hama"), ("fn next", "ne"), ("RegexSetBuilder", "rsb"), ("a_ab_abc", "abc")] { assert_eq!(how(word, typed), Some(3), "{word} {typed}"); }
        assert_eq!((how("trim_start", "art"), how("println!", "prln")), (Some(4), Some(5)));
        for (word, typed) in [("split", "x"), ("split", "splits"), ("RegexSet", "t"), ("", "a"), ("ă", "a")] { assert_eq!(how(word, typed), None, "{word} {typed}"); }
        assert_eq!(how("Ăla", "ăl"), Some(2));
    }

    #[test]
    fn the_best_one_comes_first() {
        let names = |all: &[Offer], before: &str, typed: &str| choose(all, before, typed).into_iter().map(|n| all[n].name.clone()).collect::<Vec<_>>();
        let mut all = vec![offer("remap", "1"), offer("map_or", "2"), offer("map", "2"), offer("match_all", "1"), offer("Map", "0"), offer("zip", "0")];
        assert_eq!(names(&all, "a.", "map"), ["map", "map_or", "Map", "remap"]);
        assert_eq!(names(&all, "a.", ""), ["Map", "zip", "match_all", "remap", "map", "map_or"]);
        all[2].old = true;
        assert_eq!(names(&all, "a.", "ma"), ["match_all", "map_or", "map", "Map", "remap"]);
        // only what's far-fetched is left
        assert_eq!((names(&all, "a.", "mch"), names(&all, "a.", "mp")), (vec!["match_all".into()], vec!["Map".to_string(), "map_or".into(), "map".into()]));
        assert_eq!(names(&[offer("simd_else_if", "0"), offer("self", "1")], "", "self"), ["self"]);
        // this one takes the place of `fn` too
        let next = Offer { left: 3, ..offer("fn next", "0") };
        assert_eq!(names(&[next.clone(), offer("new", "0")], "    fn ", "ne"), ["fn next", "new"]);
        assert!(names(std::slice::from_ref(&next), "", "ne").is_empty() && names(&[next], "ă", "ne").is_empty());
    }

    #[test]
    fn what_it_writes() {
        let stops = |new: &str| { let (text, r) = fill(&Offer { new: new.into(), stops: true, ..offer("", "") }, "  ", "\t"); format!("{}‹{}›{}", &text[..r.start], &text[r.clone()], &text[r.end..]) };
        assert_eq!(stops("split($0)"), "split(‹›)");
        assert_eq!(stops("Some(${1:()})$0"), "Some(‹()›)");
        assert_eq!(stops("P { a$1, b$2 }$0"), "P { a‹›, b }");
        assert_eq!(stops("fn a() {\n    $0\n}"), "fn a() {\n  \t‹›\n  }");
        assert_eq!(stops("${2:b} ${1:a${3:c}\\}} \\$1 \\n"), "b ‹ac}› $1 \\n");
        assert_eq!(stops("${1|one,two|} $x $"), "‹one› $x $");
        for broken in ["$", "${", "${1", "${1:", "${1|", "${1|a", "\\", "}", "$99999999999999999999999"] { stops(broken); }
        let plain = fill(&offer("a$0", ""), "", "");
        assert_eq!(plain, ("a$0".into(), 3..3));
    }
}
