//! The TextEdit: a text the user edits, on one line or on several (`multiline`).
//!
//! Its lines are those of a model (`model_name`: one row a line, role `text`), or its own,
//! kept in step with its `text`. The editing itself ([`crate::text_edit::Editor`]) changes
//! them through the model; the TextEdit follows the changes others make to it
//! ([`RmlEngine::model_changes_since`]): a model filled by a thread shows its new lines.
//!
//! Only the lines shown are measured and broken into rows (`wrap`): a line not measured yet
//! counts as one row. The TextEdit scrolls its text itself (`scroll_x`, `scroll_y`), draws
//! it in its box, with the selection and the cursor.

use std::collections::HashMap;
use std::time::Instant;

use macroquad::prelude::{KeyCode, MouseButton};

use crate::layout::{self, Align, Breaking, Elide, Wrap};
use crate::model::{ModelChange, RmlTableModel, StoredModel};
use crate::names::names;
use crate::text_edit::{split_lines, EditKind, Editor, Lines, Pos};
use crate::{AbstractValue, ItemTypeEnum, KeyMods, NodeId, RmlEngine, SystemEvent};

/// The role of the rows of a model a TextEdit shows: its lines.
pub const LINE_ROLE: &str = "text";

/// The advance of a character without a window (tests): nothing can be measured.
const NO_WINDOW_ADVANCE: f32 = 8.0;
/// Two clicks closer in time (seconds) and space (pixels) make a double click.
const DOUBLE_CLICK: (f32, f32) = (0.4, 4.0);
/// Rows scrolled by a notch of the wheel.
const WHEEL_ROWS: f32 = 3.0;

/// The lines of a TextEdit without a model.
struct OwnLines(Vec<String>);

impl RmlTableModel for OwnLines {
    fn row_count(&self) -> usize {
        self.0.len()
    }
    fn col_count(&self) -> usize {
        1
    }
    fn data(&self, row: usize, _: usize, _: &str) -> AbstractValue {
        AbstractValue::String(self.0.get(row).cloned().unwrap_or_default())
    }
    fn set_data(&mut self, row: usize, _: usize, _: &str, value: AbstractValue) -> bool {
        match self.0.get_mut(row) {
            Some(line) => {
                *line = text_of(value);
                true
            }
            None => false,
        }
    }
    fn insert_row(&mut self, at: usize, roles: &[(&str, AbstractValue)]) -> bool {
        let line = roles.iter().find(|(role, _)| *role == LINE_ROLE).map(|(_, v)| text_of(v.clone()));
        self.0.insert(at.min(self.0.len()), line.unwrap_or_default());
        true
    }
    fn remove_row(&mut self, row: usize) -> bool {
        row < self.0.len() && {
            self.0.remove(row);
            true
        }
    }
}

fn text_of(value: AbstractValue) -> String {
    match value {
        AbstractValue::String(s) => s,
        AbstractValue::Null => String::new(),
        other => other.to_string(),
    }
}

/// The lines of a model, read.
struct ModelRead<'a>(&'a dyn RmlTableModel);

impl Lines for ModelRead<'_> {
    fn line_count(&self) -> usize {
        self.0.row_count().max(1)
    }
    fn line(&self, index: usize) -> String {
        if index < self.0.row_count() {
            text_of(self.0.data(index, 0, LINE_ROLE))
        } else {
            String::new()
        }
    }
    fn splice(&mut self, _: usize, _: usize, _: Vec<String>) -> bool {
        false
    }
}

/// The lines of a model, as the editor changes them: the changes noted.
struct ModelLines<'a> {
    model: &'a mut dyn RmlTableModel,
    changes: Vec<ModelChange>,
}

impl Lines for ModelLines<'_> {
    fn line_count(&self) -> usize {
        ModelRead(&*self.model).line_count()
    }
    fn line(&self, index: usize) -> String {
        ModelRead(&*self.model).line(index)
    }
    /// Through the model: the rows replaced changed in place, the others inserted or removed.
    /// A model that refuses the first change is read only.
    fn splice(&mut self, start: usize, end: usize, lines: Vec<String>) -> bool {
        let rows = self.model.row_count();
        let end = end.min(rows);
        let start = start.min(end);
        let same = (end - start).min(lines.len());
        for (k, line) in lines[..same].iter().enumerate() {
            if !self.model.set_data(start + k, 0, LINE_ROLE, AbstractValue::String(line.clone())) {
                return false;
            }
        }
        if same > 0 {
            self.changes.push(ModelChange::Changed { at: start, count: same });
        }
        if lines.len() > same {
            let mut count = 0;
            for (k, line) in lines[same..].iter().enumerate() {
                if !self.model.insert_row(start + same + k, &[(LINE_ROLE, AbstractValue::String(line.clone()))]) {
                    break;
                }
                count += 1;
            }
            if count > 0 {
                self.changes.push(ModelChange::Inserted { at: start + same, count });
            }
            return count == lines.len() - same;
        }
        let extra = end - start - same;
        let mut count = 0;
        while count < extra && self.model.remove_row(start + same) {
            count += 1;
        }
        if count > 0 {
            self.changes.push(ModelChange::Removed { at: start + same, count });
        }
        count == extra
    }
}

/// How a line is laid out: the advance of each character, its font, its rows.
#[derive(Debug, Default)]
pub(crate) struct LineLayout {
    chars: Vec<char>,
    advances: Vec<f32>,
    faces: Vec<u8>,
    /// The rows: the characters of each (first, end), and its width.
    rows: Vec<(usize, usize, f32)>,
}

impl LineLayout {
    /// The x of character `col` in row `row`.
    fn x_in_row(&self, row: usize, col: usize) -> f32 {
        let (start, end, _) = self.rows[row];
        self.advances[start..col.clamp(start, end)].iter().sum()
    }

    /// The row of character `col`: the last row starting at or before it, or the one
    /// before when the cursor is at the end of a row (`row_end`).
    fn row_of(&self, col: usize, row_end: bool) -> usize {
        let row = self.rows.iter().rposition(|(start, _, _)| *start <= col).unwrap_or(0);
        if row_end && row > 0 && self.rows[row].0 == col {
            row - 1
        } else {
            row
        }
    }

    /// The character nearest to `x` in row `row`, and whether it is at the end of a row that
    /// is not the last of the line.
    fn col_at(&self, row: usize, x: f32) -> (usize, bool) {
        let (start, end, _) = self.rows[row];
        let mut left = 0.0;
        for col in start..end {
            let advance = self.advances[col];
            if x < left + advance / 2.0 {
                return (col, false);
            }
            left += advance;
        }
        let last = row + 1 == self.rows.len();
        // A wrapped row ends before the start of the next: the cursor at its end is drawn
        // there, not at the start of the next row.
        (end, !last && end > start)
    }
}

/// What the lines are measured with: they are measured again when it changes.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    face: String,
    embolden: f32,
    size: f32,
    spacing: f32,
    /// The width the lines are broken for (0: not broken).
    width: f32,
    wrap: Wrap,
    fonts: u32,
    window: bool,
}

/// A drag of the mouse selecting characters, words (from a double click) or lines (from a
/// triple click): what it started on.
#[derive(Clone, Copy, Debug)]
enum Drag {
    Chars,
    Words(Pos, Pos),
    Lines(usize),
}

/// What the engine keeps of a TextEdit.
pub(crate) struct EditState {
    editor: Editor,
    /// The model of its lines: its own, or that of `model_name`.
    model: String,
    own: bool,
    /// The last change of the model the TextEdit follows.
    seen: u64,
    /// Its `text` was set: its lines become those of the text.
    pub(crate) text_set: bool,
    /// The cursor goes to the end of the text set.
    cursor_to_end: bool,
    /// The rows of each line, 0 when not measured (one row).
    rows: Vec<u32>,
    /// The rows before each line (and after the last), when not `prefix_dirty`.
    prefix: Vec<u32>,
    prefix_dirty: bool,
    /// The lines measured, by their index.
    hot: HashMap<usize, LineLayout>,
    key: Option<Key>,
    /// The fonts of the characters: that of the TextEdit first, then those of last resort.
    faces: Vec<String>,
    glyphs: HashMap<(u8, char), f32>,
    /// From the top of a row to the baseline, and from the baseline to its bottom; from a row
    /// to the next.
    ascent: f32,
    descent: f32,
    step: f32,
    /// The widest line measured.
    widest: f32,
    blink_start: f64,
    drag: Option<Drag>,
    /// Pressed with the left button, until the click: it keeps the focus.
    pub(crate) pressed: bool,
    last_click: Option<(Instant, f32, f32, u8)>,
    /// The cursor is at the end of its row, not at the start of the next.
    row_end: bool,
    /// The cursor is to be scrolled into view.
    reveal: bool,
    /// Scrolled to the bottom: with `follow`, it stays there when lines are added.
    at_bottom: bool,
}

