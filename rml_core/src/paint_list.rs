//! The paint list: the nodes in the order they are drawn, with the clipping they are drawn
//! in. Drawing ([`crate::draw`]) follows it; read backwards, it gives the nodes under the
//! mouse from the one drawn on top, which gets the mouse events first.
//!
//! Two passes: the nodes with `z_index` 0 or less, then those above 0 (overlays) with their
//! subtrees, in tree order. A node is drawn before its children, the children in their
//! order. An overlay escapes the clipping of its ancestors, not their `opacity`.
//!
//! The list is kept until something changes in the engine (the same counter as the layout).

use crate::arena::NodeId;
use crate::layout::Geometry;
use crate::names::names;
use crate::{ItemTypeEnum, RmlEngine};

/// A step of drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PaintOp {
    /// Draw the node itself, not its children, with this opacity: its own times those of its
    /// ancestors.
    Node(NodeId, f32),
    /// Clip what is drawn until the matching [`PaintOp::EndClip`] to the node's box.
    Clip(NodeId),
    EndClip,
    /// Draw what comes until the matching [`PaintOp::EndRoundedClip`] into a texture, then
    /// draw the texture in the node's box, with its rounded corners.
    RoundedClip(NodeId),
    EndRoundedClip(NodeId),
    /// Draw the node and what comes until the matching [`PaintOp::EndLayer`] into a texture
    /// (`layer`), where the `cut` Rectangles erase; then the shadow of what is left, and the
    /// texture.
    /// With the opacity of the node, for its shadow.
    Layer(NodeId, f32),
    EndLayer(NodeId, f32),
}

/// A node that takes the mouse events (a MouseArea or a TextEdit), as drawn.
#[derive(Clone, Copy, Debug)]
struct Hit {
    node: NodeId,
    /// The box it is clipped to, in window coordinates.
    clip: Option<Geometry>,
}

/// The paint list of the tree (see the module).
#[derive(Debug, Default)]
pub(crate) struct PaintList {
    /// The engine's `changes` when it was built; `None` before the first time.
    seen: Option<u64>,
    pub(crate) ops: Vec<PaintOp>,
    /// Where the second pass, the overlays, starts in `ops`.
    pub(crate) overlays_start: usize,
    /// Whether a Rectangle drawn has a `backdrop_blur`.
    pub(crate) blurs_backdrop: bool,
    /// The enabled nodes taking the mouse events among those drawn, in drawing order.
    hits: Vec<Hit>,
}

impl RmlEngine {
    /// Build the paint list again if something changed since it was built.
    pub(crate) fn refresh_paint_list(&mut self) {
        if self.paint.seen == Some(self.changes) {
            return;
        }
        let mut list = std::mem::take(&mut self.paint);
        list.ops.clear();
        list.hits.clear();
        if let Some(root) = self.get_root_node_id() {
            let opacity = self.opacity_of(root);
            self.paint_ops(root, opacity, false, &mut list.ops);
            list.overlays_start = list.ops.len();
            self.paint_ops(root, opacity, true, &mut list.ops);
        } else {
            list.overlays_start = 0;
        }
        list.blurs_backdrop = self.blurs_backdrop(&list.ops);
        // The clipping each node is drawn in: the intersection of the clips around it.
        let mut clips: Vec<Geometry> = Vec::new();
        for &op in &list.ops {
            match op {
                PaintOp::Node(nid, _) => {
                    let takes_mouse = self.arena.get_node(nid).is_some_and(|node| {
                        matches!(node.node_type, ItemTypeEnum::MouseArea | ItemTypeEnum::TextEdit)
                    });
                    if takes_mouse && self.is_node_enabled(nid) {
                        list.hits.push(Hit { node: nid, clip: clips.last().copied() });
                    }
                }
                PaintOp::Clip(nid) | PaintOp::RoundedClip(nid) => {
                    let g = self.arena.get_node(nid).map(|node| node.geometry).unwrap_or_default();
                    clips.push(clips.last().map_or(g, |outer| outer.intersection(&g)));
                }
                PaintOp::EndClip | PaintOp::EndRoundedClip(_) => {
                    clips.pop();
                }
                PaintOp::Layer(..) | PaintOp::EndLayer(..) => {}
            }
        }
        list.seen = Some(self.changes);
        self.paint = list;
    }

