use rml_core::prelude::*;
use rml_macros::{rml, RmlModelItem};
use std::sync::{Arc, Mutex};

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
        ..Default::default()
    }
}

// Field names must match the RML template property names.
#[derive(RmlModelItem, Clone)]
struct TodoItem {
    todo_text: String,
    done: bool,
}

#[macroquad::main(window_conf)]
async fn main() {
    // The model is the source of truth.
    // Arc<Mutex<>> lets it be shared with add-button callbacks (which are closures
    // in the outer setup code and CAN capture outer-scope variables).
    let todos: Arc<Mutex<RmlModel<TodoItem>>> =
        Arc::new(Mutex::new(RmlModel::new("todo_row")));

    // One clone per closure that captures the model.
    let todos_submit = todos.clone();
    let todos_click  = todos.clone();

    let mut engine = rml!(
        Node {
            id: root
            anchors: fill
            color: rgba(245, 245, 245, 255)

            // on_ready is inlined at engine-init time (not a closure), so the
            // generated todos_create_item / todos_delete_item fns are in scope here.
            on_ready: {
                todos.lock().unwrap().set_fns(todos_create_item, todos_delete_item);
                engine.attach_model("todos", todos.clone(), todos_delete_item);
            }

            Text {
                id: title
                text: "Todo List (model)"
                anchors: horizontal_center | top
                top_margin: 20
                font_size: 28
                color: rgba(50, 50, 50, 255)
            }

            Row {
                id: input_row
                anchors: horizontal_center | top
                top_margin: 65
                spacing: 8

                TextInput {
                    id: todo_input
                    width: 300
                    height: 36
                    placeholder: "New todo..."
                    color: WHITE
                    text_color: rgba(30, 30, 30, 255)
                    font_size: 16

                    // This closure is in outer setup code and can capture todos_submit.
                    on_submit: {
                        let text = $.todo_input.text.clone();
                        if !text.is_empty() {
                            todos_submit.lock().unwrap().push(engine, TodoItem {
                                todo_text: text,
                                done: false,
                            });
                            engine.set_property_of_node("todo_input", "text", AbstractValue::String(String::new()));
                        }
                    }
                }

                Rectangle {
                    id: add_btn
                    width: 60
                    height: 36
                    color: rgba(70, 130, 180, 255)
                    radius: 4

                    Text {
                        id: add_btn_label
                        text: "Add"
                        anchors: center
                        font_size: 16
                        color: WHITE
                    }

                    MouseArea {
                        id: add_btn_area
                        anchors: fill

                        on_click: {
                            let text = $.todo_input.text.clone();
                            if !text.is_empty() {
                                todos_click.lock().unwrap().push(engine, TodoItem {
                                    todo_text: text,
                                    done: false,
                                });
                                engine.set_property_of_node("todo_input", "text", AbstractValue::String(String::new()));
                            }
                        }
                    }
                }
            }

            Column {
                id: todo_list
                anchors: horizontal_center | top
                top_margin: 120
                spacing: 6

                Repeater {
                    id: todos

                    Row {
                        id: todo_row
                        string todo_text: ""
                        bool done: false
                        spacing: 8
                        height: 30

                        Rectangle {
                            id: todo_check_bg
                            width: 30
                            height: 30
                            color: { if $.todo_row.done { Color::from_rgba(70, 180, 70, 255) } else { WHITE } }
                            radius: 4

                            Text {
                                id: todo_check_label
                                text: { if $.todo_row.done { "v".to_string() } else { " ".to_string() } }
                                anchors: center
                                font_size: 18
                                color: rgba(50, 50, 50, 255)
                            }

                            MouseArea {
                                id: todo_check_area
                                anchors: fill
                                on_click: {
                                    $.todo_row.done = !$.todo_row.done;
                                }
                            }
                        }

                        Text {
                            id: todo_label
                            text: { $.todo_row.todo_text.clone() }
                            width: 320
                            height: 30
                            font_size: 16
                            color: { if $.todo_row.done {
                                Color::from_rgba(160, 160, 160, 255)
                            } else {
                                Color::from_rgba(30, 30, 30, 255)
                            }}
                        }

                        Rectangle {
                            id: todo_delete_bg
                            width: 24
                            height: 24
                            color: rgba(200, 60, 60, 255)
                            radius: 4

                            Text {
                                id: todo_delete_label
                                text: "x"
                                anchors: center
                                font_size: 16
                                color: WHITE
                            }

                            // Template callbacks are inside the generated todos_create_item
                            // fn item and cannot capture outer-scope Arc<Mutex<>>. Use
                            // engine.model_remove instead — it deletes the node AND keeps
                            // the model's items Vec in sync via the attached reference.
                            MouseArea {
                                id: todo_delete_area
                                anchors: fill
                                on_click: {
                                    engine.model_remove("todos", $.todo_row.index as u32);
                                }
                            }
                        }
                    }
                }
            }
        }
    );

    // Model is the source of truth: push/remove act immediately on the engine.
    // No sync step needed in the loop.
    loop {
        engine.process_events();
        clear_background(Color::from_rgba(245, 245, 245, 255));
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
