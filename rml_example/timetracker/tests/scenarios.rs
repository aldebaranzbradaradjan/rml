//! The scenarios of `tests/scenarios/*.toml` (see `docs/SCENARIOS.md`): always read, played
//! when `RML_SCENARIOS` is set, since they need Xvfb, xdotool and xwd:
//!
//! ```sh
//! RML_SCENARIOS=1 cargo test -p timetracker --test scenarios      # compare with the references
//! RML_SCENARIOS=bless cargo test -p timetracker --test scenarios  # accept the captures
//! ```
//!
//! Each scenario runs the application in a new copy of its `files` (`tests/scenarios/data`),
//! never in the directory of the crate, where the reports of whoever works on it are. Once
//! played, the files the application wrote are read here.

use rml_drive::{run_all, scenario_files, Mode, Options, Scenario, FILES_DIR};
use std::path::{Path, PathBuf};

fn scenarios_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/scenarios")
}

#[test]
fn the_scenarios_are_well_formed_and_run_in_a_copy_of_their_files() {
    let files = scenario_files(&[scenarios_dir()]).unwrap();
    assert!(!files.is_empty(), "no scenario in {}", scenarios_dir().display());
    for file in &files {
        let scenario = Scenario::load(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        assert_eq!(scenario.app, "timetracker", "{}", file.display());
        let data = scenario.files.unwrap_or_else(|| panic!("{}: no `files`", file.display()));
        assert!(scenarios_dir().join(&data).is_dir(), "{}: no directory {data}", file.display());
    }
}

/// What the application wrote: a scenario, a file, a text in it (or, `false`, not in it).
const WRITTEN: &[(&str, &str, &str, bool)] = &[
    ("first_report", "reports/reports.toml", "times = \"potager_{yyyy}-{mm}.csv\"\ntasks = \"Potager.toml\"", true),
    ("first_report", "reports/tasks/Potager.toml", "activity = \"Semis\"\ncategory = \"Légumes\"", true),
    ("first_report", "reports/times/potager_2026-12.csv", "\t0\tLégumes\tTomates\t\n", true),
    ("reports", "reports/reports.toml", "name = \"Verger\"", true),
    ("reports", "reports/reports.toml", "Interne", false),
    // The files of a report removed stay.
    ("reports", "reports/times/interne.csv", "Prospection", true),
    ("tasks", "reports/tasks/verger.toml", "Cahier des charges", true),
    ("tasks", "reports/tasks/verger.toml", "Tests", false),
    ("tasks", "reports/times/verger_2026-12.csv", "Tests de l'API", true),
    ("times", "reports/times/verger_2026-12.csv", "2026-12-02 09:00:00\t2026-12-02 11:00:00\t120\t", true),
    ("times", "reports/times/verger_2026-12.csv", "Réunion coopérative", false),
    ("times", "reports/times/verger_2026-12.csv", "\nSupport\t\t\t\t\t\t\n", true),
    ("summary", "parametres.toml", "hours_per_day = 8", true),
    ("settings", "parametres.toml", "language = \"en\"", true),
    ("settings", "parametres.toml", "theme = \"dracula\"", true),
];

#[test]
fn the_scenarios_play_as_their_references_and_write_their_files() {
    let Ok(mode) = std::env::var("RML_SCENARIOS") else {
        eprintln!("The scenarios are not played: RML_SCENARIOS=1 plays them (needs Xvfb, xdotool, xwd).");
        return;
    };
    let missing = rml_drive::missing_tools();
    assert!(missing.is_empty(), "missing tools: {}", missing.join(", "));
    let options = Options {
        bins: Path::new(env!("CARGO_BIN_EXE_timetracker")).parent().unwrap().to_path_buf(),
        app_dir: None,
        out: Path::new(env!("CARGO_TARGET_TMPDIR")).join("timetracker_scenarios"),
        verbose: false,
        watch: None,
    };
    let mode = Mode::References { refs: None, bless: mode == "bless" };
    let files = scenario_files(&[scenarios_dir()]).unwrap();
    let jobs = std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).clamp(1, 4));
    let reports = run_all(&files, &options, &mode, jobs, |report| eprint!("{}", report.summary()));
    let mut failed: Vec<String> = reports.iter().filter(|r| !r.passed()).map(|r| r.played.name.clone()).collect();
    for (scenario, file, text, there) in WRITTEN {
        let path = options.out.join(scenario).join(FILES_DIR).join(file);
        let written = std::fs::read_to_string(&path).unwrap_or_default();
        if written.is_empty() || written.contains(text) != *there {
            let what = if *there { "without" } else { "with" };
            failed.push(format!("{scenario} ({} {what} {text:?})", path.display()));
        }
    }
    assert!(failed.is_empty(), "scenarios failed: {} (captures in {})", failed.join(", "), options.out.display());
}
