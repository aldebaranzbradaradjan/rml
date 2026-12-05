use rml_core::prelude::*;
use rml_macros::rml;

fn window_conf() -> Conf {
    Conf {
        window_title: "RML TodoList".to_owned(),
        window_width: 480,
        window_height: 600,
        window_resizable: true,
        platform: miniquad::conf::Platform {
            linux_backend: miniquad::conf::LinuxBackend::WaylandWithX11Fallback,
            ..Default::default()
        },
        high_dpi: true,
        ..Default::default()
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    let mut engine = rml!(
        import "components"

        Node {
            id: root
            anchors: fill
            color: rgba(245, 245, 245, 255)

            Palette { id: palette }

            Text {
                id: title
                text: "Todo List"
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
                            let idx = $.todos.next_id as u32;
                            $.todos.next_id += 1.0;
                            todos_create_item(engine, idx);
                            let item_id = format!("todo_row_{}", idx);
                            engine.set_property_of_node(&item_id, "todo_text", AbstractValue::String(text));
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
                                let idx = $.todos.next_id as u32;
                                $.todos.next_id += 1.0;
                                todos_create_item(engine, idx);
                                let item_id = format!("todo_row_{}", idx);
                                engine.set_property_of_node(&item_id, "todo_text", AbstractValue::String(text));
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
                    number next_id: 0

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
                            //height: 30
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
                                    todos_delete_item(engine, $.todo_row.index as u32);
                                }
                            }
                        }
                    }
                }
            }
        }
    );

    let font = load_ttf_font("./LiberationSerif-Regular.ttf").await.unwrap();
    engine.add_font("liberation".to_string(), font);
    engine.set_default_font("liberation");

    loop {
        engine.process_events();
        clear_background(engine.palette_color("background", Color::from_rgba(239, 241, 245, 255)));
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
