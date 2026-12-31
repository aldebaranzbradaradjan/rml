//! Proxy models: a model that shows the rows of another one (its source), filtered and
//! sorted, without copying them.
//!
//! The proxy keeps, for each of its rows, the row of the source it shows. Its data, and the
//! writes made through it, go to that row. When the source changes, the proxy tests only the
//! rows changed, inserted or removed, and its views get changes as fine-grained as those of
//! the source: a row that stays in place is changed, one that enters the filter is
//! inserted, one that leaves it is removed, one whose sort key changed moves. When what the
//! filter or the sort reads changes otherwise (`$.search.text`), the proxy tests every row
//! again and compares its new rows with the old ones: only the rows that come and go are
//! inserted and removed (or, past a few runs of them, the views start again).
//!
//! The source is shared, not moved: the engine keeps it in a cell that both its own entry
//! and the proxy read. A shared model (threads) is read under its lock, as before.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

use crate::binding::BindingId;
use crate::model::{ModelChange, RmlTableModel};
use crate::{AbstractValue, RmlEngine};

/// The rules of a proxy model attached from Rust ([`RmlEngine::attach_proxy_model`]).
pub trait RmlProxy: 'static {
    /// Whether row `row` of `source` is shown.
    fn accepts(&self, source: &dyn RmlTableModel, row: usize) -> bool {
        let _ = (source, row);
        true
    }

    /// The order of rows `a` and `b` of `source`: `Equal` keeps the order of the source
    /// (the default: no sort).
    fn compare(&self, source: &dyn RmlTableModel, a: usize, b: usize) -> Ordering {
        let _ = (source, a, b);
        Ordering::Equal
    }
}

/// The filter of a `ProxyModel` of RML: whether row `row` of its source is shown.
pub type RmlFilterFn = fn(&mut RmlEngine, usize) -> bool;
/// The sort of a `ProxyModel` of RML: the key of row `row` of its source.
pub type RmlSortFn = fn(&mut RmlEngine, usize) -> SortKey;

/// A sort key: numbers, texts, booleans, tuples of them, and [`std::cmp::Reverse`] for a
/// part sorted the other way. Numbers are ordered by `total_cmp`; keys of different kinds
/// by their kind.
#[derive(Clone, Debug)]
pub enum SortKey {
    None,
    Bool(bool),
    Number(f64),
    Text(String),
    Tuple(Vec<SortKey>),
    Reverse(Box<SortKey>),
}

impl SortKey {
    fn rank(&self) -> u8 {
        match self {
            SortKey::None => 0,
            SortKey::Bool(_) => 1,
            SortKey::Number(_) => 2,
            SortKey::Text(_) => 3,
            SortKey::Tuple(_) => 4,
            SortKey::Reverse(_) => 5,
        }
    }
}

impl Ord for SortKey {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (SortKey::Bool(a), SortKey::Bool(b)) => a.cmp(b),
            (SortKey::Number(a), SortKey::Number(b)) => a.total_cmp(b),
            (SortKey::Text(a), SortKey::Text(b)) => a.cmp(b),
            (SortKey::Tuple(a), SortKey::Tuple(b)) => a.cmp(b),
            (SortKey::Reverse(a), SortKey::Reverse(b)) => b.cmp(a),
            _ => self.rank().cmp(&other.rank()),
        }
    }
}

