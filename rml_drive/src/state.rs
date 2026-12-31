//! What an RML app publishes of each frame when `RML_DRIVE_STATE` names a file (see
//! `rml_core::drive`), and how a target is found in it.

use crate::scenario::{Target, TargetSpec};
use std::fmt::Write as _;
use std::path::Path;

/// The environment variable naming the file where the app publishes its state.
pub const STATE_VAR: &str = "RML_DRIVE_STATE";
/// The environment variable giving the app the date of the day ("2026-12-15").
pub const DATE_VAR: &str = "RML_DRIVE_DATE";

/// A rectangle, in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn is_empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }

    /// The point at fractions `fx`, `fy` of the rectangle.
    pub fn at(&self, fx: f32, fy: f32) -> (f32, f32) {
        (self.x + self.w * fx, self.y + self.h * fy)
    }

    fn scaled(&self, k: f32) -> Rect {
        Rect { x: self.x * k, y: self.y * k, w: self.w * k, h: self.h * k }
    }

    fn near(&self, other: &Rect) -> bool {
        (self.x - other.x).abs() <= 1.0
            && (self.y - other.y).abs() <= 1.0
            && (self.w - other.w).abs() <= 1.0
            && (self.h - other.h).abs() <= 1.0
    }

    fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
}

/// A node drawn.
#[derive(Clone, Debug)]
pub struct Node {
    pub id: String,
    pub parent: String,
    pub kind: String,
    /// It takes the mouse events (an enabled MouseArea or TextEdit).
    pub mouse: bool,
    /// Its box as drawn, on the pixels it covers, in the logical pixels of the window.
    pub bbox: Rect,
    /// The part of its box shown (clipped by its ancestors).
    pub shown: Rect,
    pub text: String,
}

impl Node {
    /// An id written in the app, not made by the macro (`generated_id_3`): a scenario can
    /// rely on it.
    pub fn has_stable_id(&self) -> bool {
        !self.id.is_empty() && !self.id.starts_with("generated_id_")
    }
}

/// The state of a frame.
#[derive(Clone, Debug, Default)]
pub struct State {
    pub frame: u64,
    /// The window size, in logical pixels.
    pub window: (f32, f32),
    /// Pixels per logical pixel.
    pub dpi: f32,
    /// The nodes drawn: the root, then in drawing order (the last one is on top).
    pub nodes: Vec<Node>,
}

/// The number of the last frame drawn, from `<path>.frame`.
pub fn read_frame(path: &Path) -> Option<u64> {
    let mut frame_path = path.as_os_str().to_owned();
    frame_path.push(".frame");
    std::fs::read_to_string(frame_path).ok()?.trim().parse().ok()
}

/// The state in `path`, if the app published one.
pub fn read_state(path: &Path) -> Option<Result<State, String>> {
    let text = std::fs::read_to_string(path).ok()?;
    Some(State::parse(&text))
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

fn rect(field: &str) -> Result<Rect, String> {
    let v: Vec<f32> = field.split(' ').map(|n| n.parse::<f32>().map_err(|e| format!("{field:?}: {e}"))).collect::<Result<_, _>>()?;
    match v[..] {
        [x, y, w, h] => Ok(Rect { x, y, w, h }),
        _ => Err(format!("a box is `x y w h`: {field:?}")),
    }
}

/// Simple matching: `*` stands for any characters, the rest must be equal.
pub fn matches(pattern: &str, text: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == text;
    }
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if !text.starts_with(first) || !text[first.len()..].ends_with(last) || text.len() < first.len() + last.len() {
        return false;
    }
    let mut rest = &text[first.len()..text.len() - last.len()];
    for part in &parts[1..parts.len() - 1] {
        match rest.find(part) {
            Some(i) => rest = &rest[i + part.len()..],
            None => return false,
        }
    }
    true
}

