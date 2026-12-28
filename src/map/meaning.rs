use crate::map::intro::{read, Part};

// What a name means: its type or its signature, where it's from, and what its documentation says first

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Meaning {
    pub place: String, // core::str
    pub code: Vec<String>,
    pub words: Vec<Part>,
}

impl Meaning {
    // What rust-analyzer says about a name: where it is, its code, and its documentation. None: nothing
    pub fn of(said: &str) -> Option<Self> {
        let mut parts = read(said).into_iter().peekable();
        let mut code = || match parts.peek() { Some(Part::Code(_)) => parts.next().map(|p| match p { Part::Code(lines) => lines, _ => Vec::new() }), _ => None };
        let (first, second) = (code().unwrap_or_default(), code());
        // a path, and then what it is. Only one of them? Then that's what it is
        let (place, code) = match (first.as_slice(), second) { ([place], Some(code)) if !place.contains(' ') => (place.clone(), code), (_, None) => (String::new(), first), (_, Some(code)) => (String::new(), first.into_iter().chain(code).collect()) };
        let it = Self { place, code: code.iter().map(|l| shorter(l)).collect(), words: beginning(parts) };
        (!it.code.is_empty() || !it.words.is_empty()).then_some(it)
    }
    // only the documentation
    pub fn docs(said: &str) -> Option<Self> { let words = beginning(read(said).into_iter()); (!words.is_empty()).then(|| Self { words, ..Self::default() }) }
}

// Until the first title below it: those are examples, and when it stops the program. All of it is a page, and this is a small window
fn beginning(parts: impl Iterator<Item = Part>) -> Vec<Part> {
    parts.filter(|p| !matches!(p, Part::Text(t) if t.starts_with("Implements notable traits"))).skip_while(|p| matches!(p, Part::Title(_))).take_while(|p| !matches!(p, Part::Title(_))).collect()
}

// who looks after its memory and its hashes is nearly always the same, and only makes it longer
pub fn shorter(kind: &str) -> String { [", Global>", ", RandomState>"].iter().fold(kind.to_string(), |all, more| all.replace(more, ">")) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_a_name_is() {
        let trim = Meaning::of("\n```rust\ncore::str\n```\n\n```rust\npub fn trim(&self) -> &str\n```\n\n---\n\nReturns a string slice\nwithout `spaces`.\n\n# Examples\n\n```rust\nlet s = 1;\n```").unwrap();
        assert_eq!(trim, Meaning { place: "core::str".into(), code: vec!["pub fn trim(&self) -> &str".into()], words: vec![Part::Text("Returns a string slice without `spaces`.".into())] });
        // a variable, and what we leave out
        let list = Meaning::of("```rust\nlet a: Vec<HashMap<u8, u8, RandomState, Global>, Global>\n```\n\n---\n\nImplements notable traits: `Iterator<Item = &str>`\n").unwrap();
        assert_eq!((list.place.as_str(), list.code.as_slice(), list.words.len()), ("", &["let a: Vec<HashMap<u8, u8>>".to_string()][..], 0));
        assert_eq!(Meaning::of("```rust\ni32\n```\n---\n\nvalue: 1").map(|m| (m.code, m.words)), Some((vec!["i32".into()], vec![Part::Text("value: 1".into())])));
        assert_eq!((Meaning::of(""), Meaning::of("---"), Meaning::docs("# Examples")), (None, None, None));
        assert_eq!(Meaning::docs("# Name\n\nWords.\n\n# More\n\nno").map(|m| m.words), Some(vec![Part::Text("Words.".into())]));
    }
}