impl PartialOrd for SortKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for SortKey {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for SortKey {}

/// What can be a sort key (`sort:` of a `ProxyModel`).
pub trait IntoSortKey {
    fn into_sort_key(self) -> SortKey;
}

impl IntoSortKey for SortKey {
    fn into_sort_key(self) -> SortKey {
        self
    }
}

macro_rules! number_keys {
    ($($t:ty),*) => {$(
        impl IntoSortKey for $t {
            fn into_sort_key(self) -> SortKey {
                SortKey::Number(self as f64)
            }
        }
    )*};
}
number_keys!(f32, f64, i8, i16, i32, i64, isize, u8, u16, u32, u64, usize);

impl IntoSortKey for bool {
    fn into_sort_key(self) -> SortKey {
        SortKey::Bool(self)
    }
}

impl IntoSortKey for String {
    fn into_sort_key(self) -> SortKey {
        SortKey::Text(self)
    }
}

impl IntoSortKey for &str {
    fn into_sort_key(self) -> SortKey {
        SortKey::Text(self.to_string())
    }
}

impl IntoSortKey for &String {
    fn into_sort_key(self) -> SortKey {
        SortKey::Text(self.clone())
    }
}

impl IntoSortKey for AbstractValue {
    fn into_sort_key(self) -> SortKey {
        match self {
            AbstractValue::Number(n) => SortKey::Number(n as f64),
            AbstractValue::Bool(b) => SortKey::Bool(b),
            AbstractValue::String(s) => SortKey::Text(s),
            AbstractValue::Null => SortKey::None,
            other => SortKey::Text(other.to_string()),
        }
    }
}

impl<T: IntoSortKey> IntoSortKey for std::cmp::Reverse<T> {
    fn into_sort_key(self) -> SortKey {
        SortKey::Reverse(Box::new(self.0.into_sort_key()))
    }
}

macro_rules! tuple_keys {
    ($(($($t:ident $i:tt),*)),*) => {$(
        impl<$($t: IntoSortKey),*> IntoSortKey for ($($t,)*) {
            fn into_sort_key(self) -> SortKey {
                SortKey::Tuple(vec![$(self.$i.into_sort_key()),*])
            }
        }
    )*};
}
tuple_keys!((A 0, B 1), (A 0, B 1, C 2), (A 0, B 1, C 2, D 3));

// ── The models the engine holds ──────────────────────────────────────────────

/// A model shared by its own entry and the proxies on it.
pub(crate) type SourceCell = Rc<RefCell<Box<dyn RmlTableModel>>>;

/// The entry of a source: the model, in its cell.
pub(crate) struct SourceAdapter(pub SourceCell);

impl RmlTableModel for SourceAdapter {
    fn row_count(&self) -> usize {
        self.0.borrow().row_count()
    }
    fn col_count(&self) -> usize {
        self.0.borrow().col_count()
    }
    fn data(&self, row: usize, col: usize, role: &str) -> AbstractValue {
        self.0.borrow().data(row, col, role)
    }
    fn set_data(&mut self, row: usize, col: usize, role: &str, value: AbstractValue) -> bool {
        self.0.borrow_mut().set_data(row, col, role, value)
    }
    fn insert_row(&mut self, at: usize, roles: &[(&str, AbstractValue)]) -> bool {
        self.0.borrow_mut().insert_row(at, roles)
    }
    fn remove_row(&mut self, row: usize) -> bool {
        self.0.borrow_mut().remove_row(row)
    }
    fn header_data(&self, section: usize, horizontal: bool, role: &str) -> AbstractValue {
        self.0.borrow().header_data(section, horizontal, role)
    }
}

/// What a proxy and its entry share: the source (none before it is attached) and the rows.
#[derive(Default)]
pub(crate) struct ProxyRows {
    pub source: RefCell<Option<SourceCell>>,
    /// The row of the source each row shows. `usize::MAX` for a row on its way out.
    pub map: RefCell<Vec<usize>>,
}

impl ProxyRows {
    fn source_row(&self, row: usize) -> Option<usize> {
        self.map.borrow().get(row).copied()
    }

    fn with_source<R>(&self, default: R, f: impl FnOnce(&dyn RmlTableModel) -> R) -> R {
        match &*self.source.borrow() {
            Some(cell) => f(&**cell.borrow()),
            None => default,
        }
    }
}

/// The entry of a proxy: its rows, read in the source.
pub(crate) struct ProxyAdapter(pub Rc<ProxyRows>);

impl RmlTableModel for ProxyAdapter {
    fn row_count(&self) -> usize {
        self.0.map.borrow().len()
    }
    fn col_count(&self) -> usize {
        self.0.with_source(1, |m| m.col_count())
    }
    fn data(&self, row: usize, col: usize, role: &str) -> AbstractValue {
        let Some(source_row) = self.0.source_row(row) else { return AbstractValue::Null };
        // A row of the source the proxy hasn't followed yet (a thread's change, noted at
        // the next frame) is no row.
        self.0.with_source(AbstractValue::Null, |m| {
            if source_row < m.row_count() { m.data(source_row, col, role) } else { AbstractValue::Null }
        })
    }
    fn set_data(&mut self, row: usize, col: usize, role: &str, value: AbstractValue) -> bool {
        let Some(source_row) = self.0.source_row(row) else { return false };
        match &*self.0.source.borrow() {
            Some(cell) => {
                let mut model = cell.borrow_mut();
                source_row < model.row_count() && model.set_data(source_row, col, role, value)
            }
            None => false,
        }
    }
    fn header_data(&self, section: usize, horizontal: bool, role: &str) -> AbstractValue {
        // The rows of the headers are those of the proxy.
        let section = if horizontal { Some(section) } else { self.0.source_row(section) };
        match section {
            Some(section) => self.0.with_source(AbstractValue::Null, |m| m.header_data(section, horizontal, role)),
            None => AbstractValue::Null,
        }
    }
}

// ── The proxies of the engine ────────────────────────────────────────────────

pub(crate) enum Rule {
    Rust(Box<dyn RmlProxy>),
    Rml { filter: Option<RmlFilterFn>, sort: Option<RmlSortFn> },
}

pub(crate) struct Proxy {
    pub source: String,
    rule: Rule,
    pub rows: Rc<ProxyRows>,
    /// The sort key of each row of the source (an RML sort), `None` for a row not shown.
    keys: Vec<Option<SortKey>>,
    descending: bool,
    /// The generation of the source the rows follow.
    seen: u64,
    /// The binding that tests every row again when what the filter reads changes (RML).
    binding: Option<BindingId>,
    /// Whether the last evaluation of the binding ran the filter or the sort (else it read
    /// nothing, and a row of the source arriving makes it run again).
    tracked: bool,
}

/// Past this many runs of rows inserted or removed, the views of a proxy start again.
const MAX_RUNS: usize = 32;
/// Past this many rows of the source changed or inserted at once, the proxy tests every row.
const MAX_ROWS: usize = 256;

impl Proxy {
    fn sorts(&self) -> bool {
        match &self.rule {
            Rule::Rust(_) => true,
            Rule::Rml { sort, .. } => sort.is_some(),
        }
    }
}

impl RmlEngine {
    /// Attach `name`, a proxy of model `source`: the rows `proxy` accepts, in its order. The
    /// source may be attached later (or again): the proxy follows it. Reads and writes of the
    /// proxy go to the source (`model_set_cell`, `model_remove_row`, `model_notify_cell`…;
    /// `model_insert_row` adds the row to the source, shown if it is accepted); see
    /// [`Self::proxy_source_row`]. When what `proxy` decides on changes, call
    /// [`Self::proxy_invalidate`].
    pub fn attach_proxy_model(&mut self, name: &str, source: &str, proxy: impl RmlProxy) {
        self.attach_proxy(name, source, Rule::Rust(Box::new(proxy)));
        self.proxy_invalidate(name);
    }

