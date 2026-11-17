pub mod arena;
pub mod draw;
pub mod events;
pub mod model;
pub mod properties;

use arena::ArenaNodeId;
pub use arena::{ArenaNode, ArenaTree, ItemTypeEnum, NodeId, PropertyMap, PropertyName};
pub use events::{EventManager, EventType, SystemEvent};
pub use model::RmlModelItem;
use model::{AttachedModel, ModelView};
pub use properties::{AbstractValue, Property};

use macroquad::color::Color;
use std::{collections::HashMap, sync::Arc};

pub type CallbackId = usize;
pub type PropertyId = usize;
pub type BindingId = usize;
//pub type Closure = Box<dyn Fn(&mut RmlEngine) + Send + Sync>;
type Callback = Arc<dyn Fn(&mut RmlEngine) + Send + Sync>;

// #[macro_export]
// macro_rules! get_number {
//     ($engine:expr, $node:ident, $prop:ident) => {{
//         $engine.get_number_property_of_node(stringify!($node), stringify!($prop), 0.0)
//     }};
// }

// #[macro_export]
// macro_rules! set_number {
//     ($engine:expr, $node:ident, $prop:ident, $value:expr) => {{
//         $engine.set_property_of_node(stringify!($node), stringify!($prop), AbstractValue::Number($value))
//     }};
// }

// #[macro_export]
// macro_rules! get_string {
//     ($engine:expr, $node:ident, $prop:ident) => {{
//         $engine.get_string_property_of_node(stringify!($node), stringify!($prop), "".to_string())
//     }};
// }

// #[macro_export]
// macro_rules! set_string {
//     ($engine:expr, $node:ident, $prop:ident, $value:expr) => {{
//         $engine.set_property_of_node(stringify!($node), stringify!($prop), AbstractValue::String($value))
//     }};
// }

// #[macro_export]
// macro_rules! get_bool {
//     ($engine:expr, $node:ident, $prop:ident) => {{
//         $engine.get_bool_property_of_node(stringify!($node), stringify!($prop), false)
//     }};
// }

// #[macro_export]
// macro_rules! set_bool {
//     ($engine:expr, $node:ident, $prop:ident, $value:expr) => {{
//         $engine.set_property_of_node(stringify!($node), stringify!($prop), AbstractValue::Bool($value))
//     }};
// }

// #[macro_export]
// macro_rules! get_color {
//     ($engine:expr, $node:ident, $prop:ident) => {{
//         $engine.get_color_property_of_node(stringify!($node), stringify!($prop), Color::from_rgba(0, 0, 0, 0))
//     }};
// }

// #[macro_export]
// macro_rules! set_color {
//     ($engine:expr, $node:ident, $prop:ident, $value:expr) => {{
//         $engine.set_property_of_node(stringify!($node), stringify!($prop), AbstractValue::Color($value))
//     }};
// }

// #[macro_export]
// macro_rules! get_computed_x {
//     ($engine:expr, $node:ident) => {{
//         $engine.get_number_property_of_node(stringify!($node), "computed_x", 0.0)
//     }};
// }

// #[macro_export]
// macro_rules! get_computed_y {
//     ($engine:expr, $node:ident) => {{
//         $engine.get_number_property_of_node(stringify!($node), "computed_y", 0.0)
//     }};
// }

// #[macro_export]
// macro_rules! get_computed_width {
//     ($engine:expr, $node:ident) => {{
//         $engine.get_number_property_of_node(stringify!($node), "computed_width", 0.0)
//     }};
// }

// #[macro_export]
// macro_rules! get_computed_height {
//     ($engine:expr, $node:ident) => {{
//         $engine.get_number_property_of_node(stringify!($node), "computed_height", 0.0)
//     }};
// }

#[macro_export]
macro_rules! get_mouse_wheel_delta_x {
    ($engine:expr) => {{
        if let Some(SystemEvent::MouseWheel { delta_x, .. }) = &$engine.current_event {
            *delta_x
        } else {
            0.0
        }
    }};
}

#[macro_export]
macro_rules! get_mouse_wheel_delta_y {
    ($engine:expr) => {{
        if let Some(SystemEvent::MouseWheel { delta_y, .. }) = &$engine.current_event {
            *delta_y
        } else {
            0.0
        }
    }};
}

#[macro_export]
macro_rules! get_mouse_event_pos {
    ($engine:expr) => {{
        match &$engine.current_event {
            Some(SystemEvent::MouseDown { x, y, .. })
            | Some(SystemEvent::MouseUp { x, y, .. })
            | Some(SystemEvent::Click { x, y, .. }) => (*x, *y),
            _ => $engine.get_mouse_position(),
        }
    }};
}

#[macro_export]
macro_rules! get_key_event {
    ($engine:expr) => {{
        match &$engine.current_event {
            Some(SystemEvent::KeyDown { key, .. })
            | Some(SystemEvent::KeyUp { key, .. })
            | Some(SystemEvent::KeyPressed { key, .. }) => Some(*key),
            _ => None,
        }
    }};
}

// #[macro_export]
// macro_rules! emit {
//     ($engine:expr, $node:ident, $signal:ident) => {{
//         // Emit a signal by setting the signal property to trigger callbacks
//         // We use a toggle mechanism to ensure the signal always triggers
//         let current_value = $engine.get_bool_property_of_node(stringify!($node), stringify!($signal), false);
//         $engine.set_property_of_node(stringify!($node), stringify!($signal), AbstractValue::Bool(!current_value))
//     }};
// }

#[macro_export]
macro_rules! get_value {
    ($engine:expr, $node:ident, $prop:ident) => {{
        // Get the raw AbstractValue - let the context determine how to use it
        if let Some(prop_id) = $engine.get_property_id_of_node(stringify!($node), stringify!($prop))
        {
            if let Some(property) = $engine.get_property(prop_id) {
                property.get().clone()
            } else {
                AbstractValue::Null
            }
        } else {
            AbstractValue::Null
        }
    }};
}

pub fn emit(engine: &mut RmlEngine, node: &str, signal: &str) {
    // Emit a signal by setting the signal property to trigger callbacks
    // We use a toggle mechanism to ensure the signal always triggers
    let current_value = engine.get_bool_property_of_node(node, signal, false);
    engine.set_property_of_node(node, signal, AbstractValue::Bool(!current_value));
}

pub fn lighter_color(color: Color, amount: f32) -> Color {
    let mut color = color;
    color.r += amount;
    color.g += amount;
    color.b += amount;
    color
}

pub fn darker_color(color: Color, amount: f32) -> Color {
    let mut color = color;
    color.r -= amount;
    color.g -= amount;
    color.b -= amount;
    color
}

pub fn invert_color(color: Color, amount: f32) -> Color {
    let mut color = color;
    color.r = 1.0 - color.r * amount;
    color.g = 1.0 - color.g * amount;
    color.b = 1.0 - color.b * amount;
    color
}

