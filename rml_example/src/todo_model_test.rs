use rml_core::prelude::*;
use rml_macros::rml;
use std::cell::RefCell;

fn window_conf() -> Conf {
    Conf {
        window_title: "RML TodoList (Model)".to_owned(),
        window_width: 480,
        window_height: 600,
        window_resizable: true,
        platform: miniquad::conf::Platform {
            linux_backend: miniquad::conf::LinuxBackend::WaylandOnly,
            ..Default::default()
        },
        high_dpi: true,
        ..Default::default()
    }
}

// ── Model ─────────────────────────────────────────────────────────────────────

thread_local! {
    static TODOS: RefCell<Vec<(String, bool)>> = RefCell::new(Vec::new());
}

struct TodoModel;

impl RmlTableModel for TodoModel {
    fn row_count(&self) -> usize {
        TODOS.with(|t| t.borrow().len())
    }
    fn col_count(&self) -> usize {
        1
    }

    fn data(&self, row: usize, _col: usize, role: &str) -> AbstractValue {
        TODOS.with(|t| {
            let t = t.borrow();
            match role {
                "text" => AbstractValue::String(t[row].0.clone()),
                "done" => AbstractValue::Bool(t[row].1),
                _ => AbstractValue::Null,
            }
        })
    }

    fn set_data(&mut self, row: usize, _col: usize, role: &str, value: AbstractValue) -> bool {
        TODOS.with(|t| {
            let mut t = t.borrow_mut();
            match (role, value) {
                ("text", AbstractValue::String(s)) => {
                    t[row].0 = s;
                    true
                }
                ("done", AbstractValue::Bool(b)) => {
                    t[row].1 = b;
                    true
                }
                _ => false,
            }
        })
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
                (*r == "done").then(|| {
                    if let AbstractValue::Bool(b) = v {
                        *b
                    } else {
                        false
                    }
                })
            })
            .unwrap_or(false);
        TODOS.with(|t| {
            let mut t = t.borrow_mut();
            let at = at.min(t.len());
            t.insert(at, (text, done));
        });
        true
    }

    fn remove_row(&mut self, row: usize) -> bool {
        TODOS.with(|t| {
            let mut t = t.borrow_mut();
            if row < t.len() {
                t.remove(row);
                true
            } else {
                false
            }
        })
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

            Palette {
                id: palette
                on_ready: {
                    $.palette.preset_warm();
                }
            }

            Text {
                id: title
                text: "Todo List (model)"
                anchors: horizontal_center | top
                top_margin: 20
                font_size: 28
                color: rgba(50, 50, 50, 255)
            }

            Text {
                id: stats_label
                text: ""
                anchors: horizontal_center | bottom
                bottom_margin: 20
                font_size: 13
                color: rgba(100, 100, 100, 255)
            }

            Row {
                id: input_row
                anchors: horizontal_center | top
                top_margin: 65
                spacing: 8

                fn add() {
                    let text = $.todo_input.text.clone();
                    if !text.is_empty() {
                        engine.model_insert_row("todo_model", &[
                            ("text", AbstractValue::String(text)),
                            ("done", AbstractValue::Bool(false)),
                        ]);
                        $.todo_input.text = "".to_string();
                    }
                    $.todo_input.focus()
                }

                TextField {
                    id: todo_input
                    width: 300
                    height: 36
                    placeholder: "New todo..."
                    text_color: rgba(30, 30, 30, 255)
                    font_size: 16

                    on_submit: { $.input_row.add() }
                }

                Button {
                    id: add_btn
                    width: 60
                    height: 36
                    text: "Add"
                    on_click: { $.input_row.add() }
                }
            }

            ListView {
                id: todo_list
                anchors: horizontal_center | top
                top_margin: 115
                width: 420
                height: { $.root.computed_height - 165.0 }
                model: todo_model
                model.text: string
                model.done: bool
                item_height: 36
                pool_size: { ($.root.computed_height / 36.0).ceil() + 2.0 }

                Row {
                    id: todo_row
                    spacing: 8
                    height: 36

                    CheckBox {
                        id: todo_check
                        size: 24
                        checked: { $.todo_list.model.done }
                        on_change: {
                            let row = $.todo_row.row as usize;
                            engine.model_set_cell("todo_model", row, 0, "done",
                                AbstractValue::Bool(!$.todo_list.model.done));
                            engine.model_notify_cell("todo_model", row, 0);
                        }
                    }

                    Text {
                        id: todo_label
                        text: { $.todo_list.model.text.clone() }
                        width: 280
                        font_size: 16
                        color: { if $.todo_list.model.done {
                            Color::from_rgba(160, 160, 160, 255)
                        } else {
                            Color::from_rgba(30, 30, 30, 255)
                        }}
                    }

                    Button {
                        id: todo_edit_bg
                        width: 24
                        height: 24
                        text: "E"
                        on_click: {
                            $.edit_popup.editing_key  = $.todo_row.row;
                            $.edit_popup.editing_text = $.todo_list.model.text.clone();
                            $.edit_popup.editing_done = $.todo_list.model.done;
                            $.edit_popup.editing_active = true;
                        }
                    }

                    Button {
                        id: todo_delete_bg
                        width: 24
                        height: 24
                        color: rgba(200, 60, 60, 255)
                        text: "X"
                        on_click: {
                            engine.model_remove_row("todo_model", $.todo_row.row as usize);
                        }
                    }
                }
            }

            Popup {
                id: edit_popup
                visible: $.edit_popup.editing_active
                title: "Modifier"

                bool editing_active: false
                string editing_text: ""
                number editing_key: 0
                bool editing_done: false

                on_confirm: {
                    let row      = $.edit_popup.editing_key as usize;
                    let new_text = $.edit_popup_field_input.text.clone();
                    let done     = $.edit_popup.editing_done;
                    engine.model_set_cell("todo_model", row, 0, "text",
                        AbstractValue::String(new_text));
                    engine.model_set_cell("todo_model", row, 0, "done",
                        AbstractValue::Bool(done));
                    engine.model_notify_cell("todo_model", row, 0);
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

    // Pre-populate 200 todos so we can observe the pool in action
    TODOS.with(|t| {
        let mut todos = t.borrow_mut();
        for i in 0..200usize {
            todos.push((format!("Todo #{:03}", i + 1), i % 3 == 0));
        }
    });

    engine.attach_table_model("todo_model", Box::new(TodoModel));

    let font = load_ttf_font("./LiberationSerif-Regular.ttf")
        .await
        .unwrap();
    engine.add_font("liberation".to_string(), font);
    engine.set_default_font("liberation");

    loop {
        engine.process_events();
        clear_background(Color::from_rgba(245, 245, 245, 255));
        rml_core::draw::draw_root(&mut engine);

        // Count visible (rendered) pool slots
        let pool_size: usize = engine.get_number_property_of_node("todo_list", "pool_size", 20.0) as usize;
        let rendered = (0..pool_size).filter(|i| {
            engine.get_bool_property_of_node(&format!("todo_row_{}", i), "visible", false)
        }).count();
        let total = TODOS.with(|t| t.borrow().len());
        engine.set_property_of_node("stats_label", "text",
            AbstractValue::String(format!(
                "Modèle: {} items  |  Pool: {} slots  |  Rendus: {}",
                total, pool_size, rendered
            )));

        next_frame().await
    }
}