    /// The `ProxyModel` node `name` of RML (generated by `rml!`): proxy of `source`, its rows
    /// tested again whenever what `filter` or `sort` read changes.
    #[doc(hidden)]
    pub fn attach_proxy_rml(&mut self, name: &str, source: &str, filter: Option<RmlFilterFn>, sort: Option<RmlSortFn>) {
        self.attach_proxy(name, source, Rule::Rml { filter, sort });
        let owned = name.to_string();
        let binding = self.bind_property_of_node(name, "__proxy", move |engine: &mut RmlEngine| {
            AbstractValue::Number(engine.proxy_refresh(&owned) as f32)
        });
        if let Some(proxy) = self.proxies.get_mut(name) {
            proxy.binding = binding;
        }
        if binding.is_none() {
            self.proxy_invalidate(name);
        }
    }

    fn attach_proxy(&mut self, name: &str, source: &str, rule: Rule) {
        if name == source {
            eprintln!("rml: the proxy model `{name}` is its own source");
            return;
        }
        let rows = Rc::new(ProxyRows { source: RefCell::new(self.source_cell(source)), map: Default::default() });
        self.proxies.remove(name);
        self.attach_model(name, Box::new(ProxyAdapter(rows.clone())));
        let seen = self.model_generation(source);
        let proxy = Proxy {
            source: source.to_string(),
            rule,
            rows,
            keys: Vec::new(),
            descending: false,
            seen,
            binding: None,
            tracked: false,
        };
        self.proxies.insert(name.to_string(), proxy);
    }

    /// The cell of model `name`, made now if it has none: None when it isn't attached.
    fn source_cell(&mut self, name: &str) -> Option<SourceCell> {
        let entry = self.models.get_mut(name)?;
        if let Some(cell) = &entry.cell {
            return Some(cell.clone());
        }
        let model = entry.kind.take()?;
        let cell: SourceCell = Rc::new(RefCell::new(model));
        entry.kind = Some(Box::new(SourceAdapter(cell.clone())));
        entry.cell = Some(cell.clone());
        Some(cell)
    }

    /// Model `model`, attached as `name`: in the cell of `name` when proxies read it.
    pub(crate) fn source_model(&mut self, name: &str, model: Box<dyn RmlTableModel>) -> Box<dyn RmlTableModel> {
        if let Some(cell) = self.models.get(name).and_then(|m| m.cell.clone()) {
            *cell.borrow_mut() = model;
            return Box::new(SourceAdapter(cell));
        }
        if !self.proxies.values().any(|p| p.source == name) {
            return model;
        }
        let cell: SourceCell = Rc::new(RefCell::new(model));
        for proxy in self.proxies.values().filter(|p| p.source == name) {
            *proxy.rows.source.borrow_mut() = Some(cell.clone());
        }
        let entry = self.models.entry(name.to_string()).or_insert_with(crate::model::StoredModel::new_pending);
        entry.cell = Some(cell.clone());
        Box::new(SourceAdapter(cell))
    }

    /// Whether `name` is a proxy model.
    pub fn is_proxy_model(&self, name: &str) -> bool {
        self.proxies.contains_key(name)
    }

    /// The row of the source that row `row` of proxy `name` shows: `None` for no row (or
    /// no proxy).
    pub fn proxy_source_row(&self, name: &str, row: usize) -> Option<usize> {
        self.proxies.get(name)?.rows.source_row(row).filter(|&r| r != usize::MAX)
    }

    /// The row of proxy `name` that shows row `source_row` of its source: `None` when the
    /// filter leaves it out (or no proxy).
    pub fn proxy_row_of(&self, name: &str, source_row: usize) -> Option<usize> {
        self.proxies.get(name)?.rows.map.borrow().iter().position(|&r| r == source_row)
    }

    /// The source of proxy `name`, and the row of the source its row `row` shows.
    pub(crate) fn proxy_target(&self, name: &str, row: usize) -> Option<(String, Option<usize>)> {
        let proxy = self.proxies.get(name)?;
        Some((proxy.source.clone(), proxy.rows.source_row(row).filter(|&r| r != usize::MAX)))
    }

    /// Test every row of proxy `name` again: what its rules decide on changed.
    pub fn proxy_invalidate(&mut self, name: &str) {
        self.binds.begin();
        self.proxy_refresh(name);
        self.binds.end();
    }

