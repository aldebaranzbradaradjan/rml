use crate::{AbstractValue, NodeId, RmlEngine};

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

/// The widths of the columns of a virtual grid: those given, in order, and the same width for
/// the others. Written `"200,,90"`: an empty field (or one that is no width) is a column of
/// the common width.
#[derive(Clone, Debug, PartialEq)]
pub struct GridColumns {
    widths: Vec<Option<f32>>,
    common: f32,
}

impl GridColumns {
    pub fn new(widths: &str, common: f32) -> Self {
        let width = |field: &str| field.trim().parse::<f32>().ok().filter(|w| *w > 0.0 && w.is_finite());
        let widths = if widths.is_empty() { Vec::new() } else { widths.split(',').map(width).collect() };
        Self { widths, common }
    }

    pub fn width(&self, col: usize) -> f32 {
        self.widths.get(col).copied().flatten().unwrap_or(self.common)
    }

    /// Where column `col` starts; that of the column after the last: the width of them all.
    pub fn x(&self, col: usize) -> f32 {
        let given = col.min(self.widths.len());
        (0..given).map(|c| self.width(c)).sum::<f32>() + (col - given) as f32 * self.common
    }

    /// The column at `x`.
    pub fn at(&self, x: f32) -> usize {
        let mut start = 0.0;
        for col in 0..self.widths.len() {
            let end = start + self.width(col);
            if x < end {
                return col;
            }
            start = end;
        }
        self.widths.len() + ((x - start) / self.common).max(0.0) as usize
    }

    /// How many columns in a row it takes to fill `width`, at most (where they are the
    /// narrowest).
    pub fn to_fill(&self, width: f32) -> usize {
        let from = |first: usize| {
            let (mut col, mut filled) = (first, 0.0);
            while filled < width && col < self.widths.len() {
                filled += self.width(col);
                col += 1;
            }
            col - first + ((width - filled) / self.common).ceil().max(0.0) as usize
        };
        (0..=self.widths.len()).map(from).max().unwrap_or(0)
    }

    /// The first `count` columns made to take `width` together: each has the width given here,
    /// or else its width in `wanted`, and column `fill` takes what is left, at least
    /// 80 pixels ([`Self::MIN`] when all the others are given: the user chose so). When the
    /// others leave less than that, the widest are cut.
    pub fn fitted(&self, wanted: &GridColumns, count: usize, fill: usize, width: f32) -> GridColumns {
        let mut widths: Vec<f32> = (0..count)
            .map(|col| self.widths.get(col).copied().flatten().unwrap_or_else(|| wanted.width(col)).ceil())
            .collect();
        let width = width.floor();
        let given = |col: usize| self.widths.get(col).copied().flatten().is_some();
        let least = if (0..count).all(|col| col == fill || given(col)) { Self::MIN } else { 80.0 };
        // The narrowest first: each takes at most an equal part of what those before it left.
        let mut others: Vec<usize> = (0..count).filter(|col| *col != fill).collect();
        others.sort_by(|a, b| widths[*a].total_cmp(&widths[*b]));
        let mut left = (width - least).max(0.0);
        for (done, &col) in others.iter().enumerate() {
            let part = (left / (others.len() - done) as f32).floor();
            widths[col] = widths[col].min(part).max(1.0);
            left -= widths[col];
        }
        if let Some(filled) = widths.get_mut(fill) {
            *filled = (left + least).min(width).max(1.0);
        }
        GridColumns { widths: widths.into_iter().map(Some).collect(), common: self.common }
    }

    /// The least width the user can give to a column.
    pub const MIN: f32 = 24.0;

    pub fn set_width(&mut self, col: usize, width: f32) {
        if self.widths.len() <= col {
            self.widths.resize(col + 1, None);
        }
        self.widths[col] = Some(width);
    }
}

impl std::fmt::Display for GridColumns {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let widths: Vec<String> = self.widths.iter().map(|w| w.map_or(String::new(), |w| w.to_string())).collect();
        write!(f, "{}", widths.join(","))
    }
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
    /// The Repeater: the view goes with it.
    pub repeater: Option<NodeId>,
    pub template_id: String,
    /// The suffix of the items around the Repeater ("" outside any): `0` for a Repeater in
    /// item 0 of another, `0_2` one level deeper. Given back to `create_fn` and `delete_fn`.
    pub prefix: String,
    pub create_fn: RepeaterItemFn,
    pub delete_fn: fn(&mut RmlEngine, &str, u32),
    pub roles: Vec<String>,
}

/// Creates item `key` of a Repeater, given the suffix of the items around it (see
/// [`ModelView::prefix`]). Generated by the macro.
pub type RepeaterItemFn = fn(&mut RmlEngine, &str, u32) -> u32;

pub(crate) struct StoredModel {
    pub kind: Option<Box<dyn RmlTableModel>>,
    pub views: Vec<ModelView>,
    pub keys: Vec<u32>,
    pub next_key: u32,
    /// The number of the last change, and the last changes with their numbers: what a view
    /// that keeps rows of its own (TextEdit) reads to follow the model.
    pub generation: u64,
    pub history: std::collections::VecDeque<(u64, ModelChange)>,
    /// The model, shared with the proxies on it (`kind` reads it then).
    pub cell: Option<crate::proxy::SourceCell>,
}

