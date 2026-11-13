use crate::RmlEngine;
use std::sync::{Arc, Mutex};
use std::marker::PhantomData;

// ---------------------------------------------------------------------------
// Trait
// ---------------------------------------------------------------------------

/// A type whose fields map 1-to-1 with RML node properties.
/// Use `#[derive(RmlModelItem)]` from rml_macros — it generates both
/// `write_to_engine` (push/update) and `read_from_engine` (get/iter).
pub trait RmlModelItem: Send + Sync + 'static {
    fn write_to_engine(&self, engine: &mut RmlEngine, node_id: &str);
    fn read_from_engine(engine: &RmlEngine, node_id: &str) -> Self;
}

// ---------------------------------------------------------------------------
// Inner state (behind Arc<Mutex<>>)
// ---------------------------------------------------------------------------

struct RmlModelInner<T: RmlModelItem> {
    keys: Vec<u32>,
    next_key: u32,
    template_id: String,
    create_fn: Option<fn(&mut RmlEngine, u32) -> u32>,
    delete_fn: Option<fn(&mut RmlEngine, u32)>,
    _phantom: PhantomData<T>,
}

impl<T: RmlModelItem> RmlModelInner<T> {
    // Remove a key without touching the engine (used by engine.model_remove).
    fn remove_key(&mut self, key: u32) {
        self.keys.retain(|k| *k != key);
    }
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// A list model that drives a Repeater, with the engine as the live data store.
///
/// `RmlModel<T>` is a cheap-to-clone handle (Arc-backed). Share clones freely
/// with closures — there is no need for `Arc<Mutex<RmlModel<T>>>` on the user side.
///
/// # Design
/// Items are NOT stored in the model — the engine node properties are the
/// source of truth. `get` and `iter` always read fresh data via
/// `T::read_from_engine`. This means UI changes (like toggling `done` via
/// `$.todo_row.done = !$.todo_row.done`) are automatically visible through
/// the model without any sync step.
///
/// # Setup (in `on_ready`)
/// ```ignore
/// on_ready: {
///     // set_fns while the generated helpers are in scope
///     todos.set_fns(todos_create_item, todos_delete_item);
///     // attach so engine.model_remove keeps keys in sync
///     engine.attach_model("todos", todos.clone(), todos_delete_item);
/// }
/// ```
pub struct RmlModel<T: RmlModelItem> {
    inner: Arc<Mutex<RmlModelInner<T>>>,
}

impl<T: RmlModelItem> Clone for RmlModel<T> {
    fn clone(&self) -> Self {
        Self { inner: Arc::clone(&self.inner) }
    }
}

impl<T: RmlModelItem> RmlModel<T> {
    /// `template_id` is the base id of the Repeater template node
    /// (e.g. `"todo_row"` for nodes `"todo_row_0"`, `"todo_row_1"`, …).
    pub fn new(template_id: impl Into<String>) -> Self {
        Self {
            inner: Arc::new(Mutex::new(RmlModelInner {
                keys: Vec::new(),
                next_key: 0,
                template_id: template_id.into(),
                create_fn: None,
                delete_fn: None,
                _phantom: PhantomData,
            })),
        }
    }

    /// Register the generated create/delete helpers.
    /// Call from `on_ready` where those functions are in scope.
    pub fn set_fns(
        &self,
        create_fn: fn(&mut RmlEngine, u32) -> u32,
        delete_fn: fn(&mut RmlEngine, u32),
    ) {
        let mut g = self.inner.lock().unwrap();
        g.create_fn = Some(create_fn);
        g.delete_fn = Some(delete_fn);
    }

    /// Add an item. Creates the Repeater node immediately.
    /// Returns the stable key (== `$.node.index` in the template).
    pub fn push(&self, engine: &mut RmlEngine, item: T) -> u32 {
        let (key, create_fn, node_id) = {
            let mut g = self.inner.lock().unwrap();
            let key = g.next_key;
            g.next_key += 1;
            g.keys.push(key);
            let create_fn = g.create_fn.expect("RmlModel: call set_fns before push");
            let node_id = format!("{}_{}", g.template_id, key);
            (key, create_fn, node_id)
        };
        create_fn(engine, key);
        item.write_to_engine(engine, &node_id);
        key
    }

    /// Remove an item by key. Deletes the Repeater node immediately.
    pub fn remove(&self, engine: &mut RmlEngine, key: u32) {
        let (found, delete_fn) = {
            let mut g = self.inner.lock().unwrap();
            let found = g.keys.contains(&key);
            if found { g.remove_key(key); }
            (found, g.delete_fn.expect("RmlModel: call set_fns before remove"))
        };
        if found { delete_fn(engine, key); }
    }

    /// Replace an item's data and re-write its properties immediately.
    pub fn update(&self, engine: &mut RmlEngine, key: u32, item: T) {
        let (found, node_id) = {
            let g = self.inner.lock().unwrap();
            (g.keys.contains(&key), format!("{}_{}", g.template_id, key))
        };
        if found { item.write_to_engine(engine, &node_id); }
    }

    /// Read one item's current state from the engine.
    /// Always fresh — reflects any UI changes made via `$.node.prop = ...`.
    pub fn get(&self, engine: &RmlEngine, key: u32) -> Option<T> {
        let (found, node_id) = {
            let g = self.inner.lock().unwrap();
            (g.keys.contains(&key), format!("{}_{}", g.template_id, key))
        };
        if found { Some(T::read_from_engine(engine, &node_id)) } else { None }
    }

    /// Iterate all items, reading fresh state from the engine.
    pub fn iter(&self, engine: &RmlEngine) -> Vec<(u32, T)> {
        let (keys, template_id) = {
            let g = self.inner.lock().unwrap();
            (g.keys.clone(), g.template_id.clone())
        };
        keys.into_iter()
            .map(|key| {
                let node_id = format!("{}_{}", template_id, key);
                (key, T::read_from_engine(engine, &node_id))
            })
            .collect()
    }

    pub fn keys(&self) -> Vec<u32> {
        self.inner.lock().unwrap().keys.clone()
    }

    pub fn len(&self) -> usize {
        self.inner.lock().unwrap().keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.lock().unwrap().keys.is_empty()
    }
}

// ---------------------------------------------------------------------------
// Engine-side attachment (type-erased)
// ---------------------------------------------------------------------------

pub(crate) struct AttachedModelRef {
    /// Remove a key from the model (no engine call) — used by engine.model_remove.
    pub erased_remove: Box<dyn Fn(u32) + Send + Sync>,
    /// Delete the Repeater node from the engine.
    pub delete_fn: fn(&mut RmlEngine, u32),
}

impl AttachedModelRef {
    pub fn new<T: RmlModelItem>(
        model: RmlModel<T>,
        delete_fn: fn(&mut RmlEngine, u32),
    ) -> Self {
        Self {
            erased_remove: Box::new(move |key| {
                model.inner.lock().unwrap().remove_key(key);
            }),
            delete_fn,
        }
    }
}