    /// Test every row of proxy `name` again; its views follow. Its row count.
    pub(crate) fn proxy_refresh(&mut self, name: &str) -> usize {
        let Some(mut proxy) = self.proxies.remove(name) else { return 0 };
        if matches!(proxy.rule, Rule::Rml { .. }) {
            proxy.descending = self.get_bool_property_of_node(name, "sort_descending", false);
        }
        let generation = self.model_generation(&proxy.source);
        let in_step = proxy.seen == generation;
        proxy.seen = generation;
        let rows = self.source_rows(&proxy);
        // The source may have changed under the rows: their numbers are no longer those
        // of the source, the views start again.
        let new = self.proxy_compute(&mut proxy, rows);
        if matches!(proxy.rule, Rule::Rml { filter, sort } if filter.is_some() || sort.is_some()) {
            proxy.tracked = rows > 0;
        }
        let rows_shared = proxy.rows.clone();
        self.proxies.insert(name.to_string(), proxy);
        // What the views do is no business of the binding.
        self.binds.begin();
        if in_step {
            self.proxy_diff(name, &rows_shared, new);
        } else {
            *rows_shared.map.borrow_mut() = new;
            self.proxy_emit(name, ModelChange::Reset);
        }
        self.binds.end();
        let count = rows_shared.map.borrow().len();
        self.proxy_count(name, count);
        count
    }

    fn source_rows(&self, proxy: &Proxy) -> usize {
        proxy.rows.with_source(0, |m| m.row_count())
    }

    /// Whether row `row` of the source is shown, its sort key noted.
    fn proxy_test(&mut self, proxy: &mut Proxy, row: usize) -> bool {
        let accepted = match &proxy.rule {
            Rule::Rust(rule) => proxy.rows.with_source(false, |m| row < m.row_count() && rule.accepts(m, row)),
            Rule::Rml { filter, .. } => filter.map_or(true, |f| f(self, row)),
        };
        if let Rule::Rml { sort: Some(sort), .. } = proxy.rule {
            let key = accepted.then(|| sort(self, row));
            if proxy.keys.len() <= row {
                proxy.keys.resize(row + 1, None);
            }
            proxy.keys[row] = key;
        }
        accepted
    }

    /// The rows shown of a source of `rows` rows, in order.
    fn proxy_compute(&mut self, proxy: &mut Proxy, rows: usize) -> Vec<usize> {
        proxy.keys.clear();
        let mut shown: Vec<usize> = (0..rows).filter(|&row| self.proxy_test(proxy, row)).collect();
        if proxy.sorts() {
            shown.sort_by(|&a, &b| order(proxy, a, b));
        }
        shown
    }

    /// Where row `row` of the source goes among the rows shown (`row` not among them).
    fn proxy_place(&self, proxy: &Proxy, row: usize) -> usize {
        let map = proxy.rows.map.borrow();
        map.partition_point(|&other| order(proxy, other, row) == Ordering::Less)
    }

    /// Replace the rows of proxy `name` by `new`: the rows that went removed, those that
    /// came inserted, run by run; the views start again when the order changed, or past
    /// [`MAX_RUNS`] runs.
    fn proxy_diff(&mut self, name: &str, rows: &Rc<ProxyRows>, new: Vec<usize>) {
        let old = rows.map.borrow().clone();
        if old == new {
            return;
        }
        let size = old.iter().chain(&new).copied().max().map_or(0, |m| m + 1);
        let (mut in_old, mut in_new) = (vec![false; size], vec![false; size]);
        old.iter().for_each(|&r| in_old[r] = true);
        new.iter().for_each(|&r| in_new[r] = true);
        let kept_old = old.iter().filter(|&&r| in_new[r]);
        let kept_new = new.iter().filter(|&&r| in_old[r]);
        let removed = runs(old.iter().map(|&r| !in_new[r]));
        let inserted = runs(new.iter().map(|&r| !in_old[r]));
        if !kept_old.eq(kept_new) || removed.len() + inserted.len() > MAX_RUNS {
            *rows.map.borrow_mut() = new;
            return self.proxy_emit(name, ModelChange::Reset);
        }
        for &(at, count) in removed.iter().rev() {
            rows.map.borrow_mut().drain(at..at + count);
            self.proxy_emit(name, ModelChange::Removed { at, count });
        }
        for &(at, count) in &inserted {
            rows.map.borrow_mut().splice(at..at, new[at..at + count].iter().copied());
            self.proxy_emit(name, ModelChange::Inserted { at, count });
        }
    }

    /// The views of proxy `name` follow a change of its rows (and the proxies on it).
    fn proxy_emit(&mut self, name: &str, change: ModelChange) {
        self.model_rows_inner(name, change);
    }

    /// Give the `ProxyModel` node `name` its `count`.
    fn proxy_count(&mut self, name: &str, count: usize) {
        if self.arena.id_to_node_id.contains_key(name) {
            self.set_property_of_node(name, "count", AbstractValue::Number(count as f32));
        }
    }