impl State {
    pub fn parse(text: &str) -> Result<State, String> {
        let mut lines = text.lines();
        if lines.next() != Some("rml-drive 1") {
            return Err("not an rml-drive 1 state".into());
        }
        let mut state = State { dpi: 1.0, ..State::default() };
        for line in lines {
            let fields: Vec<&str> = line.split('\t').collect();
            match fields[..] {
                ["node", id, parent, kind, mouse, bbox, shown, text] => state.nodes.push(Node {
                    id: unescape(id),
                    parent: unescape(parent),
                    kind: kind.to_string(),
                    mouse: mouse == "1",
                    bbox: rect(bbox)?,
                    shown: rect(shown)?,
                    text: unescape(text),
                }),
                [single] => {
                    let words: Vec<&str> = single.split(' ').collect();
                    match words[..] {
                        ["frame", n] => state.frame = n.parse().map_err(|e| format!("frame: {e}"))?,
                        ["window", w, h, dpi] => {
                            let num = |s: &str| s.parse::<f32>().map_err(|e| format!("window: {e}"));
                            state.window = (num(w)?, num(h)?);
                            state.dpi = num(dpi)?;
                        }
                        _ => return Err(format!("unknown line {line:?}")),
                    }
                }
                _ => return Err(format!("unknown line {line:?}")),
            }
        }
        Ok(state)
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|node| node.id == id)
    }

    /// The node a spec finds (`id`, `text`, `type`, then `index` and `up`), among those
    /// shown: drawn, with a size, not clipped out (a TextField has a hidden TextEdit with
    /// its text).
    pub fn find(&self, spec: &TargetSpec) -> Result<&Node, String> {
        let found = self.shown(spec)?;
        let index = spec.index.unwrap_or(0);
        let at = if index < 0 { found.len() as i64 + index } else { index };
        let Some(node) = usize::try_from(at).ok().and_then(|i| found.get(i).copied()) else {
            return Err(format!("{} nodes drawn are {}: no index {index}", found.len(), spec_text(spec)));
        };
        self.up(node, spec)
    }

    /// The nodes a spec finds, as [`State::find`]: the one `index` chooses, or all of them.
    pub fn find_all(&self, spec: &TargetSpec) -> Result<Vec<&Node>, String> {
        if spec.index.is_some() {
            return self.find(spec).map(|node| vec![node]);
        }
        self.shown(spec)?.into_iter().map(|node| self.up(node, spec)).collect()
    }

    /// The nodes with the spec's `id`, `text` and `type`, shown, in drawing order.
    fn shown(&self, spec: &TargetSpec) -> Result<Vec<&Node>, String> {
        let drawn: Vec<&Node> = self
            .nodes
            .iter()
            .filter(|node| spec.id.as_deref().is_none_or(|p| matches(p, &node.id)))
            .filter(|node| spec.text.as_deref().is_none_or(|p| matches(p, &node.text)))
            .filter(|node| spec.kind.as_deref().is_none_or(|k| node.kind == k))
            .collect();
        let what = spec_text(spec);
        if drawn.is_empty() {
            return Err(format!("no node drawn is {what}{}", self.suggest(spec)));
        }
        let found: Vec<&Node> = drawn.into_iter().filter(|node| !node.shown.is_empty()).collect();
        if found.is_empty() {
            return Err(format!("{what}: drawn, but without a size or clipped out"));
        }
        Ok(found)
    }

    /// The ancestor of `node` the spec's `up` names.
    fn up<'a>(&'a self, mut node: &'a Node, spec: &TargetSpec) -> Result<&'a Node, String> {
        for _ in 0..spec.up.unwrap_or(0) {
            node = self.node(&node.parent).ok_or_else(|| format!("{}: no ancestor that high", spec_text(spec)))?;
        }
        Ok(node)
    }

    /// Ids that look like the one asked for, to help fix a scenario.
    fn suggest(&self, spec: &TargetSpec) -> String {
        let Some(id) = spec.id.as_deref() else {
            return String::new();
        };
        let key = id.trim_matches('*').to_lowercase();
        let mut near: Vec<&str> = self
            .nodes
            .iter()
            .filter(|n| n.has_stable_id())
            .filter(|n| {
                let other = n.id.to_lowercase();
                key.split('_').filter(|w| w.len() > 2).any(|w| other.contains(w))
            })
            .map(|n| n.id.as_str())
            .collect();
        near.truncate(8);
        if near.is_empty() {
            String::new()
        } else {
            format!(" (ids drawn that look like it: {})", near.join(", "))
        }
    }

    /// The point a target aims at, in pixels of the window.
    pub fn point(&self, target: &Target) -> Result<(f32, f32), String> {
        let spec = target.spec();
        if let Some([x, y]) = spec.at {
            return Ok((x, y));
        }
        if let Some([x, y, w, h]) = spec.rect {
            return Ok(Rect { x, y, w, h }.at(0.5, 0.5));
        }
        let node = self.find(&spec)?;
        let shown = node.shown.scaled(self.dpi);
        if shown.is_empty() {
            return Err(format!("{}: drawn, but without a size or clipped out", spec_text(&spec)));
        }
        let [fx, fy] = spec.point.unwrap_or([0.5, 0.5]);
        let (x, y) = shown.at(fx, fy);
        // On a pixel of the box: `point = [1, 1]` is its last pixel, not the one after.
        let x = x.min(shown.x + shown.w - 1.0).max(shown.x);
        let y = y.min(shown.y + shown.h - 1.0).max(shown.y);
        let [dx, dy] = spec.offset.unwrap_or([0.0, 0.0]);
        Ok((x + dx, y + dy))
    }

    /// The region of a target, in pixels of the window: a node's part shown, or a rect.
    pub fn region(&self, target: &Target) -> Result<Rect, String> {
        let spec = target.spec();
        if let Some([x, y, w, h]) = spec.rect {
            return Ok(Rect { x, y, w, h });
        }
        if spec.at.is_some() {
            return Err("a region is a node or a `rect`, not a point".into());
        }
        Ok(self.find(&spec)?.shown.scaled(self.dpi))
    }

    /// The regions a mask leaves out: a rect, or the parts shown of the nodes it finds (all
    /// of them, unless `index` chooses one: `{ id = "clock_*" }` masks every clock).
    pub fn regions(&self, target: &Target) -> Result<Vec<Rect>, String> {
        let spec = target.spec();
        if let Some([x, y, w, h]) = spec.rect {
            return Ok(vec![Rect { x, y, w, h }]);
        }
        if spec.at.is_some() {
            return Err("a region is a node or a `rect`, not a point".into());
        }
        // A pixel more on each side: the edge of a glyph can go past the box of its text.
        let grown = |r: Rect| Rect { x: r.x - 1.0, y: r.y - 1.0, w: r.w + 2.0, h: r.h + 2.0 };
        Ok(self.find_all(&spec)?.into_iter().map(|node| grown(node.shown.scaled(self.dpi))).collect())
    }

    /// A target a scenario can use for `node`, the most robust first: the id of the highest
    /// node with the same box, the node or an ancestor (the id written in the app rather
    /// than the one of a part of a component); a text shown in it found once; an ancestor
    /// with an id and a point in it; the point.
    pub fn suggest_target(&self, node: &Node) -> String {
        let mut same_box = node.has_stable_id().then_some(node);
        let mut current = node;
        while let Some(parent) = self.node(&current.parent).filter(|p| p.shown.near(&node.shown)) {
            if parent.has_stable_id() {
                same_box = Some(parent);
            }
            current = parent;
        }
        if let Some(found) = same_box {
            return format!("{:?}", found.id);
        }
        for text in self.texts_on(node) {
            if self.nodes.iter().filter(|n| n.text == text).count() == 1 {
                return format!("{{ text = {text:?} }}");
            }
        }
        let (cx, cy) = node.shown.at(0.5, 0.5);
        let mut ancestor = self.node(&node.parent);
        while let Some(a) = ancestor {
            if a.has_stable_id() && !a.shown.is_empty() {
                let fx = (cx - a.shown.x) / a.shown.w;
                let fy = (cy - a.shown.y) / a.shown.h;
                return format!("{{ id = {:?}, point = [{fx:.2}, {fy:.2}] }}", a.id);
            }
            ancestor = self.node(&a.parent);
        }
        format!("[{cx:.0}, {cy:.0}]")
    }

    /// Whether `ancestor` is `node` or one of its ancestors.
    fn descends(&self, node: &Node, ancestor: &str) -> bool {
        let mut current = Some(node);
        while let Some(n) = current {
            if n.id == ancestor {
                return true;
            }
            current = self.node(&n.parent);
        }
        false
    }

    /// The texts shown on a node: in its box, and in the subtree of its parent (a button's
    /// label is next to its MouseArea; a text below a menu is not on the menu).
    pub fn texts_on(&self, node: &Node) -> Vec<&str> {
        let parent = if node.parent.is_empty() { &node.id } else { &node.parent };
        self.nodes
            .iter()
            .filter(|n| !n.text.is_empty() && !n.shown.is_empty())
            .filter(|n| {
                let (x, y) = n.shown.at(0.5, 0.5);
                node.shown.contains(x, y)
            })
            .filter(|n| self.descends(n, parent))
            .map(|n| n.text.as_str())
            .collect()
    }
}

