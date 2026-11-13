use crate::RmlEngine;

/// Implemented by types that can write their fields as RML node properties.
/// Use `#[derive(RmlModelItem)]` from rml_macros when field names match property names.
pub trait RmlModelItem: Send + Sync + 'static {
    fn write_to_engine(&self, engine: &mut RmlEngine, node_id: &str);
}

enum ModelOp {
    Insert(u32),
    Remove(u32),
    Update(u32),
}

/// A reactive list model that drives a Repeater.
///
/// Items have stable keys (u32) assigned on `push`. The key matches the
/// number suffix in the Repeater node name (e.g. "todo_row_2" → key 2),
/// which is also the value of `$.node.index` inside the template.
///
/// # Setup
/// Because `{repeater}_create_item` / `{repeater}_delete_item` are generated
/// inside the `rml!` block, they must be registered via `set_fns` in an
/// `on_ready` callback before the first `sync` call:
///
/// ```ignore
/// on_ready: {
///     model.set_fns(todos_create_item, todos_delete_item);
/// }
/// ```
///
/// Then call `model.sync(&mut engine)` once per frame.
pub struct RmlModel<T: RmlModelItem> {
    items: Vec<(u32, T)>,
    next_key: u32,
    ops: Vec<ModelOp>,
    template_id: String,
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
            ops: Vec::new(),
            template_id: template_id.into(),
            create_fn: None,
            delete_fn: None,
        }
    }

    /// Register the Repeater's generated create/delete functions.
    /// Call this from an `on_ready` block where those functions are in scope.
    pub fn set_fns(
        &mut self,
        create_fn: fn(&mut RmlEngine, u32) -> u32,
        delete_fn: fn(&mut RmlEngine, u32),
    ) {
        self.create_fn = Some(create_fn);
        self.delete_fn = Some(delete_fn);
    }

    /// Append an item. Returns its stable key (== `$.node.index` in the template).
    pub fn push(&mut self, item: T) -> u32 {
        let key = self.next_key;
        self.next_key += 1;
        self.items.push((key, item));
        self.ops.push(ModelOp::Insert(key));
        key
    }

    /// Remove the item with the given key.
    /// Also callable from outside the template to sync after a direct engine deletion.
    pub fn remove(&mut self, key: u32) {
        if let Some(pos) = self.items.iter().position(|(k, _)| *k == key) {
            self.items.remove(pos);
            self.ops.push(ModelOp::Remove(key));
        }
    }

    /// Replace an item's data and re-write its engine properties on the next sync.
    pub fn update(&mut self, key: u32, item: T) {
        if let Some((_, existing)) = self.items.iter_mut().find(|(k, _)| *k == key) {
            *existing = item;
            self.ops.push(ModelOp::Update(key));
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

    /// Flush all pending operations to the engine.
    /// Panics if `set_fns` has not been called yet.
    pub fn sync(&mut self, engine: &mut RmlEngine) {
        let create_fn = self.create_fn.expect("RmlModel: call set_fns before sync");
        let delete_fn = self.delete_fn.expect("RmlModel: call set_fns before sync");

        for op in std::mem::take(&mut self.ops) {
            match op {
                ModelOp::Insert(key) => {
                    create_fn(engine, key);
                    if let Some((_, item)) = self.items.iter().find(|(k, _)| *k == key) {
                        let node_id = format!("{}_{}", self.template_id, key);
                        item.write_to_engine(engine, &node_id);
                    }
                }
                ModelOp::Remove(key) => {
                    delete_fn(engine, key);
                }
                ModelOp::Update(key) => {
                    if let Some((_, item)) = self.items.iter().find(|(k, _)| *k == key) {
                        let node_id = format!("{}_{}", self.template_id, key);
                        item.write_to_engine(engine, &node_id);
                    }
                }
            }
        }
    }
}
