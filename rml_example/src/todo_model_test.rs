use rml_core::prelude::*;
use rml_macros::rml;
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

fn window_conf() -> Conf {
    Conf {
        window_title: "RML Model Comparison".to_owned(),
        window_width: 980,
        window_height: 680,
        window_resizable: true,
        platform: miniquad::conf::Platform {
            linux_backend: miniquad::conf::LinuxBackend::WaylandOnly,
            ..Default::default()
        },
        high_dpi: true,
        ..Default::default()
    }
}

// ── Vec model (10 000 items pre-allocated) ────────────────────────────────────

thread_local! {
    static VEC_TODOS: RefCell<Vec<(String, bool)>> = RefCell::new(Vec::new());
}

struct VecTodoModel;

impl RmlTableModel for VecTodoModel {
    fn row_count(&self) -> usize { VEC_TODOS.with(|t| t.borrow().len()) }
    fn col_count(&self) -> usize { 1 }

    fn data(&self, row: usize, _: usize, role: &str) -> AbstractValue {
        VEC_TODOS.with(|t| {
            let t = t.borrow();
            match role {
                "text" => AbstractValue::String(t[row].0.clone()),
                "done" => AbstractValue::Bool(t[row].1),
                _ => AbstractValue::Null,
            }
        })
    }

    fn set_data(&mut self, row: usize, _: usize, role: &str, value: AbstractValue) -> bool {
        VEC_TODOS.with(|t| {
            let mut t = t.borrow_mut();
            match (role, value) {
                ("text", AbstractValue::String(s)) => { t[row].0 = s; true }
                ("done", AbstractValue::Bool(b))   => { t[row].1 = b; true }
                _ => false,
            }
        })
    }

    fn insert_row(&mut self, at: usize, roles: &[(&str, AbstractValue)]) -> bool {
        let text = roles.iter().find_map(|(r, v)| {
            (*r == "text").then(|| if let AbstractValue::String(s) = v { s.clone() } else { String::new() })
        }).unwrap_or_default();
        let done = roles.iter().find_map(|(r, v)| {
            (*r == "done").then(|| if let AbstractValue::Bool(b) = v { *b } else { false })
        }).unwrap_or(false);
        VEC_TODOS.with(|t| {
            let mut t = t.borrow_mut();
            let len = t.len();
            t.insert(at.min(len), (text, done));
        });
        true
    }

    fn remove_row(&mut self, row: usize) -> bool {
        VEC_TODOS.with(|t| {
            let mut t = t.borrow_mut();
            if row < t.len() { t.remove(row); true } else { false }
        })
    }
}

// ── Lazy model (1 000 000 items, zero allocation at startup) ──────────────────
//
// Seed rows (0..SEED_COUNT) are generated lazily. Mutations are tracked via
// separate maps without changing row positions:
//   LAZY_TEXT    : text overrides for edited seed rows
//   LAZY_DONE    : done overrides for toggled seed rows
//   LAZY_DELETED : actual seed indices that have been deleted (sorted set)
//   LAZY_INSERTS : rows appended via Add (after the seed block)

const SEED_COUNT: usize = 1_000_000;

thread_local! {
    static LAZY_TEXT:    RefCell<HashMap<usize, String>> = RefCell::new(HashMap::new());
    static LAZY_DONE:    RefCell<HashMap<usize, bool>>   = RefCell::new(HashMap::new());
    static LAZY_DELETED: RefCell<BTreeSet<usize>>        = RefCell::new(BTreeSet::new());
    static LAZY_INSERTS: RefCell<Vec<(String, bool)>>    = RefCell::new(Vec::new());
}

fn lazy_seed_len() -> usize {
    SEED_COUNT - LAZY_DELETED.with(|d| d.borrow().len())
}

// Map a logical seed row (0..seed_len) to its actual index in the full seed range,
// skipping deleted indices. BTreeSet is sorted so we can short-circuit.
fn logical_to_actual(logical: usize) -> usize {
    LAZY_DELETED.with(|d| {
        let d = d.borrow();
        let mut actual = logical;
        for &del in d.iter() {
            if del <= actual { actual += 1; } else { break; }
        }
        actual
    })
}

struct LazyTodoModel;

impl RmlTableModel for LazyTodoModel {
    fn row_count(&self) -> usize {
        lazy_seed_len() + LAZY_INSERTS.with(|i| i.borrow().len())
    }
    fn col_count(&self) -> usize { 1 }

