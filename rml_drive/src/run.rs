//! Playing a scenario: its app started on a virtual screen (see [`crate::x11`]), its steps
//! done with xdotool, its captures written; then the captures compared with references, or
//! with those of another build of the app.

use crate::image::{compare, Difference, Image, Region};
use crate::scenario::{Action, Scenario, Target};
use crate::state::{self, State};
use crate::x11::{tail, App, Display};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long an app may take to show its window.
const WINDOW_TIMEOUT: Duration = Duration::from_secs(30);
/// How long an app may take to draw the frames waited for.
const FRAME_TIMEOUT: Duration = Duration::from_secs(20);
/// How long `wait_for` waits.
const WAIT_FOR_TIMEOUT: Duration = Duration::from_secs(10);
/// Frames between the parts of an action (moving the mouse, pressing, releasing): the
/// frame being drawn when a part is done may have read its events already, the next one
/// handles it.
const TICK: u32 = 2;
/// The date the apps read from `rml_core::today`, the same at each run.
const DATE: &str = "2026-12-15";
/// Milliseconds standing for a frame, for an app that doesn't publish its frames.
const FRAME_MS: u64 = 20;

/// Where to find the apps and where to write.
#[derive(Clone, Debug)]
pub struct Options {
    /// The directory of the apps' binaries.
    pub bins: PathBuf,
    /// The working directory of the apps; by default the directory of the nearest
    /// `Cargo.toml` above the scenario (where an app finds its files).
    pub app_dir: Option<PathBuf>,
    /// Where the captures, the states and the logs go: `<out>/<scenario>/`.
    pub out: PathBuf,
    /// Print each step.
    pub verbose: bool,
    /// Show the scenario in a window of the desktop (Xephyr), waiting this long after each
    /// step, instead of on a virtual screen.
    pub watch: Option<std::time::Duration>,
}

/// A scenario played.
#[derive(Debug, Default)]
pub struct Played {
    pub name: String,
    /// Where it wrote: `<capture>.png`, the state of the app at each capture
    /// `<capture>.state`, the output of the app `app.log`, `error.png` when a step failed.
    pub dir: PathBuf,
    /// The names of the captures taken, in order.
    pub captures: Vec<String>,
    pub warnings: Vec<String>,
    /// Why it stopped before its end.
    pub error: Option<String>,
}

/// The name of the scenario in a file: the file's name without `.toml`.
pub fn scenario_name(path: &Path) -> String {
    path.file_stem().map_or_else(|| "scenario".into(), |stem| stem.to_string_lossy().into_owned())
}

