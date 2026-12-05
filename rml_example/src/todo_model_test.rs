use rml_core::prelude::*;
use rml_macros::rml;
use std::collections::{BTreeSet, HashMap};

fn window_conf() -> Conf {
    Conf {
        window_title: "RML Model Comparison".to_owned(),
        window_width: 980,
        window_height: 750,
        window_resizable: true,
        platform: miniquad::conf::Platform {
            linux_backend: miniquad::conf::LinuxBackend::WaylandWithX11Fallback,
            ..Default::default()
        },
        high_dpi: true,
        ..Default::default()
    }
}

// ── Vec model ─────────────────────────────────────────────────────────────────

struct VecTodoModel {
    todos: Vec<(String, bool)>,
}

impl VecTodoModel {
    fn new(count: usize) -> Self {
        Self {
            todos: (0..count)
                .map(|i| (format!("Todo #{:05}", i + 1), i % 3 == 0))
                .collect(),
        }
    }
}

impl RmlTableModel for VecTodoModel {
    fn row_count(&self) -> usize {
        self.todos.len()
    }
    fn col_count(&self) -> usize {
        1
    }

    fn data(&self, row: usize, _: usize, role: &str) -> AbstractValue {
        match role {
            "text" => AbstractValue::String(self.todos[row].0.clone()),
            "done" => AbstractValue::Bool(self.todos[row].1),
            _ => AbstractValue::Null,
        }
    }

    fn set_data(&mut self, row: usize, _: usize, role: &str, value: AbstractValue) -> bool {
        match (role, value) {
            ("text", AbstractValue::String(s)) => {
                self.todos[row].0 = s;
                true
            }
            ("done", AbstractValue::Bool(b)) => {
                self.todos[row].1 = b;
                true
            }
            _ => false,
        }
    }

    fn insert_row(&mut self, at: usize, roles: &[(&str, AbstractValue)]) -> bool {
        let text = roles
            .iter()
            .find_map(|(r, v)| {
                (*r == "text").then(|| {
                    if let AbstractValue::String(s) = v {
                        s.clone()
                    } else {
                        String::new()
                    }
                })
            })
            .unwrap_or_default();
        let done = roles
            .iter()
            .find_map(|(r, v)| {
                (*r == "done").then_some({
                    if let AbstractValue::Bool(b) = v {
                        *b
                    } else {
                        false
                    }
                })
            })
            .unwrap_or(false);
        let len = self.todos.len();
        self.todos.insert(at.min(len), (text, done));
        true
    }

    fn remove_row(&mut self, row: usize) -> bool {
        if row < self.todos.len() {
            self.todos.remove(row);
            true
        } else {
            false
        }
    }
}

// ── Lazy model ────────────────────────────────────────────────────────────────
//
// Seed rows (0..SEED_COUNT) are generated lazily — no allocation at startup.
// Mutations are stored in fields without changing row positions:
//   text     : text overrides for edited seed rows
//   done     : done overrides for toggled seed rows
//   deleted  : actual seed indices that have been deleted (sorted set)
//   inserts  : rows appended after the seed block via Add

const SEED_COUNT: usize = 1_000_000;

struct LazyTodoModel {
    text: HashMap<usize, String>,
    done: HashMap<usize, bool>,
    deleted: BTreeSet<usize>,
    inserts: Vec<(String, bool)>,
}

impl LazyTodoModel {
    fn new() -> Self {
        Self {
            text: HashMap::new(),
            done: HashMap::new(),
            deleted: BTreeSet::new(),
            inserts: Vec::new(),
        }
    }

    fn seed_len(&self) -> usize {
        SEED_COUNT - self.deleted.len()
    }

    // Map logical row (0..seed_len) to its actual index in the seed range,
    // skipping over deleted indices. BTreeSet is sorted so we can short-circuit.
    fn logical_to_actual(&self, logical: usize) -> usize {
        let mut actual = logical;
        for &del in &self.deleted {
            if del <= actual {
                actual += 1;
            } else {
                break;
            }
        }
        actual
    }
}

impl RmlTableModel for LazyTodoModel {
    fn row_count(&self) -> usize {
        self.seed_len() + self.inserts.len()
    }
    fn col_count(&self) -> usize {
        1
    }

