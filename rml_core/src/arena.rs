
use std::collections::{HashMap};
use proc_macro2::TokenStream;
use quote::{quote, ToTokens};

use indexmap::IndexSet;

use crate::{Property, PropertyId, AbstractValue};

pub type NodeId = usize;

#[derive(Debug)]
pub struct ArenaTree {
    pub nodes: Vec<ArenaNode>,
    pub id_to_node_id: HashMap<ArenaNodeId, NodeId>,
}

#[derive(PartialEq, Clone, Debug)]
pub enum ItemTypeEnum {
    Node,
    Rectangle,
    Text,
    MouseArea,
    Texture,
    Repeater,
    Column,
    Row,
    TextInput,
    Timer,
}

pub type ArenaNodeId = String;
pub type PropertyName = String;
pub type PropertyMap = HashMap<PropertyName, PropertyId>;

#[derive(Debug)]
pub struct ArenaNode {
    pub id: ArenaNodeId,
    pub node_type: ItemTypeEnum,
    pub properties: PropertyMap,
    pub parent: Option<NodeId>,
    pub children: IndexSet<NodeId>,
    pub z_index_cache: f32,
    pub has_overlay_descendant: bool,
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
        }
    }

    /// Insert a new property into the node's property map, with the given `name` and
    /// `initial_value`. If a property with the same name already exists, it will be
    /// overwritten.
    pub fn add_property(&mut self, name: PropertyName, id: PropertyId) {
        self.properties.insert(name, id);
    }

    pub fn get_property(&self, name: &str) -> Option<usize> {
        self.properties.get(name).copied()
    }
}

impl ToTokens for ItemTypeEnum {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let tokenized = match self {
            ItemTypeEnum::Node => quote! { ItemTypeEnum::Node },
            ItemTypeEnum::Rectangle => quote! { ItemTypeEnum::Rectangle },
            ItemTypeEnum::Text => quote! { ItemTypeEnum::Text },
            ItemTypeEnum::MouseArea => quote! { ItemTypeEnum::MouseArea },
            ItemTypeEnum::Texture => quote! { ItemTypeEnum::Texture },
            ItemTypeEnum::Repeater => quote! { ItemTypeEnum::Repeater },
            ItemTypeEnum::Column => quote! { ItemTypeEnum::Column },
            ItemTypeEnum::Row => quote! { ItemTypeEnum::Row },
            ItemTypeEnum::TextInput => quote! { ItemTypeEnum::TextInput },
            ItemTypeEnum::Timer => quote! { ItemTypeEnum::Timer },
        };
        tokenized.to_tokens(tokens);
    }
}

impl ToTokens for Property {

    fn to_tokens(&self, tokens: &mut TokenStream) {
        let tokenized = quote! { Property::new(#self.value.clone()) };
        tokenized.to_tokens(tokens);
    }
}

// impl ToTokens for Color {
//     fn to_tokens(&self, tokens: &mut TokenStream) {
//         let tokenized = quote! { Color::new(#self.r, #self.g, #self.b, #self.a) };
//         tokenized.to_tokens(tokens);
//     }
// }

// Used in macro crate to parse a value
impl ToTokens for AbstractValue {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let tokenized = match self {
            AbstractValue::Bool(b) => quote! { AbstractValue::Bool(#b) },
            AbstractValue::String(s) => quote! { AbstractValue::String(#s.to_string()) },
            AbstractValue::Number(n) => quote! { AbstractValue::Number(#n) },
            AbstractValue::Color(c) => {
                let (r, g, b, a) = (c.r, c.g, c.b, c.a);
                quote! { Color::new(#r, #g, #b, #a) }
            },
            AbstractValue::Array(arr) => {
                let items = arr.iter().map(|item| quote! { #item });
                quote! { AbstractValue::Array(vec![#(#items),*]) }
            }
            AbstractValue::Null => quote! { AbstractValue::Null },
        };
        tokenized.to_tokens(tokens);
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
            nodes: Vec::new(),
            id_to_node_id: HashMap::new(),
        }
    }

    /// Add a node to the tree and return its `NodeId`
    pub fn add_node(&mut self, node_type: ItemTypeEnum, id: ArenaNodeId, properties: PropertyMap) -> Option<NodeId> {
        if self.id_to_node_id.contains_key(&id) {
            return None;
        }
        let node_id = self.nodes.len();
        self.nodes.push(ArenaNode {
            id: id.clone(),
            node_type,
            properties,
            parent: None,
            children: IndexSet::new(),
            z_index_cache: 0.0,
            has_overlay_descendant: false,
        });
        self.id_to_node_id.insert(id, node_id);
        Some(node_id)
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
        if self.nodes.is_empty() { return None }
        Some(0)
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
    
    /// Remove a node by NodeId
    pub fn remove_node(&mut self, node_id: NodeId) {
        let mut parent_node: Option<NodeId> = None;
        let mut children: IndexSet<usize> = IndexSet::new();
        let mut id = String::new();

        if let Some(node) = self.nodes.get(node_id) {
            id = node.id.clone();
            parent_node = node.parent;
            children = node.children.clone();
        }

        // remove node from children of parent
        if let Some(parent_id) = parent_node {
            if let Some(parent) = self.nodes.get_mut(parent_id) {
                parent.children.shift_remove(&node_id);
            }
        }
        // Collect children by string ID so that NodeId shifts during recursion don't cause
        // wrong nodes to be removed. Each child is looked up fresh before recursing.
        let children_str_ids: Vec<String> = children
            .iter()
            .filter_map(|&child_id| self.nodes.get(child_id).map(|n| n.id.clone()))
            .collect();
        for child_str_id in children_str_ids {
            if let Some(&current_child_id) = self.id_to_node_id.get(&child_str_id) {
                self.remove_node(current_child_id);
            }
        }
        // After recursive removals the node may have shifted; look it up again by string id
        if let Some(&current_node_id) = self.id_to_node_id.get(&id) {
            self.id_to_node_id.remove(&id);
            self.nodes.remove(current_node_id);
            // Update all NodeId references in id_to_node_id that shifted after the removal
            for v in self.id_to_node_id.values_mut() {
                if *v > current_node_id {
                    *v -= 1;
                }
            }
            // Update parent/children references that may have shifted
            for node in &mut self.nodes {
                if let Some(ref mut p) = node.parent {
                    if *p > current_node_id {
                        *p -= 1;
                    }
                }
                node.children = node.children.iter().map(|&c| {
                    if c > current_node_id { c - 1 } else { c }
                }).collect();
            }
        }
    }
}
