use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::places;

// rustfmt, for a text that isn't saved yet. It works in the folder of the file, so the project's own rustfmt.toml counts

pub fn format(file: &Path, text: &str) -> Result<String, String> {
    let folder = file.parent().unwrap_or(Path::new("."));
    let mut command = Command::new(places::program("rustfmt").unwrap_or_else(|| "rustfmt".into()));
    command.args(["--emit", "stdout", "--quiet", "--edition", &edition(folder)]).current_dir(folder);
    let mut run = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|why| format!("Can’t start rustfmt: {why}. `rustup component add rustfmt` installs it"))?;
    let (input, text) = (run.stdin.take(), text.to_string());
    // on its own: it can already be answering while we're still talking
    let talk = std::thread::spawn(move || { if let Some(mut input) = input { let _ = input.write_all(text.as_bytes()); } });
    let said = run.wait_with_output().map_err(|why| format!("rustfmt stopped: {why}"))?;
    let _ = talk.join();
    if !said.status.success() { return Err(trouble(&String::from_utf8_lossy(&said.stderr))) }
    String::from_utf8(said.stdout).map_err(|_| "rustfmt gave back something strange".into())
}

// "error: expected one of..." and "--> <stdin>:3:5"
fn trouble(said: &str) -> String {
    let what = said.lines().find_map(|l| l.strip_prefix("error: ").or_else(|| l.strip_prefix("error[")?.split_once("]: ").map(|x| x.1))).unwrap_or_else(|| said.lines().next().unwrap_or("it doesn’t say why"));
    let line = said.lines().find_map(|l| l.trim_start().strip_prefix("--> ")?.rsplit(':').nth(1).map(String::from));
    match line { Some(line) => format!("rustfmt can’t read this yet, line {line}: {what}"), None => format!("rustfmt can’t do this: {what}") }
}

// Which Rust it's written in, says the closest Cargo.toml. Or the one of the workspace, if that one points there
fn edition(folder: &Path) -> String {
    let mut files = folder.ancestors().map(|f| f.join("Cargo.toml")).filter(|f| f.is_file());
    let Some(own) = files.next() else { return "2021".into() };
    match said(&own, "package") {
        Said::This(year) => year,
        Said::Above => files.find_map(|f: PathBuf| match said(&f, "workspace.package") { Said::This(year) => Some(year), _ => None }).unwrap_or_else(|| match said(&own, "workspace.package") { Said::This(year) => year, _ => "2021".into() }),
        Said::Nothing => "2015".into(), // that's what cargo does then
    }
}
enum Said { This(String), Above, Nothing }
fn said(file: &Path, part: &str) -> Said {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let mut here = false;
    for line in text.lines().map(|l| l.split('#').next().unwrap_or("").trim()) {
        if let Some(head) = line.strip_prefix('[') { here = head.trim_end_matches(']').trim() == part; continue }
        let Some((name, value)) = line.split_once('=').filter(|_| here) else { continue };
        match name.trim() {
            "edition" if value.contains("workspace") => return Said::Above,
            "edition.workspace" => return Said::Above,
            "edition" => return Said::This(value.trim().trim_matches(['"', '\'']).into()),
            _ => {}
        }
    }
    Said::Nothing
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_edition_and_says_whats_wrong() {
        let root = std::env::temp_dir().join(format!("strata-format-{}", std::process::id()));
        let shop = root.join("shop/src");
        std::fs::create_dir_all(&shop).unwrap();
        std::fs::write(root.join("Cargo.toml"), "[workspace]\n[workspace.package]\nedition = \"2024\" # new\n").unwrap();
        let own = |text: &str| { std::fs::write(root.join("shop/Cargo.toml"), text).unwrap(); edition(&shop) };
        assert_eq!(own("[package]\nedition = \"2018\"\n"), "2018");
        assert_eq!(own("[package]\nedition.workspace = true\n"), "2024");
        assert_eq!(own("[package]\nedition = { workspace = true }\n"), "2024");
        assert_eq!(own("[package]\nname = \"a\"\n[lib]\nedition = \"2021\"\n"), "2015");
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(trouble("error: expected `;`, found `}`\n --> <stdin>:3:5\n  |\n"), "rustfmt can’t read this yet, line 3: expected `;`, found `}`");
    }
}