pub fn decompose_color_string(color_string: &str) -> Color {
    //"rgba(0.4, 0.9, 0.7, 1.0)"
    // remove rgba( and )
    // split by comma
    // parse each part as f32
    let s = color_string
        .trim_start_matches("rgba(")
        .trim_end_matches(")");
    let parts: Vec<&str> = s.split(',').map(|s| s.trim()).collect();
    let r = parts[0].parse::<f32>().unwrap();
    let g = parts[1].parse::<f32>().unwrap();
    let b = parts[2].parse::<f32>().unwrap();
    let a = parts[3].parse::<f32>().unwrap();

    //Color::from_rgba(r as u8, g as u8, b as u8, a as u8)
    Color::new(r, g, b, a)
}

pub struct RmlEngine {
    arena: ArenaTree,
    properties: HashMap<PropertyId, Property>,

    callbacks: HashMap<CallbackId, Callback>,
    bindings: HashMap<PropertyId, Vec<CallbackId>>,
    callbacks_to_eval: Vec<CallbackId>,

    tick_callbacks: Vec<(NodeId, CallbackId)>,
    timer_last_fired: HashMap<NodeId, f64>,

    event_manager: EventManager,
    pub current_event: Option<SystemEvent>,
    pub current_event_consumed: bool,

    fonts: HashMap<String, macroquad::prelude::Font>,
    default_font: Option<String>,
    textures: HashMap<String, macroquad::prelude::Texture2D>,

    models: HashMap<String, AttachedModel>,

    clip_material: Option<macroquad::material::Material>,
    clip_render_targets: HashMap<String, (macroquad::prelude::RenderTarget, u32, u32)>,

    clipboard: String,
    // key_repeat_state: (first_press_time, last_fire_time)
    key_repeat_state: HashMap<u32, (f64, f64)>,
}

impl RmlEngine {
    pub fn new() -> Self {
        Self {
            arena: ArenaTree::new(),
            properties: HashMap::new(),
            callbacks: HashMap::new(),
            bindings: HashMap::new(),
            callbacks_to_eval: Vec::new(),
            tick_callbacks: Vec::new(),
            timer_last_fired: HashMap::new(),
            event_manager: EventManager::new(),
            current_event: None,
            current_event_consumed: false,
            fonts: HashMap::new(),
            default_font: None,
            textures: HashMap::new(),
            models: HashMap::new(),
            clip_material: None,
            clip_render_targets: HashMap::new(),
            clipboard: String::new(),
            key_repeat_state: HashMap::new(),
        }
    }

    // Returns true on first press and then repeatedly after repeat_delay, every repeat_rate seconds.
    fn is_key_active(&mut self, key: macroquad::prelude::KeyCode, now: f64) -> bool {
        use macroquad::prelude::{is_key_pressed, is_key_down};
        const REPEAT_DELAY: f64 = 0.4;
        const REPEAT_RATE:  f64 = 0.04;
        let key_id = key as u32;
        if is_key_pressed(key) {
            self.key_repeat_state.insert(key_id, (now, now));
            return true;
        }
        if is_key_down(key) {
            if let Some((first, last)) = self.key_repeat_state.get_mut(&key_id) {
                if now - *first >= REPEAT_DELAY && now - *last >= REPEAT_RATE {
                    *last = now;
                    return true;
                }
            }
        } else {
            self.key_repeat_state.remove(&key_id);
        }
        false
    }

    pub fn ensure_clip_material(&mut self) {
        if self.clip_material.is_some() {
            return;
        }

        const VERTEX: &str = r#"#version 100
            attribute vec3 position;
            attribute vec2 texcoord;
            attribute vec4 color0;
            attribute vec4 normal;
            varying lowp vec2 uv;
            varying lowp vec4 color;
            uniform mat4 Model;
            uniform mat4 Projection;
            void main() {
                gl_Position = Projection * Model * vec4(position, 1);
                color = color0 / 255.0;
                uv = texcoord;
            }"#;

        const FRAGMENT: &str = r#"#version 100
            varying lowp vec2 uv;
            varying lowp vec4 color;
            uniform sampler2D Texture;
            uniform mediump vec2 u_size;
            uniform mediump float u_radius;

            mediump float rounded_sdf(mediump vec2 p, mediump vec2 b, mediump float r) {
                mediump vec2 d = abs(p) - b + r;
                return length(max(d, 0.0)) + min(max(d.x, d.y), 0.0) - r;
            }

            void main() {
                mediump vec2 p = (uv - 0.5) * u_size;
                mediump float d = rounded_sdf(p, u_size * 0.5, u_radius);
                mediump float alpha = 1.0 - smoothstep(-0.5, 0.5, d);
                gl_FragColor = color * texture2D(Texture, uv) * vec4(1.0, 1.0, 1.0, alpha);
            }"#;

        use macroquad::miniquad::{BlendFactor, BlendState, BlendValue, Equation};
        use macroquad::prelude::{PipelineParams, ShaderSource, UniformDesc, UniformType};
        let mat = macroquad::material::load_material(
            ShaderSource::Glsl {
                vertex: VERTEX,
                fragment: FRAGMENT,
            },
            macroquad::material::MaterialParams {
                pipeline_params: PipelineParams {
                    color_blend: Some(BlendState::new(
                        Equation::Add,
                        BlendFactor::Value(BlendValue::SourceAlpha),
                        BlendFactor::OneMinusValue(BlendValue::SourceAlpha),
                    )),
                    ..Default::default()
                },
                uniforms: vec![
                    UniformDesc::new("u_size", UniformType::Float2),
                    UniformDesc::new("u_radius", UniformType::Float1),
                ],
                ..Default::default()
            },
        )
        .expect("rounded clip material");
        self.clip_material = Some(mat);
    }

    pub fn get_or_create_clip_render_target(
        &mut self,
        node_id: &str,
        w: u32,
        h: u32,
    ) -> macroquad::prelude::RenderTarget {
        let entry = self
            .clip_render_targets
            .entry(node_id.to_string())
            .or_insert_with(|| (macroquad::prelude::render_target(w, h), w, h));
        if entry.1 != w || entry.2 != h {
            *entry = (macroquad::prelude::render_target(w, h), w, h);
        }
        entry.0.clone()
    }

    pub fn register_tick_callback(&mut self, node_id: NodeId, callback_id: CallbackId) {
        self.tick_callbacks.push((node_id, callback_id));
    }

    pub fn is_node_enabled(&self, node_id: NodeId) -> bool {
        let mut current = node_id;
        loop {
            let enabled = self
                .get_property_by_name(current, "enabled")
                .map(|p| p.get().to_bool().unwrap_or(true))
                .unwrap_or(true);
            if !enabled {
                return false;
            }
            match self.get_node(current).and_then(|n| n.parent) {
                Some(parent) => current = parent,
                None => return true,
            }
        }
    }

    pub fn get_arena(&self) -> &ArenaTree {
        &self.arena
    }

    pub fn get_arena_mut(&mut self) -> &mut ArenaTree {
        &mut self.arena
    }

    // arena tree methods
    pub fn add_node(
        &mut self,
        id: String,
        node_type: ItemTypeEnum,
        properties: PropertyMap,
    ) -> Option<NodeId> {
        self.arena.add_node(node_type, id, properties)
    }

    pub fn add_child(&mut self, parent_id: NodeId, child_id: NodeId) {
        self.arena.add_child(parent_id, child_id);
    }

