use macroquad::prelude::*;
use rml_core::prelude::*;
use rml_macros::rml;

struct ComboModel {
    labels: Vec<String>,
}

impl RmlTableModel for ComboModel {
    fn row_count(&self) -> usize { self.labels.len() }
    fn col_count(&self) -> usize { 1 }
    fn data(&self, row: usize, _col: usize, role: &str) -> AbstractValue {
        match role {
            "label" => AbstractValue::String(self.labels[row].clone()),
            _       => AbstractValue::Null,
        }
    }
}

// ── Window ────────────────────────────────────────────────────────────────────

fn window_conf() -> Conf {
    Conf {
        window_title: "RML Gallery".to_owned(),
        window_width: 920,
        window_height: 720,
        window_resizable: true,
        high_dpi: true,
        platform: miniquad::conf::Platform {
            linux_backend: miniquad::conf::LinuxBackend::WaylandWithX11Fallback,
            ..Default::default()
        },
        ..Default::default()
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    let mut engine = rml!(
        import "../rml_components"

        Node {
            id: root
            anchors: fill
            color: $.palette.background

            on_ready: $.palette.preset_alucard()

            Palette { id: palette }

            FpsCounter {
                anchors: top | right
                top_margin: 14
                right_margin: 18
            }

            Text {
                text: "Component Gallery"
                anchors: horizontal_center | top
                top_margin: 20
                font_size: 28
                color: $.palette.text
            }

            // ── Preset switcher ───────────────────────────────────────────

            Row {
                anchors: horizontal_center | top
                top_margin: 60
                spacing: 10

                Button {
                    width: 90
                    height: 30
                    base_color: rgba(68, 71, 90, 255)
                    text: "Dracula"
                    on_click: $.palette.preset_dracula()
                }

                Button {
                    width: 90
                    height: 30
                    base_color: rgba(100, 74, 201, 255)
                    text: "Alucard"
                    on_click: $.palette.preset_alucard()
                }

                Button {
                    width: 90
                    height: 30
                    base_color: rgba(192, 105, 58, 255)
                    text: "Warm"
                    on_click: $.palette.preset_warm()
                }
            }

            // ── Row 1 : Button | Card ─────────────────────────────────────

            Rectangle {
                id: row1
                anchors: horizontal_center | top
                top_margin: 108
                width: 820
                height: 140
                color: rgba(0, 0, 0, 0)

                Rectangle {
                    id: sec_btn
                    x: 0
                    width: 390
                    height: 140
                    radius: 8
                    color: $.palette.surface
                    border_width: 1
                    border_color: $.palette.border

                    Text {
                        anchors: top | left
                        left_margin: 14
                        top_margin: 10
                        text: "Button"
                        font_size: 12
                        color: $.palette.text_muted
                    }

                    Row {
                        anchors: center
                        spacing: 10

                        Button {
                            id: btn_normal
                            width: 110
                            height: 36
                            text: "Normal"
                            on_click: $.btn_normal.text = "Clicked!".to_string()
                        }

                        Button {
                            id: btn_danger
                            width: 110
                            height: 36
                            base_color: $.palette.danger
                            text: "Danger"
                        }

                        Button {
                            width: 110
                            height: 36
                            enabled: false
                            text: "Désactivé"
                        }
                    }
                }

                Rectangle {
                    id: sec_card
                    x: 430
                    width: 390
                    height: 140
                    radius: 8
                    color: $.palette.surface
                    border_width: 1
                    border_color: $.palette.border

                    Text {
                        anchors: top | left
                        left_margin: 14
                        top_margin: 10
                        text: "Card"
                        font_size: 12
                        color: $.palette.text_muted
                    }

                    Card {
                        anchors: center
                        width: 320
                        height: 95

                        Text {
                            anchors: horizontal_center | top
                            margins: 10
                            text: "Info Card"
                            font_size: 18
                            color: $.palette.text
                        }

                        Text {
                            anchors: center
                            text: "Une carte, avec ce qu'on met dedans."
                            font_size: 15
                            color: $.palette.text_muted
                        }
                    }
                }
            }

            // ── Row 2 : CheckBox | TextField ──────────────────────────────

            Rectangle {
                id: row2
                anchors: horizontal_center | top
                top_margin: 262
                width: 820
                height: 120
                color: rgba(0, 0, 0, 0)

                Rectangle {
                    id: sec_check
                    x: 0
                    width: 390
                    height: 120
                    radius: 8
                    color: $.palette.surface
                    border_width: 1
                    border_color: $.palette.border

                    Text {
                        anchors: top | left
                        left_margin: 14
                        top_margin: 10
                        text: "CheckBox"
                        font_size: 12
                        color: $.palette.text_muted
                    }

                    Column {
                        anchors: center
                        spacing: 10

                        Row {
                            spacing: 10

                            CheckBox {
                                id: chk_a
                                size: 22
                                checked: false
                                on_change: $.chk_a.checked = !$.chk_a.checked
                            }

                            Text {
                                anchors: vertical_center
                                text: "Option A"
                                font_size: 15
                                color: $.palette.text
                            }
                        }

                        Row {
                            spacing: 10

                            CheckBox {
                                id: chk_b
                                size: 22
                                checked: true
                                check_color: $.palette.danger
                                on_change: $.chk_b.checked = !$.chk_b.checked
                            }

                            Text {
                                anchors: vertical_center
                                text: "Option B (danger)"
                                font_size: 15
                                color: $.palette.text
                            }
                        }
                    }
                }

                Rectangle {
                    id: sec_tf
                    x: 430
                    width: 390
                    height: 120
                    radius: 8
                    color: $.palette.surface
                    border_width: 1
                    border_color: $.palette.border

                    Text {
                        anchors: top | left
                        left_margin: 14
                        top_margin: 10
                        text: "TextField"
                        font_size: 12
                        color: $.palette.text_muted
                    }

                    TextField {
                        anchors: center
                        width: 320
                        height: 36
                        placeholder: "Saisir du texte..."
                        font_size: 15
                    }
                }
            }

            // ── Row 3 : Slider | ComboBox ─────────────────────────────────

            Rectangle {
                id: row3
                anchors: horizontal_center | top
                top_margin: 396
                width: 820
                height: 130
                color: rgba(0, 0, 0, 0)

                Rectangle {
                    id: sec_slider
                    x: 0
                    width: 390
                    height: 130
                    radius: 8
                    color: $.palette.surface
                    border_width: 1
                    border_color: $.palette.border

                    Text {
                        anchors: top | left
                        left_margin: 14
                        top_margin: 10
                        text: "Slider"
                        font_size: 12
                        color: $.palette.text_muted
                    }

                    Column {
                        anchors: center
                        spacing: 12

                        Slider {
                            id: gallery_slider
                            width: 300
                            value: 0.4
                            min: 0
                            max: 1
                        }

                        Text {
                            anchors: horizontal_center
                            text: format!("Valeur : {:.2}", $.gallery_slider.value)
                            font_size: 15
                            color: $.palette.text_muted
                        }
                    }
                }

                Rectangle {
                    id: sec_combo
                    x: 430
                    width: 390
                    height: 130
                    radius: 8
                    color: $.palette.surface
                    border_width: 1
                    border_color: $.palette.border

                    Text {
                        anchors: top | left
                        left_margin: 14
                        top_margin: 10
                        text: "ComboBox"
                        font_size: 12
                        color: $.palette.text_muted
                    }

                    Column {
                        anchors: center
                        spacing: 10

                        ComboBox {
                            id: gallery_combo
                            width: 240
                            placeholder: "Choisir un langage..."
                            model_name: "gallery_langs"
                        }

                        Text {
                            anchors: horizontal_center
                            text: if $.gallery_combo.selected.is_empty() {
                                    "Aucune sélection".to_string()
                                } else {
                                    format!("Choisi : {}", $.gallery_combo.selected)
                                }

                            font_size: 15
                            color: $.palette.text_muted
                        }
                    }
                }
            }

            // ── Row 4 : Popup ─────────────────────────────────────────────

            Rectangle {
                id: sec_popup
                anchors: horizontal_center | top
                top_margin: 542
                width: 820
                height: 90
                radius: 8
                color: $.palette.surface
                border_width: 1
                border_color: $.palette.border

                Text {
                    anchors: top | left
                    left_margin: 14
                    top_margin: 10
                    text: "Popup"
                    font_size: 12
                    color: $.palette.text_muted
                }

                Row {
                    anchors: center
                    spacing: 20

                    Button {
                        width: 160
                        height: 36
                        text: "Ouvrir le Popup"
                        on_click: $.gallery_popup.popup_open = true
                    }

                    Text {
                        id: popup_result
                        anchors: vertical_center
                        text: "En attente..."
                        font_size: 15
                        color: $.palette.text_muted
                    }
                }
            }

            Popup {
                id: gallery_popup
                visible: $.gallery_popup.popup_open
                bool popup_open: false
                title: "Confirmation"
                on_confirm: {
                    $.gallery_popup.popup_open = false;
                    $.popup_result.text = "Confirmé".to_string();
                }
                on_cancel: {
                    $.gallery_popup.popup_open = false;
                    $.popup_result.text = "Annulé".to_string();
                }
            }
        }
    );

    engine.attach_table_model("gallery_langs", Box::new(ComboModel {
        labels: ["Rust", "C++", "Go", "Python", "Zig"].iter().map(|s| s.to_string()).collect(),
    }));

    let font = load_ttf_font("./NotoSans-Regular.ttf")
        .await
        .unwrap();
    engine.add_font("noto_sans".to_string(), font);
    engine.set_default_font("noto_sans");

    loop {
        engine.process_events();
        let bg = engine.palette_color("background", Color::from_rgba(239, 241, 245, 255));
        clear_background(bg);
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
