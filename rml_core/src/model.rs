use crate::{AbstractValue, RmlEngine};

// ── Virtual view (ListView pool) ─────────────────────────────────────────────

pub(crate) struct VirtualView {
    pub actual_model: String,
    pub pool_model: String,
    pub template_root: String,
    pub pool_size: usize,
    pub item_height: f32,
    pub roles: Vec<String>,
    pub first_row: usize,
    // Grid extension — zero-initialised for 1-D lists
    pub item_width: f32,
    pub pool_cols: usize,
    pub last_x: f32,
    pub last_y: f32,
}

/// Fixed-count stub model backing a virtual pool.
/// Data is pushed directly by `virtual_list_scroll`; `data()` is never called.
pub(crate) struct FixedCountModel(pub usize);

impl RmlTableModel for FixedCountModel {
    fn row_count(&self) -> usize { self.0 }
    fn col_count(&self) -> usize { 1 }
    fn data(&self, _r: usize, _c: usize, _role: &str) -> AbstractValue { AbstractValue::Null }
}

/// Trait for 2-D (table) or 1-D (list) model data sources.
///
/// For a 1-D list: `col_count() = 1`, `data(row, 0, role)`.
/// For a 2-D table: the engine creates `row_count * col_count` nodes;
///   built-in roles "row" and "col" are injected automatically.
pub trait RmlTableModel: 'static {
    fn row_count(&self) -> usize;
    fn col_count(&self) -> usize;
    fn data(&self, row: usize, col: usize, role: &str) -> AbstractValue;
    fn set_data(&mut self, _row: usize, _col: usize, _role: &str, _value: AbstractValue) -> bool { false }
    /// Append a new row (1-D list only). Called by `engine.model_insert_row`.
    fn insert_row(&mut self, _at: usize, _roles: &[(&str, AbstractValue)]) -> bool { false }
    /// Remove a row (1-D list only). Called by `engine.model_remove_row`.
    fn remove_row(&mut self, _row: usize) -> bool { false }
    fn header_data(&self, _section: usize, _horizontal: bool, _role: &str) -> AbstractValue {
        AbstractValue::Null
    }
}

// ── Internal engine storage ───────────────────────────────────────────────────

#[derive(Clone)]
pub(crate) struct ModelView {
    pub template_id: String,
    pub create_fn: fn(&mut RmlEngine, u32) -> u32,
    pub delete_fn: fn(&mut RmlEngine, u32),
    pub roles: Vec<String>,
}

pub(crate) struct StoredModel {
    pub kind: Option<Box<dyn RmlTableModel>>,
    pub views: Vec<ModelView>,
    pub keys: Vec<u32>,
    pub next_key: u32,
}

impl StoredModel {
    pub fn new_pending() -> Self {
        Self { kind: None, views: Vec::new(), keys: Vec::new(), next_key: 0 }
    }
}
