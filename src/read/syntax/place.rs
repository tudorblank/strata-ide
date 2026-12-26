use proc_macro2::LineColumn;

// where something is in a text: the line, and how many bytes into it. Both from 0
pub type At = (usize, usize);

// syn counts lines from 1, and letters instead of bytes
pub fn at(place: LineColumn, lines: &[&str]) -> At {
    let line = place.line.saturating_sub(1);
    let text = lines.get(line).copied().unwrap_or_default();
    (line, text.char_indices().nth(place.column).map_or(text.len(), |(byte, _)| byte))
}