    fn data(&self, row: usize, _: usize, role: &str) -> AbstractValue {
        if row < self.seed_len() {
            let actual = self.logical_to_actual(row);
            match role {
                "text" => AbstractValue::String(
                    self.text
                        .get(&actual)
                        .cloned()
                        .unwrap_or_else(|| format!("Todo #{:07}", actual + 1)),
                ),
                "done" => {
                    AbstractValue::Bool(*self.done.get(&actual).unwrap_or(&actual.is_multiple_of(3)))
                }
                _ => AbstractValue::Null,
            }
        } else {
            let ov = row - self.seed_len();
            match role {
                "text" => AbstractValue::String(self.inserts[ov].0.clone()),
                "done" => AbstractValue::Bool(self.inserts[ov].1),
                _ => AbstractValue::Null,
            }
        }
    }

    fn set_data(&mut self, row: usize, _: usize, role: &str, value: AbstractValue) -> bool {
        if row < self.seed_len() {
            let actual = self.logical_to_actual(row);
            match (role, value) {
                ("text", AbstractValue::String(s)) => {
                    self.text.insert(actual, s);
                    true
                }
                ("done", AbstractValue::Bool(b)) => {
                    self.done.insert(actual, b);
                    true
                }
                _ => false,
            }
        } else {
            let ov = row - self.seed_len();
            match (role, value) {
                ("text", AbstractValue::String(s)) => {
                    self.inserts[ov].0 = s;
                    true
                }
                ("done", AbstractValue::Bool(b)) => {
                    self.inserts[ov].1 = b;
                    true
                }
                _ => false,
            }
        }
    }

    fn insert_row(&mut self, at: usize, roles: &[(&str, AbstractValue)]) -> bool {
        let text = roles
            .iter()
            .find_map(|(r, v)| {
                (*r == "text").then(|| {
                    if let AbstractValue::String(s) = v {
                        s.clone()
                    } else {
                        String::new()
                    }
                })
            })
            .unwrap_or_default();
        let done = roles
            .iter()
            .find_map(|(r, v)| {
                (*r == "done").then_some({
                    if let AbstractValue::Bool(b) = v {
                        *b
                    } else {
                        false
                    }
                })
            })
            .unwrap_or(false);
        let ov_at = at.saturating_sub(self.seed_len()).min(self.inserts.len());
        self.inserts.insert(ov_at, (text, done));
        true
    }

    fn remove_row(&mut self, row: usize) -> bool {
        if row < self.seed_len() {
            let actual = self.logical_to_actual(row);
            self.deleted.insert(actual);
            true
        } else {
            let ov = row - self.seed_len();
            if ov < self.inserts.len() {
                self.inserts.remove(ov);
                true
            } else {
                false
            }
        }
    }
}

// ── App ───────────────────────────────────────────────────────────────────────