impl EditState {
    fn new(model: String, own: bool) -> Self {
        EditState {
            editor: Editor::default(),
            model,
            own,
            seen: 0,
            text_set: false,
            cursor_to_end: false,
            rows: Vec::new(),
            prefix: Vec::new(),
            prefix_dirty: true,
            hot: HashMap::new(),
            key: None,
            faces: Vec::new(),
            glyphs: HashMap::new(),
            ascent: 0.0,
            descent: 0.0,
            step: 0.0,
            widest: 0.0,
            blink_start: 0.0,
            drag: None,
            pressed: false,
            last_click: None,
            row_end: false,
            reveal: false,
            at_bottom: true,
        }
    }

    /// The TextEdit is gone: its own lines with it.
    pub(crate) fn forget_model(self, models: &mut HashMap<String, StoredModel>) {
        if self.own {
            models.remove(&self.model);
        }
    }

    fn ensure_prefix(&mut self) {
        if !self.prefix_dirty && self.prefix.len() == self.rows.len() + 1 {
            return;
        }
        self.prefix.clear();
        self.prefix.reserve(self.rows.len() + 1);
        let mut total = 0;
        self.prefix.push(0);
        for rows in &self.rows {
            total += (*rows).max(1);
            self.prefix.push(total);
        }
        self.prefix_dirty = false;
    }

    fn total_rows(&mut self) -> u32 {
        self.ensure_prefix();
        self.prefix.last().copied().unwrap_or(0).max(1)
    }

    /// The line of row `row` of the text, and the row in it.
    fn line_of_row(&mut self, row: u32) -> (usize, u32) {
        self.ensure_prefix();
        if self.rows.is_empty() {
            return (0, 0);
        }
        let line = self.prefix.partition_point(|&p| p <= row).saturating_sub(1).min(self.rows.len() - 1);
        (line, row - self.prefix[line])
    }

    /// The height of the text.
    fn content_height(&mut self) -> f32 {
        let rows = self.total_rows();
        (rows - 1) as f32 * self.step + self.ascent + self.descent
    }

    /// Follow the changes of the lines: the rows known, the lines measured, and (`moved`,
    /// changes made by others) the cursor and the selection.
    fn apply(&mut self, changes: &[ModelChange], line_count: usize, moved: bool) {
        let shift = |pos: &mut Pos, change: &ModelChange| match *change {
            ModelChange::Inserted { at, count } if pos.line >= at => pos.line += count,
            ModelChange::Removed { at, count } if pos.line >= at + count => pos.line -= count,
            ModelChange::Removed { at, .. } if pos.line >= at => *pos = Pos::new(at, 0),
            _ => {}
        };
        for change in changes {
            match *change {
                ModelChange::Reset => {
                    self.rows = vec![0; line_count];
                    self.hot.clear();
                }
                ModelChange::Inserted { at, count } => {
                    let at = at.min(self.rows.len());
                    self.rows.splice(at..at, std::iter::repeat_n(0, count));
                    self.hot = std::mem::take(&mut self.hot)
                        .into_iter()
                        .map(|(line, l)| (if line >= at { line + count } else { line }, l))
                        .collect();
                }
                ModelChange::Removed { at, count } => {
                    let end = (at + count).min(self.rows.len());
                    let at = at.min(end);
                    self.rows.drain(at..end);
                    self.hot = std::mem::take(&mut self.hot)
                        .into_iter()
                        .filter(|(line, _)| *line < at || *line >= end)
                        .map(|(line, l)| (if line >= end { line - (end - at) } else { line }, l))
                        .collect();
                }
                ModelChange::Changed { at, count } => {
                    for line in at..at + count {
                        self.hot.remove(&line);
                    }
                }
            }
            if moved {
                shift(&mut self.editor.cursor, change);
                shift(&mut self.editor.anchor, change);
            }
        }
        if self.rows.len() != line_count {
            self.rows.resize(line_count, 0);
            self.hot.retain(|line, _| *line < line_count);
        }
        self.prefix_dirty = true;
    }
}

/// A row of a TextEdit to draw: where its first character is drawn (`x`, `baseline`), its
/// characters, their advances and fonts (indices in [`EditPaint::faces`]).
pub(crate) struct PaintRow {
    pub x: f32,
    pub baseline: f32,
    pub chars: Vec<char>,
    pub advances: Vec<f32>,
    pub faces: Vec<u8>,
}

/// What drawing a TextEdit needs ([`RmlEngine::edit_paint`]).
pub(crate) struct EditPaint {
    /// The rows shown.
    pub rows: Vec<PaintRow>,
    pub faces: Vec<String>,
    pub size: u16,
    pub embolden: f32,
    pub selection: Vec<(f32, f32, f32, f32)>,
    pub cursor: Option<(f32, f32, f32, f32)>,
    /// The placeholder and its baseline, when the text is empty.
    pub placeholder: Option<(String, f32, f32)>,
}

impl RmlEngine {
    // ── State ──────────────────────────────────────────────────────────────

    fn is_text_edit(&self, nid: NodeId) -> bool {
        self.get_node(nid).is_some_and(|n| n.node_type == ItemTypeEnum::TextEdit)
    }

    /// The state of TextEdit `nid`, taken out of the engine (put back by [`Self::put_edit`]):
    /// created at its first use, its lines in step with its model or its text.
    fn take_edit(&mut self, nid: NodeId) -> EditState {
        let mut st = match self.edits.remove(&nid) {
            Some(st) => st,
            None => {
                let id = self.get_node(nid).map(|n| n.id.clone()).unwrap_or_default();
                let mut st = EditState::new(format!("\u{1}edit:{id}"), true);
                st.text_set = true;
                st
            }
        };
        self.edit_sync(nid, &mut st);
        st
    }

    fn put_edit(&mut self, nid: NodeId, st: EditState) {
        self.edits.insert(nid, st);
    }

    /// Bring the lines of `st` in step: its model (another one named), its text set, the
    /// changes made to its model by others.
    fn edit_sync(&mut self, nid: NodeId, st: &mut EditState) {
        let n = names();
        let named = self.str_of(nid, n.model_name).unwrap_or_default().into_owned();
        let single = !self.bool_of(nid, n.multiline, false);
        st.editor.single_line = single;
        let wanted = if named.is_empty() { None } else { Some(named) };
        let switched = match &wanted {
            Some(name) => st.own || st.model != *name,
            None => !st.own,
        };
        if switched {
            if st.own {
                self.models.remove(&st.model);
            }
            match wanted {
                Some(name) => {
                    st.model = name;
                    st.own = false;
                }
                None => {
                    let id = self.get_node(nid).map(|n| n.id.clone()).unwrap_or_default();
                    st.model = format!("\u{1}edit:{id}");
                    st.own = true;
                    st.text_set = true;
                }
            }
            st.seen = u64::MAX;
            st.editor.forget();
        }
        if st.own && st.text_set {
            st.text_set = false;
            let text = self.get_string_prop_nid(nid, "text", String::new());
            let mut lines = split_lines(&text);
            if single && lines.len() > 1 {
                lines = vec![lines.join(" ")];
            }
            let entry = self.models.entry(st.model.clone()).or_insert_with(StoredModel::new_pending);
            entry.kind = Some(Box::new(OwnLines(lines)));
            entry.record(ModelChange::Reset);
            st.editor.forget();
            // A text set by the application: the cursor after it, as in QML (on one line, its
            // first text too).
            st.cursor_to_end = single || st.seen != 0;
        }
        let generation = self.model_generation(&st.model);
        if generation == st.seen {
            return;
        }
        let line_count = self.edit_line_count(st);
        let changes = match self.model_changes_since(&st.model, st.seen) {
            Some(changes) if st.seen != u64::MAX => changes,
            _ => vec![ModelChange::Reset],
        };
        st.apply(&changes, line_count, true);
        st.seen = generation;
        // The lines changed under the history: it would put back what is no longer there.
        st.editor.forget();
        let lines = self.edit_lines(st);
        let (cursor, anchor) = if std::mem::take(&mut st.cursor_to_end) {
            (Editor::end(&lines), Editor::end(&lines))
        } else {
            (Editor::clamp(&lines, st.editor.cursor), Editor::clamp(&lines, st.editor.anchor))
        };
        (st.editor.cursor, st.editor.anchor) = (cursor, anchor);
    }

    fn edit_model(&self, st: &EditState) -> Option<&dyn RmlTableModel> {
        self.models.get(&st.model).and_then(|m| m.kind.as_deref())
    }