/// How many changes a model keeps: a view further behind starts again from the whole model.
const HISTORY: usize = 1024;

impl StoredModel {
    pub fn new_pending() -> Self {
        Self { kind: None, views: Vec::new(), keys: Vec::new(), next_key: 0, generation: 0, history: Default::default(), cell: None }
    }

    /// Note a change: its number.
    pub fn record(&mut self, change: ModelChange) -> u64 {
        self.generation += 1;
        if change == ModelChange::Reset {
            self.history.clear();
        }
        self.history.push_back((self.generation, change));
        if self.history.len() > HISTORY {
            self.history.pop_front();
        }
        self.generation
    }

    /// The changes after number `since`, in order; None when they are no longer all known
    /// (the whole model is then to be read again).
    pub fn changes_since(&self, since: u64) -> Option<Vec<ModelChange>> {
        if since == self.generation {
            return Some(Vec::new());
        }
        let first = self.history.front().map_or(self.generation + 1, |(g, _)| *g);
        if since + 1 < first || since > self.generation {
            return None;
        }
        Some(self.history.iter().filter(|(g, _)| *g > since).map(|(_, c)| *c).collect())
    }
}

/// A change of the rows of a model ([`crate::RmlEngine::model_changes_since`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelChange {
    /// Anything may have changed: everything is to be read again.
    Reset,
    /// `count` rows inserted before row `at` (the rows from `at` on moved down).
    Inserted { at: usize, count: usize },
    /// `count` rows from row `at` removed.
    Removed { at: usize, count: usize },
    /// `count` rows from row `at` changed, in place.
    Changed { at: usize, count: usize },
}

#[cfg(test)]
mod tests {
    use super::GridColumns;
    use super::{ModelChange, StoredModel};

    #[test]
    fn a_model_keeps_its_last_changes() {
        let mut model = StoredModel::new_pending();
        let start = model.generation;
        model.record(ModelChange::Inserted { at: 0, count: 2 });
        let middle = model.record(ModelChange::Changed { at: 1, count: 1 });
        assert_eq!(
            model.changes_since(start),
            Some(vec![ModelChange::Inserted { at: 0, count: 2 }, ModelChange::Changed { at: 1, count: 1 }])
        );
        assert_eq!(model.changes_since(middle), Some(vec![]));
        // A reset forgets what was before it.
        model.record(ModelChange::Reset);
        assert_eq!(model.changes_since(start), None);
        assert_eq!(model.changes_since(middle), Some(vec![ModelChange::Reset]));
        // Too far behind: everything again.
        for _ in 0..2000 {
            model.record(ModelChange::Changed { at: 0, count: 1 });
        }
        assert_eq!(model.changes_since(middle), None);
    }

    #[test]
    fn the_columns_of_a_grid_have_their_widths() {
        let mut columns = GridColumns::new("200,,x,30", 100.0);
        assert_eq!((0..5).map(|c| columns.width(c)).collect::<Vec<_>>(), [200.0, 100.0, 100.0, 30.0, 100.0]);
        assert_eq!([0, 1, 3, 4, 6].map(|c| columns.x(c)), [0.0, 200.0, 400.0, 430.0, 630.0]);
        assert_eq!([0.0, 199.0, 200.0, 429.0, 430.0, 635.0].map(|x| columns.at(x)), [0, 0, 1, 3, 4, 6]);
        // Column 3 and two others.
        assert_eq!(columns.to_fill(220.0), 3);
        columns.set_width(5, 50.0);
        assert_eq!(columns.to_string(), "200,,,30,,50");
        // Fitted: column 1 takes what is left.
        let given = GridColumns::new("50", 100.0);
        let wanted = GridColumns::new("70,300,60.5,140", 100.0);
        assert_eq!(given.fitted(&wanted, 4, 1, 500.4).to_string(), "50,249,61,140");
        // Too narrow: the widest of the others are cut.
        assert_eq!(given.fitted(&wanted, 4, 1, 280.0).to_string(), "50,80,61,89");
        assert_eq!(given.fitted(&wanted, 4, 1, 230.0).to_string(), "50,80,50,50");
        // All given but the one that fills: it goes under 80.
        let given = GridColumns::new("50,,60,140", 100.0);
        assert_eq!(given.fitted(&wanted, 4, 1, 280.0).to_string(), "50,30,60,140");
        assert_eq!(given.fitted(&wanted, 4, 1, 254.0).to_string(), "50,24,60,120");
        // All the same.
        let same = GridColumns::new("", 90.0);
        assert_eq!((same.x(3), same.at(185.0), same.to_fill(1018.0)), (270.0, 2, 12));
        assert_eq!(same.to_string(), "");
    }
}

/// A list of texts, as a model of one column whose role `label` is the text: the items of a
/// ComboBox.
pub struct LabelModel(pub Vec<String>);

impl RmlTableModel for LabelModel {
    fn row_count(&self) -> usize {
        self.0.len()
    }

    fn col_count(&self) -> usize {
        1
    }

    fn data(&self, row: usize, _col: usize, role: &str) -> AbstractValue {
        match (role, self.0.get(row)) {
            ("label" | "display", Some(text)) => AbstractValue::String(text.clone()),
            _ => AbstractValue::Null,
        }
    }
}
