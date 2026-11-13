use crate::RmlEngine;

// ---------------------------------------------------------------------------
// Trait
// ---------------------------------------------------------------------------

/// A type whose fields map 1-to-1 with RML node properties.
/// Use `#[derive(RmlModelItem)]` from rml_macros — it generates both
/// `write_to_engine` and `read_from_engine` from the struct's field names.
pub trait RmlModelItem: 'static {
    fn write_to_engine(&self, engine: &mut RmlEngine, node_id: &str);
    fn read_from_engine(engine: &RmlEngine, node_id: &str) -> Self;
}

// ---------------------------------------------------------------------------
// Engine-side storage (plain struct, no Arc/closure)
// ---------------------------------------------------------------------------

pub(crate) struct AttachedModel {
    pub keys: Vec<u32>,
    pub next_key: u32,
    pub template_id: String,
    pub create_fn: fn(&mut RmlEngine, u32) -> u32,
    pub delete_fn: fn(&mut RmlEngine, u32),
}

impl AttachedModel {
    pub fn new(
        template_id: impl Into<String>,
        create_fn: fn(&mut RmlEngine, u32) -> u32,
        delete_fn: fn(&mut RmlEngine, u32),
    ) -> Self {
        Self {
            keys: Vec::new(),
            next_key: 0,
            template_id: template_id.into(),
            create_fn,
            delete_fn,
        }
    }
}