    pub fn get_root_node_id(&self) -> Option<NodeId> {
        self.arena.get_root_node_id()
    }
    pub fn get_root_node(&self) -> Option<&ArenaNode> {
        match self.arena.get_root_node_id() {
            Some(node_id) => self.arena.get_node(node_id),
            None => None,
        }
    }

    pub fn get_root_node_str_id(&self) -> Option<String> {
        self.get_root_node().map(|node| node.id.clone())
    }

    pub fn get_node_by_id(&self, id: &str) -> Option<&ArenaNode> {
        self.arena.get_node_by_id(id)
    }

    pub fn get_node_mut_by_id(&mut self, id: &str) -> Option<&mut ArenaNode> {
        self.arena.get_node_mut_by_id(id)
    }

    pub fn get_node(&self, node_id: NodeId) -> Option<&ArenaNode> {
        self.arena.get_node(node_id)
    }

    pub fn get_node_mut(&mut self, node_id: NodeId) -> Option<&mut ArenaNode> {
        self.arena.get_node_mut(node_id)
    }

    pub fn get_children_count_by_id(&self, node_id_str: &str) -> usize {
        if let Some(node_id) = self.arena.id_to_node_id.get(node_id_str) {
            return self.arena.get_childrens_ids(*node_id).len();
        } else {
            0
        }
    }

    pub fn get_children(&self, node_id: NodeId) -> Vec<&ArenaNode> {
        self.arena.get_children(node_id)
    }

    pub fn get_children_by_id(&self, node_id_str: &str) -> Option<Vec<&ArenaNode>> {
        self.arena.get_children_by_id(node_id_str)
    }

    pub fn get_childrens_ids(&self, node_id_str: &str) -> Vec<NodeId> {
        if let Some(node_id) = self.arena.id_to_node_id.get(node_id_str) {
            return self.arena.get_childrens_ids(*node_id);
        } else {
            Vec::new()
        }
    }

    pub fn get_children_str_ids(&self, node_id: NodeId) -> Vec<ArenaNodeId> {
        self.arena.get_childrens_ids_str(node_id)
    }

    pub fn get_children_str_ids_by_id(&self, node_id_str: &str) -> Option<Vec<ArenaNodeId>> {
        if let Some(node_id) = self.arena.id_to_node_id.get(node_id_str) {
            Some(self.arena.get_childrens_ids_str(*node_id))
        } else {
            None
        }
    }

    pub fn get_nth_child_str_id(&self, node_id_str: &str, n: usize) -> String {
        if let Some(ids) = self.get_children_str_ids_by_id(node_id_str) {
            ids.into_iter().nth(n).unwrap_or_default()
        } else {
            String::new()
        }
    }

    /// Returns children, expanding Repeater children in-place.
    /// A Repeater node is replaced by its own children in the returned list.
    pub fn get_flat_children_str_ids_by_id(&self, node_id_str: &str) -> Vec<ArenaNodeId> {
        let Some(children) = self.get_children_str_ids_by_id(node_id_str) else {
            return Vec::new();
        };
        let mut result = Vec::new();
        for child_id in children {
            if self.get_node_type(&child_id) == Some(ItemTypeEnum::Repeater) {
                if let Some(repeater_children) = self.get_children_str_ids_by_id(&child_id) {
                    result.extend(repeater_children);
                }
            } else {
                result.push(child_id);
            }
        }
        result
    }

    pub fn get_flat_children_count_by_id(&self, node_id_str: &str) -> usize {
        self.get_flat_children_str_ids_by_id(node_id_str).len()
    }

    pub fn get_nth_flat_child_str_id(&self, node_id_str: &str, n: usize) -> String {
        self.get_flat_children_str_ids_by_id(node_id_str)
            .into_iter()
            .nth(n)
            .unwrap_or_default()
    }

    pub fn get_childrens_id(&self, node_id_str: &str) -> Option<Vec<NodeId>> {
        if let Some(node_id) = self.arena.id_to_node_id.get(node_id_str) {
            Some(self.arena.get_childrens_ids(*node_id))
        } else {
            None
        }
    }

    pub fn get_parent_by_id(&self, node_id_str: &str) -> Option<&ArenaNode> {
        if let Some(parent_id) = self.get_parent_id(node_id_str) {
            self.arena.get_node(parent_id)
        } else {
            None
        }
    }

    pub fn get_parent_id(&self, node_id_str: &str) -> Option<NodeId> {
        if let Some(node_id) = self.arena.id_to_node_id.get(node_id_str) {
            self.arena.get_node(*node_id).and_then(|node| node.parent)
        } else {
            None
        }
    }

    pub fn remove_node(&mut self, node_id: NodeId) {
        // Collect all NodeIds in the subtree before removal so we can fix EventManager refs.
        let mut to_remove = Vec::new();
        self.collect_subtree_node_ids(node_id, &mut to_remove);
        to_remove.sort_unstable();

        self.arena.remove_node(node_id);

        // Remove handlers for deleted nodes; shift remaining handlers' NodeIds.
        self.event_manager
            .handlers
            .retain(|h| to_remove.binary_search(&h.node_id).is_err());
        for handler in &mut self.event_manager.handlers {
            let shift = to_remove.partition_point(|&r| r < handler.node_id);
            handler.node_id -= shift;
        }

        // Fix focused_node.
        if let Some(focused) = self.event_manager.get_focused_node() {
            if to_remove.binary_search(&focused).is_ok() {
                self.event_manager.set_focused_node(None);
            } else {
                let shift = to_remove.partition_point(|&r| r < focused);
                self.event_manager.set_focused_node(Some(focused - shift));
            }
        }

        // Fix hovered_nodes.
        self.event_manager
            .hovered_nodes
            .retain(|&h| to_remove.binary_search(&h).is_err());
        for node in &mut self.event_manager.hovered_nodes {
            let shift = to_remove.partition_point(|&r| r < *node);
            *node -= shift;
        }
    }

    fn collect_subtree_node_ids(&self, node_id: NodeId, ids: &mut Vec<NodeId>) {
        ids.push(node_id);
        if let Some(node) = self.arena.get_node(node_id) {
            let children: Vec<NodeId> = node.children.iter().copied().collect();
            for child_id in children {
                self.collect_subtree_node_ids(child_id, ids);
            }
        }
    }
    pub fn get_node_id(&self, id: &str) -> Option<NodeId> {
        self.arena.id_to_node_id.get(id).copied()
    }

    /// Attach a Repeater view to a named model — call AFTER `rml!()`.
    ///
    /// `model_name` is the logical model id (e.g. `"todos"`).
    /// `repeater_id` is the Repeater node id; its template node id is inferred
    /// from its first child automatically.
    ///
    /// Call the same `model_name` with a different `repeater_id` to add a
    /// second view — both are updated on every `model_push / remove / edit`.
    ///
    /// For the simple 1-view case use the same string for both:
    /// ```ignore
    /// engine.model_attach("todos", "todos", todos_create_item, todos_delete_item);
    /// // then $.todos.append(item) works inside the DSL
    /// ```
    pub fn model_attach(
        &mut self,
        model_name: &str,
        template_id: &str,
        create_fn: fn(&mut RmlEngine, u32) -> u32,
        delete_fn: fn(&mut RmlEngine, u32),
    ) {
        let model = self
            .models
            .entry(model_name.to_string())
            .or_insert_with(AttachedModel::new);
        model.views.push(ModelView {
            template_id: template_id.to_string(),
            create_fn,
            delete_fn,
        });
    }

