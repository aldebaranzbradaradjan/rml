use macroquad::prelude::*;
use rml_core::prelude::*;
use rml_macros::rml;

fn window_conf() -> Conf {
    Conf {
        window_title: "7GUIs – 5. CRUD".to_owned(),
        window_width: 540,
        window_height: 460,
        window_resizable: false,
        platform: miniquad::conf::Platform {
            linux_backend: miniquad::conf::LinuxBackend::WaylandWithX11Fallback,
            ..Default::default()
        },
        ..Default::default()
    }
}

// doc:begin crud-model
/// The people: (name, surname). The list shows them through a ProxyModel, filtered.
struct CrudModel {
    entries: Vec<(String, String)>,
}

impl RmlTableModel for CrudModel {
    fn row_count(&self) -> usize { self.entries.len() }
    fn col_count(&self) -> usize { 1 }
    fn data(&self, row: usize, _col: usize, role: &str) -> AbstractValue {
        let (name, surname) = &self.entries[row];
        match role {
            "name"    => AbstractValue::String(name.clone()),
            "surname" => AbstractValue::String(surname.clone()),
            _         => AbstractValue::Null,
        }
    }
    fn set_data(&mut self, row: usize, _col: usize, role: &str, value: AbstractValue) -> bool {
        let (name, surname) = &mut self.entries[row];
        match role {
            "name"    => *name = value.to_string(),
            "surname" => *surname = value.to_string(),
            _         => return false,
        }
        true
    }
    fn insert_row(&mut self, at: usize, roles: &[(&str, AbstractValue)]) -> bool {
        let role = |name: &str| roles.iter().find(|(r, _)| *r == name).map_or(String::new(), |(_, v)| v.to_string());
        self.entries.insert(at, (role("name"), role("surname")));
        true
    }
    fn remove_row(&mut self, row: usize) -> bool {
        self.entries.remove(row);
        true
    }
}
// doc:end crud-model

#[macroquad::main(window_conf)]
async fn main() {
    let mut engine = rml!(
        import "../rml_components"

        Node {
            id: root
            anchors: fill
            color: rgba(242, 242, 242, 255)

            Palette { id: palette }

            // The row of `crud_model` selected: -1 for none.
            number selected: -1
            bool has_selection: $.root.selected >= 0.0

            // doc:begin crud-proxy
            ProxyModel {
                id: crud_view
                source: crud_model
                model.surname: string
                filter: $.crud_view.model.surname.to_lowercase().starts_with(&$.prefix_input.text.to_lowercase())
                sort: $.crud_view.model.surname.to_lowercase()
            }
            // doc:end crud-proxy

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
                x: 20
                y: 52
                spacing: 8
                Text {
                    id: prefix_lbl
                    anchors: vertical_center
                    text: "Filter prefix:"
                    font_size: 15
                    color: rgba(60, 60, 60, 255)
                }
                TextField {
                    id: prefix_input
                    width: 180
                    height: 32
                    placeholder: "surname prefix..."
                    font_size: 15
                }
            }

            Text {
                id: name_lbl
                x: 20
                y: 100
                font_size: 15
                color: rgba(60, 60, 60, 255)
                text: "Name:"
            }
            Text {
                id: surname_lbl
                x: 230
                y: 100
                font_size: 15
                color: rgba(60, 60, 60, 255)
                text: "Surname:"
            }

            TextField {
                id: name_input
                x: 20
                y: 118
                width: 200
                height: 32
                placeholder: "First name"
                font_size: 15
            }

            TextField {
                id: surname_input
                x: 230
                y: 118
                width: 200
                height: 32
                placeholder: "Last name"
                font_size: 15
            }

            Rectangle {
                id: list_bg
                x: 20
                y: 165
                width: 500
                height: 220
                color: rgba(255, 255, 255, 255)
                border_width: 1
                border_color: rgba(200, 200, 200, 255)
                radius: 4

                Column {
                    id: crud_col
                    x: 0
                    y: 0
                    spacing: 0

                    // doc:begin crud-repeater
                    Repeater {
                        id: crud_list
                        model: crud_view
                        model.name: string
                        model.surname: string

                        Rectangle {
                            id: crud_row
                            height: 32
                            width: 500
                            color: if $.crud_view.source_row($.crud_row.row) == $.root.selected {
                                rgba(210, 225, 245, 255)
                            } else {
                                rgba(255, 255, 255, 255)
                            }
                            border_width: 0

                            Text {
                                id: crud_row_text
                                x: 10
                                anchors: vertical_center
                                font_size: 15
                                text: format!("{}, {}", $.crud_list.model.surname, $.crud_list.model.name)
                                color: rgba(30, 30, 30, 255)
                            }

                            Rectangle {
                                id: crud_row_sep
                                x: 0
                                y: 31
                                width: 500
                                height: 1
                                color: rgba(220, 220, 220, 255)
                            }

                            MouseArea {
                                id: crud_row_ma
                                anchors: fill
                                on_click: {
                                    // The row of the source: the list may change, filtered again.
                                    $.root.selected = $.crud_view.source_row($.crud_row.row);
                                    $.name_input.text = $.crud_list.model.name.clone();
                                    $.surname_input.text = $.crud_list.model.surname.clone();
                                }
                            }
                        }
                    }
                    // doc:end crud-repeater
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
                    // doc:begin crud-actions
                    // Added to the source: shown if the filter accepts it.
                    on_click: if !$.surname_input.text.is_empty() {
                            $.crud_view.add("name", $.name_input.text.clone(), "surname", $.surname_input.text.clone());
                        }
                    // doc:end crud-actions
                }

                Button {
                    id: update_btn
                    width: 100
                    height: 36
                    text: "Update"
                    base_color: if $.root.has_selection { Color::from_rgba(100, 160, 100, 255) } else { Color::from_rgba(160, 160, 160, 255) }
                    on_click: if $.root.has_selection && !$.surname_input.text.is_empty() {
                            let row = $.root.selected;
                            $.crud_model.set(row, "name", $.name_input.text.clone());
                            $.crud_model.set(row, "surname", $.surname_input.text.clone());
                            $.crud_model.notify(row);
                        }
                }

                Button {
                    id: delete_btn
                    width: 100
                    height: 36
                    text: "Delete"
                    base_color: if $.root.has_selection { Color::from_rgba(200, 60, 60, 255) } else { Color::from_rgba(160, 160, 160, 255) }
                    on_click: if $.root.has_selection {
                            $.crud_model.remove($.root.selected);
                            $.root.selected = -1;
                        }
                }
            }
        }
    );

    let font = load_ttf_font_from_bytes(include_bytes!("../../NotoSans-Regular.ttf")).unwrap();
    engine.add_font("noto_sans".to_string(), font);
    engine.set_default_font("noto_sans");

    // doc:begin crud-attach
    let people = [("Emil", "Hans"), ("Mustermann", "Max"), ("Tisch", "Roman")];
    let entries = people.iter().map(|(name, surname)| (name.to_string(), surname.to_string())).collect();
    engine.attach_table_model("crud_model", Box::new(CrudModel { entries }));
    // doc:end crud-attach

    loop {
        engine.process_events();

        clear_background(engine.palette_color("background", Color::from_rgba(239, 241, 245, 255)));
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