    /// The proxies of model `name` follow its changes.
    pub(crate) fn proxies_follow(&mut self, name: &str) {
        if self.proxies.is_empty() {
            return;
        }
        let proxies: Vec<String> = (self.proxies.iter()).filter(|(_, p)| p.source == name).map(|(n, _)| n.clone()).collect();
        for proxy in proxies {
            self.proxy_sync(&proxy);
        }
    }

    /// Proxy `name` follows the changes of its source since it last did.
    fn proxy_sync(&mut self, name: &str) {
        let Some(proxy) = self.proxies.get(name) else { return };
        let generation = self.model_generation(&proxy.source);
        if proxy.seen == generation {
            return;
        }
        let changes = self.model_changes_since(&proxy.source, proxy.seen);
        // Nothing tested yet: the filter read nothing, the binding runs it now.
        let untracked = matches!(proxy.rule, Rule::Rml { .. }) && !proxy.tracked;
        let binding = proxy.binding;
        let changes = match changes {
            Some(changes) if !untracked && followable(&changes) => changes,
            _ => return self.proxy_restart(name, binding),
        };
        let Some(mut proxy) = self.proxies.remove(name) else { return };
        proxy.seen = generation;
        if matches!(proxy.rule, Rule::Rml { .. }) {
            proxy.descending = self.get_bool_property_of_node(name, "sort_descending", false);
        }
        let rows = proxy.rows.clone();
        // The filter is run for some rows: what it reads stays that of the binding.
        self.binds.begin();
        let mut whole = false;
        let mut emitted: Vec<ModelChange> = Vec::new();
        for change in changes {
            match change {
                ModelChange::Inserted { count, .. } | ModelChange::Changed { count, .. } if count > MAX_ROWS => {
                    whole = true;
                    break;
                }
                ModelChange::Inserted { at, count } => {
                    for row in rows.map.borrow_mut().iter_mut().filter(|r| **r >= at && **r != usize::MAX) {
                        *row += count;
                    }
                    if proxy.keys.len() >= at {
                        proxy.keys.splice(at..at, std::iter::repeat_n(None, count));
                    }
                    for row in at..at + count {
                        if self.proxy_test(&mut proxy, row) {
                            let place = self.proxy_place(&proxy, row);
                            rows.map.borrow_mut().insert(place, row);
                            emitted.push(ModelChange::Inserted { at: place, count: 1 });
                        }
                    }
                }
                ModelChange::Removed { at, count } => {
                    let end = at + count;
                    for row in rows.map.borrow_mut().iter_mut() {
                        if (at..end).contains(row) {
                            *row = usize::MAX;
                        } else if *row >= end && *row != usize::MAX {
                            *row -= count;
                        }
                    }
                    if proxy.keys.len() > at {
                        proxy.keys.drain(at..end.min(proxy.keys.len()));
                    }
                    let gone = runs(rows.map.borrow().iter().map(|&r| r == usize::MAX));
                    for &(at, count) in gone.iter().rev() {
                        rows.map.borrow_mut().drain(at..at + count);
                        emitted.push(ModelChange::Removed { at, count });
                    }
                }
                ModelChange::Changed { at, count } => {
                    for row in at..at + count {
                        let place = rows.map.borrow().iter().position(|&r| r == row);
                        let shown = self.proxy_test(&mut proxy, row);
                        match (place, shown) {
                            (Some(place), true) => {
                                rows.map.borrow_mut().remove(place);
                                let new_place = self.proxy_place(&proxy, row);
                                rows.map.borrow_mut().insert(place, row);
                                if new_place == place {
                                    emitted.push(ModelChange::Changed { at: place, count: 1 });
                                } else {
                                    rows.map.borrow_mut().remove(place);
                                    emitted.push(ModelChange::Removed { at: place, count: 1 });
                                    rows.map.borrow_mut().insert(new_place, row);
                                    emitted.push(ModelChange::Inserted { at: new_place, count: 1 });
                                }
                            }
                            (Some(place), false) => {
                                rows.map.borrow_mut().remove(place);
                                emitted.push(ModelChange::Removed { at: place, count: 1 });
                            }
                            (None, true) => {
                                let place = self.proxy_place(&proxy, row);
                                rows.map.borrow_mut().insert(place, row);
                                emitted.push(ModelChange::Inserted { at: place, count: 1 });
                            }
                            (None, false) => {}
                        }
                    }
                }
                ModelChange::Reset => unreachable!(),
            }
        }
        self.binds.end();
        self.proxies.insert(name.to_string(), proxy);
        if whole {
            return self.proxy_restart(name, binding);
        }
        if emitted.len() > MAX_RUNS {
            // From where the views are: the rows now, all again.
            self.binds.begin();
            self.proxy_emit(name, ModelChange::Reset);
            self.binds.end();
        } else {
            // The changes were made to the rows one after the other: the views follow them
            // in the same order, from the rows as they are at the end. Replayed on a copy so
            // that each one meets the rows it was made on.
            self.proxy_replay(name, &rows, emitted);
        }
        let count = rows.map.borrow().len();
        self.proxy_count(name, count);
    }