#[macroquad::main(window_conf)]
async fn main() {
    let mut engine = rml!(

        import "components"

        Node {
            id: root
            anchors: fill
            color: rgba(245, 245, 245, 255)

            Palette { id: palette on_ready: { $.palette.preset_alucard(); } }

            Text {
                id: title
                text: "Model Comparison"
                anchors: horizontal_center | top
                top_margin: 12
                font_size: 20
                color: rgba(50, 50, 50, 255)
            }

            // ── Stats bar ─────────────────────────────────────────────────────
            Text {
                id: stats_label
                text: ""
                anchors: horizontal_center | bottom
                bottom_margin: 6
                font_size: 12
                color: rgba(100, 100, 100, 255)

                Timer {
                    interval: 0.5
                    running: true
                    on_tick: {
                        let vec_total  = engine.model_row_count("vec_model");
                        let lazy_total = engine.model_row_count("lazy_model");
                        let vec_pool   = engine.virtual_pool_size("vec_list");
                        let lazy_pool  = engine.virtual_pool_size("lazy_list");
                        let vec_vis = (0..vec_pool)
                            .filter(|i| engine.get_bool_property_of_node(&format!("vec_row_{}", i), "visible", false))
                            .count();
                        let lazy_vis = (0..lazy_pool)
                            .filter(|i| engine.get_bool_property_of_node(&format!("lazy_row_{}", i), "visible", false))
                            .count();
                        $.stats_label.text = format!(
                            "Vec: {} items  ({} rendus)    |    Lazy: {} items  ({} rendus)",
                            vec_total, vec_vis, lazy_total, lazy_vis
                        );
                    }
                }
            }

            // ── Left panel: Vec model ─────────────────────────────────────────
            Node {
                id: left_panel
                x: 8
                y: 48
                width: { $.root.computed_width / 2.0 - 12.0 }
                height: { $.root.computed_height - 72.0 }
                color: rgba(0, 0, 0, 0)

                Text {
                    id: left_header
                    text: "Vec  —  10 000 items"
                    anchors: horizontal_center | top
                    top_margin: 2
                    font_size: 13
                    color: rgba(100, 100, 100, 255)
                }

                Row {
                    id: vec_input_row
                    anchors: horizontal_center | top
                    top_margin: 22
                    spacing: 6

                    fn add_vec() {
                        let text = $.vec_input.text.clone();
                        if !text.is_empty() {
                            engine.model_insert_row("vec_model", &[
                                ("text", AbstractValue::String(text)),
                                ("done", AbstractValue::Bool(false)),
                            ]);
                            $.vec_input.text = "".to_string();
                        }
                        $.vec_input.focus()
                    }

                    TextField {
                        id: vec_input
                        width: { $.left_panel.computed_width - 76.0 }
                        height: 32
                        placeholder: "Nouveau todo…"
                        font_size: 14
                        on_submit: { $.vec_input_row.add_vec() }
                    }

                    Button {
                        id: vec_add_btn
                        width: 60
                        height: 32
                        text: "Add"
                        on_click: { $.vec_input_row.add_vec() }
                    }
                }

                ListView {
                    id: vec_list
                    anchors: top
                    top_margin: 62
                    width: { $.left_panel.computed_width }
                    height: { $.left_panel.computed_height - 62.0 }
                    model: vec_model
                    model.text: string
                    model.done: bool
                    item_height: 36
                    pool_size: { ($.left_panel.computed_height / 36.0).ceil() + 2.0 }

                    Row {
                        id: vec_row
                        height: 36
                        spacing: 6

                        CheckBox {
                            id: vec_check
                            size: 22
                            checked: { $.vec_list.model.done }
                            on_change: {
                                let row = $.vec_row.row as usize;
                                engine.model_set_cell("vec_model", row, 0, "done",
                                    AbstractValue::Bool(!$.vec_list.model.done));
                                engine.model_notify_cell("vec_model", row, 0);
                            }
                        }

                        Text {
                            id: vec_label
                            text: { $.vec_list.model.text.clone() }
                            width: { $.left_panel.computed_width - 108.0 }
                            font_size: 15
                            color: { if $.vec_list.model.done {
                                Color::from_rgba(160, 160, 160, 255)
                            } else {
                                Color::from_rgba(30, 30, 30, 255)
                            }}
                        }

                        Button {
                            id: vec_edit_btn
                            width: 26
                            height: 26
                            text: "E"
                            on_click: {
                                $.edit_popup.editing_model = "vec_model".to_string();
                                $.edit_popup.editing_key   = $.vec_row.row;
                                $.edit_popup.editing_text  = $.vec_list.model.text.clone();
                                $.edit_popup.editing_done  = $.vec_list.model.done;
                                $.edit_popup.editing_active = true;
                            }
                        }

                        Button {
                            id: vec_del_btn
                            width: 26
                            height: 26
                            color: rgba(200, 60, 60, 255)
                            text: "X"
                            on_click: {
                                engine.model_remove_row("vec_model", $.vec_row.row as usize);
                            }
                        }
                    }
                }
            }

            // ── Right panel: Lazy model ───────────────────────────────────────
            Node {
                id: right_panel
                x: { $.root.computed_width / 2.0 + 4.0 }
                y: 48
                width: { $.root.computed_width / 2.0 - 12.0 }
                height: { $.root.computed_height - 72.0 }
                color: rgba(0, 0, 0, 0)

                Text {
                    id: right_header
                    text: "Lazy  —  1 000 000 items"
                    anchors: horizontal_center | top
                    top_margin: 2
                    font_size: 13
                    color: rgba(100, 100, 100, 255)
                }

                Row {
                    id: lazy_input_row
                    anchors: horizontal_center | top
                    top_margin: 22
                    spacing: 6

                    fn add_lazy() {
                        let text = $.lazy_input.text.clone();
                        if !text.is_empty() {
                            engine.model_insert_row("lazy_model", &[
                                ("text", AbstractValue::String(text)),
                                ("done", AbstractValue::Bool(false)),
                            ]);
                            $.lazy_input.text = "".to_string();
                        }
                        $.lazy_input.focus()
                    }

                    TextField {
                        id: lazy_input
                        width: { $.right_panel.computed_width - 76.0 }
                        height: 32
                        placeholder: "Nouveau todo…"
                        font_size: 14
                        on_submit: { $.lazy_input_row.add_lazy() }
                    }

                    Button {
                        id: lazy_add_btn
                        width: 60
                        height: 32
                        text: "Add"
                        on_click: { $.lazy_input_row.add_lazy() }
                    }
                }

                ListView {
                    id: lazy_list
                    anchors: top
                    top_margin: 62
                    width: { $.right_panel.computed_width }
                    height: { $.right_panel.computed_height - 62.0 }
                    model: lazy_model
                    model.text: string
                    model.done: bool
                    item_height: 36
                    pool_size: { ($.right_panel.computed_height / 36.0).ceil() + 2.0 }

                    Row {
                        id: lazy_row
                        height: 36
                        spacing: 6

                        CheckBox {
                            id: lazy_check
                            size: 22
                            checked: { $.lazy_list.model.done }
                            on_change: {
                                let row = $.lazy_row.row as usize;
                                engine.model_set_cell("lazy_model", row, 0, "done",
                                    AbstractValue::Bool(!$.lazy_list.model.done));
                                engine.model_notify_cell("lazy_model", row, 0);
                            }
                        }

                        Text {
                            id: lazy_label
                            text: { $.lazy_list.model.text.clone() }
                            width: { $.right_panel.computed_width - 108.0 }
                            font_size: 15
                            color: { if $.lazy_list.model.done {
                                Color::from_rgba(160, 160, 160, 255)
                            } else {
                                Color::from_rgba(30, 30, 30, 255)
                            }}
                        }

                        Button {
                            id: lazy_edit_btn
                            width: 26
                            height: 26
                            text: "E"
                            on_click: {
                                $.edit_popup.editing_model = "lazy_model".to_string();
                                $.edit_popup.editing_key   = $.lazy_row.row;
                                $.edit_popup.editing_text  = $.lazy_list.model.text.clone();
                                $.edit_popup.editing_done  = $.lazy_list.model.done;
                                $.edit_popup.editing_active = true;
                            }
                        }

                        Button {
                            id: lazy_del_btn
                            width: 26
                            height: 26
                            color: rgba(200, 60, 60, 255)
                            text: "X"
                            on_click: {
                                engine.model_remove_row("lazy_model", $.lazy_row.row as usize);
                            }
                        }
                    }
                }
            }

            // ── Shared edit popup ─────────────────────────────────────────────
            Popup {
                id: edit_popup
                visible: $.edit_popup.editing_active
                title: "Modifier"

                bool   editing_active: false
                string editing_model:  ""
                string editing_text:   ""
                number editing_key:    0
                bool   editing_done:   false

                on_confirm: {
                    let model    = $.edit_popup.editing_model.clone();
                    let row      = $.edit_popup.editing_key as usize;
                    let new_text = $.edit_popup_field_input.text.clone();
                    let done     = $.edit_popup.editing_done;
                    engine.model_set_cell(&model, row, 0, "text", AbstractValue::String(new_text));
                    engine.model_set_cell(&model, row, 0, "done", AbstractValue::Bool(done));
                    engine.model_notify_cell(&model, row, 0);
                    $.edit_popup.editing_active = false;
                }
                on_cancel: { $.edit_popup.editing_active = false; }

                TextField {
                    id: edit_popup_field
                    width: 340
                    height: 36
                    anchors: horizontal_center | top
                    top_margin: 246
                    text: { $.edit_popup.editing_text }
                    on_submit: { emit(engine, "edit_popup", "confirm"); }
                }
            }

            FpsCounter {
                anchors: top | right
                top_margin: 2
                right_margin: 2
                z_index: 20
            }
        }
    );

    engine.attach_table_model("vec_model", Box::new(VecTodoModel::new(10_000)));
    engine.attach_table_model("lazy_model", Box::new(LazyTodoModel::new()));

    let font = load_ttf_font("./LiberationSerif-Regular.ttf")
        .await
        .unwrap();
    engine.add_font("liberation".to_string(), font);
    engine.set_default_font("liberation");

    loop {
        engine.process_events();
        clear_background(Color::from_rgba(245, 245, 245, 255));
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