    /// Whether one of `ops` draws a Rectangle with a `backdrop_blur`.
    pub(crate) fn blurs_backdrop(&self, ops: &[PaintOp]) -> bool {
        ops.iter().any(|op| matches!(*op, PaintOp::Node(nid, opacity) if self.backdrop_blur_of(nid, opacity).is_some()))
    }

    /// The `backdrop_blur` of a node drawn with `opacity`, `None` when it blurs nothing.
    pub(crate) fn backdrop_blur_of(&self, nid: NodeId, opacity: f32) -> Option<f32> {
        let n = names();
        if opacity <= 0.0 || self.arena.get_node(nid)?.node_type != ItemTypeEnum::Rectangle {
            return None;
        }
        let blur = self.number_of(nid, n.backdrop_blur, 0.0);
        (blur > 0.0 && !self.bool_of(nid, n.cut, false)).then_some(blur)
    }

    /// The `opacity` of the node itself, 0 to 1.
    pub(crate) fn opacity_of(&self, nid: NodeId) -> f32 {
        self.number_of(nid, names().opacity, 1.0).clamp(0.0, 1.0)
    }

    /// Append the drawing of the children of `parent` and their subtrees to `ops`: in the
    /// first pass (`overlay` false) those with z 0 or less; in the second one the overlays
    /// (z > 0), found through the nodes that have one below them. `opacity`: that of
    /// `parent`, with its ancestors.
    pub(crate) fn paint_ops(&self, parent: NodeId, opacity: f32, overlay: bool, ops: &mut Vec<PaintOp>) {
        let n = names();
        let Some(node) = self.arena.get_node(parent) else {
            return;
        };
        for &nid in &node.children {
            let Some(child) = self.arena.get_node(nid) else {
                continue;
            };
            if !self.bool_of(nid, n.visible, true) {
                continue;
            }
            let opacity = opacity * self.opacity_of(nid);
            let z = child.z_index_cache;
            if overlay && z <= 0.0 {
                if child.has_overlay_descendant {
                    self.paint_ops(nid, opacity, true, ops);
                }
                continue;
            }
            if !overlay && z > 0.0 {
                continue;
            }
            let layer = self.bool_of(nid, n.layer, false);
            if layer {
                ops.push(PaintOp::Layer(nid, opacity));
            }
            ops.push(PaintOp::Node(nid, opacity));
            let clip = self.bool_of(nid, n.clip, false);
            if clip && self.number_of(nid, n.radius, 0.0) > 0.0 {
                // Drawn into a texture: the overlays below are not drawn here.
                ops.push(PaintOp::RoundedClip(nid));
                self.paint_ops(nid, opacity, false, ops);
                ops.push(PaintOp::EndRoundedClip(nid));
            } else {
                if clip {
                    ops.push(PaintOp::Clip(nid));
                }
                self.paint_ops(nid, opacity, false, ops);
                if overlay {
                    self.paint_ops(nid, opacity, true, ops);
                }
                if clip {
                    ops.push(PaintOp::EndClip);
                }
            }
            if layer {
                ops.push(PaintOp::EndLayer(nid, opacity));
            }
        }
    }

