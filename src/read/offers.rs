use serde_json::{json, Value};

use crate::map::meaning::{shorter, Meaning};
use crate::offers::{Edit, Kind, Offer, Question};
use crate::read::rust_analyzer::RustAnalyzer;

// What rust-analyzer says when you type, in the words of the rest of Strata

pub fn ask(it: &mut RustAnalyzer, question: &Question) -> Result<Vec<Offer>, String> {
    let said = it.ask("textDocument/completion", vec![it.about(&question.path, Some((question.line, question.byte)))])?;
    let Some(said) = said.first() else { return Ok(Vec::new()) };
    let list = said["items"].as_array().or(said.as_array());
    Ok(list.into_iter().flatten().filter_map(|item| offer(item, question)).collect())
}

// You took one. What else has to change for it? That's a `use`, or something in front of it
pub fn more(it: &mut RustAnalyzer, question: &Question, item: Value) -> Result<Vec<Edit>, String> {
    let known = edits(&item);
    Ok(edits(&whole(it, question, item)?).into_iter().filter(|e| !known.contains(e)).collect())
}
// what its documentation says
pub fn docs(it: &mut RustAnalyzer, question: &Question, item: Value) -> Result<Option<Meaning>, String> {
    let said = whole(it, question, item)?;
    Ok(said["documentation"]["value"].as_str().or(said["documentation"].as_str()).and_then(Meaning::docs))
}
// What this name is. It's the name at that place, so it doesn't matter where in it
pub fn meaning(it: &mut RustAnalyzer, question: &Question) -> Result<Option<Meaning>, String> {
    let said = it.ask("textDocument/hover", vec![it.about(&question.path, Some((question.line, question.byte)))])?;
    Ok(said.first().and_then(|s| s["contents"]["value"].as_str()).and_then(Meaning::of))
}

fn whole(it: &mut RustAnalyzer, question: &Question, mut item: Value) -> Result<Value, String> {
    // the text is the same as when we asked, but it can have seen others since then
    if let (Some(version), Some(data)) = (it.version(&question.path), item["data"].as_object_mut()) { data.insert("version".into(), json!(version)); }
    Ok(it.ask("completionItem/resolve", vec![item])?.pop().unwrap_or_default())
}

fn text(of: &Value) -> String { of.as_str().unwrap_or_default().to_string() }
fn place(at: &Value) -> Option<(usize, usize)> { Some((at["line"].as_u64()? as usize, at["character"].as_u64()? as usize)) }
fn edits(item: &Value) -> Vec<Edit> { item["additionalTextEdits"].as_array().into_iter().flatten().filter_map(edit).collect() }
fn edit(it: &Value) -> Option<Edit> { Some(Edit { from: place(&it["range"]["start"])?, to: place(&it["range"]["end"])?, new: it["newText"].as_str()?.into() }) }

// None: it wants to change something else than what's in front of the cursor
fn offer(item: &Value, question: &Question) -> Option<Offer> {
    let label = item["label"].as_str()?;
    let edit = edit(&item["textEdit"])?;
    let here = (question.line, question.byte);
    if edit.to != here || edit.from.0 != here.0 { return None }
    let line = question.text().split('\n').nth(here.0)?;
    let before = line.get(..here.1)?;
    let typed = before.len() - before.trim_end_matches(|c: char| c.is_alphanumeric() || c == '_').len();
    let left = (here.1 - edit.from.1).checked_sub(typed)?;
    // `split(…)`, `fn next(..)`, `Regex {…}`
    let cut = label.find(['(', '{']).filter(|&n| n > 0).unwrap_or(label.len());
    let (name, tail) = (label[..cut].trim_end(), &label[cut..]);
    let stops = item["insertTextFormat"] == 2;
    let mut about = text(&item["labelDetails"]["description"]);
    if about.contains('$') { about = without_stops(&about); }
    if about.strip_prefix(name).is_some_and(|rest| rest.is_empty() || rest.starts_with('<')) { about.clear(); } // a type's type is only its name again
    if about.starts_with("macro") { about.clear(); } // its ! says so already
    about = shorter(&about);
    let mut tail = tail.replace("(..)", "(…)");
    if let Some((needs, gives)) = signature(&about, name) { (tail, about) = (needs, gives); }
    let from = item["labelDetails"]["detail"].as_str().and_then(|d| d.trim().strip_prefix("(use ")?.strip_suffix(')')).map(String::from);
    let old = item["deprecated"] == true || item["tags"].as_array().is_some_and(|t| t.iter().any(|t| *t == 1));
    Some(Offer {
        name: name.into(), tail, about, from, old, stops, left,
        word: item["filterText"].as_str().unwrap_or(label).into(),
        kind: match item["kind"].as_u64() {
            Some(2..=4) => Kind::Function,
            Some(7 | 8 | 13 | 22 | 25) => Kind::Type,
            Some(12 | 20 | 21) => Kind::Value,
            Some(5 | 10) => Kind::Field,
            Some(9) => Kind::Module,
            Some(14) => Kind::Word,
            _ => Kind::Other,
        },
        new: edit.new,
        also: edits(item),
        order: text(&item["sortText"]),
        rest: if item["data"].is_null() { Value::Null } else { item.clone() },
    })
}

