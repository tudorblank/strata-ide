use std::ops::Range;

use crate::edit::buffer::is_word;

// Finds words in a text. `case`: big and small letters are different. `whole`: not in the middle of another word

pub const MOST: usize = 20_000; // more places than this and nobody looks at them all

pub fn find(all: &str, what: &str, case: bool, whole: bool) -> Vec<Range<usize>> {
    if what.is_empty() { return Vec::new() }
    let mut out = Vec::new();
    let mut at = 0;
    let first: Vec<char> = what.chars().next().into_iter().flat_map(char::to_lowercase).collect();
    while at <= all.len() {
        let found = if case { all[at..].find(what).map(|n| at + n..at + n + what.len()) }
            else { all[at..].char_indices().filter(|(_, c)| c.to_lowercase().next() == first.first().copied()).find_map(|(n, _)| same(&all[at + n..], what).map(|long| at + n..at + n + long)) };
        let Some(found) = found else { break };
        if !whole || is_whole(all, &found) { at = found.end; out.push(found); if out.len() >= MOST { break } } else { at = found.start + all[found.start..].chars().next().map_or(1, char::len_utf8); }
    }
    out
}
// how long that is there, if it begins with it. A letter can be longer when it's small
fn same(text: &str, what: &str) -> Option<usize> {
    let mut want = what.chars().flat_map(char::to_lowercase);
    let mut long = 0;
    let mut next = want.next();
    for c in text.chars() {
        if next.is_none() { break }
        for low in c.to_lowercase() { if next != Some(low) { return None } next = want.next(); }
        long += c.len_utf8();
    }
    next.is_none().then_some(long)
}
pub fn is_whole(all: &str, r: &Range<usize>) -> bool {
    let edge = |a: Option<char>, b: Option<char>| !(a.is_some_and(is_word) && b.is_some_and(is_word));
    edge(all[..r.start].chars().next_back(), all[r.start..].chars().next()) && edge(all[..r.end].chars().next_back(), all[r.end..].chars().next())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_words() {
        let all = "Cart cart carts ȘTIE ştie İx\ncart";
        let words = |what, case, whole| find(all, what, case, whole).into_iter().map(|r| r.start).collect::<Vec<_>>();
        assert_eq!(words("cart", false, false).len(), 4);
        assert_eq!(words("cart", true, false).len(), 3);
        assert_eq!(words("cart", true, true).len(), 2);
        assert_eq!((words("știe", false, false).len(), words("x\nC", false, false).len(), words("", false, false).len(), words("zz", false, true).len()), (1, 1, 0, 0));
        assert_eq!(find("aaaa", "aa", true, false), [0..2, 2..4]);
    }
}
