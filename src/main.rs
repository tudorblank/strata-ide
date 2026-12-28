// SPDX-License-Identifier: GPL-3.0-or-later

mod app;
mod changes;
#[cfg(feature = "check")]
mod check;
mod diff;
mod dock;
mod draw;
mod edit;
mod editor;
mod format;
mod git;
mod map;
mod offers;
mod opened;
mod places;
mod problems;
mod read;
mod reader;
mod side;
mod text;
mod ui;
mod view;
mod yours;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::read::build;

const HELP: &str = "strata [project folders] [--print] [--careful] [--editor \"code -g {file}:{line}\"]
  Without a folder it opens a window where you can choose one
  --print    only print the folders and the arrows between them
  --careful  don't run the project's build.rs and macros. What they write isn't on the map then
  --editor   what opens a line of code. Without it, Strata looks for one you have";

fn main() -> ExitCode {
    let (mut folders, mut print, mut editor) = (Vec::new(), false, None);
    let mut careful = false;
    #[cfg(feature = "check")]
    let mut checking = false;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--print") => print = true,
            Some("--careful") => careful = true,
            Some("--editor") => match args.next().and_then(|a| a.into_string().ok()) { Some(command) => editor = Some(command), None => return fail(HELP) },
            #[cfg(feature = "check")]
            Some("--check") => checking = true,
            Some(other) if other.starts_with('-') => return fail(HELP),
            _ => folders.push(PathBuf::from(arg)),
        }
    }
    #[cfg(feature = "check")]
    if checking { return match check::run(&folders, careful) { Ok(()) => ExitCode::SUCCESS, Err(why) => fail(&why) } }
    let done = if print {
        app::desk::project(folders.first().map_or(Path::new("."), PathBuf::as_path)).and_then(|root| build::build(&root, &mut Default::default(), &mut read::links::Reader::new(careful, Default::default()))).map(|(map, _)| build::print(&map))
    } else { app::window::run(&folders, editor, careful) };
    match done { Ok(()) => ExitCode::SUCCESS, Err(problem) => fail(&problem) }
}

fn fail(text: &str) -> ExitCode {
    eprintln!("{text}");
    ExitCode::FAILURE
}
