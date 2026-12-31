//! The scenario format: a TOML file naming an app and the steps of a journey through it.
//!
//! ```toml
//! app = "7guis_counter"                 # a binary of the directory of the binaries
//! description = "Counts three clicks"
//! mask = [{ text = "FPS: *", up = 1 }]  # left out of every capture
//!
//! steps = [
//!   { capture = "start" },
//!   { click = "counter_button", repeat = 3 },
//!   { capture = "three_clicks" },
//! ]
//! ```
//!
//! A step does one thing (`click`, `type`, `capture`...), with its options next to it. A
//! target is a node id (`"add_button"`), a point of the window (`[120, 40]`), or a table
//! (`{ text = "Add" }`, `{ id = "list", point = [0.5, 0.1] }`): see [`TargetSpec`]. The whole
//! reference is in `docs/SCENARIOS.md`.

use serde::Deserialize;
use std::collections::HashSet;
use std::path::Path;

/// A scenario (see the module).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    /// The app: the name of a binary in the directory of the binaries.
    pub app: String,
    /// What the scenario covers.
    #[serde(default)]
    pub description: String,
    /// Arguments given to the app.
    #[serde(default)]
    pub args: Vec<String>,
    /// A directory of files the app reads and writes, beside the scenario: the app runs in a
    /// new copy of it. Without it, in the directory of its crate.
    #[serde(default)]
    pub files: Option<String>,
    /// Regions left out of every capture: what changes by itself (a frame rate, a clock).
    #[serde(default)]
    pub mask: Vec<Target>,
    /// The share of the pixels of a capture that may differ, in percent.
    #[serde(default)]
    pub tolerance: f64,
    /// A pixel differs when one of its channels differs by more than this (0 to 255). By
    /// default 2: the edges of the glyphs vary by 1 when the glyph atlas is filled in
    /// another order (a frame rate shown draws its digits as they come).
    #[serde(default = "default_threshold")]
    pub threshold: u8,
    /// Frames to wait after each step, when the app publishes its frames (an RML app does).
    #[serde(default = "default_settle_frames")]
    pub settle_frames: u32,
    /// Milliseconds to wait after each step, when the app doesn't publish its frames.
    #[serde(default = "default_settle_ms")]
    pub settle_ms: u64,
    /// Frames to wait after the app's window appeared, before the first step.
    #[serde(default = "default_start_frames")]
    pub start_frames: u32,
    /// Milliseconds to wait after the app's window appeared, when it doesn't publish its frames.
    #[serde(default = "default_start_ms")]
    pub start_ms: u64,
    /// Size of the virtual screen, in pixels.
    #[serde(default = "default_screen")]
    pub screen: [u32; 2],
    pub steps: Vec<Step>,
}

fn default_threshold() -> u8 {
    2
}
fn default_settle_frames() -> u32 {
    3
}
fn default_settle_ms() -> u64 {
    300
}
fn default_start_frames() -> u32 {
    10
}
fn default_start_ms() -> u64 {
    10_000
}
fn default_screen() -> [u32; 2] {
    [1920, 1200]
}

/// A step: one action (exactly one of the action fields), with its options.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    // Actions.
    /// Click with the left button (`button` for another one).
    pub click: Option<Target>,
    pub right_click: Option<Target>,
    pub double_click: Option<Target>,
    /// Move the mouse there (hover).
    #[serde(rename = "move")]
    pub move_to: Option<Target>,
    /// Press the left button there, without releasing it.
    pub press: Option<Target>,
    /// Release the left button there.
    pub release: Option<Target>,
    /// Press the left button at `from`, move to `to`, release.
    pub drag: Option<Drag>,
    /// Turn the wheel there: `lines` down (up when negative).
    pub scroll: Option<Target>,
    /// Type a text.
    #[serde(rename = "type")]
    pub type_text: Option<String>,
    /// Press and release keys, xdotool names: `"Return"`, `"ctrl+a"`, `"shift+Tab"`.
    pub key: Option<String>,
    /// Press a key and keep it down (`key_up` releases it).
    pub key_down: Option<String>,
    pub key_up: Option<String>,
    /// Wait, in milliseconds.
    pub wait: Option<u64>,
    /// Wait for frames drawn by the app.
    pub wait_frames: Option<u32>,
    /// Wait until the target is shown (a popup that opens).
    pub wait_for: Option<Target>,
    /// Capture the window, under this name (letters, digits, `_` and `-`).
    pub capture: Option<String>,

    // Options.
    /// `scroll`: lines down, up when negative (3 by default).
    pub lines: Option<i32>,
    /// `click`: `"left"` (default), `"middle"` or `"right"`.
    pub button: Option<String>,
    /// Do the action this many times.
    pub repeat: Option<u32>,
    /// `capture`: only this region of the window.
    pub region: Option<Target>,
    /// `capture`: more regions left out of this capture.
    pub mask: Option<Vec<Target>>,
    /// `drag`: intermediate moves between `from` and `to` (8 by default).
    pub moves: Option<u32>,
    /// What the step is for: shown when it fails.
    pub note: Option<String>,
}