    /// The enabled MouseAreas and TextEdits under the point (`x`, `y`) of the window, the
    /// one drawn on top first: in a box clipped by an ancestor, only the part shown counts.
    pub fn nodes_at(&mut self, x: f32, y: f32) -> Vec<NodeId> {
        self.refresh_paint_list();
        let arena = &self.arena;
        self.paint
            .hits
            .iter()
            .rev()
            .filter(|hit| {
                hit.clip.is_none_or(|clip| clip.contains(x, y))
                    && arena.get_node(hit.node).is_some_and(|node| node.geometry.contains(x, y))
            })
            .map(|hit| hit.node)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AbstractValue;

    /// Nodes from (id, type, parent, z_index, clip, geometry) rows; the first one is the root.
    type Row<'a> = (&'a str, ItemTypeEnum, Option<&'a str>, f32, bool, [f32; 4]);

    fn tree(rows: &[Row]) -> RmlEngine {
        let mut engine = RmlEngine::new();
        for &(id, kind, parent, z, clip, [x, y, w, h]) in rows {
            let nid = engine.create_node(id.to_string(), kind).unwrap();
            if let Some(parent) = parent {
                let pid = engine.get_node_id(parent).unwrap();
                engine.add_child(pid, nid);
            }
            engine.create_property(nid, "z_index", z.into());
            engine.create_property(nid, "clip", AbstractValue::Bool(clip));
            for (name, v) in [("computed_x", x), ("computed_y", y), ("computed_width", w), ("computed_height", h)] {
                engine.set_property_of_node(id, name, v.into());
            }
        }
        engine
    }

    #[test]
    fn the_paint_list_draws_each_node_once_overlays_last() {
        use ItemTypeEnum::{MouseArea, Node, Rectangle};
        let all = [0.0, 0.0, 100.0, 100.0];
        let mut engine = tree(&[
            ("root", Node, None, 0.0, false, all),
            ("below", Rectangle, Some("root"), -1.0, false, all),
            ("overlay", Rectangle, Some("root"), 1.0, false, all),
            ("in_overlay", MouseArea, Some("overlay"), 0.0, false, all),
            ("clipper", Rectangle, Some("root"), 0.0, true, [0.0, 0.0, 50.0, 50.0]),
            ("clipped", MouseArea, Some("clipper"), 0.0, false, all),
            ("escaping", Rectangle, Some("clipper"), 2.0, false, all),
            ("last", MouseArea, Some("root"), 0.0, false, all),
        ]);
        let node = |name: &str| PaintOp::Node(engine.get_node_id(name).unwrap(), 1.0);
        let expected = [
            // A node below 0 is drawn in the first pass only (it was drawn in both).
            node("below"),
            node("clipper"),
            PaintOp::Clip(engine.get_node_id("clipper").unwrap()),
            node("clipped"),
            PaintOp::EndClip,
            node("last"),
            // The overlays, in tree order, out of the clip of their ancestors.
            node("overlay"),
            node("in_overlay"),
            node("escaping"),
        ];
        engine.refresh_paint_list();
        assert_eq!(engine.paint.ops, expected);
        assert_eq!(engine.paint.overlays_start, 6);

        let names = |engine: &mut RmlEngine, x, y| -> Vec<String> {
            let nodes = engine.nodes_at(x, y);
            nodes.iter().map(|&n| engine.get_node(n).unwrap().id.clone()).collect()
        };
        assert_eq!(names(&mut engine, 25.0, 25.0), ["in_overlay", "last", "clipped"]);
        assert_eq!(names(&mut engine, 75.0, 75.0), ["in_overlay", "last"]);
    }

    #[test]
    fn a_layer_holds_its_node_and_its_subtree() {
        use ItemTypeEnum::{Node, Rectangle};
        let all = [0.0, 0.0, 100.0, 100.0];
        let mut engine = tree(&[
            ("root", Node, None, 0.0, false, all),
            ("shape", Node, Some("root"), 0.0, false, all),
            ("white", Rectangle, Some("shape"), 0.0, false, all),
            ("hole", Rectangle, Some("shape"), 0.0, false, all),
            ("after", Rectangle, Some("root"), 0.0, false, all),
        ]);
        let shape = engine.get_node_id("shape").unwrap();
        engine.create_property(shape, "opacity", AbstractValue::Number(0.5));
        engine.create_property(shape, "layer", AbstractValue::Bool(true));
        let node = |name: &str, opacity| PaintOp::Node(engine.get_node_id(name).unwrap(), opacity);
        let expected = [
            PaintOp::Layer(shape, 0.5),
            node("shape", 0.5),
            node("white", 0.5),
            node("hole", 0.5),
            PaintOp::EndLayer(shape, 0.5),
            node("after", 1.0),
        ];
        engine.refresh_paint_list();
        assert_eq!(engine.paint.ops, expected);
        // Not a clip: what it holds takes the mouse everywhere.
        engine.set_property_of_node("shape", "layer", AbstractValue::Bool(false));
        engine.refresh_paint_list();
        assert!(!engine.paint.ops.contains(&PaintOp::Layer(shape, 0.5)));
    }

    #[test]
    fn a_backdrop_is_blurred_only_by_a_rectangle_that_is_drawn() {
        use ItemTypeEnum::{Node, Rectangle};
        let all = [0.0, 0.0, 100.0, 100.0];
        let mut engine = tree(&[
            ("root", Node, None, 0.0, false, all),
            ("glass", Rectangle, Some("root"), 1.0, false, all),
        ]);
        let glass = engine.get_node_id("glass").unwrap();
        let mut blurs = |name: &str, value: AbstractValue| {
            engine.create_property(glass, name, value.clone());
            engine.set_property_of_node("glass", name, value);
            engine.refresh_paint_list();
            engine.paint.blurs_backdrop
        };
        assert!(!blurs("color", AbstractValue::Color(macroquad::prelude::WHITE)));
        assert!(blurs("backdrop_blur", 20.0.into()));
        assert!(!blurs("opacity", 0.0.into()));
        assert!(blurs("opacity", 0.5.into()));
        assert!(!blurs("visible", AbstractValue::Bool(false)));
        assert!(blurs("visible", AbstractValue::Bool(true)));
        assert!(!blurs("backdrop_blur", 0.0.into()));
    }

    #[test]
    fn the_opacity_of_a_node_applies_to_what_it_contains() {
        use ItemTypeEnum::{MouseArea, Node, Rectangle};
        let all = [0.0, 0.0, 100.0, 100.0];
        let mut engine = tree(&[
            ("root", Node, None, 0.0, false, all),
            ("card", Rectangle, Some("root"), 0.0, false, all),
            ("label", Rectangle, Some("card"), 0.0, false, all),
            ("overlay", Rectangle, Some("label"), 1.0, false, all),
            ("gone", MouseArea, Some("root"), 0.0, false, all),
            ("over", Rectangle, Some("root"), 0.0, false, all),
        ]);
        for (id, opacity) in [("card", 0.5), ("label", 0.5), ("gone", 0.0), ("over", 3.0)] {
            let nid = engine.get_node_id(id).unwrap();
            engine.create_property(nid, "opacity", AbstractValue::Number(opacity));
        }
        let drawn = |engine: &mut RmlEngine| -> Vec<(String, f32)> {
            engine.refresh_paint_list();
            let name = |nid| engine.get_node(nid).unwrap().id.clone();
            engine.paint.ops.iter().filter_map(|op| match op {
                PaintOp::Node(nid, opacity) => Some((name(*nid), *opacity)),
                _ => None,
            }).collect()
        };
        let expected = [("card", 0.5), ("label", 0.25), ("gone", 0.0), ("over", 1.0), ("overlay", 0.25)];
        assert_eq!(drawn(&mut engine), expected.map(|(id, o)| (id.to_string(), o)));
        // Seen through, but still there for the mouse.
        assert_eq!(engine.nodes_at(50.0, 50.0), [engine.get_node_id("gone").unwrap()]);

        engine.set_property_of_node("card", "opacity", AbstractValue::Number(1.0));
        assert_eq!(drawn(&mut engine)[..2], [("card".to_string(), 1.0), ("label".to_string(), 0.5)]);
    }
}