/// The directory of the nearest `Cargo.toml` above `path`, or the current one.
fn crate_dir(path: &Path) -> PathBuf {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let found = path.ancestors().skip(1).find(|dir| dir.join("Cargo.toml").is_file());
    found.map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

/// Remove what an earlier play wrote in `dir` (only the files it writes).
fn clean(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let ours = name.ends_with(".png") || name.ends_with(".state") || name.ends_with(".log") || name.starts_with("state");
        if ours && entry.path().is_file() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    Ok(())
}

/// The name of the copy of the `files` of a scenario, in the directory of its captures.
pub const FILES_DIR: &str = "app_files";

/// Where the app of a scenario read from `path` runs: a new copy, in `dir`, of the files the
/// scenario gives, else `options.app_dir`, else the directory of its crate.
fn run_dir(path: &Path, scenario: &Scenario, options: &Options, dir: &Path) -> Result<PathBuf, String> {
    let Some(files) = &scenario.files else {
        return Ok(options.app_dir.clone().unwrap_or_else(|| crate_dir(path)));
    };
    let from = path.parent().unwrap_or(Path::new("")).join(files);
    let to = dir.join(FILES_DIR);
    if to.exists() {
        std::fs::remove_dir_all(&to).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    copy_dir(&from, &to).map_err(|e| format!("files {}: {e}", from.display()))?;
    Ok(to)
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let to = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &to)?;
        } else {
            std::fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}

fn log_tail(log: &Path) -> String {
    let tail = tail(log, 15);
    if tail.trim().is_empty() {
        String::new()
    } else {
        format!("\n--- the end of {} ---\n{tail}", log.display())
    }
}

/// Play a scenario read from `path`: its captures go to `<out>/<name>/`.
pub fn play(path: &Path, scenario: &Scenario, options: &Options) -> Played {
    let name = scenario_name(path);
    let dir = options.out.join(&name);
    let mut played = Played { name: name.clone(), dir: dir.clone(), ..Played::default() };
    if let Err(e) = clean(&dir) {
        played.error = Some(e);
        return played;
    }
    let session = run_dir(path, scenario, options, &dir)
        .and_then(|app_dir| Session::start(scenario, &name, &options.bins, &app_dir, &dir, options.verbose, options.watch));
    match session {
        Ok(mut session) => session.play_steps(&mut played),
        Err(e) => played.error = Some(e),
    }
    played
}

/// An app running on its screen, and what the steps need.
pub(crate) struct Session<'a> {
    scenario: &'a Scenario,
    name: String,
    // Dropped in this order: the app before its screen.
    app: App,
    pub(crate) display: Display,
    pub(crate) window: String,
    pub(crate) state_path: PathBuf,
    log_path: PathBuf,
    dir: PathBuf,
    /// The app publishes its frames (an RML app does, see `rml_core::drive`).
    frames: bool,
    verbose: bool,
    /// Shown in a window: the pause after each step.
    watch: Option<std::time::Duration>,
    /// Which masks of the scenario matched a node in a capture.
    masks_used: Vec<bool>,
}

impl<'a> Session<'a> {
    /// Start the app of `scenario` on a new screen, and wait until it is drawn.
    pub(crate) fn start(
        scenario: &'a Scenario,
        name: &str,
        bins: &Path,
        app_dir: &Path,
        dir: &Path,
        verbose: bool,
        watch: Option<std::time::Duration>,
    ) -> Result<Session<'a>, String> {
        let program = bins.join(&scenario.app);
        if !program.is_file() {
            let app = &scenario.app;
            return Err(format!("no app {app} in {} (build it: cargo build --bin {app})", bins.display()));
        }
        // The app runs in another directory: absolute paths.
        let program = std::fs::canonicalize(&program).map_err(|e| format!("{}: {e}", program.display()))?;
        let dir = std::path::absolute(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let (state_path, log_path) = (dir.join("state"), dir.join("app.log"));
        let [width, height] = scenario.screen;
        // In a window: no bigger than a desktop, the app's window is what matters.
        let (width, height) = if watch.is_some() { (width.min(1400), height.min(900)) } else { (width, height) };
        let title = format!("rml_drive: {name}");
        let display = Display::start(width, height, &dir.join("xvfb.log"), watch.map(|_| title.as_str()))?;
        display.add_keys(scenario.steps.iter().filter_map(|step| step.type_text.as_deref()));
        let log = std::fs::File::create(&log_path).map_err(|e| format!("{}: {e}", log_path.display()))?;
        let log_err = log.try_clone().map_err(|e| e.to_string())?;
        let child = display
            .command(&program)
            .args(&scenario.args)
            .current_dir(app_dir)
            .env(state::STATE_VAR, &state_path)
            .env(state::DATE_VAR, DATE)
            .stdin(Stdio::null())
            .stdout(log)
            .stderr(log_err)
            .spawn()
            .map_err(|e| format!("{}: {e}", program.display()))?;
        let mut app = App { child };
        let window = wait_window(&display, &mut app, &log_path)?;
        display.xdotool(&["windowfocus", &window])?;
        // The pointer out of the window: nothing is hovered at the start.
        display.xdotool(&["mousemove", &(width - 1).to_string(), &(height - 1).to_string()])?;
        let mut session = Session {
            scenario,
            name: name.to_string(),
            app,
            display,
            window,
            state_path,
            log_path,
            dir,
            frames: false,
            verbose,
            watch,
            masks_used: vec![false; scenario.mask.len()],
        };
        session.wait_start()?;
        Ok(session)
    }