/// `drag = { from = ..., to = ... }`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drag {
    pub from: Target,
    pub to: Target,
}

/// What a step aims at: a node id, a point of the window, or a [`TargetSpec`].
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Target {
    /// A node id: the center of the part of its box shown.
    Id(String),
    /// A point of the window, in pixels.
    Point([f32; 2]),
    Spec(TargetSpec),
}

/// A node found by its id, its text or its type, or a point or a region of the window.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetSpec {
    /// The node's id; `*` stands for any characters.
    pub id: Option<String>,
    /// The text of a Text or TextEdit; `*` stands for any characters.
    pub text: Option<String>,
    /// The node's type (`MouseArea`, `Text`, `Rectangle`...).
    #[serde(rename = "type")]
    pub kind: Option<String>,
    /// Among the nodes found, in drawing order, the one at this index (0 by default); a
    /// negative index counts from the last one drawn, on top.
    pub index: Option<i64>,
    /// The ancestor this many levels above the node found.
    pub up: Option<u32>,
    /// Where in the node: fractions of the part of its box shown, `[0.5, 0.5]` (the center)
    /// by default.
    pub point: Option<[f32; 2]>,
    /// Pixels added to the point.
    pub offset: Option<[f32; 2]>,
    /// A point of the window, in pixels, instead of a node.
    pub at: Option<[f32; 2]>,
    /// A region of the window, `[x, y, width, height]` in pixels, instead of a node
    /// (for `mask` and `region`).
    pub rect: Option<[f32; 4]>,
}

impl Target {
    /// The target as a table.
    pub fn spec(&self) -> TargetSpec {
        match self {
            Target::Id(id) => TargetSpec { id: Some(id.clone()), ..TargetSpec::default() },
            Target::Point(at) => TargetSpec { at: Some(*at), ..TargetSpec::default() },
            Target::Spec(spec) => spec.clone(),
        }
    }

    /// A target aiming at a region (`mask`, `region`): a node or a `rect`, not a point.
    fn check_region(&self) -> Result<(), String> {
        self.check()?;
        let spec = self.spec();
        if spec.at.is_some() || spec.point.is_some() || spec.offset.is_some() {
            return Err("a region is a node or a `rect`: no `at`, `point` or `offset`".into());
        }
        Ok(())
    }

    fn check(&self) -> Result<(), String> {
        let spec = self.spec();
        let finds = spec.id.is_some() || spec.text.is_some() || spec.kind.is_some();
        let places = usize::from(spec.at.is_some()) + usize::from(spec.rect.is_some());
        if usize::from(finds) + places != 1 {
            return Err("a target is a node (`id`, `text`, `type`), a point (`at`) or a region (`rect`): one of them".into());
        }
        if !finds && (spec.index.is_some() || spec.up.is_some() || spec.point.is_some()) {
            return Err("`index`, `up` and `point` choose in a node: they need `id`, `text` or `type`".into());
        }
        Ok(())
    }
}

