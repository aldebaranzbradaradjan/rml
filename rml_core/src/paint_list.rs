//! The paint list: the nodes in the order they are drawn, with the clipping they are drawn
//! in. Drawing ([`crate::draw`]) follows it; read backwards, it gives the nodes under the
//! mouse from the one drawn on top, which gets the mouse events first.
//!
//! Two passes: the nodes with `z_index` 0 or less, then those above 0 (overlays) with their
//! subtrees, in tree order. A node is drawn before its children, the children in their
//! order. An overlay escapes the clipping of its ancestors.
//!
//! The list is kept until something changes in the engine (the same counter as the layout).

use crate::arena::NodeId;
use crate::layout::Geometry;
use crate::names::names;
use crate::{ItemTypeEnum, RmlEngine};

/// A step of drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PaintOp {
    /// Draw the node itself, not its children.
    Node(NodeId),
    /// Clip what is drawn until the matching [`PaintOp::EndClip`] to the node's box.
    Clip(NodeId),
    EndClip,
    /// Draw what comes until the matching [`PaintOp::EndRoundedClip`] into a texture, then
    /// draw the texture in the node's box, with its rounded corners.
    RoundedClip(NodeId),
    EndRoundedClip(NodeId),
}

/// A node that takes the mouse events (a MouseArea or a TextInput), as drawn.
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
            self.paint_ops(root, false, &mut list.ops);
            list.overlays_start = list.ops.len();
            self.paint_ops(root, true, &mut list.ops);
        } else {
            list.overlays_start = 0;
        }
        // The clipping each node is drawn in: the intersection of the clips around it.
        let mut clips: Vec<Geometry> = Vec::new();
        for &op in &list.ops {
            match op {
                PaintOp::Node(nid) => {
                    let takes_mouse = self.arena.get_node(nid).is_some_and(|node| {
                        matches!(node.node_type, ItemTypeEnum::MouseArea | ItemTypeEnum::TextInput)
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
            }
        }
        list.seen = Some(self.changes);
        self.paint = list;
    }

    /// Append the drawing of the children of `parent` and their subtrees to `ops`: in the
    /// first pass (`overlay` false) those with z 0 or less; in the second one the overlays
    /// (z > 0), found through the nodes that have one below them.
    pub(crate) fn paint_ops(&self, parent: NodeId, overlay: bool, ops: &mut Vec<PaintOp>) {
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
            let z = child.z_index_cache;
            if overlay && z <= 0.0 {
                if child.has_overlay_descendant {
                    self.paint_ops(nid, true, ops);
                }
                continue;
            }
            if !overlay && z > 0.0 {
                continue;
            }
            ops.push(PaintOp::Node(nid));
            let clip = self.bool_of(nid, n.clip, false);
            if clip && self.number_of(nid, n.radius, 0.0) > 0.0 {
                // Drawn into a texture: the overlays below are not drawn here.
                ops.push(PaintOp::RoundedClip(nid));
                self.paint_ops(nid, false, ops);
                ops.push(PaintOp::EndRoundedClip(nid));
            } else {
                if clip {
                    ops.push(PaintOp::Clip(nid));
                }
                self.paint_ops(nid, false, ops);
                if overlay {
                    self.paint_ops(nid, true, ops);
                }
                if clip {
                    ops.push(PaintOp::EndClip);
                }
            }
        }
    }

    /// The enabled MouseAreas and TextInputs under the point (`x`, `y`) of the window, the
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
        let node = |name: &str| PaintOp::Node(engine.get_node_id(name).unwrap());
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
}
