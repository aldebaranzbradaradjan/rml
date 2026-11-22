use macroquad::prelude::*;
use rml_core::prelude::*;
use rml_macros::{rml, RmlModelItem};
use std::collections::HashMap;

fn window_conf() -> Conf {
    Conf {
        window_title: "7GUIs – 5. CRUD".to_owned(),
        window_width: 540,
        window_height: 460,
        window_resizable: false,
        platform: miniquad::conf::Platform {
            linux_backend: miniquad::conf::LinuxBackend::WaylandOnly,
            ..Default::default()
        },
        ..Default::default()
    }
}

#[derive(RmlModelItem, Clone)]
struct CrudEntry {
    name: String,
    surname: String,
    db_idx: f32,
}

fn rebuild_model(
    engine: &mut RmlEngine,
    db: &[(String, String)],
    prefix: &str,
    displayed_count: &mut usize,
) {
    for i in (0..*displayed_count).rev() {
        engine.model_remove("crud_model", i as u32);
    }
    *displayed_count = 0;
    for (db_idx, (name, surname)) in db.iter().enumerate() {
        if prefix.is_empty() || surname.to_lowercase().starts_with(&prefix.to_lowercase()) {
            engine.model_push(
                "crud_model",
                CrudEntry {
                    name: name.clone(),
                    surname: surname.clone(),
                    db_idx: db_idx as f32,
                },
            );
            *displayed_count += 1;
        }
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    let mut engine = rml!(
        import "components"

        Node {
            id: root
            anchors: fill
            color: rgba(242, 242, 242, 255)

            Palette { id: palette }

            number pending_action: 0
            number selected_db_idx: -1
            bool has_selection: false

            Text {
                id: title
                text: "CRUD"
                anchors: horizontal_center | top
                top_margin: 16
                font_size: 22
                color: rgba(50, 50, 50, 255)
            }

            Row {
                id: prefix_row
                number x: 20
                number y: 52
                spacing: 8
                Text {
                    id: prefix_lbl
                    anchors: vertical_center
                    text: "Filter prefix:"
                    font_size: 14
                    color: rgba(60, 60, 60, 255)
                }
                TextField {
                    id: prefix_input
                    width: 180
                    height: 32
                    placeholder: "surname prefix..."
                    font_size: 14
                }
            }

            Text {
                id: name_lbl
                number x: 20
                number y: 100
                font_size: 14
                color: rgba(60, 60, 60, 255)
                text: "Name:"
            }
            Text {
                id: surname_lbl
                number x: 230
                number y: 100
                font_size: 14
                color: rgba(60, 60, 60, 255)
                text: "Surname:"
            }

            TextField {
                id: name_input
                number x: 20
                number y: 118
                width: 200
                height: 32
                placeholder: "First name"
                font_size: 14
            }

            TextField {
                id: surname_input
                number x: 230
                number y: 118
                width: 200
                height: 32
                placeholder: "Last name"
                font_size: 14
            }

            Rectangle {
                id: list_bg
                number x: 20
                number y: 165
                number width: 500
                number height: 220
                color: rgba(255, 255, 255, 255)
                border_width: 1
                border_color: rgba(200, 200, 200, 255)
                radius: 4

                Column {
                    id: crud_col
                    number x: 0
                    number y: 0
                    spacing: 0

                    Repeater {
                        id: crud_list
                        model: crud_model
                        model.name: string
                        model.surname: string
                        model.db_idx: number

                        Rectangle {
                            id: crud_row
                            number height: 32
                            number width: 500
                            color: rgba(255, 255, 255, 255)
                            border_width: 0

                            Text {
                                id: crud_row_text
                                number x: 10
                                anchors: vertical_center
                                font_size: 14
                                text: { format!("{}, {}", $.crud_list.model.surname, $.crud_list.model.name) }
                                color: rgba(30, 30, 30, 255)
                            }

                            Rectangle {
                                id: crud_row_sep
                                number x: 0
                                number y: 31
                                number width: 500
                                number height: 1
                                color: rgba(220, 220, 220, 255)
                            }

                            MouseArea {
                                id: crud_row_ma
                                anchors: fill
                                on_click: {
                                    $.root.selected_db_idx = $.crud_list.model.db_idx;
                                    $.root.has_selection = true;
                                    $.name_input.text = $.crud_list.model.name.clone();
                                    $.surname_input.text = $.crud_list.model.surname.clone();
                                }
                            }
                        }
                    }
                }
            }

            Row {
                id: btn_row
                anchors: horizontal_center | top
                top_margin: 400
                spacing: 10

                Button {
                    id: create_btn
                    width: 100
                    height: 36
                    text: "Create"
                    base_color: rgba(70, 130, 180, 255)
                    on_click: { $.root.pending_action = 1.0; }
                }

                Button {
                    id: update_btn
                    width: 100
                    height: 36
                    text: "Update"
                    base_color: { if $.root.has_selection { Color::from_rgba(100, 160, 100, 255) } else { Color::from_rgba(160, 160, 160, 255) } }
                    on_click: {
                        if $.root.has_selection {
                            $.root.pending_action = 2.0;
                        }
                    }
                }

                Button {
                    id: delete_btn
                    width: 100
                    height: 36
                    text: "Delete"
                    base_color: { if $.root.has_selection { Color::from_rgba(200, 60, 60, 255) } else { Color::from_rgba(160, 160, 160, 255) } }
                    on_click: {
                        if $.root.has_selection {
                            $.root.pending_action = 3.0;
                        }
                    }
                }
            }
        }
    );

    let font = load_ttf_font("./LiberationSerif-Regular.ttf").await.unwrap();
    engine.add_font("liberation".to_string(), font);
    engine.set_default_font("liberation");

    engine.create_model("crud_model");

    let mut db: Vec<(String, String)> = vec![
        ("Emil".to_string(), "Hans".to_string()),
        ("Mustermann".to_string(), "Max".to_string()),
        ("Tisch".to_string(), "Roman".to_string()),
    ];
    let mut displayed_count = 0usize;
    let mut last_prefix = String::new();

    rebuild_model(&mut engine, &db, "", &mut displayed_count);

    loop {
        engine.process_events();

        // Handle prefix filter changes
        let prefix = engine.get_string_property_of_node("prefix_input", "text", String::new());
        if prefix != last_prefix {
            last_prefix = prefix.clone();
            rebuild_model(&mut engine, &db, &prefix, &mut displayed_count);
            engine.set_property_of_node("root", "has_selection", AbstractValue::Bool(false));
        }

        // Handle pending actions
        let action = engine.get_number_property_of_node("root", "pending_action", 0.0) as i32;
        if action != 0 {
            engine.set_property_of_node("root", "pending_action", AbstractValue::Number(0.0));
            match action {
                1 => {
                    // Create
                    let name =
                        engine.get_string_property_of_node("name_input", "text", String::new());
                    let surname =
                        engine.get_string_property_of_node("surname_input", "text", String::new());
                    if !surname.is_empty() {
                        db.push((name, surname));
                        rebuild_model(&mut engine, &db, &last_prefix, &mut displayed_count);
                    }
                }
                2 => {
                    // Update
                    let db_idx =
                        engine.get_number_property_of_node("root", "selected_db_idx", -1.0) as i32;
                    let name =
                        engine.get_string_property_of_node("name_input", "text", String::new());
                    let surname =
                        engine.get_string_property_of_node("surname_input", "text", String::new());
                    if db_idx >= 0 && (db_idx as usize) < db.len() && !surname.is_empty() {
                        db[db_idx as usize] = (name, surname);
                        rebuild_model(&mut engine, &db, &last_prefix, &mut displayed_count);
                    }
                }
                3 => {
                    // Delete
                    let db_idx =
                        engine.get_number_property_of_node("root", "selected_db_idx", -1.0) as i32;
                    if db_idx >= 0 && (db_idx as usize) < db.len() {
                        db.remove(db_idx as usize);
                        engine.set_property_of_node(
                            "root",
                            "has_selection",
                            AbstractValue::Bool(false),
                        );
                        rebuild_model(&mut engine, &db, &last_prefix, &mut displayed_count);
                    }
                }
                _ => {}
            }
        }

        clear_background(engine.palette_color("background", Color::from_rgba(239, 241, 245, 255)));
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