/// At most `max` characters of `text`, `…` ending it when cut.
fn cut(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_string(),
    }
}

/// What is shown, for whoever writes a scenario: what takes the mouse, with a target to
/// aim at it; the nodes with an id written in the app; the other texts.
pub fn describe(state: &State, app: &str, screen: &Path, state_path: &Path) -> String {
    let mut out = String::new();
    let (w, h) = state.window;
    let _ = writeln!(out, "app {app}: window {w}x{h} (scale {}), frame {}", state.dpi, state.frame);
    let _ = writeln!(out, "capture: {}", screen.display());
    let _ = writeln!(out, "state:   {}", state_path.display());
    let row = |b: &Rect| format!("{:>5.0} {:>5.0} {:>5.0} {:>5.0}", b.x, b.y, b.w, b.h);

    let _ = writeln!(out, "\nTaking the mouse (MouseArea, TextEdit), in drawing order (the last one on top):");
    let _ = writeln!(out, "  {:<44} {:>5} {:>5} {:>5} {:>5}  texts in it", "target", "x", "y", "w", "h");
    let mut hidden = 0;
    for node in state.nodes.iter().filter(|n| n.mouse) {
        if node.shown.is_empty() {
            hidden += 1;
            continue;
        }
        let texts: Vec<String> = state.texts_on(node).iter().map(|t| format!("{:?}", cut(t, 30))).collect();
        let target = state.suggest_target(node);
        let _ = writeln!(out, "  {target:<44} {}  {}", row(&node.shown), cut(&texts.join(" "), 90));
    }
    if hidden > 0 {
        let _ = writeln!(out, "  ({hidden} more, without a size or clipped out)");
    }

    let _ = writeln!(out, "\nNodes with an id written in the app, in drawing order:");
    let _ = writeln!(out, "  {:<32} {:<10} {:>5} {:>5} {:>5} {:>5}  text", "id", "type", "x", "y", "w", "h");
    for node in state.nodes.iter().filter(|n| n.has_stable_id()) {
        let text = if node.text.is_empty() { String::new() } else { format!("{:?}", cut(&node.text, 60)) };
        let _ = writeln!(out, "  {:<32} {:<10} {}  {text}", node.id, node.kind, row(&node.shown));
    }

    let others: Vec<&Node> =
        state.nodes.iter().filter(|n| !n.has_stable_id() && !n.text.is_empty() && !n.shown.is_empty()).collect();
    if !others.is_empty() {
        let _ = writeln!(out, "\nOther texts shown:");
        for node in others {
            let _ = writeln!(out, "  {:<44} {}", format!("{:?}", cut(&node.text, 40)), row(&node.shown));
        }
    }
    let _ = writeln!(out, "\n(Boxes in pixels of the window, the part shown: clipped by the ancestors.)");
    out
}