    fn edit_lines<'a>(&'a self, st: &EditState) -> ModelRead<'a> {
        static EMPTY: OwnLinesEmpty = OwnLinesEmpty;
        ModelRead(self.edit_model(st).unwrap_or(&EMPTY))
    }

    fn edit_line_count(&self, st: &EditState) -> usize {
        self.edit_lines(st).line_count()
    }

    /// Change the lines of `st` with `edit`, then follow what it did: the model's change
    /// noted for its other views, the `text` of a TextEdit without a model.
    fn edit_with<R>(&mut self, nid: NodeId, st: &mut EditState, edit: impl FnOnce(&mut Editor, &mut dyn Lines) -> R) -> R {
        let Some(model) = self.models.get_mut(&st.model).and_then(|m| m.kind.as_deref_mut()) else {
            let mut empty = Vec::<String>::new();
            return edit(&mut st.editor, &mut empty);
        };
        let mut lines = ModelLines { model, changes: Vec::new() };
        let result = edit(&mut st.editor, &mut lines);
        let changes = lines.changes;
        if !changes.is_empty() {
            let line_count = self.edit_line_count(st);
            st.apply(&changes, line_count, false);
            if let Some(entry) = self.models.get_mut(&st.model) {
                for change in &changes {
                    entry.record(*change);
                }
                st.seen = entry.generation;
            }
            if st.own {
                let text = (0..line_count).map(|i| self.edit_lines(st).line(i)).collect::<Vec<_>>().join("\n");
                self.writing_edit_text = true;
                self.set_prop_nid(nid, "text", AbstractValue::String(text));
                self.writing_edit_text = false;
            } else {
                self.model_follows(&st.model.clone());
            }
        }
        result
    }

    /// The rows of a model changed in place, inserted or removed by a TextEdit: its other
    /// views follow.
    fn model_follows(&mut self, name: &str) {
        if self.models.get(name).is_some_and(|m| m.kind.is_some()) {
            self.model_views_follow(name);
        }
        self.proxies_follow(name);
    }

    // ── Layout ─────────────────────────────────────────────────────────────

    /// Measure the TextEdits again where needed: their visible lines, the cursor scrolled
    /// into view, their properties written. Called by the layout.
    pub(crate) fn update_text_edits(&mut self) {
        for nid in self.text_edits.clone() {
            if !self.bool_of(nid, names().visible, true) {
                continue;
            }
            let mut st = self.take_edit(nid);
            self.edit_layout(nid, &mut st);
            self.put_edit(nid, st);
        }
    }

    /// What the lines of TextEdit `nid` are measured with.
    fn edit_key(&mut self, nid: NodeId) -> (Key, f32) {
        let n = names();
        let font = self.str_of(nid, n.font).unwrap_or_default().into_owned();
        let bold = self.bool_of(nid, n.bold, false);
        let italic = self.bool_of(nid, n.italic, false);
        let size = self.number_of(nid, n.font_size, 16.0) * self.text_scale;
        let spacing = self.number_of(nid, n.letter_spacing, 0.0);
        let multiline = self.bool_of(nid, n.multiline, false);
        let wrap = if multiline { self.str_of(nid, n.wrap).map_or(Wrap::Word, |w| Wrap::parse(&w)) } else { Wrap::None };
        let width = if wrap == Wrap::None { 0.0 } else { self.number_of(nid, n.computed_width, 0.0) };
        let (face, embolden) = if self.has_window {
            let (face, drawn_bold) = self.font_face(&font, bold, italic);
            (face, if drawn_bold { layout::embolden_width(size) } else { 0.0 })
        } else {
            (font, 0.0)
        };
        let line_height = self.number_of(nid, n.line_height, 0.0);
        let key = Key { face, embolden, size, spacing, width, wrap, fonts: self.fonts_generation, window: self.has_window };
        (key, line_height)
    }

    /// Lay out TextEdit `nid`: measured again if its font or width changed, its visible
    /// lines measured, scrolled (to the cursor, to the bottom with `follow`), its properties
    /// written.
    fn edit_layout(&mut self, nid: NodeId, st: &mut EditState) {
        let n = names();
        let (key, line_height) = self.edit_key(nid);
        if st.key.as_ref() != Some(&key) {
            let (ascent, descent) = if key.window {
                layout::line_metrics(self.get_effective_font(&key.face), key.size as u16)
            } else {
                (key.size * 0.8, key.size * 0.2)
            };
            st.ascent = ascent;
            st.descent = descent;
            st.faces = vec![key.face.clone()];
            st.glyphs.clear();
            st.hot.clear();
            st.rows.iter_mut().for_each(|r| *r = 0);
            st.prefix_dirty = true;
            st.widest = 0.0;
            st.key = Some(key.clone());
        }
        st.step = if line_height > 0.0 { line_height } else { key.size * 1.2 };
        let multiline = self.bool_of(nid, n.multiline, false);
        let width = self.number_of(nid, n.computed_width, 0.0);
        let height = self.number_of(nid, n.computed_height, 0.0);
        let mut scroll_x = self.number_of(nid, n.scroll_x, 0.0);
        let mut scroll_y = self.number_of(nid, n.scroll_y, 0.0);
        let line_count = self.edit_line_count(st);
        if st.rows.len() != line_count {
            st.apply(&[], line_count, false);
        }

        // Follow the end of a text that grows, when it was shown.
        let follow = multiline && self.bool_of(nid, n.follow, false);
        if follow && st.at_bottom {
            scroll_y = f32::MAX;
        }
        // The cursor in view.
        if st.reveal {
            st.reveal = false;
            let cursor = st.editor.cursor;
            let (row, x) = self.edit_row_of(st, cursor);
            if multiline {
                let top = row as f32 * st.step;
                let bottom = top + st.ascent + st.descent;
                if top < scroll_y {
                    scroll_y = top;
                } else if bottom > scroll_y + height {
                    scroll_y = bottom - height;
                }
            }
            if key.wrap == Wrap::None {
                let margin = 2.0;
                if x < scroll_x {
                    scroll_x = x;
                } else if x > scroll_x + width - margin {
                    scroll_x = x - width + margin;
                }
            }
        }
        // The visible lines measured; the scrolling within the text.
        let content_height = st.content_height();
        let max_y = if multiline { (content_height - height).max(0.0) } else { 0.0 };
        scroll_y = scroll_y.clamp(0.0, max_y);
        if multiline {
            self.edit_measure_rows(st, scroll_y, height);
        } else {
            self.edit_layout_of(st, 0);
        }
        let mut content_height = st.content_height();
        let mut max_y = if multiline { (content_height - height).max(0.0) } else { 0.0 };
        // The lines measured at the end may be taller than counted: the end again.
        if follow && st.at_bottom {
            for _ in 0..4 {
                if scroll_y >= max_y - 0.5 {
                    break;
                }
                scroll_y = max_y;
                self.edit_measure_rows(st, scroll_y, height);
                content_height = st.content_height();
                max_y = (content_height - height).max(0.0);
            }
        }
        scroll_y = scroll_y.clamp(0.0, max_y);
        let max_x = if key.wrap == Wrap::None { (st.widest + 2.0 - width).max(0.0) } else { 0.0 };
        scroll_x = scroll_x.clamp(0.0, max_x);
        st.at_bottom = scroll_y >= max_y - 0.5;
        self.evict_lines(st, scroll_y, height);

        let one_line = st.ascent + st.descent;
        let set = |engine: &mut Self, name, value: f32| {
            engine.set_prop_interned(nid, name, AbstractValue::Number(value));
        };
        set(self, n.scroll_x, scroll_x);
        set(self, n.scroll_y, scroll_y);
        set(self, n.content_width, st.widest);
        set(self, n.content_height, if multiline { content_height } else { one_line });
        set(self, n.implicit_width, st.widest);
        set(self, n.implicit_height, if multiline { content_height } else { one_line });
        set(self, n.line_count, line_count as f32);
        self.edit_write_state(nid, st);
    }

    /// Write the properties that tell where the cursor and the selection are, and what can
    /// be undone.
    fn edit_write_state(&mut self, nid: NodeId, st: &EditState) {
        let n = names();
        let editor = &st.editor;
        let offset = |engine: &Self, pos: Pos| {
            if !st.own {
                return pos.col as f32;
            }
            let lines = engine.edit_lines(st);
            let before: usize = (0..pos.line).map(|i| lines.line(i).chars().count() + 1).sum();
            (before + pos.col) as f32
        };
        let (cursor, anchor) = (offset(self, editor.cursor), offset(self, editor.anchor));
        self.set_prop_interned(nid, n.cursor_pos, cursor.into());
        self.set_prop_interned(nid, n.selection_anchor, anchor.into());
        self.set_prop_interned(nid, n.cursor_line, (editor.cursor.line as f32).into());
        self.set_prop_interned(nid, n.cursor_col, (editor.cursor.col as f32).into());
        self.set_prop_interned(nid, n.has_selection, editor.has_selection().into());
        self.set_prop_interned(nid, n.can_undo, editor.can_undo().into());
        self.set_prop_interned(nid, n.can_redo, editor.can_redo().into());
    }

    /// Measure the lines shown from `scroll_y` in `height`.
    fn edit_measure_rows(&mut self, st: &mut EditState, scroll_y: f32, height: f32) {
        let first = (scroll_y / st.step).floor().max(0.0) as u32;
        let last = ((scroll_y + height) / st.step).ceil() as u32;
        let (mut line, _) = st.line_of_row(first);
        st.ensure_prefix();
        let mut row = st.prefix.get(line).copied().unwrap_or(0);
        while row <= last && line < st.rows.len() {
            self.edit_layout_of(st, line);
            row += st.rows[line].max(1);
            line += 1;
        }
    }

    /// Forget the lines measured far from those shown.
    fn evict_lines(&mut self, st: &mut EditState, scroll_y: f32, height: f32) {
        if st.hot.len() < 512 {
            return;
        }
        let (first, _) = st.line_of_row((scroll_y / st.step) as u32);
        let (last, _) = st.line_of_row(((scroll_y + height) / st.step) as u32);
        let cursor = st.editor.cursor.line;
        st.hot.retain(|&line, _| (line + 100 >= first && line <= last + 100) || line == cursor);
    }

    /// The layout of line `line`, measured if it isn't.
    fn edit_layout_of<'a>(&mut self, st: &'a mut EditState, line: usize) -> &'a LineLayout {
        if !st.hot.contains_key(&line) {
            let text = self.edit_lines(st).line(line);
            let layout = self.measure_line(st, &text);
            let rows = layout.rows.len() as u32;
            if let Some(known) = st.rows.get_mut(line) {
                if *known != rows {
                    *known = rows;
                    st.prefix_dirty = true;
                }
            }
            let width: f32 = layout.rows.iter().map(|r| r.2).fold(0.0, f32::max);
            st.widest = st.widest.max(width);
            st.hot.insert(line, layout);
        }
        &st.hot[&line]
    }

    /// Measure `text`: the advance and the font of each character, its rows.
    fn measure_line(&mut self, st: &mut EditState, text: &str) -> LineLayout {
        let Some(key) = st.key.clone() else {
            return LineLayout::default();
        };
        let chars: Vec<char> = text.chars().collect();
        let mut faces = Vec::with_capacity(chars.len());
        for &ch in &chars {
            let face = if key.window && !ch.is_control() {
                match self.fallback_face(&key.face, ch) {
                    None => 0,
                    Some(name) => match st.faces.iter().position(|f| *f == name) {
                        Some(i) => i as u8,
                        None if st.faces.len() < u8::MAX as usize => {
                            st.faces.push(name);
                            (st.faces.len() - 1) as u8
                        }
                        None => 0,
                    },
                }
            } else {
                0
            };
            faces.push(face);
        }
        let extra = key.embolden + key.spacing;
        let mut advances = Vec::with_capacity(chars.len());
        let mut x = 0.0f32;
        for (&ch, &face) in chars.iter().zip(&faces) {
            let advance = if !key.window {
                NO_WINDOW_ADVANCE
            } else if let Some(&a) = st.glyphs.get(&(face, ch)) {
                a
            } else {
                let font = self.get_effective_font(&st.faces[face as usize]);
                let size = key.size as u16;
                let a = match ch {
                    '\t' => 8.0 * layout::advance(' ', font, size, key.size),
                    ch if ch.is_control() => 0.0,
                    ch => layout::advance(ch, font, size, key.size),
                } + extra;
                st.glyphs.insert((face, ch), a);
                a
            };
            // A tab goes to the next stop, every 8 spaces.
            let advance = if ch == '\t' && advance > 0.0 { advance - x.rem_euclid(advance) } else { advance };
            x += advance;
            advances.push(advance);
        }
        let whole = |start: usize, end: usize| (start, end, advances[start..end].iter().sum::<f32>());
        let rows = if chars.is_empty() || key.wrap == Wrap::None || key.width <= 0.0 {
            vec![whole(0, chars.len())]
        } else {
            let breaking = Breaking {
                width: key.width,
                box_width: key.width,
                wrap: key.wrap,
                max_lines: 0,
                elide: Elide::None,
                align: Align::Left,
                line_height: 0.0,
            };
            let (lines, _) = layout::break_text(text, &advances, &faces, 0.0, &breaking);
            let mut start = 0;
            let mut rows = Vec::with_capacity(lines.len());
            for line in &lines {
                let end = start + line.text.chars().count();
                rows.push(whole(start, end));
                start = end;
            }
            if rows.is_empty() {
                rows.push(whole(0, chars.len()));
            }
            rows
        };
        LineLayout { chars, advances, faces, rows }
    }

    /// The row of the text `pos` is on, and its x in the text.
    fn edit_row_of(&mut self, st: &mut EditState, pos: Pos) -> (u32, f32) {
        let row_end = st.row_end;
        let layout = self.edit_layout_of(st, pos.line);
        let row = layout.row_of(pos.col, row_end);
        let x = layout.x_in_row(row, pos.col);
        st.ensure_prefix();
        let before = st.prefix.get(pos.line).copied().unwrap_or(0);
        (before + row as u32, x)
    }

    /// The place nearest to `x` in row `row` of the text, and whether it is at the end of a
    /// wrapped row.
    fn edit_pos_at_row(&mut self, st: &mut EditState, row: u32, x: f32) -> (Pos, bool) {
        let row = row.min(st.total_rows() - 1);
        let (line, in_line) = st.line_of_row(row);
        let layout = self.edit_layout_of(st, line);
        let in_line = (in_line as usize).min(layout.rows.len() - 1);
        let (col, row_end) = layout.col_at(in_line, x);
        (Pos::new(line, col), row_end)
    }

    /// The place under the point (`x`, `y`) of the window.
    fn edit_pos_at_point(&mut self, nid: NodeId, st: &mut EditState, x: f32, y: f32) -> (Pos, bool) {
        let n = names();
        let left = self.number_of(nid, n.computed_x, 0.0) - self.number_of(nid, n.scroll_x, 0.0);
        let row = if self.bool_of(nid, n.multiline, false) {
            let top = self.number_of(nid, n.computed_y, 0.0) - self.number_of(nid, n.scroll_y, 0.0);
            ((y - top) / st.step).floor().max(0.0) as u32
        } else {
            0
        };
        self.edit_pos_at_row(st, row, x - left)
    }

    // ── Events ─────────────────────────────────────────────────────────────

    /// Do what `event` does to TextEdit `nid`, before its handlers get it: false when they
    /// don't (Enter in a text of several lines is a line break, not a submit).
    pub(crate) fn edit_event(&mut self, nid: NodeId, event: &SystemEvent) -> bool {
        if !self.is_text_edit(nid) || !self.is_node_enabled(nid) {
            return true;
        }
        let n = names();
        let multiline = self.bool_of(nid, n.multiline, false);
        match *event {
            SystemEvent::KeyDown { key, mods, .. } => {
                if self.is_key_active(key, self.now) {
                    self.edit_key_down(nid, key, mods);
                }
            }
            SystemEvent::KeyPressed { key, mods, .. } => self.edit_shortcut(nid, key, mods),
            SystemEvent::CharInput { ch, .. } => {
                if self.editable(nid) {
                    self.edit_change(nid, |editor, lines| editor.insert(lines, &ch.to_string(), EditKind::Typing));
                }
            }
            SystemEvent::Submit { .. } if multiline && !self.edit_submitting => {
                if !self.edit_skip_return && self.editable(nid) {
                    self.edit_change(nid, |editor, lines| editor.insert(lines, "\n", EditKind::Other));
                }
                return false;
            }
            SystemEvent::MouseDown { x, y, button: MouseButton::Left, .. } => self.edit_press(nid, x, y),
            SystemEvent::MouseMove { x, y, .. } => self.edit_drag(nid, x, y),
            SystemEvent::MouseUp { button: MouseButton::Left, .. } => {
                if let Some(st) = self.edits.get_mut(&nid) {
                    st.drag = None;
                }
            }
            SystemEvent::Click { button: MouseButton::Left, .. } => {
                // The click unfocused it, as any click does: it takes the focus back.
                if self.event_manager.get_focused_node() != Some(nid) {
                    self.focus_node(Some(nid));
                }
            }
            SystemEvent::MouseWheel { delta_x, delta_y, .. } => self.edit_wheel(nid, delta_x, delta_y),
            _ => {}
        }
        true
    }

    /// Whether the user can change the text of TextEdit `nid`.
    fn editable(&self, nid: NodeId) -> bool {
        !self.bool_of(nid, names().read_only, false)
    }

    /// Change the text of TextEdit `nid` with `edit` (the cursor scrolled into view).
    fn edit_change<R>(&mut self, nid: NodeId, edit: impl FnOnce(&mut Editor, &mut dyn Lines) -> R) -> R {
        let mut st = self.take_edit(nid);
        let result = self.edit_with(nid, &mut st, edit);
        st.row_end = false;
        self.edit_moved(nid, &mut st);
        self.put_edit(nid, st);
        result
    }

    /// Move the cursor of TextEdit `nid` with `motion`, which reads the lines.
    fn edit_motion(&mut self, nid: NodeId, motion: impl FnOnce(&mut Editor, &dyn Lines)) {
        let mut st = self.take_edit(nid);
        {
            let lines = self.edit_lines(&st);
            motion(&mut st.editor, &lines);
        }
        st.row_end = false;
        self.edit_moved(nid, &mut st);
        self.put_edit(nid, st);
    }

    /// The cursor moved or the text changed: shown at once, scrolled into view, the
    /// properties written.
    fn edit_moved(&mut self, nid: NodeId, st: &mut EditState) {
        st.blink_start = self.now;
        st.reveal = true;
        self.edit_write_state(nid, st);
        // The layout scrolls to the cursor.
        self.mark_layout(nid, crate::layout::NEEDS_LAYOUT);
        self.changes += 1;
    }

    /// A key held (pressed, then repeated): the moves, the deletions, Tab.
    fn edit_key_down(&mut self, nid: NodeId, key: KeyCode, mods: KeyMods) {
        let multiline = self.bool_of(nid, names().multiline, false);
        let (word, extend) = (mods.ctrl || mods.alt, mods.shift);
        match key {
            KeyCode::Left => self.edit_motion(nid, |e, lines| e.left(lines, word, extend)),
            KeyCode::Right => self.edit_motion(nid, |e, lines| e.right(lines, word, extend)),
            KeyCode::Up if multiline => self.edit_vertical(nid, -1, extend),
            KeyCode::Down if multiline => self.edit_vertical(nid, 1, extend),
            KeyCode::PageUp if multiline => self.edit_vertical(nid, -self.edit_page_rows(nid), extend),
            KeyCode::PageDown if multiline => self.edit_vertical(nid, self.edit_page_rows(nid), extend),
            KeyCode::Home if mods.ctrl => self.edit_motion(nid, |e, lines| e.move_to(lines, Pos::default(), extend)),
            KeyCode::End if mods.ctrl => self.edit_motion(nid, |e, lines| e.move_to(lines, Editor::end(lines), extend)),
            KeyCode::Home | KeyCode::End => self.edit_row_edge(nid, key == KeyCode::End, extend),
            KeyCode::Backspace if self.editable(nid) => {
                self.edit_change(nid, |e, lines| e.backspace(lines, word));
            }
            KeyCode::Delete if self.editable(nid) => {
                self.edit_change(nid, |e, lines| e.delete(lines, word));
            }
            // Tab is the TextEdit's when it keeps it (`keeps_tab`): a tabulation.
            KeyCode::Tab
                if !mods.ctrl && !mods.shift && self.bool_of(nid, names().keeps_tab, false) && self.editable(nid) =>
            {
                self.edit_change(nid, |e, lines| e.insert(lines, "\t", EditKind::Typing));
            }
            _ => {}
        }
    }

    /// The rows of a page: those the TextEdit shows, less one.
    fn edit_page_rows(&self, nid: NodeId) -> i64 {
        let step = self.edits.get(&nid).map_or(20.0, |st| st.step.max(1.0));
        let height = self.number_of(nid, names().computed_height, 0.0);
        ((height / step).floor() as i64 - 1).max(1)
    }

    /// Move the cursor `rows` rows up (negative) or down, keeping its x.
    fn edit_vertical(&mut self, nid: NodeId, rows: i64, extend: bool) {
        let mut st = self.take_edit(nid);
        let cursor = st.editor.cursor;
        let (row, x) = self.edit_row_of(&mut st, cursor);
        let goal = st.editor.goal_x.unwrap_or(x);
        let total = st.total_rows() as i64;
        let target = row as i64 + rows;
        let lines_end = |engine: &Self, st: &EditState| Editor::end(&engine.edit_lines(st));
        let (pos, row_end) = if target < 0 {
            (Pos::default(), false)
        } else if target >= total {
            (lines_end(self, &st), false)
        } else {
            self.edit_pos_at_row(&mut st, target as u32, goal)
        };
        {
            let lines = self.edit_lines(&st);
            st.editor.set_cursor(&lines, pos, extend);
        }
        st.editor.goal_x = Some(goal);
        st.row_end = row_end;
        self.edit_moved(nid, &mut st);
        self.put_edit(nid, st);
    }

    /// Home or End (`end`): the start or the end of the cursor's row.
    fn edit_row_edge(&mut self, nid: NodeId, end: bool, extend: bool) {
        let mut st = self.take_edit(nid);
        let cursor = st.editor.cursor;
        let row_end = st.row_end;
        let layout = self.edit_layout_of(&mut st, cursor.line);
        let row = layout.row_of(cursor.col, row_end);
        let (start, stop, _) = layout.rows[row];
        let last = row + 1 == layout.rows.len();
        let (col, at_end) = if end { (stop, !last && stop > start) } else { (start, false) };
        {
            let lines = self.edit_lines(&st);
            st.editor.set_cursor(&lines, Pos::new(cursor.line, col), extend);
        }
        st.row_end = at_end;
        self.edit_moved(nid, &mut st);
        self.put_edit(nid, st);
    }

    /// The shortcuts, on their press: select all, copy, cut, paste, undo, redo; Ctrl+Enter
    /// submits a text of several lines.
    fn edit_shortcut(&mut self, nid: NodeId, key: KeyCode, mods: KeyMods) {
        if !mods.ctrl || mods.alt {
            return;
        }
        let editable = self.editable(nid);
        match key {
            KeyCode::A => self.edit_motion(nid, |e, lines| e.select_all(lines)),
            KeyCode::C | KeyCode::Insert => self.edit_copy_nid(nid),
            KeyCode::X if editable => self.edit_cut_nid(nid),
            KeyCode::V if editable => self.edit_paste_nid(nid),
            KeyCode::Z if editable && mods.shift => self.edit_redo_nid(nid),
            KeyCode::Z if editable => self.edit_undo_nid(nid),
            KeyCode::Y if editable => self.edit_redo_nid(nid),
            KeyCode::Enter | KeyCode::KpEnter if self.bool_of(nid, names().multiline, false) => {
                // The line break that comes with it is not typed.
                self.edit_skip_return = true;
                self.edit_submitting = true;
                self.handle_system_event(&SystemEvent::Submit { node_id: nid });
                self.edit_submitting = false;
            }
            _ => {}
        }
    }

    /// The left button pressed on TextEdit `nid`: the focus, the cursor under the mouse; a
    /// word selected by a double click, a line by a triple click; Shift extends the
    /// selection.
    fn edit_press(&mut self, nid: NodeId, x: f32, y: f32) {
        if self.event_manager.get_focused_node() != Some(nid) {
            self.focus_node(Some(nid));
        }
        let shift = self.frame_keys_down.iter().any(|k| matches!(k, KeyCode::LeftShift | KeyCode::RightShift));
        let mut st = self.take_edit(nid);
        let now = Instant::now();
        let count = match st.last_click {
            Some((at, cx, cy, count))
                if now.duration_since(at).as_secs_f32() < DOUBLE_CLICK.0
                    && (x - cx).abs() <= DOUBLE_CLICK.1
                    && (y - cy).abs() <= DOUBLE_CLICK.1 =>
            {
                count % 3 + 1
            }
            _ => 1,
        };
        st.last_click = Some((now, x, y, count));
        let (pos, row_end) = self.edit_pos_at_point(nid, &mut st, x, y);
        {
            let lines = self.edit_lines(&st);
            match count {
                1 => {
                    st.editor.set_cursor(&lines, pos, shift);
                    st.drag = Some(Drag::Chars);
                }
                2 => {
                    let (start, end) = Editor::word_at(&lines, pos);
                    st.editor.select(&lines, start, end);
                    st.drag = Some(Drag::Words(start, end));
                }
                _ => {
                    let end = Pos::new(pos.line, lines.line(pos.line).chars().count());
                    st.editor.select(&lines, Pos::new(pos.line, 0), end);
                    st.drag = Some(Drag::Lines(pos.line));
                }
            }
        }
        st.row_end = row_end && count == 1;
        st.pressed = true;
        self.edit_moved(nid, &mut st);
        self.put_edit(nid, st);
    }

    /// The mouse moved while the left button is down on TextEdit `nid`: the selection
    /// follows it, by characters, words or lines.
    fn edit_drag(&mut self, nid: NodeId, x: f32, y: f32) {
        let Some(drag) = self.edits.get(&nid).and_then(|st| st.drag) else {
            return;
        };
        let mut st = self.take_edit(nid);
        let (pos, row_end) = self.edit_pos_at_point(nid, &mut st, x, y);
        {
            let lines = self.edit_lines(&st);
            match drag {
                Drag::Chars => st.editor.set_cursor(&lines, pos, true),
                Drag::Words(start, end) => {
                    let (word_start, word_end) = Editor::word_at(&lines, pos);
                    if pos < start {
                        st.editor.select(&lines, end, word_start);
                    } else {
                        st.editor.select(&lines, start, word_end.max(end));
                    }
                }
                Drag::Lines(line) => {
                    let line_end = |l: usize| Pos::new(l, lines.line(l).chars().count());
                    if pos.line < line {
                        st.editor.select(&lines, line_end(line), Pos::new(pos.line, 0));
                    } else {
                        st.editor.select(&lines, Pos::new(line, 0), line_end(pos.line));
                    }
                }
            }
        }
        st.drag = Some(drag);
        st.row_end = row_end && matches!(drag, Drag::Chars);
        self.edit_moved(nid, &mut st);
        self.put_edit(nid, st);
    }

    /// The wheel over TextEdit `nid`: its text scrolled, when it is taller (or wider) than
    /// it. Whether it scrolled: the wheel is then its own.
    fn edit_wheel(&mut self, nid: NodeId, delta_x: f32, delta_y: f32) {
        let n = names();
        let step = self.edits.get(&nid).map_or(20.0, |st| st.step);
        let height = self.number_of(nid, n.computed_height, 0.0);
        let width = self.number_of(nid, n.computed_width, 0.0);
        let content_height = self.number_of(nid, n.content_height, 0.0);
        let content_width = self.number_of(nid, n.content_width, 0.0);
        let multiline = self.bool_of(nid, n.multiline, false);
        let mut scrolled = false;
        if multiline && delta_y != 0.0 && content_height > height {
            let y = self.number_of(nid, n.scroll_y, 0.0);
            let to = (y - delta_y.signum() * WHEEL_ROWS * step).clamp(0.0, content_height - height);
            scrolled |= to != y;
            self.set_prop_interned(nid, n.scroll_y, to.into());
        }
        if delta_x != 0.0 && content_width > width {
            let x = self.number_of(nid, n.scroll_x, 0.0);
            let to = (x - delta_x.signum() * WHEEL_ROWS * step).clamp(0.0, content_width + 2.0 - width);
            scrolled |= to != x;
            self.set_prop_interned(nid, n.scroll_x, to.into());
        }
        if let (true, Some(st)) = (scrolled, self.edits.get_mut(&nid)) {
            st.at_bottom = false;
        }
        self.edit_wheel_used |= scrolled;
        if scrolled {
            self.mark_layout(nid, crate::layout::NEEDS_LAYOUT);
        }
    }

    /// The text the last [`Self::edit_wheel`] scrolled: the wheel is its own.
    pub(crate) fn take_edit_wheel(&mut self) -> bool {
        std::mem::take(&mut self.edit_wheel_used)
    }

    /// The end of a press on a TextEdit: it keeps the focus no more.
    pub(crate) fn edit_presses_done(&mut self) {
        for st in self.edits.values_mut() {
            st.pressed = false;
        }
        self.edit_skip_return = false;
    }

    /// Whether a TextEdit is being pressed (a drag that may end outside of it).
    pub(crate) fn edit_pressed(&self) -> Option<NodeId> {
        self.edits.iter().find(|(_, st)| st.pressed).map(|(&nid, _)| nid)
    }

    // ── Clipboard ──────────────────────────────────────────────────────────

    /// Put `text` in the clipboard of the system (and of the engine, without a window).
    pub fn set_clipboard(&mut self, text: &str) {
        self.clipboard_write(text.to_string());
    }

    /// The text of the clipboard of the system, else the last one the engine put there.
    pub fn clipboard_text(&self) -> String {
        self.clipboard_read()
    }

    fn clipboard_write(&mut self, text: String) {
        if self.has_window {
            macroquad::miniquad::window::clipboard_set(&text);
        }
        self.clipboard = text;
    }

    fn clipboard_read(&self) -> String {
        // The system's, else the engine's (Wayland gives nothing back after a
        // `clipboard_set` of the same application).
        let system = if self.has_window { macroquad::miniquad::window::clipboard_get() } else { None };
        system.filter(|s| !s.is_empty()).unwrap_or_else(|| self.clipboard.clone())
    }

    fn edit_copy_nid(&mut self, nid: NodeId) {
        let st = self.take_edit(nid);
        let text = st.editor.selected_text(&self.edit_lines(&st));
        self.put_edit(nid, st);
        if !text.is_empty() {
            self.clipboard_write(text);
        }
    }

    fn edit_cut_nid(&mut self, nid: NodeId) {
        let text = self.edit_change(nid, |e, lines| e.cut(lines));
        if !text.is_empty() {
            self.clipboard_write(text);
        }
    }

    fn edit_paste_nid(&mut self, nid: NodeId) {
        let text: String = self.clipboard_read().chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
        if !text.is_empty() {
            self.edit_change(nid, |e, lines| e.insert(lines, &text, EditKind::Other));
        }
    }

    fn edit_undo_nid(&mut self, nid: NodeId) {
        self.edit_change(nid, |e, lines| e.undo(lines));
    }

    fn edit_redo_nid(&mut self, nid: NodeId) {
        self.edit_change(nid, |e, lines| e.redo(lines));
    }

    /// Select the whole text of TextEdit `nid` (the focus moved to it with Tab).
    pub(crate) fn edit_select_all_nid(&mut self, nid: NodeId) {
        self.edit_motion(nid, |e, lines| e.select_all(lines));
    }

    // ── For the components ─────────────────────────────────────────────────

    fn text_edit_id(&self, id: &str) -> Option<NodeId> {
        self.get_node_id(id).filter(|&nid| self.is_text_edit(nid))
    }

    /// Copy the selection of TextEdit `id` to the clipboard.
    pub fn edit_copy(&mut self, id: &str) {
        if let Some(nid) = self.text_edit_id(id) {
            self.edit_copy_nid(nid);
        }
    }

    /// Cut the selection of TextEdit `id` (unless it is `read_only`).
    pub fn edit_cut(&mut self, id: &str) {
        if let Some(nid) = self.text_edit_id(id).filter(|&nid| self.editable(nid)) {
            self.edit_cut_nid(nid);
        }
    }

    /// Paste the clipboard in place of the selection of TextEdit `id`.
    pub fn edit_paste(&mut self, id: &str) {
        if let Some(nid) = self.text_edit_id(id).filter(|&nid| self.editable(nid)) {
            self.edit_paste_nid(nid);
        }
    }

    pub fn edit_undo(&mut self, id: &str) {
        if let Some(nid) = self.text_edit_id(id).filter(|&nid| self.editable(nid)) {
            self.edit_undo_nid(nid);
        }
    }

    pub fn edit_redo(&mut self, id: &str) {
        if let Some(nid) = self.text_edit_id(id).filter(|&nid| self.editable(nid)) {
            self.edit_redo_nid(nid);
        }
    }

    pub fn edit_select_all(&mut self, id: &str) {
        if let Some(nid) = self.text_edit_id(id) {
            self.edit_select_all_nid(nid);
        }
    }

    /// Put the cursor of TextEdit `id` at the end of its text, without a selection.
    pub fn edit_cursor_to_end(&mut self, id: &str) {
        if let Some(nid) = self.text_edit_id(id) {
            self.edit_motion(nid, |e, lines| e.move_to(lines, Editor::end(lines), false));
        }
    }

    /// Select from (`line`, `col`) to (`to_line`, `to_col`) in TextEdit `id`, the cursor at
    /// the end (characters, not bytes).
    pub fn edit_select(&mut self, id: &str, from: (usize, usize), to: (usize, usize)) {
        if let Some(nid) = self.text_edit_id(id) {
            self.edit_motion(nid, |e, lines| e.select(lines, Pos::new(from.0, from.1), Pos::new(to.0, to.1)));
        }
    }

    /// Type `text` in place of the selection of TextEdit `id`, as the user would (undone
    /// with Ctrl+Z), even if it is `read_only`.
    pub fn edit_insert(&mut self, id: &str, text: &str) {
        if let Some(nid) = self.text_edit_id(id) {
            self.edit_change(nid, |e, lines| e.insert(lines, text, EditKind::Other));
        }
    }

    /// The selected text of TextEdit `id`.
    pub fn edit_selected_text(&mut self, id: &str) -> String {
        let Some(nid) = self.text_edit_id(id) else {
            return String::new();
        };
        let st = self.take_edit(nid);
        let text = st.editor.selected_text(&self.edit_lines(&st));
        self.put_edit(nid, st);
        text
    }

    /// The whole text of TextEdit `id`, its lines joined by `\n` (that of its model too).
    pub fn edit_text(&mut self, id: &str) -> String {
        let Some(nid) = self.text_edit_id(id) else {
            return String::new();
        };
        let st = self.take_edit(nid);
        let lines = self.edit_lines(&st);
        let text = (0..lines.line_count()).map(|i| lines.line(i)).collect::<Vec<_>>().join("\n");
        self.put_edit(nid, st);
        text
    }

    // ── Drawing ────────────────────────────────────────────────────────────

    /// What drawing TextEdit `nid` in its box (`x`, `y`, `width`, `height`) needs: the rows
    /// shown (measured by the layout), the selection, the cursor (blinking, when focused),
    /// the placeholder.
    pub(crate) fn edit_paint(&self, nid: NodeId, x: f32, y: f32, width: f32, height: f32) -> Option<EditPaint> {
        let st = self.edits.get(&nid)?;
        let key = st.key.as_ref()?;
        if st.prefix_dirty {
            // Not laid out since the last change: drawn at the next frame.
            return None;
        }
        let n = names();
        let multiline = self.bool_of(nid, n.multiline, false);
        let focused = self.bool_of(nid, n.focused, false);
        let scroll_x = self.number_of(nid, n.scroll_x, 0.0);
        let scroll_y = if multiline { self.number_of(nid, n.scroll_y, 0.0) } else { 0.0 };
        let one_line = st.ascent + st.descent;
        let top = if multiline { y - scroll_y } else { y + (height - one_line) / 2.0 };
        let left = x - scroll_x;
        let (sel_start, sel_end) = st.editor.selection();
        let show_selection = focused && st.editor.has_selection();
        let mut paint = EditPaint {
            rows: Vec::new(),
            faces: st.faces.clone(),
            size: key.size as u16,
            embolden: key.embolden,
            selection: Vec::new(),
            cursor: None,
            placeholder: None,
        };
        let first = if multiline { (scroll_y / st.step).floor().max(0.0) as u32 } else { 0 };
        let last = if multiline { ((scroll_y + height) / st.step).ceil() as u32 } else { 0 };
        let lines = st.rows.len();
        let mut line = st.prefix.partition_point(|&p| p <= first).saturating_sub(1).min(lines.saturating_sub(1));
        let space = st.glyphs.get(&(0, ' ')).copied().unwrap_or(key.size / 4.0);
        while line < lines && st.prefix[line] <= last {
            let Some(layout) = st.hot.get(&line) else {
                line += 1;
                continue;
            };
            for (r, &(start, end, row_width)) in layout.rows.iter().enumerate() {
                let row = st.prefix[line] + r as u32;
                if row < first || row > last {
                    continue;
                }
                let row_top = top + row as f32 * st.step;
                paint.rows.push(PaintRow {
                    x: left,
                    baseline: row_top + st.ascent,
                    chars: layout.chars[start..end].to_vec(),
                    advances: layout.advances[start..end].to_vec(),
                    faces: layout.faces[start..end].to_vec(),
                });
                if show_selection {
                    let row_first = Pos::new(line, start);
                    let row_last = Pos::new(line, end);
                    let last_row = r + 1 == layout.rows.len();
                    if sel_start <= row_last && sel_end >= row_first && !(sel_end == row_first && start != end) {
                        let from = if sel_start > row_first { layout.x_in_row(r, sel_start.col) } else { 0.0 };
                        let to = if sel_end < row_last { layout.x_in_row(r, sel_end.col) } else { row_width };
                        // The line break selected: a space after the line.
                        let to = if last_row && sel_end.line > line { to + space } else { to };
                        if to > from {
                            paint.selection.push((left + from, row_top, to - from, st.step.min(one_line * 1.15)));
                        }
                    }
                }
            }
            line += 1;
        }
        let cursor = st.editor.cursor;
        // Steady for a test driver: the captures don't depend on the time.
        let blink_on = self.drive.is_some() || ((self.now - st.blink_start) / 0.53) as i64 % 2 == 0;
        if focused && blink_on {
            if let Some(layout) = st.hot.get(&cursor.line) {
                let r = layout.row_of(cursor.col, st.row_end);
                let row = st.prefix.get(cursor.line).copied().unwrap_or(0) + r as u32;
                let cx = left + layout.x_in_row(r, cursor.col);
                let width = (1.5f32).max(1.0 / macroquad::miniquad::window::dpi_scale().max(1.0));
                paint.cursor = Some((cx.round() - width / 2.0, top + row as f32 * st.step, width, one_line));
            }
        }
        let empty = lines <= 1 && st.hot.get(&0).is_some_and(|l| l.chars.is_empty());
        let placeholder = self.str_of(nid, n.placeholder).unwrap_or_default();
        if empty && !placeholder.is_empty() {
            paint.placeholder = Some((placeholder.into_owned(), x, top + st.ascent));
        }
        let _ = width;
        Some(paint)
    }
}