    /// Add an item. Creates a node in every attached view immediately.
    /// Returns the stable key (`$.node.index` in the template).
    pub fn model_push<T: RmlModelItem>(&mut self, model_name: &str, item: T) -> u32 {
        let (key, views) = {
            let m = self
                .models
                .get_mut(model_name)
                .unwrap_or_else(|| panic!("model_push: no model '{}'", model_name));
            let key = m.next_key;
            m.next_key += 1;
            m.keys.push(key);
            (key, m.views.clone())
        };
        for view in &views {
            (view.create_fn)(self, key);
            item.write_to_engine(self, &format!("{}_{}", view.template_id, key));
        }
        key
    }

    /// Remove an item by key from every attached view.
    pub fn model_remove(&mut self, model_name: &str, key: u32) {
        let (views, found) = {
            let Some(m) = self.models.get_mut(model_name) else {
                panic!("model_remove: no model '{}'", model_name);
            };
            let found = m.keys.contains(&key);
            if found {
                m.keys.retain(|k| *k != key);
            }
            (m.views.clone(), found)
        };
        if found {
            for view in &views {
                (view.delete_fn)(self, key);
            }
        }
    }

    /// Replace an item's data in every attached view immediately.
    pub fn model_edit<T: RmlModelItem>(&mut self, model_name: &str, key: u32, item: T) {
        let (found, views) = {
            let Some(m) = self.models.get(model_name) else {
                return;
            };
            (m.keys.contains(&key), m.views.clone())
        };
        if found {
            for view in &views {
                item.write_to_engine(self, &format!("{}_{}", view.template_id, key));
            }
        }
    }

    /// Read one item from the engine (always fresh, from the first view).
    pub fn model_get<T: RmlModelItem>(&self, model_name: &str, key: u32) -> Option<T> {
        let m = self.models.get(model_name)?;
        let view = m.views.first()?;
        if m.keys.contains(&key) {
            Some(T::read_from_engine(
                self,
                &format!("{}_{}", view.template_id, key),
            ))
        } else {
            None
        }
    }

    /// Iterate all items, reading fresh state (from the first view).
    pub fn model_iter<T: RmlModelItem>(&self, model_name: &str) -> Vec<(u32, T)> {
        let Some(m) = self.models.get(model_name) else {
            return Vec::new();
        };
        let Some(view) = m.views.first() else {
            return Vec::new();
        };
        let keys = m.keys.clone();
        let tmpl = view.template_id.clone();
        keys.into_iter()
            .map(|key| (key, T::read_from_engine(self, &format!("{}_{}", tmpl, key))))
            .collect()
    }

    pub fn model_len(&self, model_name: &str) -> usize {
        self.models
            .get(model_name)
            .map(|m| m.keys.len())
            .unwrap_or(0)
    }

    pub fn model_keys(&self, model_name: &str) -> Vec<u32> {
        self.models
            .get(model_name)
            .map(|m| m.keys.clone())
            .unwrap_or_default()
    }

    /// Ensure a named model exists. No-op if already created (e.g. by a Repeater's auto-wiring).
    /// Call this after `rml!()` when you want to register a model by name without using the
    /// Repeater id directly.
    pub fn create_model(&mut self, name: &str) {
        self.models
            .entry(name.to_string())
            .or_insert_with(AttachedModel::new);
    }

    pub fn add_property_to_node(
        &mut self,
        node_id: NodeId,
        name: PropertyName,
        property_id: PropertyId,
    ) {
        if let Some(node) = self.arena.get_node_mut(node_id) {
            node.add_property(name, property_id);
        }
    }

    pub fn create_property(&mut self, node_id: NodeId, name: String, value: AbstractValue) {
        let prop = self.add_property(Property::new(value));
        self.add_property_to_node(node_id, name, prop);
    }

    pub fn get_property_of_node<T>(
        &self,
        node_name: &str,
        property_name: &str,
        default_value: T,
        convert: impl Fn(&AbstractValue) -> Option<T>,
    ) -> T {
        self.arena
            .id_to_node_id
            .get(node_name)
            .and_then(|node_id| self.arena.get_node(*node_id))
            .and_then(|node| node.get_property(property_name))
            .and_then(|prop_id| self.get_property(prop_id))
            .and_then(|property| convert(&property.value))
            .unwrap_or(default_value)
    }

    pub fn get_property_id_of_node(
        &self,
        node_name: &str,
        property_name: &str,
    ) -> Option<PropertyId> {
        self.arena
            .id_to_node_id
            .get(node_name)
            .and_then(|node_id| self.arena.get_node(*node_id))
            .and_then(|node| node.get_property(property_name))
    }

    pub fn get_number_property_of_node(
        &self,
        node_name: &str,
        property_name: &str,
        default_value: f32,
    ) -> f32 {
        self.get_property_of_node(node_name, property_name, default_value, |v| {
            v.to_number().map(|n| n as f32)
        })
    }

    pub fn get_string_property_of_node(
        &self,
        node_name: &str,
        property_name: &str,
        default_value: String,
    ) -> String {
        self.get_property_of_node(node_name, property_name, default_value, |v| {
            if matches!(v, AbstractValue::Null) {
                None
            } else {
                Some(v.to_string())
            }
        })
    }

    pub fn get_bool_property_of_node(
        &self,
        node_name: &str,
        property_name: &str,
        default_value: bool,
    ) -> bool {
        self.get_property_of_node(node_name, property_name, default_value, |v| v.to_bool())
    }

    pub fn get_color_property_of_node(
        &self,
        node_name: &str,
        property_name: &str,
        default_value: Color,
    ) -> Color {
        self.get_property_of_node(node_name, property_name, default_value, |v| v.to_color())
    }

    pub fn set_property_of_node(
        &mut self,
        node_name: &str,
        property_name: &str,
        value: AbstractValue,
    ) -> bool {
        if let Some(node_id) = self.arena.id_to_node_id.get(node_name) {
            if let Some(node) = self.arena.get_node_mut(*node_id) {
                if let Some(property_id) = node.get_property(property_name) {
                    if let Some(property) = self.get_property_mut(property_id) {
                        // test if value changed
                        if property.get() == value {
                            return false;
                        }
                        property.set(value);

                        if let Some(callback_ids) = self.bindings.get(&property_id) {
                            for &cb_id in callback_ids {
                                self.callbacks_to_eval.push(cb_id);
                            }
                        }

                        return true;
                    }
                }
            }
        }
        false
    }

    pub fn add_property(&mut self, property: Property) -> PropertyId {
        let id = self.properties.len();
        self.properties.insert(id, property);
        id
    }

    pub fn get_property(&self, id: PropertyId) -> Option<&Property> {
        self.properties.get(&id)
    }

    pub fn get_property_mut(&mut self, id: PropertyId) -> Option<&mut Property> {
        self.properties.get_mut(&id)
    }

    pub fn remove_property(&mut self, id: PropertyId) {
        self.properties.remove(&id);
    }

