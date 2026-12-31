//! The command line of rml_drive (see `docs/SCENARIOS.md`).

use rml_drive::{inspect, run_all, tools_missing, scenario_files, Mode, Options, Report, Scenario};
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
rml_drive: plays scenarios (TOML) on apps in a virtual X screen, compares the captures

usage:
  rml_drive run [options] <scenario.toml | directory>...
      Play the scenarios, compare their captures with the references.
  rml_drive ab --a <bins> [options] <scenario.toml | directory>...
      Play the scenarios with two builds of the apps, A (--a) and B (--bins), and
      compare the captures of B with those of A.
  rml_drive inspect [options] <app | scenario.toml>
      Start the app (or play the scenario), then list what a scenario can aim at.
  rml_drive check <scenario.toml | directory>...
      Only read the scenarios.

options:
  --bins <dir>     the apps' binaries (default: the directory of rml_drive)
  --app-dir <dir>  the apps' working directory (default: the directory of the nearest
                   Cargo.toml above the scenario; for `inspect <app>`, the current one)
  --a-app-dir <dir>  the working directory of the apps of A (default: --app-dir)
  --refs <dir>     the references, <dir>/<scenario>/<capture>.png (default: snapshots/
                   next to the scenarios)
  --out <dir>      the captures, differences, states and logs (default: target/scenarios)
  --bless          the captures new or different become the references
  -j <n>           scenarios played at the same time, each on its screen
  -v               print each step
  --watch [ms]     show the scenarios in a window of the desktop (Xephyr) one after the
                   other, pausing after each step (default 800 ms), and print the steps

The apps are found by their name in --bins: build them first (cargo build --bins).
Needs Xvfb (Xephyr for --watch), xdotool and xwd.";

struct Args {
    command: String,
    paths: Vec<PathBuf>,
    bins: Option<PathBuf>,
    app_dir: Option<PathBuf>,
    a_bins: Option<PathBuf>,
    a_app_dir: Option<PathBuf>,
    refs: Option<PathBuf>,
    out: Option<PathBuf>,
    bless: bool,
    jobs: Option<usize>,
    verbose: bool,
    watch: Option<u64>,
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let command = args.next().ok_or("no command")?;
    let mut parsed = Args {
        command,
        paths: Vec::new(),
        bins: None,
        app_dir: None,
        a_bins: None,
        a_app_dir: None,
        refs: None,
        out: None,
        bless: false,
        jobs: None,
        verbose: false,
        watch: None,
    };
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value"));
        match arg.as_str() {
            "--bins" => parsed.bins = Some(value(&arg)?.into()),
            "--app-dir" => parsed.app_dir = Some(value(&arg)?.into()),
            "--a" => parsed.a_bins = Some(value(&arg)?.into()),
            "--a-app-dir" => parsed.a_app_dir = Some(value(&arg)?.into()),
            "--refs" => parsed.refs = Some(value(&arg)?.into()),
            "--out" => parsed.out = Some(value(&arg)?.into()),
            "--bless" => parsed.bless = true,
            "-j" => parsed.jobs = Some(value(&arg)?.parse().map_err(|e| format!("-j: {e}"))?),
            "-v" => parsed.verbose = true,
            "--watch" => parsed.watch = Some(800),
            ms if parsed.watch.is_some() && parsed.paths.is_empty() && ms.parse::<u64>().is_ok() => {
                parsed.watch = ms.parse().ok();
            }
            "-h" | "--help" => return Err(String::new()),
            other if other.starts_with('-') => return Err(format!("unknown option {other}")),
            path => parsed.paths.push(path.into()),
        }
    }
    Ok(parsed)
}

fn main() -> ExitCode {
    let args = match parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(e) => {
            if !e.is_empty() {
                eprintln!("rml_drive: {e}\n");
            }
            eprintln!("{USAGE}");
            return if e.is_empty() { ExitCode::SUCCESS } else { ExitCode::from(2) };
        }
    };
    match command(args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("rml_drive: {e}");
            ExitCode::from(2)
        }
    }
}

/// Run a command: whether all went well.
fn command(args: Args) -> Result<bool, String> {
    if args.command == "help" {
        println!("{USAGE}");
        return Ok(true);
    }
    // The binaries are by default next to rml_drive, its output in `target/scenarios`.
    let exe_dir = std::env::current_exe().ok().and_then(|exe| exe.parent().map(PathBuf::from));
    let bins = args.bins.clone().or_else(|| exe_dir.clone()).unwrap_or_else(|| PathBuf::from("."));
    let target = exe_dir.as_ref().and_then(|dir| dir.parent().map(PathBuf::from));
    let out = args.out.clone().unwrap_or_else(|| target.unwrap_or_else(|| PathBuf::from("target")).join("scenarios"));
    let watch = args.watch.map(std::time::Duration::from_millis);
    let options = Options { bins, app_dir: args.app_dir.clone(), out, verbose: args.verbose, watch };

    if args.command == "inspect" {
        let [what] = &args.paths[..] else {
            return Err("inspect: one app or scenario".into());
        };
        check_tools(watch.is_some())?;
        println!("{}", inspect(&what.to_string_lossy(), &options)?);
        return Ok(true);
    }

    if args.paths.is_empty() {
        return Err(format!("{}: no scenario given", args.command));
    }
    let files = scenario_files(&args.paths)?;
    if files.is_empty() {
        return Err("no scenario found".into());
    }
    let mode = match args.command.as_str() {
        "check" => {
            let mut ok = true;
            for file in &files {
                match Scenario::load(file) {
                    Ok(scenario) => println!("ok   {} ({}, {} steps)", file.display(), scenario.app, scenario.steps.len()),
                    Err(e) => {
                        ok = false;
                        println!("FAIL {}: {e}", file.display());
                    }
                }
            }
            return Ok(ok);
        }
        "run" => Mode::References { refs: args.refs.clone(), bless: args.bless },
        "ab" => {
            let a_bins = args.a_bins.clone().ok_or("ab: --a <bins> names the build to compare with")?;
            Mode::Builds { a_bins, a_app_dir: args.a_app_dir.clone() }
        }
        other => return Err(format!("unknown command {other}")),
    };
    check_tools(watch.is_some())?;
    // Watched: one window at a time.
    let jobs = if watch.is_some() { 1 } else { args.jobs.unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).clamp(1, 4))) };
    let reports = run_all(&files, &options, &mode, jobs, |report: &Report| print!("{}", report.summary()));
    let failed: Vec<&str> = reports.iter().filter(|r| !r.passed()).map(|r| r.played.name.as_str()).collect();
    println!(
        "\n{} scenarios, {} passed{}",
        reports.len(),
        reports.len() - failed.len(),
        if failed.is_empty() { String::new() } else { format!(", failed: {}", failed.join(", ")) }
    );
    println!("captures: {}", options.out.display());
    Ok(failed.is_empty())
}

fn check_tools(watch: bool) -> Result<(), String> {
    let missing = tools_missing(watch);
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "missing tools: {} (Xvfb is in xorg-server-xvfb or xvfb, Xephyr in xorg-server-xephyr or \
             xserver-xephyr, xwd in xorg-xwd or x11-apps)",
            missing.join(", ")
        ))
    }
}
