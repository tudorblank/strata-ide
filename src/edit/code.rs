use std::ops::Range;

// The little an editor has to know about Rust by itself, also when it's broken: what's a text, what's a comment, and which
// brackets belong together

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Text, Comment }

pub const PAIRS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];
pub fn closes(open: char) -> Option<char> { PAIRS.iter().find(|p| p.0 == open).map(|p| p.1) }
pub fn opens(close: char) -> Option<char> { PAIRS.iter().find(|p| p.1 == close).map(|p| p.0) }

// every text and every comment, in order
pub fn quiet(all: &str) -> Vec<(Range<usize>, Kind)> {
    let b = all.as_bytes();
    let get = |at: usize| b.get(at).copied().unwrap_or(0);
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c >= 128;
    let (mut out, mut at) = (Vec::new(), 0);
    while at < b.len() {
        let start = at;
        match b[at] {
            b'/' if get(at + 1) == b'/' => { while at < b.len() && b[at] != b'\n' { at += 1; } out.push((start..at, Kind::Comment)); }
            b'/' if get(at + 1) == b'*' => {
                let mut deep = 0;
                while at < b.len() {
                    if b[at] == b'/' && get(at + 1) == b'*' { deep += 1; at += 2; }
                    else if b[at] == b'*' && get(at + 1) == b'/' { deep -= 1; at += 2; if deep == 0 { break } }
                    else { at += 1; }
                }
                at = at.min(b.len());
                out.push((start..at, Kind::Comment));
            }
            b'"' => { at += 1; while at < b.len() && b[at] != b'"' { at += if b[at] == b'\\' { 2 } else { 1 }; } at = (at + 1).min(b.len()); out.push((start..at, Kind::Text)); }
            // r"..", r#".."#, br"..". Not the end of a name, and not r#type
            b'r' if (start == 0 || !word(b[start - 1]) || b[start - 1] == b'b') && matches!(get(at + 1), b'"' | b'#') => {
                let hashes = b[at + 1..].iter().take_while(|&&c| c == b'#').count();
                if get(at + 1 + hashes) != b'"' { at += 1; continue }
                at += hashes + 2;
                while at < b.len() && !(b[at] == b'"' && b[at + 1..].iter().take_while(|&&c| c == b'#').count() >= hashes) { at += 1; }
                at = (at + 1 + hashes).min(b.len());
                out.push((start..at, Kind::Text));
            }
            // 'a' and '\'', and not the lifetime 'a
            b'\'' => {
                let end = if get(at + 1) == b'\\' { b[(at + 3).min(b.len())..].iter().take(12).position(|&c| c == b'\'').map(|n| at + 4 + n) }
                    else { all[at + 1..].chars().next().map(|c| at + 1 + c.len_utf8()).filter(|&end| get(end) == b'\'' && end > at + 1 && get(at + 1) != b'\'').map(|end| end + 1) };
                match end { Some(end) => { at = end; out.push((start..at, Kind::Text)); } None => at += 1 }
            }
            _ => at += 1,
        }
    }
    out
}

pub fn inside(quiet: &[(Range<usize>, Kind)], at: usize) -> Option<Kind> {
    let n = quiet.partition_point(|q| q.0.start < at);
    let (range, kind) = quiet.get(n.checked_sub(1)?)?;
    // at the end of a // comment you're still in it
    (at < range.end || *kind == Kind::Comment && at == range.end).then_some(*kind)
}

// The bracket that belongs to this one. Those in texts and comments don't count
pub fn partner(all: &str, at: usize) -> Option<usize> {
    let this = all.get(at..)?.chars().next()?;
    let quiet = quiet(all);
    let skip = |at: usize| { let n = quiet.partition_point(|q| q.0.start <= at); n > 0 && at < quiet[n - 1].0.end };
    if skip(at) { return None }
    let (other, forward) = match (closes(this), opens(this)) { (Some(c), _) => (c, true), (_, Some(o)) => (o, false), _ => return None };
    let mut deep = 0usize;
    let mut look = |(n, c): (usize, char)| {
        if (c != this && c != other) || skip(n) { return None }
        if c == this { deep += 1; } else { deep = deep.saturating_sub(1); }
        (deep == 0).then_some(n)
    };
    if forward { all[at..].char_indices().map(|(n, c)| (at + n, c)).find_map(&mut look) } else { all[..=at].char_indices().rev().find_map(&mut look) }
}

// The closest brackets around this part. Gives back where they are
pub fn around(all: &str, part: &Range<usize>) -> Option<(usize, usize)> {
    let quiet = quiet(all);
    let mut open: Vec<(usize, char)> = Vec::new();
    let mut next = quiet.iter().map(|q| &q.0).peekable();
    let mut best = None;
    let mut skip = 0;
    for (at, c) in all.char_indices() {
        if at < skip { continue }
        if let Some(q) = next.next_if(|q| q.start == at) { skip = q.end; continue }
        if closes(c).is_some() { open.push((at, c)); }
        else if let Some(o) = opens(c) && let Some(n) = open.iter().rposition(|x| x.1 == o) {
            let start = open[n].0;
            open.truncate(n);
            if start < part.start && at >= part.end { best = Some((start, at)); break }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_texts_and_comments() {
        let code = "let a = \"x\\\"(\"; // it's\n/* /* ( */ ) */ let b: &'a str = r#\"\"(\"#; '(' '\\'' 'ă' r#type b\"x\"";
        let seen: Vec<&str> = quiet(code).into_iter().map(|q| &code[q.0]).collect();
        assert_eq!(seen, ["\"x\\\"(\"", "// it's", "/* /* ( */ ) */", "r#\"\"(\"#", "'('", "'\\''", "'ă'", "\"x\""]);
        for broken in ["\"", "'", "'\\", "/*", "r#\"", "r#", "//", "\"\\", "b'", "''", "'\\u{1"] { quiet(broken); }
    }

    #[test]
    fn brackets_belong_together() {
        let code = "fn a(x: [u8; 2]) { b(\"}\"); /* } */ }";
        let brace = code.find('{').unwrap();
        assert_eq!(partner(code, brace), Some(code.len() - 1));
        assert_eq!(partner(code, code.len() - 1), Some(brace));
        assert_eq!((partner(code, 0), partner("(((", 1), partner(")", 0)), (None, None, None));
        let x = code.find('8').unwrap();
        assert_eq!(around(code, &(x..x)), Some((code.find('[').unwrap(), code.find(']').unwrap())));
        assert_eq!(around(code, &(0..2)), None);
    }
}
