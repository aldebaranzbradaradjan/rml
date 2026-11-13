use crate::RmlEngine;
use std::sync::{Arc, Mutex};

/// Implemented by types that can write their fields as RML node properties.
/// Use `#[derive(RmlModelItem)]` from rml_macros when field names match property names.
pub trait RmlModelItem: Send + Sync + 'static {
    fn write_to_engine(&self, engine: &mut RmlEngine, node_id: &str);
}

// ---------------------------------------------------------------------------
// RmlModel<T>
// ---------------------------------------------------------------------------

/// A list model that is the source of truth for a Repeater.
///
/// Mutations (`push`, `remove`, `update`) immediately create or delete the
/// corresponding Repeater nodes in the engine — no explicit sync step.
///
/// # Setup
/// Because `{repeater}_create_item` / `{repeater}_delete_item` are generated
/// inside the `rml!` block, register them via `set_fns` from an `on_ready`
/// block (which is inlined at engine-init time, so the generated fns are in
/// scope):
///
/// ```ignore
/// on_ready: {
///     todos.lock().unwrap().set_fns(todos_create_item, todos_delete_item);
///     engine.attach_model("todos", todos.clone(), todos_delete_item);
/// }
/// ```
///
/// `attach_model` lets the engine keep the model in sync when a deletion is
/// triggered from inside a template callback (`engine.model_remove("todos", key)`).
pub struct RmlModel<T: RmlModelItem> {
    items: Vec<(u32, T)>,
    next_key: u32,
    pub(crate) template_id: String,
    create_fn: Option<fn(&mut RmlEngine, u32) -> u32>,
    delete_fn: Option<fn(&mut RmlEngine, u32)>,
}

impl<T: RmlModelItem> RmlModel<T> {
    /// `template_id` is the base id of the Repeater template node
    /// (e.g. `"todo_row"` for nodes `"todo_row_0"`, `"todo_row_1"`, …).
    pub fn new(template_id: impl Into<String>) -> Self {
        Self {
            items: Vec::new(),
            next_key: 0,
            template_id: template_id.into(),
            create_fn: None,
            delete_fn: None,
        }
    }

    /// Register the Repeater's generated create/delete functions.
    /// Call from an `on_ready` block where those functions are in scope.
    pub fn set_fns(
        &mut self,
        create_fn: fn(&mut RmlEngine, u32) -> u32,
        delete_fn: fn(&mut RmlEngine, u32),
    ) {
        self.create_fn = Some(create_fn);
        self.delete_fn = Some(delete_fn);
    }

    /// Append an item and immediately create the corresponding Repeater node.
    /// Returns the stable key (== `$.node.index` inside the template).
    pub fn push(&mut self, engine: &mut RmlEngine, item: T) -> u32 {
        let key = self.next_key;
        self.next_key += 1;
        self.items.push((key, item));
        let create_fn = self.create_fn.expect("RmlModel: call set_fns before push");
        create_fn(engine, key);
        if let Some((_, item)) = self.items.last() {
            let node_id = format!("{}_{}", self.template_id, key);
            item.write_to_engine(engine, &node_id);
        }
        key
    }

    /// Remove an item and immediately delete the corresponding Repeater node.
    pub fn remove(&mut self, engine: &mut RmlEngine, key: u32) {
        if let Some(pos) = self.items.iter().position(|(k, _)| *k == key) {
            self.items.remove(pos);
            let delete_fn = self.delete_fn.expect("RmlModel: call set_fns before remove");
            delete_fn(engine, key);
        }
    }

    /// Replace an item and re-write its properties in the engine immediately.
    pub fn update(&mut self, engine: &mut RmlEngine, key: u32, item: T) {
        if let Some((_, existing)) = self.items.iter_mut().find(|(k, _)| *k == key) {
            *existing = item;
            let node_id = format!("{}_{}", self.template_id, key);
            if let Some((_, item)) = self.items.iter().find(|(k, _)| *k == key) {
                item.write_to_engine(engine, &node_id);
            }
        }
    }

    pub fn get(&self, key: u32) -> Option<&T> {
        self.items.iter().find(|(k, _)| *k == key).map(|(_, v)| v)
    }

    pub fn get_mut(&mut self, key: u32) -> Option<&mut T> {
        self.items.iter_mut().find(|(k, _)| *k == key).map(|(_, v)| v)
    }

    pub fn len(&self) -> usize { self.items.len() }

    pub fn is_empty(&self) -> bool { self.items.is_empty() }

    pub fn iter(&self) -> impl Iterator<Item = (u32, &T)> {
        self.items.iter().map(|(k, v)| (*k, v))
    }

    // Called by engine.model_remove — removes from items without touching the engine
    // (the engine deletion is handled by the caller).
    pub(crate) fn erased_remove(&mut self, key: u32) {
        if let Some(pos) = self.items.iter().position(|(k, _)| *k == key) {
            self.items.remove(pos);
        }
    }
}

// ---------------------------------------------------------------------------
// Engine-side attachment (type-erased)
// ---------------------------------------------------------------------------

/// Stored inside RmlEngine for each attached model.
/// Holds a type-erased callback that removes an item from the model's Vec,
/// and the generated delete function pointer for engine-side node deletion.
pub(crate) struct AttachedModelRef {
    /// Removes the item from the model's items Vec (no engine call).
    pub erased_remove: Box<dyn Fn(u32) + Send + Sync>,
    /// Deletes the Repeater node from the engine.
    pub delete_fn: fn(&mut RmlEngine, u32),
}

impl AttachedModelRef {
    pub fn new<T: RmlModelItem>(
        model: Arc<Mutex<RmlModel<T>>>,
        delete_fn: fn(&mut RmlEngine, u32),
    ) -> Self {
        Self {
            erased_remove: Box::new(move |key| {
                model.lock().unwrap().erased_remove(key);
            }),
            delete_fn,
        }
    }
}
