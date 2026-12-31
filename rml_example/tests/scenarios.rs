//! The scenarios of `tests/scenarios/*.toml` (see `docs/SCENARIOS.md`): always read, played
//! when `RML_SCENARIOS` is set, since they need Xvfb, xdotool and xwd:
//!
//! ```sh
//! RML_SCENARIOS=1 cargo test -p rml_example --test scenarios      # compare with the references
//! RML_SCENARIOS=bless cargo test -p rml_example --test scenarios  # accept the captures
//! ```
//!
//! The references are in `tests/scenarios/snapshots/`, not committed: they depend on the
//! rendering of the machine. The captures, their differences and the logs of the apps go
//! to `target/tmp/scenarios/`.

use rml_drive::{run_all, scenario_files, Mode, Options, Scenario};
use std::path::{Path, PathBuf};

fn scenarios_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/scenarios")
}

/// The binaries of the package: cargo builds them for its integration tests.
fn bins() -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_gallery")).parent().expect("the directory of the binaries").to_path_buf()
}

#[test]
fn the_scenarios_are_well_formed() {
    let files = scenario_files(&[scenarios_dir()]).unwrap();
    assert!(!files.is_empty(), "no scenario in {}", scenarios_dir().display());
    for file in &files {
        let scenario = Scenario::load(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        let app = bins().join(&scenario.app);
        assert!(app.is_file(), "{}: no app {} among the binaries of rml_example", file.display(), scenario.app);
    }
}

#[test]
fn the_scenarios_play_as_their_references() {
    let Ok(mode) = std::env::var("RML_SCENARIOS") else {
        eprintln!("The scenarios are not played: RML_SCENARIOS=1 plays them (needs Xvfb, xdotool, xwd).");
        return;
    };
    let missing = rml_drive::missing_tools();
    assert!(missing.is_empty(), "missing tools: {}", missing.join(", "));
    let options = Options {
        bins: bins(),
        app_dir: Some(PathBuf::from(env!("CARGO_MANIFEST_DIR"))),
        out: Path::new(env!("CARGO_TARGET_TMPDIR")).join("scenarios"),
        verbose: false,
        watch: None,
    };
    let mode = Mode::References { refs: None, bless: mode == "bless" };
    let files = scenario_files(&[scenarios_dir()]).unwrap();
    let jobs = std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).clamp(1, 4));
    let reports = run_all(&files, &options, &mode, jobs, |report| eprint!("{}", report.summary()));
    let failed: Vec<&str> = reports.iter().filter(|r| !r.passed()).map(|r| r.played.name.as_str()).collect();
    assert!(failed.is_empty(), "scenarios failed: {} (captures in {})", failed.join(", "), options.out.display());
}