    pub fn get_property_by_name(&self, node_id: NodeId, name: &str) -> Option<&Property> {
        if let Some(node) = self.arena.get_node(node_id) {
            if let Some(property_id) = node.get_property(name) {
                return self.get_property(property_id);
            }
        }
        None
    }

    pub fn get_property_by_name_mut(
        &mut self,
        node_id: NodeId,
        name: &str,
    ) -> Option<&mut Property> {
        if let Some(node) = self.arena.get_node(node_id) {
            if let Some(property_id) = node.get_property(name) {
                return self.get_property_mut(property_id);
            }
        }
        None
    }

    pub fn add_callback<F>(&mut self, callback: F) -> CallbackId
    where
        F: Fn(&mut RmlEngine) + Send + Sync + 'static,
    {
        let id = self.callbacks.len();
        self.callbacks.insert(id, Arc::new(callback));
        id
    }

    pub fn bind_property_to_callback(&mut self, prop_id: PropertyId, callback_id: CallbackId) {
        self.bindings.entry(prop_id).or_default().push(callback_id);
    }

    pub fn bind_node_property_to_callback(
        &mut self,
        node_name: &str,
        property_name: &str,
        callback_id: CallbackId,
    ) {
        if let Some(node_id) = self.arena.id_to_node_id.get(node_name) {
            if let Some(node) = self.arena.get_node(*node_id) {
                if let Some(prop_id) = node.get_property(property_name) {
                    self.bind_property_to_callback(prop_id, callback_id);
                }
            }
        }
    }

    pub fn run_callbacks(&mut self) {
        let to_eval = std::mem::take(&mut self.callbacks_to_eval);

        // clone les callbacks à exécuter
        let callbacks_to_run: Vec<_> = to_eval
            .into_iter()
            .filter_map(|cb_id| self.callbacks.get(&cb_id).cloned().map(|cb| (cb_id, cb)))
            .collect();

        for (_cb_id, callback) in callbacks_to_run {
            callback(self);
        }
    }

    pub fn get_node_type(&self, node_id: &str) -> Option<ItemTypeEnum> {
        self.arena
            .get_node_by_id(node_id)
            .map(|node| node.node_type.clone())
    }

    // Event system methods
    pub fn add_event_handler(
        &mut self,
        event_type: EventType,
        node_id_str: &str,
        callback_id: CallbackId,
    ) {
        if let Some(node_id) = self.get_node_id(node_id_str) {
            self.event_manager
                .add_event_handler(event_type, node_id, callback_id);
        }
    }

    pub fn get_event_manager(&self) -> &EventManager {
        &self.event_manager
    }

    pub fn get_event_manager_mut(&mut self) -> &mut EventManager {
        &mut self.event_manager
    }

    /// Fire a Click event on `node_id_str`. Useful in tests to trigger `on_click` callbacks.
    pub fn fire_click_on_node(&mut self, node_id_str: &str) {
        if let Some(node_id) = self.get_node_id(node_id_str) {
            self.handle_system_event(&SystemEvent::Click {
                node_id,
                x: 0.0,
                y: 0.0,
                button: macroquad::prelude::MouseButton::Left,
            });
        }
    }

    /// Fire a Submit event on `node_id_str`. Useful in tests to trigger `on_submit` callbacks.
    pub fn fire_submit_on_node(&mut self, node_id_str: &str) {
        if let Some(node_id) = self.get_node_id(node_id_str) {
            self.handle_system_event(&SystemEvent::Submit { node_id });
        }
    }

    /// Given a text string and a logical X offset (pixels from text origin),
    /// returns the character index closest to that position.
    pub fn cursor_pos_from_x(&self, text: &str, font_name: &str, font_size: f32, offset_x: f32) -> usize {
        use macroquad::prelude::{measure_text, screen_dpi_scale};
        let dpi = screen_dpi_scale();
        let atlas_size = (font_size * dpi).ceil() as u16;
        let font = self.get_effective_font(font_name);
        let mut accumulated = 0.0f32;
        for (i, ch) in text.chars().enumerate() {
            let w = measure_text(&ch.to_string(), font, atlas_size, 1.0).width;
            if accumulated + w * 0.5 >= offset_x {
                return i;
            }
            accumulated += w;
        }
        text.chars().count()
    }

    /// Copy the current selection of the focused TextInput to clipboard.
    pub fn selection_copy(&mut self) {
        use macroquad::miniquad::window::clipboard_set;
        let Some(focused) = self.event_manager.get_focused_node() else { return };
        let Some(node) = self.get_node(focused) else { return };
        let id = node.id.clone();
        let text = self.get_string_property_of_node(&id, "text", String::new());
        let cur = self.get_number_property_of_node(&id, "cursor_pos", 0.0) as usize;
        let anc = self.get_number_property_of_node(&id, "selection_anchor", 0.0) as usize;
        if cur == anc { return; }
        let chars: Vec<char> = text.chars().collect();
        let (s, e) = if cur < anc { (cur, anc) } else { (anc, cur) };
        let selected: String = chars[s..e.min(chars.len())].iter().collect();
        self.clipboard = selected.clone();
        clipboard_set(&selected);
    }

    /// Cut the current selection of the focused TextInput to clipboard.
    pub fn selection_cut(&mut self) {
        use macroquad::miniquad::window::clipboard_set;
        let Some(focused) = self.event_manager.get_focused_node() else { return };
        let Some(node) = self.get_node(focused) else { return };
        let id = node.id.clone();
        let text = self.get_string_property_of_node(&id, "text", String::new());
        let cur = self.get_number_property_of_node(&id, "cursor_pos", 0.0) as usize;
        let anc = self.get_number_property_of_node(&id, "selection_anchor", 0.0) as usize;
        if cur == anc { return; }
        let mut chars: Vec<char> = text.chars().collect();
        let (s, e) = if cur < anc { (cur, anc) } else { (anc, cur) };
        let selected: String = chars[s..e.min(chars.len())].iter().collect();
        self.clipboard = selected.clone();
        clipboard_set(&selected);
        chars.drain(s..e.min(chars.len()));
        let new_text: String = chars.iter().collect();
        self.set_property_of_node(&id, "text", AbstractValue::String(new_text));
        self.set_property_of_node(&id, "cursor_pos", AbstractValue::Number(s as f32));
        self.set_property_of_node(&id, "selection_anchor", AbstractValue::Number(s as f32));
        self.set_property_of_node(&id, "has_selection", AbstractValue::Bool(false));
    }

