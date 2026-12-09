
use std::collections::{HashMap};

use indexmap::IndexSet;
use slotmap::SlotMap;

use crate::layout::{Anchor, Geometry, Positioned, TextCache, NEEDS_SUBTREE};
use crate::PropertyId;
pub use crate::names::PropertyMap;

slotmap::new_key_type! {
    /// Id of a node in the arena. It stays valid until the node is removed and is never
    /// reused afterwards: a stale id resolves to nothing (`get_node` returns `None`).
    pub struct NodeId;
}

#[derive(Debug)]
pub struct ArenaTree {
    nodes: SlotMap<NodeId, ArenaNode>,
    pub id_to_node_id: HashMap<ArenaNodeId, NodeId, foldhash::fast::RandomState>,
    root: Option<NodeId>,
    next_seq: u64,
}

/// The built-in node types (shared with the `rml!` macro).
pub use rml_types::ItemTypeEnum;

pub type ArenaNodeId = String;
/// Kept for compatibility: names are passed as `&str` and interned (see `PropertyMap`).
pub type PropertyName = String;

#[derive(Debug)]
pub struct ArenaNode {
    pub id: ArenaNodeId,
    pub node_type: ItemTypeEnum,
    pub properties: PropertyMap,
    pub parent: Option<NodeId>,
    pub children: IndexSet<NodeId>,
    pub z_index_cache: f32,
    pub has_overlay_descendant: bool,
    /// Creation order. (Which node is above which is the drawing order: see
    /// [`crate::RmlEngine::nodes_at`].)
    pub seq: u64,
    /// The absolute geometry computed by the last layout, in window coordinates (also in
    /// the `computed_*` properties, for the bindings).
    pub geometry: Geometry,
    /// The box where the node is drawn: placed like `geometry`, but in its parent's box as
    /// drawn, which is on whole device pixels (see [`crate::layout`]).
    pub(crate) draw_box: Geometry,
    /// The position of `geometry` in its parent's box: the size of a Row, Column or
    /// Repeater comes from those of its children, whatever its own position.
    pub(crate) local: (f32, f32),
    /// The `anchors` property, parsed when it is set.
    pub(crate) anchors: Box<[Anchor]>,
    /// The place given by a Row or Column parent, instead of the node's own anchors.
    pub(crate) positioned: Option<Positioned>,
    /// A Text's lines and sizes, kept until its text, font or width change.
    pub(crate) text: Option<Box<TextCache>>,
    /// What the next layout has to do here (see [`crate::layout`]): a new node lays out
    /// its whole subtree.
    pub(crate) layout_flags: u8,
}

impl ArenaNode {
    pub fn new(id: ArenaNodeId) -> Self {
        Self {
            id,
            node_type: ItemTypeEnum::Node,
            properties: PropertyMap::new(),
            parent: None,
            children: IndexSet::new(),
            z_index_cache: 0.0,
            has_overlay_descendant: false,
            seq: 0,
            geometry: Geometry::default(),
            draw_box: Geometry::default(),
            local: (0.0, 0.0),
            anchors: Box::default(),
            positioned: None,
            text: None,
            layout_flags: NEEDS_SUBTREE,
        }
    }

    /// Register property `id` under `name` in the node's property map. If a property with
    /// the same name already exists, it is replaced: its id is returned.
    pub fn add_property(&mut self, name: &str, id: PropertyId) -> Option<PropertyId> {
        self.properties.insert(name, id)
    }

    pub fn get_property(&self, name: &str) -> Option<PropertyId> {
        self.properties.get(name)
    }
}

impl Default for ArenaTree {
    fn default() -> Self {
        Self::new()
    }
}

impl ArenaTree {
    /// Create a new, empty tree
    pub fn new() -> Self {
        Self {
            nodes: SlotMap::with_key(),
            id_to_node_id: HashMap::default(),
            root: None,
            next_seq: 0,
        }
    }

    /// Add a node to the tree and return its `NodeId` (`None` if the string id is taken).
    /// The first node added is the root.
    pub fn add_node(&mut self, node_type: ItemTypeEnum, id: ArenaNodeId, properties: PropertyMap) -> Option<NodeId> {
        if self.id_to_node_id.contains_key(&id) {
            return None;
        }
        let seq = self.next_seq;
        self.next_seq += 1;
        let node_id = self.nodes.insert(ArenaNode {
            id: id.clone(),
            node_type,
            properties,
            parent: None,
            children: IndexSet::new(),
            z_index_cache: 0.0,
            has_overlay_descendant: false,
            seq,
            geometry: Geometry::default(),
            draw_box: Geometry::default(),
            local: (0.0, 0.0),
            anchors: Box::default(),
            positioned: None,
            text: None,
            layout_flags: NEEDS_SUBTREE,
        });
        self.id_to_node_id.insert(id, node_id);
        self.root.get_or_insert(node_id);
        Some(node_id)
    }

