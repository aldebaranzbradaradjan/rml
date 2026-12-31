//! What a test driver needs to act on an app from outside (the `rml_drive` crate drives it
//! with xdotool in a virtual X screen): when the environment variable `RML_DRIVE_STATE`
//! names a file, each frame drawn by [`crate::draw::draw_root`] publishes there the nodes
//! drawn, with their boxes in the window, so that a scenario can click a node by its id;
//! and the number of the frame, so that the driver knows when what it did has been drawn.
//! What depends on the time is fixed, for captures that are the same at each run: the
//! animations are off (see [`RmlEngine::set_animations_enabled`]), the cursor of a TextEdit
//! doesn't blink, a key held doesn't repeat ([`RmlEngine::is_key_active`]), and
//! [`crate::today`] is the date of [`DATE_VAR`].
//!
//! Two files, each written whole (a temporary file renamed over it):
//! - `<path>.frame`: the number of the last frame drawn, written at each frame;
//! - `<path>`, written again when the tree changed: a line `rml-drive 1`, a line
//!   `frame <n>`, a line `window <width> <height> <dpi>`, then a line per node drawn, the
//!   root first, then in drawing order (the node drawn last is on top). Its fields are
//!   separated by tabs: `node`, the node's id, the id of its parent (empty for the root),
//!   its type, `1` if it takes the mouse events (an enabled MouseArea or TextEdit) or `0`,
//!   its box `x y w h` as drawn, moved to the pixel edges it covers
//!   ([`Geometry::on_pixels`]), the part of the box shown (clipped by its ancestors, as
//!   drawn) `x y w h`, in the logical pixels of the window, and its text (Text and
//!   TextEdit, the placeholder of an empty one; `\`, tab and new line written `\\`, `\t` and `\n`). A region masked
//!   from these boxes covers what the node paints: its layout box can be a fraction of a
//!   pixel off (a child is placed in the box drawn of its parent).
//!
//! The nodes file is written before the frame file: a frame number read means that the
//! nodes of that frame, or of a later one, are there.

use crate::layout::Geometry;
use crate::names::names;
use crate::paint_list::PaintOp;
use crate::{ItemTypeEnum, RmlEngine};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// The environment variable naming the state file (see the module).
pub const STATE_VAR: &str = "RML_DRIVE_STATE";

/// The environment variable giving the date of [`crate::today`], "2026-12-15".
pub const DATE_VAR: &str = "RML_DRIVE_DATE";

#[derive(Debug)]
pub(crate) struct DriveState {
    path: PathBuf,
    frame: u64,
    /// The engine's `changes` when the nodes were last written.
    written: Option<u64>,
}

impl DriveState {
    /// The state to publish, if [`STATE_VAR`] names a file.
    pub(crate) fn from_env() -> Option<Box<Self>> {
        let path = std::env::var_os(STATE_VAR).filter(|path| !path.is_empty())?;
        Some(Box::new(DriveState { path: path.into(), frame: 0, written: None }))
    }
}

impl RmlEngine {
    /// Publish the frame just drawn, when a driver asked for it (see the module).
    pub(crate) fn publish_drive_state(&mut self) {
        let Some(mut drive) = self.drive.take() else {
            return;
        };
        drive.frame += 1;
        if drive.written != Some(self.changes) && write_whole(&drive.path, &self.drive_nodes(drive.frame)).is_ok() {
            drive.written = Some(self.changes);
        }
        let mut frame_path = drive.path.clone().into_os_string();
        frame_path.push(".frame");
        // A frame that can't be written is not published: the driver waits for the next one.
        let _ = write_whole(Path::new(&frame_path), &format!("{}\n", drive.frame));
        self.drive = Some(drive);
    }

    /// The text of the nodes file (see the module), from the paint list.
    fn drive_nodes(&self, frame: u64) -> String {
        let (width, height) = self.layout_window.unwrap_or_default();
        let mut out = format!("rml-drive 1\nframe {frame}\nwindow {width} {height} {}\n", self.draw_dpi);
        let mut clips: Vec<Geometry> = Vec::new();
        let root = self.get_root_node_id().into_iter().map(|root| PaintOp::Node(root, 1.0));
        for op in root.chain(self.paint.ops.iter().copied()) {
            match op {
                PaintOp::Node(nid, _) => self.drive_node(nid, clips.last(), &mut out),
                PaintOp::Clip(nid) | PaintOp::RoundedClip(nid) => {
                    let g = self.arena.get_node(nid).map(|node| on_pixels(node.draw_box, self.draw_dpi)).unwrap_or_default();
                    clips.push(clips.last().map_or(g, |outer| outer.intersection(&g)));
                }
                PaintOp::EndClip | PaintOp::EndRoundedClip(_) => {
                    clips.pop();
                }
                PaintOp::Layer(..) | PaintOp::EndLayer(..) => {}
            }
        }
        out
    }