    fn data(&self, row: usize, _: usize, role: &str) -> AbstractValue {
        let seed_len = lazy_seed_len();
        if row < seed_len {
            let actual = logical_to_actual(row);
            match role {
                "text" => {
                    let default = format!("Todo #{:07}", actual + 1);
                    AbstractValue::String(
                        LAZY_TEXT.with(|t| t.borrow().get(&actual).cloned()).unwrap_or(default)
                    )
                }
                "done" => {
                    let default = actual % 3 == 0;
                    AbstractValue::Bool(
                        LAZY_DONE.with(|d| *d.borrow().get(&actual).unwrap_or(&default))
                    )
                }
                _ => AbstractValue::Null,
            }
        } else {
            let ov = row - seed_len;
            LAZY_INSERTS.with(|i| {
                let i = i.borrow();
                match role {
                    "text" => AbstractValue::String(i[ov].0.clone()),
                    "done" => AbstractValue::Bool(i[ov].1),
                    _ => AbstractValue::Null,
                }
            })
        }
    }

    fn set_data(&mut self, row: usize, _: usize, role: &str, value: AbstractValue) -> bool {
        let seed_len = lazy_seed_len();
        if row < seed_len {
            let actual = logical_to_actual(row);
            match (role, value) {
                ("text", AbstractValue::String(s)) => { LAZY_TEXT.with(|t| t.borrow_mut().insert(actual, s)); true }
                ("done", AbstractValue::Bool(b))   => { LAZY_DONE.with(|d| d.borrow_mut().insert(actual, b)); true }
                _ => false,
            }
        } else {
            let ov = row - seed_len;
            LAZY_INSERTS.with(|i| {
                let mut i = i.borrow_mut();
                match (role, value) {
                    ("text", AbstractValue::String(s)) => { i[ov].0 = s; true }
                    ("done", AbstractValue::Bool(b))   => { i[ov].1 = b; true }
                    _ => false,
                }
            })
        }
    }

    fn insert_row(&mut self, at: usize, roles: &[(&str, AbstractValue)]) -> bool {
        let text = roles.iter().find_map(|(r, v)| {
            (*r == "text").then(|| if let AbstractValue::String(s) = v { s.clone() } else { String::new() })
        }).unwrap_or_default();
        let done = roles.iter().find_map(|(r, v)| {
            (*r == "done").then(|| if let AbstractValue::Bool(b) = v { *b } else { false })
        }).unwrap_or(false);
        let inserts_len = LAZY_INSERTS.with(|i| i.borrow().len());
        let ov_at = at.saturating_sub(lazy_seed_len()).min(inserts_len);
        LAZY_INSERTS.with(|i| i.borrow_mut().insert(ov_at, (text, done)));
        true
    }

    fn remove_row(&mut self, row: usize) -> bool {
        let seed_len = lazy_seed_len();
        if row < seed_len {
            let actual = logical_to_actual(row);
            LAZY_DELETED.with(|d| d.borrow_mut().insert(actual));
            true
        } else {
            let ov = row - seed_len;
            LAZY_INSERTS.with(|i| {
                let mut i = i.borrow_mut();
                if ov < i.len() { i.remove(ov); true } else { false }
            })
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

            Palette { id: palette on_ready: { $.palette.preset_warm(); } }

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
                        let vec_total   = VEC_TODOS.with(|t| t.borrow().len());
                        let lazy_total  = lazy_seed_len() + LAZY_INSERTS.with(|i| i.borrow().len());
                        let vec_pool    = $.vec_list.pool_size as usize;
                        let lazy_pool   = $.lazy_list.pool_size as usize;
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
        }
    );

    // Pre-populate Vec model with 10 000 items (fast: Vec push only)
    VEC_TODOS.with(|t| {
        let mut todos = t.borrow_mut();
        todos.reserve(10_000);
        for i in 0..10_000usize {
            todos.push((format!("Todo #{:05}", i + 1), i % 3 == 0));
        }
    });

    engine.attach_table_model("vec_model",  Box::new(VecTodoModel));
    // Lazy model: row_count() = 1_000_000 but attach is O(N) bulk-extend, ~instant
    engine.attach_table_model("lazy_model", Box::new(LazyTodoModel));

    let font = load_ttf_font("./LiberationSerif-Regular.ttf").await.unwrap();
    engine.add_font("liberation".to_string(), font);
    engine.set_default_font("liberation");

    loop {
        engine.process_events();
        clear_background(Color::from_rgba(245, 245, 245, 255));
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