    /// Wait for the first frames, or for `start_ms` if the app doesn't publish them.
    fn wait_start(&mut self) -> Result<(), String> {
        let start = Instant::now();
        let without_frames = Duration::from_millis(self.scenario.start_ms);
        loop {
            match self.frame() {
                Some(frame) if frame >= u64::from(self.scenario.start_frames) => {
                    self.frames = true;
                    return Ok(());
                }
                None if start.elapsed() >= without_frames => return Ok(()),
                _ => {}
            }
            self.alive()?;
            if start.elapsed() > FRAME_TIMEOUT {
                return Err(format!("the app drew no frame for {}s", FRAME_TIMEOUT.as_secs()));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn frame(&self) -> Option<u64> {
        state::read_frame(&self.state_path)
    }

    fn alive(&mut self) -> Result<(), String> {
        match self.app.exited() {
            Some(status) => Err(format!("the app stopped ({status}){}", log_tail(&self.log_path))),
            None => Ok(()),
        }
    }

    /// Wait until `n` more frames are drawn.
    fn wait_frames(&mut self, n: u32) -> Result<(), String> {
        if !self.frames {
            std::thread::sleep(Duration::from_millis(FRAME_MS * u64::from(n)));
            return self.alive();
        }
        let until = self.frame().unwrap_or(0) + u64::from(n);
        let start = Instant::now();
        while self.frame().unwrap_or(0) < until {
            self.alive()?;
            if start.elapsed() > FRAME_TIMEOUT {
                return Err(format!("the app drew no frame for {}s", FRAME_TIMEOUT.as_secs()));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        Ok(())
    }

    /// Wait until what a step did is drawn.
    fn settle(&mut self) -> Result<(), String> {
        if self.frames {
            self.wait_frames(self.scenario.settle_frames)
        } else {
            std::thread::sleep(Duration::from_millis(self.scenario.settle_ms));
            self.alive()
        }
    }

    /// What the app published of its last frame drawn; without it, only points and
    /// rectangles can be aimed at.
    pub(crate) fn state(&self) -> Result<State, String> {
        if !self.frames {
            return Ok(State { dpi: 1.0, ..State::default() });
        }
        state::read_state(&self.state_path).unwrap_or_else(|| Err("the app published no state".into()))
    }

    fn no_state(&self, e: String) -> String {
        if self.frames {
            e
        } else {
            format!("{e}: the app publishes no state ({}), a scenario can only aim at points", state::STATE_VAR)
        }
    }

    /// The point a target aims at, in the window.
    fn point(&mut self, target: &Target) -> Result<(i32, i32), String> {
        let state = self.state()?;
        self.note_masks(&state);
        let (x, y) = state.point(target).map_err(|e| self.no_state(e))?;
        Ok((x.round() as i32, y.round() as i32))
    }

    /// Note the masks of the scenario finding a node in `state`: one that never does is
    /// reported (a caret blinking is not always shown when a capture is taken).
    fn note_masks(&mut self, state: &State) {
        for (target, used) in self.scenario.mask.iter().zip(self.masks_used.iter_mut()) {
            *used = *used || state.regions(target).is_ok();
        }
    }

    fn xdotool(&self, args: &[&str]) -> Result<(), String> {
        self.display.xdotool(args).map(drop)
    }

    fn mouse_to(&mut self, (x, y): (i32, i32)) -> Result<(), String> {
        let window = self.window.clone();
        self.xdotool(&["mousemove", "--window", &window, &x.to_string(), &y.to_string()])?;
        self.wait_frames(TICK)
    }

    /// Play the steps; the first one failing stops.
    pub(crate) fn play_steps(&mut self, played: &mut Played) {
        if !self.frames {
            played.warnings.push(format!("the app publishes no state ({}): steps wait by time", state::STATE_VAR));
        }
        for (i, step) in self.scenario.steps.iter().enumerate() {
            let result = step.action().and_then(|action| {
                if self.verbose || self.watch.is_some() {
                    let note = step.note.as_deref().map(|note| format!("  ({note})")).unwrap_or_default();
                    eprintln!("{}: step {}: {action}{note}", self.name, i + 1);
                }
                (0..step.repeat.unwrap_or(1)).try_for_each(|_| self.act(&action, played))
            });
            if let Some(pause) = self.watch {
                std::thread::sleep(pause);
            }
            if let Err(e) = result {
                let action = step.action().map_or_else(|_| "?".into(), |a| a.to_string());
                let note = step.note.as_deref().map(|note| format!(" [{note}]")).unwrap_or_default();
                played.error = Some(format!("step {} ({action}){note}: {e}", i + 1));
                self.capture_error();
                break;
            }
        }
        if !played.captures.is_empty() {
            for (target, used) in self.scenario.mask.iter().zip(&self.masks_used) {
                if !used {
                    played.warnings.push(format!("mask {target} found no node drawn during the scenario"));
                }
            }
        }
    }

    fn act(&mut self, action: &Action, played: &mut Played) -> Result<(), String> {
        match *action {
            Action::Click { target, button, count } => {
                let button = button.to_string();
                let point = self.point(target)?;
                self.mouse_to(point)?;
                for _ in 0..count {
                    self.xdotool(&["mousedown", &button])?;
                    self.wait_frames(TICK)?;
                    self.xdotool(&["mouseup", &button])?;
                    self.wait_frames(TICK)?;
                }
                self.settle()
            }
            Action::Move(target) => {
                let point = self.point(target)?;
                self.mouse_to(point)?;
                self.settle()
            }
            Action::Press(target) | Action::Release(target) => {
                let point = self.point(target)?;
                self.mouse_to(point)?;
                let what = if matches!(action, Action::Press(_)) { "mousedown" } else { "mouseup" };
                self.xdotool(&[what, "1"])?;
                self.settle()
            }
            Action::Drag { from, to, moves } => {
                let (x0, y0) = self.point(from)?;
                let (x1, y1) = self.point(to)?;
                self.mouse_to((x0, y0))?;
                self.xdotool(&["mousedown", "1"])?;
                self.wait_frames(TICK)?;
                let moves = moves.max(1);
                for i in 1..=moves {
                    let t = i as f32 / moves as f32;
                    let x = x0 as f32 + (x1 - x0) as f32 * t;
                    let y = y0 as f32 + (y1 - y0) as f32 * t;
                    self.mouse_to((x.round() as i32, y.round() as i32))?;
                }
                self.xdotool(&["mouseup", "1"])?;
                self.settle()
            }
            Action::Scroll { target, lines } => {
                let point = self.point(target)?;
                self.mouse_to(point)?;
                // A wheel event a frame: macroquad keeps only the last one of a frame.
                let button = if lines < 0 { "4" } else { "5" };
                for _ in 0..lines.unsigned_abs() {
                    self.xdotool(&["click", button])?;
                    self.wait_frames(TICK)?;
                }
                self.settle()
            }
            Action::Type(text) => {
                // From stdin: a text starting with `-` is not an option.
                self.display.run("xdotool", &["type", "--delay", "20", "--file", "-"], Some(text))?;
                self.settle()
            }
            Action::Key(keys) => {
                // Held for a frame: the app sees each key down, with its modifiers.
                for chord in keys.split_whitespace() {
                    self.xdotool(&["keydown", chord])?;
                    self.wait_frames(TICK)?;
                    self.xdotool(&["keyup", chord])?;
                    self.wait_frames(TICK)?;
                }
                self.settle()
            }
            Action::KeyDown(key) => {
                self.xdotool(&["keydown", key])?;
                self.settle()
            }
            Action::KeyUp(key) => {
                self.xdotool(&["keyup", key])?;
                self.settle()
            }
            Action::Wait(ms) => {
                std::thread::sleep(Duration::from_millis(ms));
                self.alive()
            }
            Action::WaitFrames(n) => self.wait_frames(n),
            Action::WaitFor(target) => {
                let start = Instant::now();
                loop {
                    match self.point(target) {
                        // Published at the end of a frame, before it is shown.
                        Ok(_) => return self.settle(),
                        Err(e) if start.elapsed() > WAIT_FOR_TIMEOUT => {
                            return Err(format!("still not shown after {}s: {e}", WAIT_FOR_TIMEOUT.as_secs()));
                        }
                        Err(_) => {}
                    }
                    self.wait_frames(1)?;
                }
            }
            Action::Capture { name, region, mask } => self.capture(name, region, mask, played),
        }
    }

    /// Capture the window (or a region of it) as `<name>.png`, with its masked regions.
    fn capture(&mut self, name: &str, region: Option<&Target>, mask: &[Target], played: &mut Played) -> Result<(), String> {
        let (image, state, state_text) = self.consistent_capture()?;
        let area = match region {
            Some(target) => {
                let rect = state.region(target).map_err(|e| self.no_state(e))?;
                let area = Region::of(&rect, (0.0, 0.0), image.width, image.height);
                area.ok_or_else(|| format!("region {target} is out of the window"))?
            }
            None => Region { x: 0, y: 0, w: image.width, h: image.height },
        };
        let image = image.crop(area);
        let origin = (area.x as f32, area.y as f32);
        let mut regions = Vec::new();
        for target in &self.scenario.mask {
            // A node not drawn leaves nothing to mask.
            regions.extend(state.regions(target).unwrap_or_default());
        }
        for target in mask {
            match state.regions(target) {
                Ok(rects) => regions.extend(rects),
                Err(e) => played.warnings.push(format!("capture {name}: mask {target}: {e}")),
            }
        }
        let masks: Vec<Region> = regions.iter().filter_map(|rect| Region::of(rect, origin, image.width, image.height)).collect();
        image.write_png(&self.dir.join(format!("{name}.png")), &masks)?;
        if let Some(text) = state_text {
            let _ = std::fs::write(self.dir.join(format!("{name}.state")), text);
        }
        played.captures.push(name.to_string());
        Ok(())
    }

    /// The window, and the state of what it shows: the state is published at the end of a
    /// frame, before the frame is shown, and a timer may change it while the window is
    /// captured (a caret blinking). The state read before and after the capture must be
    /// the same, a frame shown in between.
    fn consistent_capture(&mut self) -> Result<(Image, State, Option<String>), String> {
        if !self.frames {
            return Ok((self.display.capture(&self.window)?, self.state()?, None));
        }
        let read = |session: &Self| std::fs::read_to_string(&session.state_path).map_err(|e| format!("the state: {e}"));
        let mut attempts = 0;
        loop {
            let before = read(self)?;
            self.wait_frames(1)?;
            let image = self.display.capture(&self.window)?;
            let after = read(self)?;
            attempts += 1;
            if before == after || attempts == 5 {
                let state = State::parse(&after)?;
                self.note_masks(&state);
                return Ok((image, state, Some(after)));
            }
        }
    }

    /// What was shown when a step failed: `error.png`, `error.state`.
    fn capture_error(&mut self) {
        if let Ok(image) = self.display.capture(&self.window) {
            let _ = image.write_png(&self.dir.join("error.png"), &[]);
        }
        if self.frames {
            let _ = std::fs::copy(&self.state_path, self.dir.join("error.state"));
        }
    }
}

/// Wait for the app's window.
fn wait_window(display: &Display, app: &mut App, log: &Path) -> Result<String, String> {
    let start = Instant::now();
    loop {
        if let Some(window) = display.app_windows()?.into_iter().next() {
            return Ok(window);
        }
        if let Some(status) = app.exited() {
            let xvfb = log.with_file_name("xvfb.log");
            let what = format!("the app stopped ({status}) before showing its window on {}", display.name);
            return Err(format!("{what}{}{}", log_tail(log), log_tail(&xvfb)));
        }
        if start.elapsed() > WINDOW_TIMEOUT {
            return Err(format!("no window after {}s{}", WINDOW_TIMEOUT.as_secs(), log_tail(log)));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// What a capture gave.
#[derive(Debug)]
pub enum Verdict {
    /// The same as the reference (within the tolerance).
    Same(Difference),
    /// Not the same; the image of the differences, when the sizes are the same.
    Differs { difference: Difference, diff: Option<PathBuf> },
    /// There is no reference.
    New,
    /// Written as the reference: it was new (`None`), or differed.
    Blessed(Option<Difference>),
}

/// A capture compared with its reference.
#[derive(Debug)]
pub struct CaptureReport {
    pub name: String,
    pub actual: PathBuf,
    pub reference: PathBuf,
    pub verdict: Verdict,
}

/// Compare a capture with its reference, outside the masked regions of both; with
/// `bless`, write it as the reference when it is new or differs.
pub fn check_capture(name: &str, actual: &Path, reference: &Path, scenario: &Scenario, bless: bool) -> Result<CaptureReport, String> {
    let compared = if reference.is_file() {
        let (expected, expected_masks) = Image::read_png(reference)?;
        let (image, masks) = Image::read_png(actual)?;
        let all: Vec<Region> = masks.into_iter().chain(expected_masks).collect();
        Some(compare(&expected, &image, &all, scenario.threshold, scenario.tolerance))
    } else {
        None
    };
    let verdict = match compared {
        Some((same @ Difference::Same { .. }, _)) => Verdict::Same(same),
        compared if bless => {
            if let Some(dir) = reference.parent() {
                std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            }
            std::fs::copy(actual, reference).map_err(|e| format!("{}: {e}", reference.display()))?;
            Verdict::Blessed(compared.map(|(difference, _)| difference))
        }
        None => Verdict::New,
        Some((difference, diff)) => {
            let path = actual.with_extension("diff.png");
            let diff = match diff {
                Some(image) => image.write_png(&path, &[]).map(|()| Some(path))?,
                None => None,
            };
            Verdict::Differs { difference, diff }
        }
    };
    Ok(CaptureReport { name: name.to_string(), actual: actual.to_path_buf(), reference: reference.to_path_buf(), verdict })
}

/// What to compare the captures with.
#[derive(Clone, Debug)]
pub enum Mode {
    /// With references: `<refs>/<scenario>/<capture>.png`, by default `snapshots/` next to
    /// the scenario. With `bless`, the captures new or different become the references.
    References { refs: Option<PathBuf>, bless: bool },
    /// With the captures of another build of the apps (A): `bins` of [`Options`] is B.
    Builds { a_bins: PathBuf, a_app_dir: Option<PathBuf> },
}

/// A scenario played and its captures compared.
#[derive(Debug, Default)]
pub struct Report {
    pub played: Played,
    /// In a comparison of two builds, the scenario played with A.
    pub a: Option<Played>,
    pub captures: Vec<CaptureReport>,
    /// References of captures the scenario doesn't take anymore (removed when blessing).
    pub stale: Vec<PathBuf>,
}

impl Report {
    /// The scenario played to its end, its captures the same as the references.
    pub fn passed(&self) -> bool {
        let errors = [Some(&self.played), self.a.as_ref()].into_iter().flatten().any(|p| p.error.is_some());
        !errors && self.captures.iter().all(|c| matches!(c.verdict, Verdict::Same(_) | Verdict::Blessed(_)))
    }

    /// The report, a line a fact.
    pub fn summary(&self) -> String {
        let name = &self.played.name;
        let mut out = String::new();
        let status = if self.passed() { "ok  " } else { "FAIL" };
        let _ = writeln!(out, "{status} {name} ({} captures)", self.played.captures.len());
        for (side, played) in [("A: ", self.a.as_ref()), (if self.a.is_some() { "B: " } else { "" }, Some(&self.played))] {
            let Some(played) = played else { continue };
            if let Some(e) = &played.error {
                let _ = writeln!(out, "     {side}{}", e.replace('\n', "\n     "));
                let error_png = played.dir.join("error.png");
                if error_png.is_file() {
                    let _ = writeln!(out, "     {side}what was shown: {}", error_png.display());
                }
            }
            for warning in &played.warnings {
                let _ = writeln!(out, "     {side}warning: {warning}");
            }
        }
        for c in &self.captures {
            let line = match &c.verdict {
                Verdict::Same(Difference::Same { differing: 0 }) => continue,
                Verdict::Same(difference) => format!("{}: {difference}", c.name),
                Verdict::Differs { difference, diff } => {
                    let diff = diff.as_ref().map(|d| format!(", the differences: {}", d.display())).unwrap_or_default();
                    format!("{}: {difference}: {} against {}{diff}", c.name, c.actual.display(), c.reference.display())
                }
                Verdict::New => format!("{}: no reference: look at {}, then bless it", c.name, c.actual.display()),
                Verdict::Blessed(None) => format!("{}: new reference {}", c.name, c.reference.display()),
                Verdict::Blessed(Some(was)) => format!("{}: reference written again (it was: {was})", c.name),
            };
            let _ = writeln!(out, "     {line}");
        }
        for stale in &self.stale {
            let _ = writeln!(out, "     reference of no capture: {}", stale.display());
        }
        out
    }
}

/// Play a scenario and compare its captures.
pub fn run_one(path: &Path, options: &Options, mode: &Mode) -> Report {
    let scenario = match Scenario::load(path) {
        Ok(scenario) => scenario,
        Err(e) => {
            let name = scenario_name(path);
            return Report { played: Played { name, error: Some(e), ..Played::default() }, ..Report::default() };
        }
    };
    // The scenario played, the directory of the captures it is compared with, whether to
    // bless, and in a comparison of two builds the scenario played with A.
    let (mut played, against, bless, a) = match mode {
        Mode::References { refs, bless } => {
            let played = play(path, &scenario, options);
            let parent = path.parent().unwrap_or(Path::new("."));
            let refs = refs.clone().unwrap_or_else(|| parent.join("snapshots")).join(&played.name);
            // A scenario stopped before its end is not blessed.
            let bless = *bless && played.error.is_none();
            (played, refs, bless, None)
        }
        Mode::Builds { a_bins, a_app_dir } => {
            let a_options = Options {
                bins: a_bins.clone(),
                app_dir: a_app_dir.clone().or_else(|| options.app_dir.clone()),
                out: options.out.join("a"),
                ..options.clone()
            };
            let a = play(path, &scenario, &a_options);
            let played = play(path, &scenario, &Options { out: options.out.join("b"), ..options.clone() });
            (played, a.dir.clone(), false, Some(a))
        }
    };
    let mut report = Report::default();
    for name in &played.captures {
        if a.as_ref().is_some_and(|a| !a.captures.contains(name)) {
            continue;
        }
        let (actual, reference) = (played.dir.join(format!("{name}.png")), against.join(format!("{name}.png")));
        match check_capture(name, &actual, &reference, &scenario, bless) {
            Ok(capture) => report.captures.push(capture),
            Err(e) => played.warnings.push(e),
        }
    }
    if a.is_none() && played.error.is_none() {
        report.stale = stale_references(&against, &scenario);
        if bless {
            report.stale.retain(|stale| std::fs::remove_file(stale).is_err());
        }
    }
    report.played = played;
    report.a = a;
    report
}

/// The PNG files in `refs` that are no capture of the scenario.
fn stale_references(refs: &Path, scenario: &Scenario) -> Vec<PathBuf> {
    let names = scenario.capture_names();
    let Ok(entries) = std::fs::read_dir(refs) else {
        return Vec::new();
    };
    let mut stale: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "png"))
        .filter(|path| !names.iter().any(|name| path.file_stem().is_some_and(|stem| stem == *name)))
        .collect();
    stale.sort();
    stale
}

/// Play the scenarios, `jobs` at the same time (each on its own screen); `on_report` is
/// called as each one ends. The reports, in the order of the files.
pub fn run_all(files: &[PathBuf], options: &Options, mode: &Mode, jobs: usize, on_report: impl Fn(&Report) + Sync) -> Vec<Report> {
    let next = AtomicUsize::new(0);
    let reports = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..jobs.clamp(1, files.len().max(1)) {
            scope.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(file) = files.get(i) else { break };
                let report = run_one(file, options, mode);
                on_report(&report);
                reports.lock().unwrap_or_else(|e| e.into_inner()).push((i, report));
            });
        }
    });
    let mut reports = reports.into_inner().unwrap_or_else(|e| e.into_inner());
    reports.sort_by_key(|(i, _)| *i);
    reports.into_iter().map(|(_, report)| report).collect()
}

/// Play the steps of a scenario (or none: start an app), then describe what is shown: what
/// a scenario can aim at. `what` is a scenario file (`.toml`) or the name of an app.
pub fn inspect(what: &str, options: &Options) -> Result<String, String> {
    let path = Path::new(what);
    let (scenario, name) = match what.ends_with(".toml") {
        true => (Scenario::load(path)?, scenario_name(path)),
        false => (Scenario::new(what), what.to_string()),
    };
    let dir = options.out.join("inspect").join(&name);
    clean(&dir)?;
    let app_dir = match what.ends_with(".toml") {
        true => run_dir(path, &scenario, options, &dir)?,
        false => options.app_dir.clone().unwrap_or_else(|| PathBuf::from(".")),
    };
    let mut played = Played { name: name.clone(), dir: dir.clone(), ..Played::default() };
    let mut session = Session::start(&scenario, &name, &options.bins, &app_dir, &dir, options.verbose, options.watch)?;
    session.play_steps(&mut played);
    let screen = std::path::absolute(dir.join("screen.png")).unwrap_or_else(|_| dir.join("screen.png"));
    session.display.capture(&session.window)?.write_png(&screen, &[])?;
    if !session.frames {
        return Err(format!("the app publishes no state ({}); what is shown: {}", state::STATE_VAR, screen.display()));
    }
    let state = session.state()?;
    let mut out = String::new();
    if let Some(e) = &played.error {
        let _ = writeln!(out, "The scenario stopped: {e}\nWhat is shown then:\n");
    }
    out.push_str(&state::describe(&state, &scenario.app, &screen, &session.state_path));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_runs_in_a_new_copy_of_the_files_of_its_scenario() {
        let root = std::env::temp_dir().join(format!("rml_drive_files_{}", std::process::id()));
        let data = root.join("scenarios/data/sub");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("a.txt"), "first").unwrap();
        let options = Options { bins: root.clone(), app_dir: Some(root.clone()), out: root.join("out"), verbose: false, watch: None };
        let path = root.join("scenarios/s.toml");
        let mut scenario = Scenario::new("app");
        let dir = root.join("out/s");
        assert_eq!(run_dir(&path, &scenario, &options, &dir), Ok(root.clone()));
        scenario.files = Some("data".into());
        let copy = run_dir(&path, &scenario, &options, &dir).unwrap();
        assert_eq!(copy, dir.join(FILES_DIR));
        // What an earlier run wrote is gone, the files given are untouched.
        std::fs::write(copy.join("sub/a.txt"), "changed").unwrap();
        std::fs::write(copy.join("b.txt"), "new").unwrap();
        run_dir(&path, &scenario, &options, &dir).unwrap();
        assert_eq!(std::fs::read_to_string(copy.join("sub/a.txt")).unwrap(), "first");
        assert!(!copy.join("b.txt").exists());
        assert_eq!(std::fs::read_to_string(data.join("a.txt")).unwrap(), "first");
        scenario.files = Some("nothing".into());
        assert!(run_dir(&path, &scenario, &options, &dir).unwrap_err().contains("nothing"));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