    /// Test every row of proxy `name` again, its views started again (its rows no longer
    /// follow the source): through its binding when it has one, what the filter reads noted.
    fn proxy_restart(&mut self, name: &str, binding: Option<BindingId>) {
        if let Some(proxy) = self.proxies.get_mut(name) {
            proxy.seen = u64::MAX;
        }
        match binding {
            Some(binding) if self.binds.contains(binding) => self.evaluate_binding(binding),
            _ => self.proxy_invalidate(name),
        }
    }

    /// The views of proxy `name` follow `changes`, made one after the other to its rows,
    /// which are now as `rows` holds them.
    fn proxy_replay(&mut self, name: &str, rows: &Rc<ProxyRows>, changes: Vec<ModelChange>) {
        if changes.is_empty() {
            return;
        }
        // Undo the changes on a copy to find the rows before each.
        let end = rows.map.borrow().clone();
        let mut states = vec![end.clone()];
        let mut current = end.clone();
        for change in changes.iter().rev() {
            match *change {
                ModelChange::Inserted { at, count } => {
                    current.drain(at..at + count);
                }
                ModelChange::Removed { at, count } => {
                    current.splice(at..at, std::iter::repeat_n(usize::MAX, count));
                }
                _ => {}
            }
            states.push(current.clone());
        }
        states.reverse();
        // states[i] is before change i, states[i + 1] after it.
        self.binds.begin();
        for (i, change) in changes.into_iter().enumerate() {
            *rows.map.borrow_mut() = states[i + 1].clone();
            self.proxy_emit(name, change);
        }
        self.binds.end();
        *rows.map.borrow_mut() = end;
    }
}

/// The order of rows `a` and `b` of the source in `proxy`: its sort, then the order of the
/// source.
fn order(proxy: &Proxy, a: usize, b: usize) -> Ordering {
    let by_sort = match &proxy.rule {
        Rule::Rust(rule) => proxy.rows.with_source(Ordering::Equal, |m| rule.compare(m, a, b)),
        Rule::Rml { sort: Some(_), .. } => {
            let key = |r: usize| proxy.keys.get(r).and_then(|k| k.as_ref());
            let by_key = key(a).cmp(&key(b));
            if proxy.descending { by_key.reverse() } else { by_key }
        }
        Rule::Rml { sort: None, .. } => Ordering::Equal,
    };
    by_sort.then(a.cmp(&b))
}

/// Whether the proxy can follow `changes` one by one. It tests the rows a change inserts or
/// changes in the source as it is now: no row may have moved after that change (inserted or
/// removed before it). A reset: everything again.
fn followable(changes: &[ModelChange]) -> bool {
    let mut moved_after = false;
    for change in changes.iter().rev() {
        match change {
            ModelChange::Reset => return false,
            ModelChange::Inserted { .. } if moved_after => return false,
            ModelChange::Changed { .. } if moved_after => return false,
            ModelChange::Inserted { .. } | ModelChange::Removed { .. } => moved_after = true,
            ModelChange::Changed { .. } => {}
        }
    }
    true
}

/// The runs of `true` in `flags`: (start, length), in order.
fn runs(flags: impl Iterator<Item = bool>) -> Vec<(usize, usize)> {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for (i, flag) in flags.enumerate() {
        if !flag {
            continue;
        }
        match runs.last_mut() {
            Some((start, len)) if *start + *len == i => *len += 1,
            _ => runs.push((i, 1)),
        }
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ModelChange::*;
    use crate::ItemTypeEnum;

    /// Names and ages.
    struct People(Vec<(String, f32)>);

    impl RmlTableModel for People {
        fn row_count(&self) -> usize {
            self.0.len()
        }
        fn col_count(&self) -> usize {
            1
        }
        fn data(&self, row: usize, _col: usize, role: &str) -> AbstractValue {
            match role {
                "name" => AbstractValue::String(self.0[row].0.clone()),
                "age" => AbstractValue::Number(self.0[row].1),
                _ => AbstractValue::Null,
            }
        }
        fn set_data(&mut self, row: usize, _col: usize, role: &str, value: AbstractValue) -> bool {
            match (role, value) {
                ("name", AbstractValue::String(name)) => self.0[row].0 = name,
                ("age", AbstractValue::Number(age)) => self.0[row].1 = age,
                _ => return false,
            }
            true
        }
        fn insert_row(&mut self, at: usize, roles: &[(&str, AbstractValue)]) -> bool {
            let get = |role: &str| roles.iter().find(|(r, _)| *r == role).map(|(_, v)| v.clone());
            let name = get("name").map(|v| v.to_string()).unwrap_or_default();
            let age = match get("age") {
                Some(AbstractValue::Number(age)) => age,
                _ => 0.0,
            };
            self.0.insert(at, (name, age));
            true
        }
        fn remove_row(&mut self, row: usize) -> bool {
            self.0.remove(row);
            true
        }
    }

    fn people(list: &[(&str, f32)]) -> Box<People> {
        Box::new(People(list.iter().map(|(n, a)| (n.to_string(), *a)).collect()))
    }

    /// Adults, by name.
    struct Adults;

    impl RmlProxy for Adults {
        fn accepts(&self, source: &dyn RmlTableModel, row: usize) -> bool {
            matches!(source.data(row, 0, "age"), AbstractValue::Number(age) if age >= 18.0)
        }
        fn compare(&self, source: &dyn RmlTableModel, a: usize, b: usize) -> Ordering {
            source.data(a, 0, "name").to_string().cmp(&source.data(b, 0, "name").to_string())
        }
    }

    fn names(engine: &RmlEngine, model: &str) -> Vec<String> {
        (0..engine.model_row_count(model)).map(|row| engine.model_get_cell(model, row, 0, "name").to_string()).collect()
    }

    fn changes(engine: &RmlEngine, model: &str, since: u64) -> Vec<ModelChange> {
        engine.model_changes_since(model, since).expect("changes known")
    }

    #[test]
    fn a_proxy_shows_the_rows_it_accepts_in_its_order() {
        let mut engine = RmlEngine::new();
        engine.attach_table_model("people", people(&[("Zoe", 30.0), ("Tim", 12.0), ("Ann", 40.0)]));
        engine.attach_proxy_model("adults", "people", Adults);
        assert_eq!(names(&engine, "adults"), ["Ann", "Zoe"]);
        assert_eq!(engine.proxy_source_row("adults", 0), Some(2));
        // The source is the same: its own rows, unchanged.
        assert_eq!(names(&engine, "people"), ["Zoe", "Tim", "Ann"]);
    }

    #[test]
    fn a_proxy_follows_its_source_row_by_row() {
        let mut engine = RmlEngine::new();
        engine.attach_table_model("people", people(&[("Zoe", 30.0), ("Tim", 12.0), ("Ann", 40.0)]));
        engine.attach_proxy_model("adults", "people", Adults);
        let start = engine.model_generation("adults");

        // Inserted in the source, at its place in the proxy.
        engine.model_insert_row("people", &[("name", "Bob".into()), ("age", 20.0.into())]);
        assert_eq!(names(&engine, "adults"), ["Ann", "Bob", "Zoe"]);
        // A child: not shown, nothing changes.
        engine.model_insert_row_at("people", 0, &[("name", "Kid".into()), ("age", 5.0.into())]);
        assert_eq!(names(&engine, "adults"), ["Ann", "Bob", "Zoe"]);
        assert_eq!(changes(&engine, "adults", start), [Inserted { at: 1, count: 1 }]);

        // Tim grows up: he comes in; Zoe changes in place.
        let before = engine.model_generation("adults");
        engine.model_set_cell("people", 2, 0, "age", 18.0.into());
        engine.model_notify_cell("people", 2, 0);
        engine.model_set_cell("people", 1, 0, "age", 31.0.into());
        engine.model_notify_cell("people", 1, 0);
        assert_eq!(names(&engine, "adults"), ["Ann", "Bob", "Tim", "Zoe"]);
        assert_eq!(changes(&engine, "adults", before), [Inserted { at: 2, count: 1 }, Changed { at: 3, count: 1 }]);

        // Renamed: it moves.
        let before = engine.model_generation("adults");
        engine.model_set_cell("people", 3, 0, "name", "Cid".into());
        engine.model_notify_cell("people", 3, 0);
        assert_eq!(names(&engine, "adults"), ["Bob", "Cid", "Tim", "Zoe"]);
        assert_eq!(changes(&engine, "adults", before), [Removed { at: 0, count: 1 }, Inserted { at: 1, count: 1 }]);
        // Renamed and still first: changed in place.
        let before = engine.model_generation("adults");
        engine.model_set_cell("people", 4, 0, "name", "Ben".into());
        engine.model_notify_cell("people", 4, 0);
        assert_eq!(changes(&engine, "adults", before), [Changed { at: 0, count: 1 }]);

        // Removed from the source.
        let before = engine.model_generation("adults");
        engine.model_remove_row("people", 1);
        assert_eq!(names(&engine, "adults"), ["Ben", "Cid", "Tim"]);
        assert_eq!(changes(&engine, "adults", before), [Removed { at: 3, count: 1 }]);
        engine.model_remove_row("people", 0);
        assert_eq!(names(&engine, "adults"), ["Ben", "Cid", "Tim"]);
        assert_eq!(engine.model_generation("adults"), before + 1);
    }

    #[test]
    fn what_is_done_to_a_proxy_is_done_to_its_source() {
        let mut engine = RmlEngine::new();
        engine.attach_table_model("people", people(&[("Zoe", 30.0), ("Tim", 12.0), ("Ann", 40.0)]));
        engine.attach_proxy_model("adults", "people", Adults);
        // Row 0 of the proxy is Ann, row 2 of the source.
        assert!(engine.model_set_cell("adults", 0, 0, "age", 10.0.into()));
        engine.model_notify_cell("adults", 0, 0);
        assert_eq!(engine.model_get_cell("people", 2, 0, "age"), AbstractValue::Number(10.0));
        assert_eq!(names(&engine, "adults"), ["Zoe"]);
        // Added: to the source, shown when accepted.
        engine.model_insert_row("adults", &[("name", "Max".into()), ("age", 50.0.into())]);
        assert_eq!(names(&engine, "people"), ["Zoe", "Tim", "Ann", "Max"]);
        assert_eq!(names(&engine, "adults"), ["Max", "Zoe"]);
        // Removed: from the source.
        engine.model_remove_row("adults", 1);
        assert_eq!(names(&engine, "people"), ["Tim", "Ann", "Max"]);
        // A row outside the proxy: nothing.
        engine.model_remove_row("adults", 5);
        assert_eq!(names(&engine, "people"), ["Tim", "Ann", "Max"]);
    }

    #[test]
    fn a_proxy_waits_for_its_source_and_follows_another_one() {
        let mut engine = RmlEngine::new();
        engine.attach_proxy_model("adults", "people", Adults);
        assert_eq!(engine.model_row_count("adults"), 0);
        engine.attach_table_model("people", people(&[("Zoe", 30.0), ("Tim", 12.0)]));
        assert_eq!(names(&engine, "adults"), ["Zoe"]);
        engine.attach_table_model("people", people(&[("Ann", 40.0), ("Bob", 20.0)]));
        assert_eq!(names(&engine, "adults"), ["Ann", "Bob"]);
    }

    /// The names with an `o`, in the order of the source.
    struct WithO;

    impl RmlProxy for WithO {
        fn accepts(&self, source: &dyn RmlTableModel, row: usize) -> bool {
            source.data(row, 0, "name").to_string().contains('o')
        }
    }

    #[test]
    fn a_proxy_of_a_proxy() {
        let mut engine = RmlEngine::new();
        engine.attach_table_model("people", people(&[("Zoe", 30.0), ("Tom", 12.0), ("Bob", 40.0), ("Ann", 50.0)]));
        engine.attach_proxy_model("adults", "people", Adults);
        engine.attach_proxy_model("o_adults", "adults", WithO);
        assert_eq!(names(&engine, "o_adults"), ["Bob", "Zoe"]);
        // Tom grows up: in both.
        engine.model_set_cell("people", 1, 0, "age", 20.0.into());
        engine.model_notify_cell("people", 1, 0);
        assert_eq!(names(&engine, "o_adults"), ["Bob", "Tom", "Zoe"]);
        // Removed through the last one: from the first source.
        engine.model_remove_row("o_adults", 0);
        assert_eq!(names(&engine, "people"), ["Zoe", "Tom", "Ann"]);
        assert_eq!(names(&engine, "o_adults"), ["Tom", "Zoe"]);
    }

    #[test]
    fn a_proxy_of_rml_tests_its_rows_again_when_what_its_filter_reads_changes() {
        let mut engine = RmlEngine::new();
        let root = engine.create_node("root", ItemTypeEnum::Node).unwrap();
        engine.create_property(root, "prefix", AbstractValue::String(String::new()));
        engine.create_node("people_view", ItemTypeEnum::ProxyModel).unwrap();
        fn filter(engine: &mut RmlEngine, row: usize) -> bool {
            let prefix = engine.get_string_property_of_node("root", "prefix", String::new());
            engine.model_get_cell("people", row, 0, "name").to_string().starts_with(&prefix)
        }
        fn sort(engine: &mut RmlEngine, row: usize) -> SortKey {
            engine.model_get_cell("people", row, 0, "age").into_sort_key()
        }
        // Before its source: the filter reads nothing yet.
        engine.attach_proxy_rml("people_view", "people", Some(filter), Some(sort));
        engine.attach_table_model("people", people(&[("Ann", 40.0), ("Bob", 20.0), ("Anton", 30.0)]));
        assert_eq!(names(&engine, "people_view"), ["Bob", "Anton", "Ann"]);
        assert_eq!(engine.get_number_property_of_node("people_view", "count", 0.0), 3.0);

        let before = engine.model_generation("people_view");
        engine.set_property_of_node("root", "prefix", "An".into());
        engine.run_callbacks();
        assert_eq!(names(&engine, "people_view"), ["Anton", "Ann"]);
        assert_eq!(changes(&engine, "people_view", before), [Removed { at: 0, count: 1 }]);
        assert_eq!(engine.get_number_property_of_node("people_view", "count", 0.0), 2.0);

        // The other way.
        engine.set_property_of_node("people_view", "sort_descending", true.into());
        engine.run_callbacks();
        assert_eq!(names(&engine, "people_view"), ["Ann", "Anton"]);

        // Back: Bob comes back at his place.
        engine.set_property_of_node("people_view", "sort_descending", false.into());
        engine.set_property_of_node("root", "prefix", "".into());
        engine.run_callbacks();
        let before = engine.model_generation("people_view");
        engine.set_property_of_node("root", "prefix", "A".into());
        engine.run_callbacks();
        engine.set_property_of_node("root", "prefix", "".into());
        engine.run_callbacks();
        assert_eq!(names(&engine, "people_view"), ["Bob", "Anton", "Ann"]);
        assert_eq!(changes(&engine, "people_view", before), [Removed { at: 0, count: 1 }, Inserted { at: 0, count: 1 }]);
    }

    #[test]
    fn sort_keys_order_tuples_and_reversed_parts() {
        let key = |done: bool, name: &str| (done, std::cmp::Reverse(name)).into_sort_key();
        assert!(key(false, "b") < key(false, "a"));
        assert!(key(false, "a") < key(true, "z"));
        assert!(1.5f32.into_sort_key() < 2.into_sort_key());
        assert!(f32::NAN.into_sort_key() == f32::NAN.into_sort_key());
    }
}
