//! Plays scenarios on an app in a virtual X screen and compares its captures.
//!
//! A scenario (a TOML file, see [`scenario`] and `docs/SCENARIOS.md`) names an app and the
//! steps of a journey through it: clicks, text typed, keys, scrolls, and captures at the
//! moments that matter. Each scenario is played on its own screen (Xvfb), the mouse and the
//! keyboard driven by xdotool, the window captured with xwd. The captures are compared
//! with references accepted before (`bless`), or with the captures of another build.
//!
//! An RML app publishes the nodes it draws when `RML_DRIVE_STATE` names a file (see
//! `rml_core::drive`): a step aims at a node by its id or its text, not at coordinates, and
//! waits for the frames drawn, not for a time.

pub mod image;
pub mod run;
pub mod scenario;
pub mod state;
mod x11;

pub use run::{inspect, run_all, run_one, Mode, Options, Report, FILES_DIR};
pub use scenario::Scenario;
use std::path::PathBuf;

/// The scenario files of `paths`: the files given, and the `.toml` files of the
/// directories given, in the order of their names.
pub fn scenario_files(paths: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    for path in paths {
        if path.is_dir() {
            let entries = std::fs::read_dir(path).map_err(|e| format!("{}: {e}", path.display()))?;
            let mut found: Vec<PathBuf> = entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|file| file.is_file() && file.extension().is_some_and(|e| e == "toml"))
                .collect();
            found.sort();
            files.extend(found);
        } else if path.is_file() {
            files.push(path.clone());
        } else {
            return Err(format!("{}: no such file or directory", path.display()));
        }
    }
    Ok(files)
}

/// The tools a scenario needs which are missing.
pub fn missing_tools() -> Vec<&'static str> {
    tools_missing(false)
}

/// The tools missing, with Xephyr instead of Xvfb when the scenarios are watched.
pub fn tools_missing(watch: bool) -> Vec<&'static str> {
    let found = |tool: &str| {
        std::env::var_os("PATH").is_some_and(|dirs| std::env::split_paths(&dirs).any(|dir| dir.join(tool).is_file()))
    };
    let server = if watch { "Xephyr" } else { "Xvfb" };
    [server, "xdotool", "xwd"].into_iter().filter(|tool| !found(tool)).collect()
}
