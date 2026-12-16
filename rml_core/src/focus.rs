//! The keyboard focus, and its move with Tab (Shift+Tab backwards).
//!
//! Tab goes through the nodes with `tab_stop: true` and the TextInputs, in the order of the
//! tree. `tab_stop: false` takes a node out with what it contains. A focused node that is no
//! stop, or has `keeps_tab: true`, gets the Tab key itself (a sheet: its next cell). While a node with `tab_scope: true` is shown (a
//! dialog), Tab stays in it.

use crate::names::names;
use crate::{AbstractValue, ItemTypeEnum, KeyMods, NodeId, RmlEngine};

impl RmlEngine {
    /// Give the keyboard focus to the node with string id `node_id_str` ("": to none). Its
    /// property `focused`, if it has one, is true; the node that had the focus loses it.
    pub fn set_focused_node(&mut self, node_id_str: &str) {
        let node_id = self.get_node_id(node_id_str);
        self.focus_node(node_id);
    }

    pub(crate) fn focus_node(&mut self, node: Option<NodeId>) {
        self.unfocus_text_inputs(|input| Some(input) != node);
        let focused = names().focused;
        if let Some(before) = self.event_manager.get_focused_node().filter(|&before| Some(before) != node) {
            self.set_prop_interned(before, focused, AbstractValue::Bool(false));
        }
        self.event_manager.set_focused_node(node);
        if let Some(node) = node {
            self.set_prop_interned(node, focused, AbstractValue::Bool(true));
        }
    }

    /// Move the focus to the next stop (the previous one if `backwards`), from the first (the
    /// last) when nothing has it. A TextInput gets it with its text selected.
    pub fn focus_next(&mut self, backwards: bool) {
        let stops = self.tab_stops();
        let current = self.event_manager.get_focused_node().and_then(|node| stops.iter().position(|&stop| stop == node));
        let next = match (current, backwards) {
            (Some(i), false) => i + 1,
            (Some(i), true) => i + stops.len() - 1,
            (None, false) => 0,
            (None, true) => stops.len().saturating_sub(1),
        };
        let Some(&node) = stops.get(next % stops.len().max(1)) else {
            return;
        };
        self.focus_node(Some(node));
        if self.get_node(node).is_some_and(|n| n.node_type == ItemTypeEnum::TextInput) {
            let length = self.get_string_prop_nid(node, "text", String::new()).chars().count() as f32;
            self.set_prop_nid(node, "selection_anchor", AbstractValue::Number(0.0));
            self.set_prop_nid(node, "cursor_pos", AbstractValue::Number(length));
            self.set_prop_nid(node, "has_selection", AbstractValue::Bool(length > 0.0));
        }
    }

    /// Before a key goes to the focused node. A button hidden since, or behind a dialog, must
    /// not be pressed: it loses the focus. (A TextInput keeps it, as the app gave it.)
    pub(crate) fn check_focus(&mut self) {
        let Some(focused) = self.event_manager.get_focused_node() else {
            return;
        };
        let is_button = self.is_tab_stop(focused) && self.get_node(focused).is_some_and(|n| n.node_type != ItemTypeEnum::TextInput);
        if is_button && !self.tab_stops().contains(&focused) {
            self.focus_node(None);
        }
    }

    /// Tab pressed: whether it moved the focus. Otherwise the key is the focused node's.
    pub(crate) fn tab_pressed(&mut self, mods: KeyMods) -> bool {
        if mods.ctrl || mods.alt || mods.logo {
            return false;
        }
        let is_its_own = |node| !self.is_tab_stop(node) || self.bool_of(node, names().keeps_tab, false);
        if self.event_manager.get_focused_node().is_some_and(is_its_own) {
            return false;
        }
        self.focus_next(mods.shift);
        true
    }

    fn is_tab_stop(&self, node: NodeId) -> bool {
        let is_input = self.get_node(node).is_some_and(|n| n.node_type == ItemTypeEnum::TextInput);
        let mut ancestors = std::iter::successors(Some(node), |&n| self.get_node(n).and_then(|n| n.parent));
        self.bool_of(node, names().tab_stop, is_input) && ancestors.all(|n| self.bool_of(n, names().tab_stop, true))
    }

    /// The stops Tab can go to, in order: shown, enabled, in the dialog on top if there is one.
    fn tab_stops(&self) -> Vec<NodeId> {
        let Some(root) = self.get_root_node_id() else {
            return Vec::new();
        };
        let mut scope = None;
        self.visit_shown(root, &mut |node| {
            if self.bool_of(node, names().tab_scope, false) {
                scope = Some(node);
            }
        });
        let mut stops = Vec::new();
        self.visit_shown(scope.unwrap_or(root), &mut |node| {
            if self.is_tab_stop(node) && self.is_node_enabled(node) && !self.is_clipped_out(node) {
                stops.push(node);
            }
        });
        stops
    }

    fn visit_shown(&self, node: NodeId, visit: &mut dyn FnMut(NodeId)) {
        if !self.bool_of(node, names().visible, true) {
            return;
        }
        visit(node);
        if let Some(n) = self.get_node(node) {
            n.children.iter().for_each(|&child| self.visit_shown(child, visit));
        }
    }

    /// Whether an ancestor with `clip` hides the whole node (a row of a list above or below
    /// what it shows).
    fn is_clipped_out(&self, node: NodeId) -> bool {
        let n = names();
        let rect = |node| [n.computed_x, n.computed_y, n.computed_width, n.computed_height].map(|name| self.number_of(node, name, 0.0));
        let [x, y, w, h] = rect(node);
        std::iter::successors(self.get_node(node).and_then(|n| n.parent), |&p| self.get_node(p).and_then(|n| n.parent))
            .filter(|&ancestor| self.bool_of(ancestor, n.clip, false))
            .any(|ancestor| {
                let [cx, cy, cw, ch] = rect(ancestor);
                // A node without a size (an input that only takes the keys) is where it is.
                let (right, bottom) = (x + w.max(1.0), y + h.max(1.0));
                cw > 0.0 && ch > 0.0 && (x >= cx + cw || right <= cx || y >= cy + ch || bottom <= cy)
            })
    }
}
