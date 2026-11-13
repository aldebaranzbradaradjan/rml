use rml_core::prelude::*;
use rml_macros::{rml, RmlModelItem};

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

// Field names must match the RML template property names exactly.
#[derive(RmlModelItem, Clone)]
struct TodoItem {
    todo_text: String,
    done: bool,
}

#[macroquad::main(window_conf)]
async fn main() {
    // Build the UI — the Repeater is just a view, it has no model yet.
    let mut engine = rml!(
        Node {
            id: root
            anchors: fill
            color: rgba(245, 245, 245, 255)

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
                            $.todos.append(TodoItem { todo_text: text, done: false });
                            $.todo_input.text = "";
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
                                $.todos.append(TodoItem { todo_text: text, done: false });
                                $.todo_input.text = "";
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
                            text: { $.todo_row.todo_text }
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

                            MouseArea {
                                id: todo_delete_area
                                anchors: fill
                                on_click: {
                                    $.todos.remove($.todo_row.index as u32);
                                }
                            }
                        }
                    }
                }
            }
        }
    );

    // The Repeater auto-wires its model during rml!() with model_name = repeater_id.
    // Add `model: "shared_name"` to the Repeater to share one model across multiple views.
    // Initial data:
    engine.model_push("todos", TodoItem { todo_text: "Buy milk".to_string(), done: false });
    engine.model_push("todos", TodoItem { todo_text: "Call dentist".to_string(), done: true });

    loop {
        engine.process_events();
        clear_background(Color::from_rgba(245, 245, 245, 255));
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