fn spec_text(spec: &TargetSpec) -> String {
    let mut parts = Vec::new();
    if let Some(id) = &spec.id {
        parts.push(format!("id {id:?}"));
    }
    if let Some(text) = &spec.text {
        parts.push(format!("text {text:?}"));
    }
    if let Some(kind) = &spec.kind {
        parts.push(format!("type {kind}"));
    }
    parts.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATE: &str = "rml-drive 1\nframe 7\nwindow 400 300 1\n\
        node\troot\t\tNode\t0\t0 0 400 300\t0 0 400 300\t\n\
        node\tadd_button\troot\tRectangle\t0\t10 10 100 30\t10 10 100 30\t\n\
        node\tgenerated_id_4\tadd_button\tText\t0\t40 15 40 20\t40 15 40 20\tAdd\n\
        node\tgenerated_id_5\tadd_button\tMouseArea\t1\t10 10 100 30\t10 10 100 30\t\n\
        node\tlist\troot\tRectangle\t0\t0 100 200 100\t0 100 200 100\t\n\
        node\tgenerated_id_9\tlist\tMouseArea\t1\t0 100 50 20\t0 100 50 20\t\n\
        node\thidden_input\tlist\tTextEdit\t1\t0 100 0 0\t0 100 0 0\tAdd\n\
        node\tfps\troot\tText\t0\t300 0 90 20\t300 0 90 20\tFPS: 60\\ttab\n";

    #[test]
    fn a_state_is_read_and_its_targets_found() {
        let state = State::parse(STATE).unwrap();
        assert_eq!((state.frame, state.window, state.nodes.len()), (7, (400.0, 300.0), 8));
        assert_eq!(state.node("fps").unwrap().text, "FPS: 60\ttab");
        let point = |toml: &str| {
            let target: Target = toml::from_str::<std::collections::HashMap<String, Target>>(&format!("t = {toml}"))
                .unwrap()
                .remove("t")
                .unwrap();
            state.point(&target)
        };
        assert_eq!(point("\"add_button\""), Ok((60.0, 25.0)));
        // The TextEdit with the same text has no size: not counted.
        assert_eq!(point("{ text = \"Add\", up = 1 }"), Ok((60.0, 25.0)));
        assert_eq!(point("{ text = \"Add\", index = -1 }"), Ok((60.0, 25.0)));
        let err = point("{ type = \"TextEdit\" }").unwrap_err();
        assert!(err.contains("drawn, but without a size or clipped out"), "{err}");
        assert_eq!(point("{ text = \"FPS: *\" }"), Ok((345.0, 10.0)));
        assert_eq!(point("{ type = \"MouseArea\", index = -1, offset = [1, 2] }"), Ok((26.0, 112.0)));
        assert_eq!(point("{ id = \"list\", point = [0, 1] }"), Ok((0.0, 199.0)));
        assert_eq!(point("[3, 4]"), Ok((3.0, 4.0)));
        let err = point("\"add_buton\"").unwrap_err();
        assert!(err.contains("no node drawn is id \"add_buton\"") && err.contains("add_button"), "{err}");
    }

    #[test]
    fn a_mask_covers_every_node_it_finds() {
        let state = State::parse(STATE).unwrap();
        let regions = |toml: &str| {
            let target: Target = toml::from_str::<std::collections::HashMap<String, Target>>(&format!("t = {toml}"))
                .unwrap()
                .remove("t")
                .unwrap();
            state.regions(&target).map(|rects| rects.iter().map(|r| (r.x, r.y)).collect::<Vec<_>>())
        };
        assert_eq!(regions("{ type = \"MouseArea\" }"), Ok(vec![(9.0, 9.0), (-1.0, 99.0)]));
        assert_eq!(regions("{ type = \"MouseArea\", index = -1 }"), Ok(vec![(-1.0, 99.0)]));
        assert_eq!(regions("{ type = \"MouseArea\", up = 1 }"), Ok(vec![(9.0, 9.0), (-1.0, 99.0)]));
        assert_eq!(regions("{ rect = [1, 2, 3, 4] }"), Ok(vec![(1.0, 2.0)]));
        assert!(regions("{ id = \"clock\" }").is_err());
    }

    #[test]
    fn a_suggested_target_is_the_most_robust_one() {
        let state = State::parse(STATE).unwrap();
        let suggest = |id: &str| state.suggest_target(state.node(id).unwrap());
        // The MouseArea fills the button: the button's id.
        assert_eq!(suggest("generated_id_5"), "\"add_button\"");
        // A part of the list: the list and a point in it.
        assert_eq!(suggest("generated_id_9"), "{ id = \"list\", point = [0.12, 0.10] }");
    }

    #[test]
    fn stars_match_any_characters() {
        assert!(matches("FPS: *", "FPS: 60"));
        assert!(matches("*", ""));
        assert!(matches("a*c*e", "abcde"));
        assert!(!matches("a*c*e", "abde"));
        assert!(!matches("ab*ba", "aba"));
        assert!(matches("row_*_label", "row_12_label"));
    }
}
