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
    text: String,
    done: bool,
}

#[macroquad::main(window_conf)]
async fn main() {
    // Build the UI — the Repeater is just a view, it has no model yet.
    let mut engine = rml!(

        import "components"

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

                fn add() {
                    let text = $.todo_input.text.clone();
                    if !text.is_empty() {
                        $.todo_model.append(TodoItem { text: text, done: false });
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

            Column {
                id: todo_list
                anchors: horizontal_center | top
                top_margin: 115
                spacing: 6

                Repeater {
                    id: todos
                    model: todo_model
                    model.text: string
                    model.done: bool

                    Row {
                        id: todo_row

                        spacing: 8
                        height: 30

                        Button {
                            id: todo_check_bg
                            width: 30
                            height: 30
                            color: { if $.todos.model.done { Color::from_rgba(70, 180, 70, 255) } else { WHITE } }
                            on_click: {
                                $.todos.model.done = !$.todos.model.done;
                            }

                            Rectangle {
                                anchors: center
                                width: 10
                                height: 10
                                radius: { $.this.height * 0.5 }
                                color: WHITE
                            }
                        }

                        Text {
                            id: todo_label
                            text: $.todos.model.text
                            width: 280
                            font_size: 16
                            color: { if $.todos.model.done {
                                Color::from_rgba(160, 160, 160, 255)
                            } else {
                                Color::from_rgba(30, 30, 30, 255)
                            }}
                        }

                        Button {
                            id: todo_edit_bg
                            width: 24
                            height: 24
                            color: rgba(70, 130, 180, 255)
                            text: "E"
                            on_click: {
                                $.edit_popup.editing_key = $.todo_row.index;
                                $.edit_popup.editing_text = $.todos.model.text;
                                $.edit_popup.editing_done = $.todos.model.done;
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
                                $.todo_model.remove($.todo_row.index as u32);
                            }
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
                    let key = $.edit_popup.editing_key as u32;
                    let new_text = $.edit_popup_field_input.text.clone();
                    let done = $.edit_popup.editing_done;
                    //engine.model_edit("todo_model", key, TodoItem { text: new_text, done });
                    $.todo_model.edit(key, TodoItem { text: new_text, done });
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
                    on_submit :{ emit(engine, "edit_popup", "confirm"); }
                }
            }

            Rectangle {
                id: test_move
                width: 50
                height: 50
                color: RED

                Timer {
                    interval: 0.5
                    on_tick: {
                        $.parent.x += 1.0; //$.this.frame_time;
                    }
                }
            }

        }
    );

    engine.create_model("todo_model");
    // engine.model_push(
    //     "todo_model",
    //     TodoItem {
    //         text: "Buy milk".to_string(),
    //         done: false,
    //     },
    // );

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
