use crate::RmlEngine;

// ---------------------------------------------------------------------------
// Trait
// ---------------------------------------------------------------------------

pub trait RmlModelItem: 'static {
    fn write_to_engine(&self, engine: &mut RmlEngine, node_id: &str);
    fn read_from_engine(engine: &RmlEngine, node_id: &str) -> Self;
}

// ---------------------------------------------------------------------------
// Per-view wiring (one Repeater consuming the model)
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub(crate) struct ModelView {
    pub template_id: String,
    pub create_fn: fn(&mut RmlEngine, u32) -> u32,
    pub delete_fn: fn(&mut RmlEngine, u32),
}

// ---------------------------------------------------------------------------
// The model itself (independent of any Repeater)
// ---------------------------------------------------------------------------

pub(crate) struct AttachedModel {
    pub keys: Vec<u32>,
    pub next_key: u32,
    /// One entry per Repeater view that consumes this model.
    pub views: Vec<ModelView>,
}

impl AttachedModel {
    pub fn new() -> Self {
        Self { keys: Vec::new(), next_key: 0, views: Vec::new() }
    }
}
