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
    // Model lives here and is shared via Arc<Mutex<>> with the add-button callbacks.
    // Because template callbacks run inside the generated `todos_create_item` fn item,
    // they cannot capture outer-scope variables — delete still uses todos_delete_item
    // directly in the template. Full bidirectional model tracking is a future step.
    let model: Arc<Mutex<RmlModel<TodoItem>>> =
        Arc::new(Mutex::new(RmlModel::new("todo_row")));

    // One clone per callback that captures the model.
    let model_ready  = model.clone(); // on_ready: registers fn pointers
    let model_submit = model.clone(); // on_submit of todo_input
    let model_click  = model.clone(); // on_click of add button

    let mut engine = rml!(
        Node {
            id: root
            anchors: fill
            color: rgba(245, 245, 245, 255)

            // Register the Repeater helpers while they are in scope.
            // on_ready blocks are inlined at engine-init time, not closures,
            // so todos_create_item / todos_delete_item are visible here.
            on_ready: {
                model_ready.lock().unwrap().set_fns(todos_create_item, todos_delete_item);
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

                    on_submit: {
                        let text = $.todo_input.text.clone();
                        if !text.is_empty() {
                            model_submit.lock().unwrap().push(TodoItem {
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
                                model_click.lock().unwrap().push(TodoItem {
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

                            // Template callbacks run inside the generated `todos_create_item`
                            // fn item and cannot capture outer-scope variables. Use the
                            // generated helpers directly; call model.remove(key) separately
                            // from the main loop if you need to keep model.items in sync.
                            MouseArea {
                                id: todo_delete_area
                                anchors: fill
                                on_click: {
                                    todos_delete_item(engine, $.todo_row.index as u32);
                                }
                            }
                        }
                    }
                }
            }
        }
    );

    loop {
        engine.process_events();

        // Flush model operations (push → create node + write properties).
        model.lock().unwrap().sync(&mut engine);

        clear_background(Color::from_rgba(245, 245, 245, 255));
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