    /// Paste from clipboard into the focused TextInput at cursor position.
    pub fn selection_paste(&mut self) {
        use macroquad::miniquad::window::clipboard_get;
        let Some(focused) = self.event_manager.get_focused_node() else { return };
        let Some(node) = self.get_node(focused) else { return };
        let id = node.id.clone();
        let text = self.get_string_property_of_node(&id, "text", String::new());
        let cur = self.get_number_property_of_node(&id, "cursor_pos", 0.0) as usize;
        let anc = self.get_number_property_of_node(&id, "selection_anchor", 0.0) as usize;
        let paste = clipboard_get()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.clipboard.clone());
        if paste.is_empty() { return; }
        let mut chars: Vec<char> = text.chars().collect();
        let (s, e) = if cur < anc { (cur, anc) } else { (anc, cur) };
        if s != e { chars.drain(s..e.min(chars.len())); }
        let insert_pos = s.min(chars.len());
        for (i, ch) in paste.chars().enumerate() {
            chars.insert(insert_pos + i, ch);
        }
        let new_cur = insert_pos + paste.chars().count();
        let new_text: String = chars.iter().collect();
        self.set_property_of_node(&id, "text", AbstractValue::String(new_text));
        self.set_property_of_node(&id, "cursor_pos", AbstractValue::Number(new_cur as f32));
        self.set_property_of_node(&id, "selection_anchor", AbstractValue::Number(new_cur as f32));
        self.set_property_of_node(&id, "has_selection", AbstractValue::Bool(false));
    }

    pub fn set_focused_node(&mut self, node_id_str: &str) {
        let node_id = self.get_node_id(node_id_str);
        self.event_manager.set_focused_node(node_id);
    }

    pub fn process_events(&mut self) -> Vec<SystemEvent> {
        // Update from macroquad input
        let events = self.event_manager.update_from_macroquad();
        let hovered_nodes: Vec<NodeId> = self
            .get_mouse_area_nodes_under_mouse()
            .into_iter()
            .filter(|&n| self.is_node_enabled(n))
            .collect();
        let mouse_area_nodes: Vec<NodeId> = self
            .get_mouse_area_nodes()
            .into_iter()
            .filter(|&n| self.is_node_enabled(n))
            .collect();
        let focused_node = self.event_manager.get_focused_node();
        let mut current_hovered_nodes = Vec::new();
        self.current_event_consumed = false;

        // we will refine events before handling them
        // Some events can be consumed, some affects hovered only, mousearea only or focused only, and some are globals

        // Handle mouse events
        // check for enter event
        for node in hovered_nodes.clone() {
            current_hovered_nodes.push(node);
            if !self.event_manager.is_node_hovered(node) {
                // If the node is not hovered, we trigger MouseEnter
                self.handle_system_event(&SystemEvent::MouseEnter { node_id: node });
            }
            if let Some(consume) = self.get_property_by_name(node, "consume_mouse_enter") {
                self.current_event_consumed = consume.get().to_bool().unwrap_or(false);
                if self.current_event_consumed {
                    break;
                }
            }
        }

        for event in &events {
            match event {
                // global events
                SystemEvent::WindowResize { .. }
                | SystemEvent::WindowFocus { .. }
                | SystemEvent::WindowLostFocus { .. } => {
                    self.handle_system_event(event);
                }

                // key events
                SystemEvent::KeyUp { node_id: _, key } => {
                    if let Some(node_id) = focused_node {
                        self.handle_system_event(&SystemEvent::KeyUp {
                            node_id: node_id,
                            key: *key,
                        });
                    }
                }
                SystemEvent::KeyDown { node_id: _, key } => {
                    if let Some(node_id) = focused_node {
                        self.handle_system_event(&SystemEvent::KeyDown {
                            node_id: node_id,
                            key: *key,
                        });
                    }
                }
                SystemEvent::KeyPressed { node_id: _, key } => {
                    if let Some(node_id) = focused_node {
                        self.handle_system_event(&SystemEvent::KeyPressed {
                            node_id: node_id,
                            key: *key,
                        });
                    }
                }

                // mouse events
                SystemEvent::Click {
                    node_id: _,
                    x,
                    y,
                    button,
                } => {
                    // Unfocus all TextInputs before firing click handlers; a component's
                    // MouseArea is responsible for re-focusing its own TextInput.
                    let all_text_input_ids: Vec<String> = self
                        .arena
                        .nodes
                        .iter()
                        .filter(|n| n.node_type == ItemTypeEnum::TextInput)
                        .map(|n| n.id.clone())
                        .collect();
                    for str_id in all_text_input_ids {
                        self.set_property_of_node(&str_id, "focused", AbstractValue::Bool(false));
                    }
                    self.event_manager.set_focused_node(None);

                    for node in &hovered_nodes {
                        self.handle_system_event(&SystemEvent::Click {
                            node_id: *node,
                            x: *x,
                            y: *y,
                            button: *button,
                        });
                        if let Some(consume) =
                            self.get_property_by_name(*node, "consume_mouse_click")
                        {
                            self.current_event_consumed = consume.get().to_bool().unwrap_or(false);
                            if self.current_event_consumed {
                                break;
                            }
                        }
                    }
                }
                SystemEvent::MouseDown {
                    node_id: _,
                    x,
                    y,
                    button,
                } => {
                    for node in &hovered_nodes {
                        self.handle_system_event(&SystemEvent::MouseDown {
                            node_id: *node,
                            x: *x,
                            y: *y,
                            button: *button,
                        });
                        if let Some(consume) =
                            self.get_property_by_name(*node, "consume_mouse_down")
                        {
                            self.current_event_consumed = consume.get().to_bool().unwrap_or(false);
                            if self.current_event_consumed {
                                break;
                            }
                        }
                    }
                }
                SystemEvent::MouseUp {
                    node_id: _,
                    x,
                    y,
                    button,
                } => {
                    for node in &hovered_nodes {
                        self.handle_system_event(&SystemEvent::MouseUp {
                            node_id: *node,
                            x: *x,
                            y: *y,
                            button: *button,
                        });
                        if let Some(consume) = self.get_property_by_name(*node, "consume_mouse_up")
                        {
                            self.current_event_consumed = consume.get().to_bool().unwrap_or(false);
                            if self.current_event_consumed {
                                break;
                            }
                        }
                    }
                }
                SystemEvent::MouseMove {
                    node_id: _,
                    x,
                    y,
                    delta_x,
                    delta_y,
                } => {
                    for node in &mouse_area_nodes {
                        self.handle_system_event(&SystemEvent::MouseMove {
                            node_id: *node,
                            x: *x,
                            y: *y,
                            delta_x: *delta_x,
                            delta_y: *delta_y,
                        });
                        if let Some(consume) =
                            self.get_property_by_name(*node, "consume_mouse_move")
                        {
                            self.current_event_consumed = consume.get().to_bool().unwrap_or(false);
                            if self.current_event_consumed {
                                break;
                            }
                        }
                    }
                }
                SystemEvent::MouseWheel {
                    node_id: _,
                    delta_x,
                    delta_y,
                } => {
                    for node in &mouse_area_nodes {
                        self.handle_system_event(&SystemEvent::MouseWheel {
                            node_id: *node,
                            delta_x: *delta_x,
                            delta_y: *delta_y,
                        });
                        if let Some(consume) =
                            self.get_property_by_name(*node, "consume_mouse_wheel")
                        {
                            self.current_event_consumed = consume.get().to_bool().unwrap_or(false);
                            if self.current_event_consumed {
                                break;
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        // TextInput character processing for the focused node.
        // Always drain the char buffer — if nothing is focused the chars are
        // discarded so they don't accumulate and burst into the next focused field.
        let focused_is_text_input = self
            .event_manager
            .get_focused_node()
            .and_then(|id| self.get_node(id))
            .map(|n| n.node_type == ItemTypeEnum::TextInput)
            .unwrap_or(false)
            && self
                .event_manager
                .get_focused_node()
                .map(|id| self.is_node_enabled(id))
                .unwrap_or(true);
        if !focused_is_text_input {
            while macroquad::prelude::get_char_pressed().is_some() {}
        }
        if let Some(focused_id) = self.event_manager.get_focused_node() {
            if self
                .get_node(focused_id)
                .map(|n| n.node_type == ItemTypeEnum::TextInput)
                .unwrap_or(false)
            {
                let node_str_id = self
                    .get_node(focused_id)
                    .map(|n| n.id.clone())
                    .unwrap_or_default();

                use macroquad::prelude::{get_char_pressed, is_key_down, is_key_pressed, get_time, KeyCode};
                use macroquad::miniquad::window::{clipboard_get, clipboard_set};
                let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
                let ctrl  = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
                let now = get_time();

                let text_str = self.get_string_property_of_node(&node_str_id, "text", String::new());
                let mut chars: Vec<char> = text_str.chars().collect();
                let mut cur = (self.get_number_property_of_node(&node_str_id, "cursor_pos", 0.0) as usize).min(chars.len());
                let mut anc = (self.get_number_property_of_node(&node_str_id, "selection_anchor", 0.0) as usize).min(chars.len());

                let mut text_changed = false;
                let mut submit = false;

                // Drain char buffer — printable chars inserted at cursor
                while let Some(ch) = get_char_pressed() {
                    if ch == '\r' || ch == '\n' {
                        submit = true;
                    } else if ch == '\x08' || ch.is_control() {
                        // control chars handled via is_key_pressed below
                    } else if !ctrl {
                        if cur != anc {
                            let (s, e) = if cur < anc { (cur, anc) } else { (anc, cur) };
                            chars.drain(s..e);
                            cur = s; anc = s;
                        }
                        chars.insert(cur, ch);
                        cur += 1; anc = cur;
                        text_changed = true;
                    }
                }

                // Backspace
                if self.is_key_active(KeyCode::Backspace, now) {
                    if cur != anc {
                        let (s, e) = if cur < anc { (cur, anc) } else { (anc, cur) };
                        chars.drain(s..e);
                        cur = s; anc = s;
                    } else if cur > 0 {
                        cur -= 1;
                        chars.remove(cur);
                        anc = cur;
                    }
                    text_changed = true;
                }

                // Delete
                if self.is_key_active(KeyCode::Delete, now) {
                    if cur != anc {
                        let (s, e) = if cur < anc { (cur, anc) } else { (anc, cur) };
                        chars.drain(s..e);
                        cur = s; anc = s;
                    } else if cur < chars.len() {
                        chars.remove(cur);
                    }
                    text_changed = true;
                }

                // Arrow left
                if self.is_key_active(KeyCode::Left, now) {
                    if shift {
                        if cur > 0 { cur -= 1; }
                    } else if cur != anc {
                        cur = cur.min(anc); anc = cur;
                    } else if cur > 0 {
                        cur -= 1; anc = cur;
                    }
                }

                // Arrow right
                if self.is_key_active(KeyCode::Right, now) {
                    if shift {
                        if cur < chars.len() { cur += 1; }
                    } else if cur != anc {
                        cur = cur.max(anc); anc = cur;
                    } else if cur < chars.len() {
                        cur += 1; anc = cur;
                    }
                }

                // Home / End
                if self.is_key_active(KeyCode::Home, now) {
                    cur = 0;
                    if !shift { anc = 0; }
                }
                if self.is_key_active(KeyCode::End, now) {
                    cur = chars.len();
                    if !shift { anc = cur; }
                }

                // Ctrl shortcuts
                if ctrl {
                    if is_key_pressed(KeyCode::A) {
                        anc = 0; cur = chars.len();
                    }
                    if is_key_pressed(KeyCode::C) || is_key_pressed(KeyCode::X) {
                        if cur != anc {
                            let (s, e) = if cur < anc { (cur, anc) } else { (anc, cur) };
                            let selected: String = chars[s..e].iter().collect();
                            // Store internally (reliable) and attempt OS clipboard (best-effort)
                            self.clipboard = selected.clone();
                            clipboard_set(&selected);
                        }
                        if is_key_pressed(KeyCode::X) && cur != anc {
                            let (s, e) = if cur < anc { (cur, anc) } else { (anc, cur) };
                            chars.drain(s..e);
                            cur = s; anc = s;
                            text_changed = true;
                        }
                    }
                    if is_key_pressed(KeyCode::V) {
                        // Prefer OS clipboard; fall back to internal (Wayland ownership model
                        // breaks clipboard_get() after clipboard_set() within the same app)
                        let paste = clipboard_get()
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| self.clipboard.clone());
                        if !paste.is_empty() {
                            if cur != anc {
                                let (s, e) = if cur < anc { (cur, anc) } else { (anc, cur) };
                                chars.drain(s..e);
                                cur = s; anc = s;
                            }
                            for ch in paste.chars().filter(|c| !c.is_control()) {
                                chars.insert(cur, ch);
                                cur += 1;
                            }
                            anc = cur;
                            text_changed = true;
                        }
                    }
                }

                if text_changed {
                    let new_text: String = chars.iter().collect();
                    self.set_property_of_node(&node_str_id, "text", AbstractValue::String(new_text));
                }
                self.set_property_of_node(&node_str_id, "cursor_pos",       AbstractValue::Number(cur as f32));
                self.set_property_of_node(&node_str_id, "selection_anchor", AbstractValue::Number(anc as f32));
                self.set_property_of_node(&node_str_id, "has_selection",    AbstractValue::Bool(cur != anc));

                if submit {
                    self.handle_system_event(&SystemEvent::Submit { node_id: focused_id });
                    self.set_property_of_node(&node_str_id, "text",             AbstractValue::String(String::new()));
                    self.set_property_of_node(&node_str_id, "cursor_pos",       AbstractValue::Number(0.0));
                    self.set_property_of_node(&node_str_id, "selection_anchor", AbstractValue::Number(0.0));
                    self.set_property_of_node(&node_str_id, "has_selection",    AbstractValue::Bool(false));
                }

            }
        }

        // Check for nodes that are no longer hovered
        let previously_hovered_nodes = self.event_manager.hovered_nodes.clone();
        self.current_event_consumed = false;

        for &node_id in &previously_hovered_nodes {
            if !current_hovered_nodes.contains(&node_id) {
                // If the node was previously hovered but is no longer, trigger MouseLeave
                self.handle_system_event(&SystemEvent::MouseLeave { node_id });
            }
            if let Some(consume) = self.get_property_by_name(node_id, "consume_mouse_leave") {
                self.current_event_consumed = consume.get().to_bool().unwrap_or(false);
                if self.current_event_consumed {
                    break;
                }
            }
        }

        // Update hovered nodes
        self.event_manager.hovered_nodes = current_hovered_nodes;

        // Run any property change callbacks that might have been triggered by a property set
        self.run_callbacks();

        // Process Timer tick callbacks
        let dt = macroquad::prelude::get_frame_time();
        let now = macroquad::prelude::get_time();
        let tick_cbs: Vec<(NodeId, CallbackId)> = self.tick_callbacks.clone();
        for (node_id, cb_id) in tick_cbs {
            let running = self.get_property_by_name(node_id, "running")
                .map(|p| p.get().to_bool().unwrap_or(true))
                .unwrap_or(true);
            if !running { continue; }

            let interval = self.get_property_by_name(node_id, "interval")
                .map(|p| p.get().to_number().unwrap_or(0.0))
                .unwrap_or(0.0);

            let should_fire = if interval <= 0.0 {
                true
            } else {
                let last = self.timer_last_fired.get(&node_id).copied().unwrap_or(0.0);
                now - last >= interval as f64
            };

            if should_fire {
                if interval > 0.0 {
                    self.timer_last_fired.insert(node_id, now);
                }
                if let Some(prop) = self.get_property_by_name_mut(node_id, "frame_time") {
                    prop.set(AbstractValue::Number(dt));
                }
                if let Some(cb) = self.callbacks.get(&cb_id).cloned() {
                    cb(self);
                }
                self.run_callbacks();
            }
        }

        events
    }

    fn handle_system_event(&mut self, event: &SystemEvent) {
        let event_type = event.event_type();
        let mut callbacks_with_event = Vec::new();

        match event {
            // node related events
            SystemEvent::MouseWheel { node_id, .. }
            | SystemEvent::MouseMove { node_id, .. }
            | SystemEvent::MouseDown { node_id, .. }
            | SystemEvent::MouseUp { node_id, .. }
            | SystemEvent::Click { node_id, .. }
            | SystemEvent::MouseEnter { node_id }
            | SystemEvent::MouseLeave { node_id }
            | SystemEvent::KeyDown { node_id, .. }
            | SystemEvent::KeyUp { node_id, .. }
            | SystemEvent::KeyPressed { node_id, .. }
            | SystemEvent::Submit { node_id } => {
                let handlers = self
                    .event_manager
                    .get_handlers_for_node(*node_id, &event_type);
                for handler in handlers {
                    callbacks_with_event.push((handler.callback_id, event.clone()));
                }
            }
            // globals events
            SystemEvent::WindowResize { .. }
            | SystemEvent::WindowFocus { .. }
            | SystemEvent::WindowLostFocus { .. } => {
                let handlers = self.event_manager.get_handlers_for_event(&event_type);
                for handler in handlers {
                    callbacks_with_event.push((handler.callback_id, event.clone()));
                }
            }
        }

        // Execute callbacks immediately with their specific event (at the difference of other events that are processed in process_events)
        for (callback_id, event) in callbacks_with_event {
            if let Some(callback) = self.callbacks.get(&callback_id).cloned() {
                // Set the specific event for this callback
                self.current_event = Some(event);
                callback(self);
                // Clear immediately after callback execution
                self.current_event = None;
            }
        }
    }

    fn get_mouse_area_nodes_under_mouse(&self) -> Vec<NodeId> {
        let mouse_pos = self.event_manager.get_mouse_position();
        self.get_mouse_area_nodes_at_position(mouse_pos.0, mouse_pos.1)
    }

    fn get_mouse_area_nodes_at_position(&self, x: f32, y: f32) -> Vec<NodeId> {
        let mut nodes = Vec::new();

        // Check MouseArea and TextInput nodes for mouse events
        for node in &self.arena.nodes {
            if node.node_type == ItemTypeEnum::MouseArea
                || node.node_type == ItemTypeEnum::TextInput
            {
                if let Some(node_id) = self.arena.id_to_node_id.get(&node.id) {
                    if self.is_point_inside_node(*node_id, x, y) {
                        nodes.push(*node_id);
                    }
                }
            }
        }

        nodes.reverse(); // Reverse to ensure topmost nodes are checked first
                         // like the nodes are created in a top-down manner, the last created node is the topmost one
                         // and any node before a node in the list is below it visually
        nodes
    }

    fn get_mouse_area_nodes(&self) -> Vec<NodeId> {
        let mut nodes = Vec::new();

        // Only check MouseArea nodes for mouse events
        for node in &self.arena.nodes {
            if node.node_type == ItemTypeEnum::MouseArea {
                if let Some(node_id) = self.arena.id_to_node_id.get(&node.id) {
                    nodes.push(*node_id);
                }
            }
        }

        nodes.reverse(); // Reverse to ensure topmost nodes are checked first
                         // like the nodes are created in a top-down manner, the last created node is the topmost one
                         // and any node before a node in the list is below it visually
        nodes
    }

    fn is_point_inside_node(&self, node_id: NodeId, x: f32, y: f32) -> bool {
        // Use pre-computed absolute geometry from draw phase
        if let Some(node) = self.arena.get_node(node_id) {
            let computed_abs_x = self.get_number_property_of_node(&node.id, "computed_x", 0.0);
            let computed_abs_y = self.get_number_property_of_node(&node.id, "computed_y", 0.0);
            let computed_width = self.get_number_property_of_node(&node.id, "computed_width", 0.0);
            let computed_height =
                self.get_number_property_of_node(&node.id, "computed_height", 0.0);

            // Now we can directly compare with mouse coordinates (both in window coordinates)
            x >= computed_abs_x
                && x <= computed_abs_x + computed_width
                && y >= computed_abs_y
                && y <= computed_abs_y + computed_height
        } else {
            false
        }
    }

    pub fn get_mouse_position(&self) -> (f32, f32) {
        self.event_manager.get_mouse_position()
    }

    pub fn add_font(&mut self, name: String, font: macroquad::text::Font) {
        self.fonts.insert(name, font);
    }

    /// Set the global fallback font used when a node has no explicit `font` property.
    pub fn set_default_font(&mut self, name: &str) {
        self.default_font = Some(name.to_string());
    }

    pub fn get_font(&self, name: &str) -> Option<&macroquad::text::Font> {
        self.fonts.get(name)
    }

    /// Returns the font for `node_font_name`, falling back to the global default font when
    /// `node_font_name` is empty.
    pub fn get_effective_font(&self, node_font_name: &str) -> Option<&macroquad::text::Font> {
        if !node_font_name.is_empty() {
            self.fonts.get(node_font_name)
        } else {
            self.default_font
                .as_deref()
                .and_then(|name| self.fonts.get(name))
        }
    }

    pub fn add_texture(&mut self, name: String, texture: macroquad::texture::Texture2D) {
        self.textures.insert(name, texture);
    }

    pub fn get_texture(&self, name: &str) -> Option<&macroquad::texture::Texture2D> {
        self.textures.get(name)
    }
}

pub mod prelude {
    pub use macroquad::prelude::*;
    pub use std::collections::HashMap;

    pub use super::{
        // get_value,
        // get_bool,
        // set_bool,
        // get_number,
        // set_number,
        // get_string,
        // set_string,
        // get_color,
        // set_color,
        darker_color,
        decompose_color_string,
        emit,
        get_key_event,
        // model methods are on RmlEngine: attach_model_fns, model_push, model_remove, model_get, model_iter
        get_mouse_event_pos,
        get_mouse_wheel_delta_x,
        get_mouse_wheel_delta_y,
        invert_color,
        lighter_color,
        AbstractValue,
        EventType,
        ItemTypeEnum,
        NodeId,
        Property,
        RmlEngine,
        RmlModelItem,
        SystemEvent,
    };
}