    fn drive_node(&self, nid: crate::arena::NodeId, clip: Option<&Geometry>, out: &mut String) {
        let Some(node) = self.arena.get_node(nid) else {
            return;
        };
        let parent = node.parent.and_then(|p| self.arena.get_node(p)).map_or("", |p| p.id.as_str());
        let kind = node.node_type;
        let mouse = matches!(kind, ItemTypeEnum::MouseArea | ItemTypeEnum::TextEdit) && self.is_node_enabled(nid);
        let g = on_pixels(node.draw_box, self.draw_dpi);
        let shown = clip.map_or(g, |clip| clip.intersection(&g));
        let text = match kind {
            ItemTypeEnum::Text => self.str_of(nid, names().text).unwrap_or_default(),
            ItemTypeEnum::TextEdit => (self.str_of(nid, names().text).filter(|text| !text.is_empty()))
                .or_else(|| self.str_of(nid, names().placeholder))
                .unwrap_or_default(),
            _ => "".into(),
        };
        let _ = writeln!(
            out,
            "node\t{}\t{}\t{kind:?}\t{}\t{} {} {} {}\t{} {} {} {}\t{}",
            escape(&node.id),
            escape(parent),
            u8::from(mouse),
            g.x,
            g.y,
            g.width,
            g.height,
            shown.x,
            shown.y,
            shown.width,
            shown.height,
            escape(&text),
        );
    }
}

/// The box `g` drawn, on the pixel edges it covers, without negative zeros (a box at x = 0
/// would be written `-0`).
fn on_pixels(g: Geometry, dpi: f32) -> Geometry {
    let g = g.on_pixels(dpi);
    Geometry { x: g.x + 0.0, y: g.y + 0.0, width: g.width + 0.0, height: g.height + 0.0 }
}

/// `text` with `\`, tab, carriage return and new line written `\\`, `\t`, `\r` and `\n`.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out
}

/// Write `text` to a temporary file, then rename it to `path`: a reader never sees half of it.
fn write_whole(path: &Path, text: &str) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AbstractValue;

    #[test]
    fn the_nodes_drawn_are_published_with_the_part_shown() {
        use ItemTypeEnum::{MouseArea, Node, Rectangle, Text};
        let mut engine = RmlEngine::new();
        let rows = [
            ("root", Node, None, false, [0.0, 0.0, 200.0, 100.0]),
            ("panel", Rectangle, Some("root"), true, [10.0, 10.0, 50.0, 50.0]),
            ("area", MouseArea, Some("panel"), false, [40.0, 40.0, 40.0, 40.0]),
            // Drawn a fraction of a pixel off: published on the pixels it covers.
            ("label", Text, Some("root"), false, [100.4, 0.6, 30.2, 12.0]),
        ];
        for (id, kind, parent, clip, [x, y, w, h]) in rows {
            let nid = engine.create_node(id.to_string(), kind).unwrap();
            if let Some(parent) = parent {
                let pid = engine.get_node_id(parent).unwrap();
                engine.add_child(pid, nid);
            }
            engine.create_property(nid, "clip", AbstractValue::Bool(clip));
            engine.arena.get_node_mut(nid).unwrap().draw_box = Geometry { x, y, width: w, height: h };
        }
        engine.set_property_of_node("label", "text", AbstractValue::String("a\tb\\c".into()));

        let dir = std::env::temp_dir().join(format!("rml_drive_state_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("state");
        engine.drive = Some(Box::new(DriveState { path: path.clone(), frame: 0, written: None }));
        engine.refresh_paint_list();
        engine.publish_drive_state();
        let nodes = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = nodes.lines().collect();
        assert_eq!(&lines[..3], ["rml-drive 1", "frame 1", "window 0 0 1"]);
        assert_eq!(lines[3], "node\troot\t\tNode\t0\t0 0 200 100\t0 0 200 100\t");
        assert_eq!(lines[4], "node\tpanel\troot\tRectangle\t0\t10 10 50 50\t10 10 50 50\t");
        // Clipped by the panel: only its top left quarter is shown.
        assert_eq!(lines[5], "node\tarea\tpanel\tMouseArea\t1\t40 40 40 40\t40 40 20 20\t");
        assert_eq!(lines[6], "node\tlabel\troot\tText\t0\t100 1 31 12\t100 1 31 12\ta\\tb\\\\c");
        assert_eq!(lines.len(), 7);
        assert_eq!(std::fs::read_to_string(dir.join("state.frame")).unwrap(), "1\n");

        // Nothing changed: the nodes stay, the frame goes on.
        std::fs::remove_file(&path).unwrap();
        engine.publish_drive_state();
        assert!(!path.exists());
        assert_eq!(std::fs::read_to_string(dir.join("state.frame")).unwrap(), "2\n");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_key_held_does_not_repeat_and_an_empty_text_edit_shows_its_placeholder_when_driven() {
        use macroquad::prelude::KeyCode;
        let mut engine = RmlEngine::new();
        engine.drive = None;
        engine.frame_keys_pressed.push(KeyCode::Right);
        engine.frame_keys_down.push(KeyCode::Right);
        assert!(engine.is_key_active(KeyCode::Right, 0.0));
        engine.frame_keys_pressed.clear();
        assert!(engine.is_key_active(KeyCode::Right, 1.0), "a key held repeats");
        engine.drive = Some(Box::new(DriveState { path: PathBuf::new(), frame: 0, written: None }));
        assert!(!engine.is_key_active(KeyCode::Right, 2.0));

        let field = engine.create_node("field".to_string(), ItemTypeEnum::TextEdit).unwrap();
        engine.set_property_of_node("field", "placeholder", AbstractValue::String("Name".into()));
        let shown = |engine: &RmlEngine| {
            let mut out = String::new();
            engine.drive_node(field, None, &mut out);
            out.trim_end().rsplit('\t').next().unwrap().to_string()
        };
        assert_eq!(shown(&engine), "Name");
        engine.set_property_of_node("field", "text", AbstractValue::String("Ada".into()));
        assert_eq!(shown(&engine), "Ada");
    }
}
