use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;

use crate::places;

// opens a line of code in the editor you have

// what can open a file at a line, first one found
const EDITORS: [(&str, &str); 7] = [
    ("code", "code -g {file}:{line}"), ("codium", "codium -g {file}:{line}"), ("zed", "zed {file}:{line}"), ("zeditor", "zeditor {file}:{line}"),
    ("rustrover", "rustrover --line {line} {file}"), ("subl", "subl {file}:{line}"), ("kate", "kate -l {line} {file}"),
];

pub fn find_editor() -> Option<String> { EDITORS.iter().find(|(name, _)| places::program(name).is_some()).map(|(_, command)| command.to_string()) }

// Err: what to tell the user
pub fn open_editor(editor: Option<&str>, root: &Path, file: &str, line: usize) -> Result<(), String> {
    let command = editor.ok_or("No editor found. Start Strata with --editor \"code -g {file}:{line}\"")?;
    let full = root.join(file).display().to_string();
    // no shell in between, so a strange file name is only a strange file name
    let mut words = command.split_whitespace().map(|w| w.replace("{file}", &full).replace("{line}", &line.to_string()));
    let program = words.next().ok_or("--editor is empty")?;
    let mut started = Command::new(places::program(&program).unwrap_or_else(|| program.clone().into())).args(words).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
        .map_err(|e| format!("Can't start {program}: {e}"))?;
    thread::spawn(move || started.wait());
    Ok(())
}