// `pub fn split<P>(&self, by: P) -> Split`: what it needs, (&self, by: P), and what you get
fn signature(about: &str, name: &str) -> Option<(String, String)> {
    let (front, rest) = about.split_once("fn ")?;
    let rest = &rest.strip_prefix(name)?;
    let rest = &rest[rest.find('(')?..];
    let mut deep = 0;
    let end = rest.char_indices().find_map(|(n, c)| { match c { '(' => deep += 1, ')' => deep -= 1, _ => {} } (deep == 0).then_some(n + 1) })?;
    let gives = rest[end..].trim().strip_prefix("->").unwrap_or_default();
    let gives = gives.split("where").next().unwrap_or_default().trim();
    Some((rest[..end].split_whitespace().collect::<Vec<_>>().join(" "), format!("{}{gives}", if front.contains("unsafe") { "unsafe " } else { "" }).trim().into()))
}

// Regex { meta$1 }$0
fn without_stops(text: &str) -> String {
    let mut parts = text.split('$');
    let first = parts.next().unwrap_or_default().to_string();
    parts.fold(first, |all, part| all + part.trim_start_matches(|c: char| c.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str, item: Value) -> Option<Offer> {
        let byte = line.find('|').unwrap();
        offer(&item, &Question { path: "a.rs".into(), line: 1, byte, texts: vec![("a.rs".into(), format!("\n{}", line.replace('|', "")))], ..Question::default() })
    }
    fn change(from: usize, to: usize, new: &str) -> Value { json!({ "range": { "start": { "line": 1, "character": from }, "end": { "line": 1, "character": to } }, "newText": new }) }

    #[test]
    fn reads_what_rust_analyzer_says() {
        let one = read("  s.sp|", json!({ "label": "split(…)", "labelDetails": { "description": "fn(&self, P)" }, "kind": 2, "sortText": "7", "filterText": "split", "insertTextFormat": 2, "textEdit": change(4, 6, "split($0)"), "data": { "hash": "x" } })).unwrap();
        assert_eq!((one.name.as_str(), one.tail.as_str(), one.about.as_str(), one.left, one.stops, one.kind, one.rest.is_null()), ("split", "(…)", "fn(&self, P)", 0, true, Kind::Function, false));
        let long = read("|", json!({ "label": "get(…)", "labelDetails": { "description": "pub const unsafe fn get<P>(&self, by: fn(P) -> bool) -> Vec<P, Global>\nwhere\n    P: Eq" }, "kind": 2, "textEdit": change(0, 0, "get()") })).unwrap();
        assert_eq!((long.name.as_str(), long.tail.as_str(), long.about.as_str()), ("get", "(&self, by: fn(P) -> bool)", "unsafe Vec<P>"));
        let map = read("Ha|", json!({ "label": "HashMap", "labelDetails": { "detail": " (use std::collections::HashMap)", "description": "HashMap" }, "kind": 22, "tags": [1], "textEdit": change(0, 2, "HashMap") })).unwrap();
        assert_eq!((map.from.as_deref(), map.about.as_str(), map.old, map.kind, map.rest.is_null()), (Some("std::collections::HashMap"), "", true, Kind::Type, true));
        let next = read("ă fn ne|", json!({ "label": "fn next(..)", "kind": 2, "filterText": "fn next", "textEdit": change(3, 8, "fn next()") })).unwrap();
        assert_eq!((next.name.as_str(), next.tail.as_str(), next.left), ("fn next", "(…)", 3));
        let regex = read("|", json!({ "label": "Regex {…}", "labelDetails": { "description": "Regex { meta$1, b$2 }$0" }, "kind": 6, "textEdit": change(0, 0, "Regex") })).unwrap();
        assert_eq!((regex.name.as_str(), regex.tail.as_str(), regex.about.as_str()), ("Regex", "{…}", "Regex { meta, b }"));
        let boxed = read("s.pin|", json!({ "label": "pinbox", "kind": 15, "textEdit": change(2, 5, "Box::pin(s)"), "additionalTextEdits": [change(0, 2, "")] })).unwrap();
        assert_eq!(boxed.also, [Edit { from: (1, 0), to: (1, 2), new: String::new() }]);
        // it's about another place, or about nothing at all
        for wrong in [json!({ "label": "a", "textEdit": change(0, 9, "a") }), json!({ "label": "a", "textEdit": change(1, 2, "a") }), json!({ "label": "a" }), json!({}), json!(null)] { assert!(read("abc|", wrong).is_none()); }
    }
}