/// An empty model, for a TextEdit whose model isn't attached yet.
struct OwnLinesEmpty;

impl RmlTableModel for OwnLinesEmpty {
    fn row_count(&self) -> usize {
        0
    }
    fn col_count(&self) -> usize {
        1
    }
    fn data(&self, _: usize, _: usize, _: &str) -> AbstractValue {
        AbstractValue::Null
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use macroquad::prelude::KeyCode;

    /// An engine with TextEdit `edit` (`props`) of 200 × 100 at (10, 20) in a root. Without a
    /// window, a character advances by 8 pixels and a row is 19.2 high (size 16).
    fn engine_with(props: &[(&str, AbstractValue)]) -> RmlEngine {
        let mut engine = RmlEngine::new();
        let root = engine.create_node("root", ItemTypeEnum::Node).unwrap();
        engine.set_property_of_node("root", "width", 400.0.into());
        engine.set_property_of_node("root", "height", 300.0.into());
        let edit = engine.create_node("edit", ItemTypeEnum::TextEdit).unwrap();
        engine.add_child(root, edit);
        for (name, value) in [("x", 10.0), ("y", 20.0), ("width", 200.0), ("height", 100.0)] {
            engine.set_property_of_node("edit", name, value.into());
        }
        for (name, value) in props {
            set(&mut engine, name, value.clone());
        }
        frame(&mut engine, &[]);
        engine
    }

    /// Set property `name` of the TextEdit, created if it is one it reads only when given.
    fn set(engine: &mut RmlEngine, name: &str, value: AbstractValue) {
        if !engine.set_property_of_node("edit", name, value.clone()) {
            let edit = engine.get_node_id("edit").unwrap();
            engine.create_property(edit, name, value);
        }
    }

    /// Dispatch the events of a frame, then lay out.
    fn frame(engine: &mut RmlEngine, events: &[SystemEvent]) {
        engine.dispatch_events(events);
        engine.run_callbacks();
        engine.layout((400.0, 300.0));
    }

    fn key(engine: &mut RmlEngine, key: KeyCode, mods: KeyMods) {
        let node_id = NodeId::default();
        frame(engine, &[SystemEvent::KeyPressed { node_id, key, mods }, SystemEvent::KeyDown { node_id, key, mods }]);
    }

    fn plain() -> KeyMods {
        KeyMods::default()
    }

    fn ctrl() -> KeyMods {
        KeyMods { ctrl: true, ..Default::default() }
    }

    fn shift() -> KeyMods {
        KeyMods { shift: true, ..Default::default() }
    }

    fn type_text(engine: &mut RmlEngine, text: &str) {
        let node_id = NodeId::default();
        let events: Vec<SystemEvent> = (text.chars())
            .map(|ch| if ch == '\n' { SystemEvent::Submit { node_id } } else { SystemEvent::CharInput { node_id, ch } })
            .collect();
        frame(engine, &events);
    }

    fn text(engine: &RmlEngine) -> String {
        engine.get_string_property_of_node("edit", "text", "?".into())
    }

    fn num(engine: &RmlEngine, name: &str) -> f32 {
        engine.get_number_property_of_node("edit", name, -1.0)
    }

    fn click(engine: &mut RmlEngine, x: f32, y: f32) {
        let node_id = NodeId::default();
        let button = MouseButton::Left;
        engine.set_mouse_position(x, y);
        frame(engine, &[SystemEvent::MouseDown { node_id, x, y, button }]);
        frame(engine, &[SystemEvent::MouseUp { node_id, x, y, button }, SystemEvent::Click { node_id, x, y, button }]);
    }

    #[test]
    fn a_text_edit_edits_its_text() {
        let mut engine = engine_with(&[("text", "hello".into())]);
        engine.set_focused_node("edit");
        key(&mut engine, KeyCode::End, plain());
        type_text(&mut engine, " world");
        assert_eq!(text(&engine), "hello world");
        assert_eq!(num(&engine, "cursor_pos"), 11.0);
        key(&mut engine, KeyCode::Backspace, ctrl());
        assert_eq!(text(&engine), "hello ");
        key(&mut engine, KeyCode::Left, shift());
        key(&mut engine, KeyCode::Left, shift());
        assert_eq!((num(&engine, "selection_anchor"), num(&engine, "cursor_pos")), (6.0, 4.0));
        assert!(engine.get_bool_property_of_node("edit", "has_selection", false));
        key(&mut engine, KeyCode::X, ctrl());
        assert_eq!((text(&engine).as_str(), engine.clipboard.as_str()), ("hell", "o "));
        key(&mut engine, KeyCode::Home, plain());
        key(&mut engine, KeyCode::V, ctrl());
        assert_eq!(text(&engine), "o hell");
        // Undone a step at a time; redone.
        key(&mut engine, KeyCode::Z, ctrl());
        assert_eq!(text(&engine), "hell");
        key(&mut engine, KeyCode::Z, ctrl());
        assert_eq!(text(&engine), "hello ");
        key(&mut engine, KeyCode::Z, KeyMods { ctrl: true, shift: true, ..Default::default() });
        assert_eq!(text(&engine), "hell");
        // The cursor where the cut left it.
        key(&mut engine, KeyCode::Home, plain());
        // One line: Enter submits, its line breaks pasted become spaces.
        engine.clipboard = "a\nb".into();
        key(&mut engine, KeyCode::V, ctrl());
        assert_eq!(text(&engine), "a bhell");
        // The text set by the application: the lines follow, nothing to undo.
        engine.set_property_of_node("edit", "text", "new".into());
        frame(&mut engine, &[]);
        assert_eq!(engine.edit_text("edit"), "new");
        assert!(!engine.get_bool_property_of_node("edit", "can_undo", true));
    }

    #[test]
    fn several_lines_are_edited_with_the_keys() {
        let mut engine = engine_with(&[("multiline", true.into()), ("text", "one\ntwo\nthree".into())]);
        engine.set_focused_node("edit");
        assert_eq!(num(&engine, "line_count"), 3.0);
        // Enter breaks the line; Up and Down keep the column.
        key(&mut engine, KeyCode::End, plain());
        type_text(&mut engine, "\nx");
        assert_eq!(text(&engine), "one\nx\ntwo\nthree");
        key(&mut engine, KeyCode::Down, plain());
        key(&mut engine, KeyCode::Down, plain());
        assert_eq!((num(&engine, "cursor_line"), num(&engine, "cursor_col")), (3.0, 1.0));
        key(&mut engine, KeyCode::Up, plain());
        key(&mut engine, KeyCode::End, shift());
        key(&mut engine, KeyCode::Up, shift());
        // From where the line was left (its column 1).
        assert_eq!(engine.edit_selected_text("edit"), "\nt");
        // Ctrl+Enter submits: no line break.
        key(&mut engine, KeyCode::End, ctrl());
        let submits = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let count = submits.clone();
        let callback = engine.add_callback(move |_| {
            count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        });
        engine.add_event_handler(crate::EventType::Submit, "edit", callback);
        // The key and its line break come in the same frame.
        let node_id = NodeId::default();
        let (key_code, mods) = (KeyCode::Enter, ctrl());
        frame(&mut engine, &[
            SystemEvent::KeyPressed { node_id, key: key_code, mods },
            SystemEvent::KeyDown { node_id, key: key_code, mods },
            SystemEvent::Submit { node_id },
        ]);
        assert_eq!(submits.load(std::sync::atomic::Ordering::Relaxed), 1);
        assert_eq!(text(&engine), "one\nx\ntwo\nthree");
        type_text(&mut engine, "\n");
        assert_eq!(text(&engine), "one\nx\ntwo\nthree\n");
        // Tab moves the focus, unless the TextEdit keeps it.
        set(&mut engine, "keeps_tab", true.into());
        key(&mut engine, KeyCode::Tab, plain());
        assert_eq!(text(&engine), "one\nx\ntwo\nthree\n\t");
    }

    #[test]
    fn a_click_puts_the_cursor_under_the_mouse() {
        let mut engine = engine_with(&[("multiline", true.into()), ("text", "abcdef\nghijkl".into())]);
        // Second line (row of 19.2 from y 20), between the 3rd and 4th character (8 px each, from x 10).
        click(&mut engine, 10.0 + 3.0 * 8.0 + 1.0, 20.0 + 19.2 + 5.0);
        assert!(engine.get_bool_property_of_node("edit", "focused", false));
        assert_eq!((num(&engine, "cursor_line"), num(&engine, "cursor_col")), (1.0, 3.0));
        // A drag selects; the focus is kept when released outside of it.
        let node_id = NodeId::default();
        let button = MouseButton::Left;
        frame(&mut engine, &[SystemEvent::MouseDown { node_id, x: 12.0, y: 25.0, button }]);
        frame(&mut engine, &[SystemEvent::MouseMove { node_id, x: 300.0, y: 25.0, delta_x: 0.0, delta_y: 0.0 }]);
        frame(&mut engine, &[SystemEvent::MouseUp { node_id, x: 300.0, y: 25.0, button }, SystemEvent::Click { node_id, x: 300.0, y: 25.0, button }]);
        assert_eq!(engine.edit_selected_text("edit"), "abcdef");
        assert!(engine.get_bool_property_of_node("edit", "focused", false));
    }

    #[test]
    fn the_text_scrolls_to_the_cursor() {
        let long: Vec<String> = (0..50).map(|i| format!("line {i}")).collect();
        let mut engine = engine_with(&[("multiline", true.into()), ("text", long.join("\n").into())]);
        engine.set_focused_node("edit");
        assert!((num(&engine, "content_height") - (49.0 * 19.2 + 16.0)).abs() < 0.01);
        key(&mut engine, KeyCode::End, ctrl());
        let max = num(&engine, "content_height") - 100.0;
        assert!((num(&engine, "scroll_y") - max).abs() < 0.01, "{}", num(&engine, "scroll_y"));
        key(&mut engine, KeyCode::Home, ctrl());
        assert_eq!(num(&engine, "scroll_y"), 0.0);
        // The wheel scrolls it, not the cursor.
        let node_id = NodeId::default();
        engine.set_mouse_position(50.0, 50.0);
        frame(&mut engine, &[SystemEvent::MouseWheel { node_id, delta_x: 0.0, delta_y: -1.0 }]);
        assert!((num(&engine, "scroll_y") - 3.0 * 19.2).abs() < 0.01);
        assert_eq!(num(&engine, "cursor_line"), 0.0);
        // One line wider than the box: scrolled sideways.
        let mut engine = engine_with(&[("text", "x".repeat(40).into())]);
        engine.set_focused_node("edit");
        key(&mut engine, KeyCode::End, plain());
        assert_eq!(num(&engine, "scroll_x"), 40.0 * 8.0 - 200.0 + 2.0);
    }

    #[test]
    fn long_lines_wrap_in_rows() {
        // 30 characters of 8 px: 240 px in a box of 200, broken after "aaaa ".
        let mut engine = engine_with(&[("multiline", true.into()), ("text", "aaaa bbbbbbbbbbbbbbbbbbbbbbbbb".into())]);
        engine.set_focused_node("edit");
        assert!((num(&engine, "content_height") - (19.2 + 16.0)).abs() < 0.01);
        // End goes to the end of the first row, Down to the second.
        key(&mut engine, KeyCode::End, plain());
        assert_eq!(num(&engine, "cursor_col"), 5.0);
        key(&mut engine, KeyCode::Down, plain());
        key(&mut engine, KeyCode::Home, plain());
        assert_eq!(num(&engine, "cursor_col"), 5.0);
        set(&mut engine, "wrap", "none".into());
        frame(&mut engine, &[]);
        assert!((num(&engine, "content_height") - 16.0).abs() < 0.01);
    }

    #[test]
    fn read_only_text_is_selected_not_changed() {
        let mut engine = engine_with(&[("text", "fixed".into()), ("read_only", true.into())]);
        engine.set_focused_node("edit");
        type_text(&mut engine, "x");
        key(&mut engine, KeyCode::Backspace, plain());
        key(&mut engine, KeyCode::A, ctrl());
        key(&mut engine, KeyCode::C, ctrl());
        assert_eq!((text(&engine).as_str(), engine.clipboard.as_str()), ("fixed", "fixed"));
    }

    /// Lines in a vector, that can be shared with a thread.
    struct Log(Vec<String>);

    impl RmlTableModel for Log {
        fn row_count(&self) -> usize {
            self.0.len()
        }
        fn col_count(&self) -> usize {
            1
        }
        fn data(&self, row: usize, _: usize, _: &str) -> AbstractValue {
            AbstractValue::String(self.0[row].clone())
        }
        fn set_data(&mut self, row: usize, _: usize, _: &str, value: AbstractValue) -> bool {
            self.0[row] = value.to_string();
            true
        }
        fn insert_row(&mut self, at: usize, roles: &[(&str, AbstractValue)]) -> bool {
            self.0.insert(at, roles[0].1.to_string());
            true
        }
        fn remove_row(&mut self, row: usize) -> bool {
            self.0.remove(row);
            true
        }
    }

    #[test]
    fn a_text_edit_edits_the_lines_of_a_model() {
        let mut engine = engine_with(&[("multiline", true.into()), ("model_name", "doc".into())]);
        engine.attach_table_model("doc", Box::new(Log(vec!["first".into(), "second".into()])));
        frame(&mut engine, &[]);
        engine.set_focused_node("edit");
        assert_eq!(engine.edit_text("edit"), "first\nsecond");
        key(&mut engine, KeyCode::End, plain());
        type_text(&mut engine, "!\nnew");
        let rows: Vec<String> = (0..engine.model_row_count("doc")).map(|r| engine.model_get_cell("doc", r, 0, "text").to_string()).collect();
        assert_eq!(rows, ["first!", "new", "second"]);
        // Its text is not copied into `text`.
        assert_eq!(text(&engine), "");
        // The application changes the model: the cursor follows its line.
        engine.model_insert_row_at("doc", 0, &[("text", AbstractValue::String("zero".into()))]);
        frame(&mut engine, &[]);
        assert_eq!((num(&engine, "cursor_line"), num(&engine, "cursor_col")), (2.0, 3.0));
        assert!(!engine.get_bool_property_of_node("edit", "can_undo", true));
    }

    #[test]
    fn a_log_filled_by_a_thread_is_followed() {
        let mut engine = engine_with(&[("multiline", true.into()), ("model_name", "log".into()), ("follow", true.into()), ("read_only", true.into())]);
        engine.attach_shared_model("log", Log(vec![]));
        let shared = engine.shared_model("log");
        std::thread::spawn(move || {
            for i in 0..40 {
                shared.add(&[("text", AbstractValue::String(format!("event {i}")))]);
            }
        })
        .join()
        .unwrap();
        engine.poll_threads();
        frame(&mut engine, &[]);
        assert_eq!(num(&engine, "line_count"), 40.0);
        let max = num(&engine, "content_height") - 100.0;
        assert!((num(&engine, "scroll_y") - max).abs() < 0.01);
        // Scrolled up by the user: it stays there.
        engine.set_mouse_position(50.0, 50.0);
        frame(&mut engine, &[SystemEvent::MouseWheel { node_id: NodeId::default(), delta_x: 0.0, delta_y: 1.0 }]);
        let scrolled = num(&engine, "scroll_y");
        engine.shared_model("log").add(&[("text", AbstractValue::String("more".into()))]);
        engine.poll_threads();
        frame(&mut engine, &[]);
        assert_eq!(num(&engine, "scroll_y"), scrolled);
    }
}