impl std::fmt::Display for Target {
    /// The target as written in a scenario.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let spec = match self {
            Target::Id(id) => return write!(f, "{id:?}"),
            Target::Point([x, y]) => return write!(f, "[{x}, {y}]"),
            Target::Spec(spec) => spec,
        };
        let pair = |[a, b]: [f32; 2]| format!("[{a}, {b}]");
        let mut parts = Vec::new();
        if let Some(id) = &spec.id {
            parts.push(format!("id = {id:?}"));
        }
        if let Some(text) = &spec.text {
            parts.push(format!("text = {text:?}"));
        }
        if let Some(kind) = &spec.kind {
            parts.push(format!("type = {kind:?}"));
        }
        if let Some(index) = spec.index {
            parts.push(format!("index = {index}"));
        }
        if let Some(up) = spec.up {
            parts.push(format!("up = {up}"));
        }
        if let Some(point) = spec.point {
            parts.push(format!("point = {}", pair(point)));
        }
        if let Some(offset) = spec.offset {
            parts.push(format!("offset = {}", pair(offset)));
        }
        if let Some(at) = spec.at {
            parts.push(format!("at = {}", pair(at)));
        }
        if let Some([x, y, w, h]) = spec.rect {
            parts.push(format!("rect = [{x}, {y}, {w}, {h}]"));
        }
        write!(f, "{{ {} }}", parts.join(", "))
    }
}