    /// Whether `node_id` refers to a node that is still in the tree.
    pub fn contains(&self, node_id: NodeId) -> bool {
        self.nodes.contains_key(node_id)
    }

    /// Number of nodes in the tree.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// All the nodes with their ids, in no particular order.
    pub fn iter(&self) -> impl Iterator<Item = (NodeId, &ArenaNode)> {
        self.nodes.iter()
    }

    /// All the nodes, in no particular order.
    pub fn nodes(&self) -> impl Iterator<Item = &ArenaNode> {
        self.nodes.values()
    }

    /// Add a child to a parent node
    pub fn add_child(&mut self, parent_id: NodeId, child_id: NodeId) {
        if let Some(parent) = self.nodes.get_mut(parent_id) {
            parent.children.insert(child_id);
        }
        let child_has_overlay = match self.nodes.get_mut(child_id) {
            Some(child) => {
                child.parent = Some(parent_id);
                child.z_index_cache > 0.0 || child.has_overlay_descendant
            }
            None => false,
        };
        // Properties (z_index included) are created before the node is attached to its
        // parent, so the overlay flag must also be propagated when the link is made.
        if child_has_overlay {
            self.mark_overlay_ancestors(child_id);
        }
    }

    /// Flag every ancestor of `node_id` as having an overlay (z_index > 0) descendant.
    /// Invariant: a flagged node has all its ancestors flagged, so the walk can stop
    /// at the first ancestor that is already flagged.
    pub fn mark_overlay_ancestors(&mut self, node_id: NodeId) {
        let mut current = self.nodes.get(node_id).and_then(|n| n.parent);
        while let Some(pid) = current {
            match self.nodes.get_mut(pid) {
                Some(p) if !p.has_overlay_descendant => {
                    p.has_overlay_descendant = true;
                    current = p.parent;
                }
                _ => break,
            }
        }
    }

    pub fn get_root_node_id(&self) -> Option<NodeId> {
        self.root.filter(|&root| self.nodes.contains_key(root))
    }

    /// Get a node by id
    pub fn get_node_by_id(&self, id: &str) -> Option<&ArenaNode> {
        self.id_to_node_id.get(id).and_then(|&node_id| self.nodes.get(node_id))
    }

    pub fn get_node_mut_by_id(&mut self, id: &str) -> Option<&mut ArenaNode> {
        self.id_to_node_id.get(id).and_then(|&node_id| self.nodes.get_mut(node_id))
    }

    /// Get a node by NodeId
    pub fn get_node(&self, node_id: NodeId) -> Option<&ArenaNode> {
        self.nodes.get(node_id)
    }

    pub fn get_node_mut(&mut self, node_id: NodeId) -> Option<&mut ArenaNode> {
        self.nodes.get_mut(node_id)
    }

    /// Get all children ids of a node
    pub fn get_childrens_ids(&self, node_id: NodeId) -> Vec<NodeId> {
        self.nodes
            .get(node_id)
            .map(|node| node.children.iter().copied().collect())
            .unwrap_or_default()
    }

    /// Get all children str ids of a node
    pub fn get_childrens_ids_str(&self, node_id: NodeId) -> Vec<ArenaNodeId> {
        self.nodes
            .get(node_id)
            .map(|node| {
                node.children
                    .iter()
                    .filter_map(|&child_id| self.get_node(child_id).map(|n| n.id.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Get all children of a node
    pub fn get_children(&self, node_id: NodeId) -> Vec<&ArenaNode> {
        self.nodes
            .get(node_id)
            .map(|node| {
                node.children
                    .iter()
                    .filter_map(|&child_id| self.get_node(child_id))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn get_children_by_id(&self, node_id_str: &str) -> Option<Vec<&ArenaNode>> {
        self.id_to_node_id.get(node_id_str).map(|node_id| self.get_children(*node_id))
    }
    
    /// Remove a node and its whole subtree. The ids of the removed nodes are never reused,
    /// and the other nodes keep theirs.
    pub fn remove_node(&mut self, node_id: NodeId) {
        let Some(parent) = self.nodes.get(node_id).map(|node| node.parent) else {
            return;
        };
        if let Some(parent) = parent.and_then(|pid| self.nodes.get_mut(pid)) {
            parent.children.shift_remove(&node_id);
        }
        let mut stack = vec![node_id];
        while let Some(nid) = stack.pop() {
            if let Some(node) = self.nodes.remove(nid) {
                if self.id_to_node_id.get(&node.id) == Some(&nid) {
                    self.id_to_node_id.remove(&node.id);
                }
                stack.extend(node.children.iter().copied());
            }
        }
    }
}
