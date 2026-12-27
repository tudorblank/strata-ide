use crate::diff;
use crate::edit::buffer::{Change, Swap};

// Two people changed the same text, and only what's different between two texts

fn lines(text: &str) -> Vec<String> { text.split_inclusive('\n').map(String::from).collect() }

// What to change in `old` so that it's `new`. Only the letters that are different, so cursors stay where they were
pub fn turn(old: &str, new: &str) -> Change {
    let (a, b) = (lines(old), lines(new));
    let starts = |list: &[String]| { let mut at = 0; let mut out = vec![0]; for l in list { at += l.len(); out.push(at); } out };
    let (from, to) = (starts(&a), starts(&b));
    Change(diff::moved(&a, &b).1.into_iter().map(|(i, x, j, y)| {
        let (was, is) = (&old[from[i]..from[x]], &new[to[j]..to[y]]);
        let start: usize = was.chars().zip(is.chars()).take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum();
        let (was, is) = (&was[start..], &is[start..]);
        let end: usize = was.chars().rev().zip(is.chars().rev()).take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum();
        Swap { at: from[i] + start, old: was[..was.len() - end].into(), new: is[..is.len() - end].into() }
    }).filter(|s| s.old != s.new).collect())
}

// `base`: how it was before both of them began. None: they changed the same lines, or two right next to each other
pub fn together(base: &str, mine: &str, theirs: &str) -> Option<String> {
    let (old, a, b) = (lines(base), lines(mine), lines(theirs));
    let (one, two) = (diff::moved(&old, &a).1, diff::moved(&old, &b).1);
    let (mut out, mut at) = (String::with_capacity(mine.len() + theirs.len()), 0);
    let (mut i, mut j) = (0, 0);
    loop {
        let (x, y) = (one.get(i), two.get(j));
        let (part, new) = match (x, y) {
            (None, None) => break,
            (Some(x), Some(y)) if x.0 <= y.1 && y.0 <= x.1 => {
                // both did exactly the same
                if (x.0, x.1) != (y.0, y.1) || a[x.2..x.3] != b[y.2..y.3] { return None }
                (i, j) = (i + 1, j + 1);
                (x, &a[x.2..x.3])
            }
            (Some(x), y) if y.is_none_or(|y| x.0 < y.0) => { i += 1; (x, &a[x.2..x.3]) }
            (_, Some(y)) => { j += 1; (y, &b[y.2..y.3]) }
            (Some(x), None) => { i += 1; (x, &a[x.2..x.3]) }
        };
        for line in &old[at..part.0] { out += line; }
        for line in new { out += line; }
        at = part.1;
    }
    for line in &old[at..] { out += line; }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::buffer::Buffer;

    #[test]
    fn only_what_is_different() {
        let texts = ["", "a", "a\nb\nc\n", "a\nb\nc", "a\nbă\nc\n", "x\na\nc\n", "\n\n", "a\nbâ\nd\n"];
        for old in texts { for new in texts {
            let (mut text, change) = (Buffer::new(old), turn(old, new));
            text.apply(&change);
            assert!(text.all() == new && text.fine(), "{old:?} -> {new:?}: {change:?}");
            text.apply(&change.back());
            assert_eq!(text.all(), old);
        } }
        assert_eq!(turn("a\n    bcd\ne\n", "a\n  bcd\ne\n").0, [Swap { at: 4, old: "  ".into(), new: String::new() }]);
    }

    #[test]
    fn both_changed_it() {
        let base = "1\n2\n3\n4\n5\n6\n";
        assert_eq!(together(base, "0\n1\n2\n3\n4\n5\n6\n", "1\n2\n3\n4\n5\nsix\n7\n").unwrap(), "0\n1\n2\n3\n4\n5\nsix\n7\n");
        assert_eq!(together(base, "1\n4\n5\n6\n", "1\n2\n3\n4\n5\n6").unwrap(), "1\n4\n5\n6");
        assert_eq!(together(base, "1\nx\n3\n4\n5\n6\n", "1\nx\n3\n4\n5\n6\n").unwrap(), "1\nx\n3\n4\n5\n6\n");
        assert!(together(base, "1\nx\n3\n4\n5\n6\n", "1\ny\n3\n4\n5\n6\n").is_none());
        assert!(together(base, "1\nx\n3\n4\n5\n6\n", "1\n2\ny\n4\n5\n6\n").is_none());
        assert_eq!(together(base, base, "z\n").unwrap(), "z\n");
        assert_eq!(together(base, "z\n", base).unwrap(), "z\n");
    }
}