/// What a step does (see [`Step`]).
#[derive(Debug)]
pub enum Action<'a> {
    Click { target: &'a Target, button: u8, count: u32 },
    Move(&'a Target),
    Press(&'a Target),
    Release(&'a Target),
    Drag { from: &'a Target, to: &'a Target, moves: u32 },
    Scroll { target: &'a Target, lines: i32 },
    Type(&'a str),
    Key(&'a str),
    KeyDown(&'a str),
    KeyUp(&'a str),
    Wait(u64),
    WaitFrames(u32),
    WaitFor(&'a Target),
    Capture { name: &'a str, region: Option<&'a Target>, mask: &'a [Target] },
}

impl std::fmt::Display for Action<'_> {
    /// The action as written in a scenario.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Action::Click { target, button: 3, count: 1 } => write!(f, "right_click = {target}"),
            Action::Click { target, count: 2, .. } => write!(f, "double_click = {target}"),
            Action::Click { target, .. } => write!(f, "click = {target}"),
            Action::Move(target) => write!(f, "move = {target}"),
            Action::Press(target) => write!(f, "press = {target}"),
            Action::Release(target) => write!(f, "release = {target}"),
            Action::Drag { from, to, .. } => write!(f, "drag = {{ from = {from}, to = {to} }}"),
            Action::Scroll { target, lines } => write!(f, "scroll = {target}, lines = {lines}"),
            Action::Type(text) => write!(f, "type = {text:?}"),
            Action::Key(keys) => write!(f, "key = {keys:?}"),
            Action::KeyDown(key) => write!(f, "key_down = {key:?}"),
            Action::KeyUp(key) => write!(f, "key_up = {key:?}"),
            Action::Wait(ms) => write!(f, "wait = {ms}"),
            Action::WaitFrames(n) => write!(f, "wait_frames = {n}"),
            Action::WaitFor(target) => write!(f, "wait_for = {target}"),
            Action::Capture { name, .. } => write!(f, "capture = {name:?}"),
        }
    }
}

impl Step {
    /// What the step does, if it is well formed.
    pub fn action(&self) -> Result<Action<'_>, String> {
        let button = match self.button.as_deref() {
            None | Some("left") => 1,
            Some("middle") => 2,
            Some("right") => 3,
            Some(other) => return Err(format!("`button = \"{other}\"`: left, middle or right")),
        };
        let mut actions = Vec::new();
        if let Some(t) = &self.click {
            actions.push(("click", Action::Click { target: t, button, count: 1 }));
        }
        if let Some(t) = &self.right_click {
            actions.push(("right_click", Action::Click { target: t, button: 3, count: 1 }));
        }
        if let Some(t) = &self.double_click {
            actions.push(("double_click", Action::Click { target: t, button, count: 2 }));
        }
        if let Some(t) = &self.move_to {
            actions.push(("move", Action::Move(t)));
        }
        if let Some(t) = &self.press {
            actions.push(("press", Action::Press(t)));
        }
        if let Some(t) = &self.release {
            actions.push(("release", Action::Release(t)));
        }
        if let Some(d) = &self.drag {
            actions.push(("drag", Action::Drag { from: &d.from, to: &d.to, moves: self.moves.unwrap_or(8) }));
        }
        if let Some(t) = &self.scroll {
            actions.push(("scroll", Action::Scroll { target: t, lines: self.lines.unwrap_or(3) }));
        }
        if let Some(text) = &self.type_text {
            actions.push(("type", Action::Type(text)));
        }
        if let Some(keys) = &self.key {
            actions.push(("key", Action::Key(keys)));
        }
        if let Some(key) = &self.key_down {
            actions.push(("key_down", Action::KeyDown(key)));
        }
        if let Some(key) = &self.key_up {
            actions.push(("key_up", Action::KeyUp(key)));
        }
        if let Some(ms) = self.wait {
            actions.push(("wait", Action::Wait(ms)));
        }
        if let Some(n) = self.wait_frames {
            actions.push(("wait_frames", Action::WaitFrames(n)));
        }
        if let Some(t) = &self.wait_for {
            actions.push(("wait_for", Action::WaitFor(t)));
        }
        if let Some(name) = &self.capture {
            let mask = self.mask.as_deref().unwrap_or(&[]);
            actions.push(("capture", Action::Capture { name, region: self.region.as_ref(), mask }));
        }
        let name = match &actions[..] {
            [(name, _)] => *name,
            [] => return Err("a step needs an action: click, type, key, capture...".into()),
            many => {
                let names: Vec<&str> = many.iter().map(|(name, _)| *name).collect();
                return Err(format!("one action per step, found {}", names.join(", ")));
            }
        };
        let only = |option: &str, set: bool, actions: &[&str]| -> Result<(), String> {
            if set && !actions.contains(&name) {
                return Err(format!("`{option}` goes with {}, not `{name}`", actions.join(" or ")));
            }
            Ok(())
        };
        only("lines", self.lines.is_some(), &["scroll"])?;
        only("button", self.button.is_some(), &["click", "double_click"])?;
        only("region", self.region.is_some(), &["capture"])?;
        only("mask", self.mask.is_some(), &["capture"])?;
        only("moves", self.moves.is_some(), &["drag"])?;
        only("repeat", self.repeat.is_some(), &["click", "right_click", "double_click", "scroll", "type", "key"])?;
        let action = actions.pop().map(|(_, action)| action).expect("one action");
        for target in self.targets() {
            target.check()?;
        }
        for target in self.region.iter().chain(self.mask.iter().flatten()) {
            target.check_region()?;
        }
        if let Action::Capture { name, .. } = &action {
            let valid = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
            if !valid {
                return Err(format!("capture name `{name}`: letters, digits, `_` and `-` only (a file name)"));
            }
        }
        Ok(action)
    }

    fn targets(&self) -> impl Iterator<Item = &Target> {
        let one = [
            &self.click,
            &self.right_click,
            &self.double_click,
            &self.move_to,
            &self.press,
            &self.release,
            &self.scroll,
            &self.wait_for,
            &self.region,
        ];
        let drag = self.drag.iter().flat_map(|d| [&d.from, &d.to]);
        one.into_iter().flatten().chain(drag).chain(self.mask.iter().flatten())
    }
}

impl Scenario {
    /// A scenario of `app` without steps, with the default settings.
    pub fn new(app: &str) -> Scenario {
        Scenario {
            app: app.to_string(),
            description: String::new(),
            args: Vec::new(),
            files: None,
            mask: Vec::new(),
            tolerance: 0.0,
            threshold: default_threshold(),
            settle_frames: default_settle_frames(),
            settle_ms: default_settle_ms(),
            start_frames: default_start_frames(),
            start_ms: default_start_ms(),
            screen: default_screen(),
            steps: Vec::new(),
        }
    }

    /// Read and check the scenario in `path`.
    pub fn load(path: &Path) -> Result<Scenario, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Scenario::parse(&text)
    }

    /// Read and check a scenario.
    pub fn parse(text: &str) -> Result<Scenario, String> {
        let scenario: Scenario = toml::from_str(text).map_err(|e| e.to_string())?;
        if scenario.steps.is_empty() {
            return Err("`steps` is empty".into());
        }
        let mut names = HashSet::new();
        for (i, step) in scenario.steps.iter().enumerate() {
            let action = step.action().map_err(|e| format!("step {}: {e}", i + 1))?;
            if let Action::Capture { name, .. } = action {
                if !names.insert(name) {
                    return Err(format!("step {}: a capture is already named `{name}`", i + 1));
                }
            }
        }
        for target in &scenario.mask {
            target.check_region().map_err(|e| format!("mask: {e}"))?;
        }
        if !(0.0..=100.0).contains(&scenario.tolerance) {
            return Err("`tolerance` is a percentage, from 0 to 100".into());
        }
        Ok(scenario)
    }

    /// The names of the captures, in order.
    pub fn capture_names(&self) -> Vec<&str> {
        self.steps.iter().filter_map(|step| step.capture.as_deref()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scenario_reads_its_steps_and_targets() {
        let scenario = Scenario::parse(
            r#"
            app = "gallery"
            mask = [{ text = "FPS: *", up = 1 }, { rect = [0, 0, 10, 10] }]
            steps = [
              { click = "add_button" },
              { click = [120, 40], button = "right" },
              { click = { text = "Add", index = -1 }, repeat = 2 },
              { drag = { from = "slider_handle", to = { id = "slider", point = [0.9, 0.5] } } },
              { scroll = "list", lines = -2 },
              { type = "hello" },
              { key = "ctrl+a" },
              { capture = "after", region = "list", mask = ["clock"] },
            ]
            "#,
        )
        .unwrap();
        assert_eq!(scenario.settle_frames, 3);
        assert_eq!(scenario.capture_names(), ["after"]);
        let actions: Vec<String> = scenario.steps.iter().map(|s| format!("{:?}", s.action().unwrap())).collect();
        assert!(actions[1].starts_with("Click { target: Point([120.0, 40.0]), button: 3"), "{}", actions[1]);
        assert!(actions[4].contains("lines: -2"), "{}", actions[4]);
        let written: Vec<String> = scenario.steps.iter().map(|s| s.action().unwrap().to_string()).collect();
        assert_eq!(written[2], "click = { text = \"Add\", index = -1 }");
        assert_eq!(written[3], "drag = { from = \"slider_handle\", to = { id = \"slider\", point = [0.9, 0.5] } }");
    }

    #[test]
    fn a_wrong_step_says_why() {
        let err = |steps: &str| Scenario::parse(&format!("app = \"a\"\nsteps = [{steps}]")).unwrap_err();
        assert!(err("{ click = \"a\", type = \"b\" }").contains("one action per step, found click, type"));
        assert!(err("{ lines = 2 }").contains("a step needs an action"));
        assert!(err("{ click = \"a\", lines = 2 }").contains("`lines` goes with scroll, not `click`"));
        assert!(err("{ capture = \"a b\" }").contains("capture name `a b`"));
        assert!(err("{ capture = \"a\" }, { capture = \"a\" }").contains("step 2: a capture is already named `a`"));
        assert!(err("{ click = { id = \"a\", at = [1, 2] } }").contains("one of them"));
        assert!(err("{ click = { at = [1, 2], up = 1 } }").contains("need `id`, `text` or `type`"));
        assert!(err("{ capture = \"a\", mask = [[1, 2]] }").contains("a region is a node or a `rect`"));
        assert!(err("{ clic = \"a\" }").contains("clic"));
    }

    /// The scenarios written in the docs, the prompt given to an LLM included, are scenarios.
    #[test]
    fn the_scenarios_of_the_docs_are_valid() {
        for doc in ["SCENARIOS.md", "SCENARIO_PROMPT.md"] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs").join(doc);
            let text = std::fs::read_to_string(&path).unwrap();
            let blocks: Vec<&str> = text.split("```toml\n").skip(1).filter_map(|block| block.split("```").next()).collect();
            assert!(!blocks.is_empty(), "{doc}: no scenario");
            for block in blocks {
                if let Err(e) = Scenario::parse(block) {
                    panic!("{doc}: {e}\n{block}");
                }
            }
        }
    }
}
