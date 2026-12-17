// Example demonstrating component imports in RML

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

fn window_conf() -> Conf {
    Conf {
        window_title: "RML Component Test".to_owned(),
        window_width: 600,
        window_height: 400,
        window_resizable: true,
        fullscreen: false,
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
    // Initialize the RML engine with imported components
    let mut engine = rml!(
        import "../rml_components" as UI

        Node {
            id: root
            anchors: fill
            color color: DARKGRAY
            string info: "Component Test"

            // Use the imported Button component
            UI::Button {
                id: main_button
                anchors: top | left
                margins: 20
                text: "Click Me !"
                font: "noto_sans"
                on_click: {
                    println!("Main button clicked!");
                    println!("Parent info: {}", $.parent.info);
                    $.info_text.text = "Main button clicked! (with unique ID) - see console output for more info about the event".to_string();
                }
            }

            UI::Button {
                anchors: top | right
                margins: 20
                text: "Click Me 2 !"
                font: "noto_sans"
                on_click: {
                    println!("Second button clicked!");
                    $.info_text.text = "Second button clicked! (with unique ID) - see console output for more info about the event".to_string();
                }
            }

            // Third button at bottom
            UI::Button {
                id: third_button
                base_color: rgba(220, 60, 60, 255)
                anchors: bottom | left
                margins: 20
                text: "Click Me"
                font: "noto_sans"
                number count: 0
                on_click: {
                    println!("Third button clicked!");
                    $.info_text.text = "Third button clicked! (with unique ID) - see console output for more info about the event".to_string();
                    $.this.count += 1.;
                    $.third_button.text = if $.third_button.count == 0.0 {
                        "Click Me".to_string()
                    } else {
                        format!("Clicked : {}", $.third_button.count)
                    };
                }
            }

            UI::ComboBox {
                id: lang_combo
                anchors: top | right
                top_margin: 80
                right_margin: 20
                width: 180
                placeholder: "Language…"
                model_name: "languages"
                on_change: println!("Selected: {} (index {})", $.lang_combo.selected, $.lang_combo.selected_index)
            }

            // Use the imported Card component
            UI::Card {
                id: info_card
                anchors: center
                width: 400
                height: 150

                Text {
                    anchors: horizontal_center | top
                    margins: 10
                    text: "Welcome"
                    font: "noto_sans"
                    font_size: 18
                    color: BLACK
                }

                Text {
                    id: info_text
                    anchors: center
                    text: "Multiple buttons test - each should have unique IDs!"
                    font: "noto_sans"
                    font_size: 15
                    color: GRAY
                }
            }
        }
    );

    engine.attach_table_model("languages", Box::new(ComboModel {
        labels: ["Rust", "C++", "Go", "Zig"].iter().map(|s| s.to_string()).collect(),
    }));

    println!("RML Component Test initialized");
    //println!("node from macro:\n {:#?}", engine.get_arena());

    let font = load_ttf_font("./NotoSans-Regular.ttf")
        .await
        .unwrap();
    engine.add_font("noto_sans".to_string(), font);
    engine.set_default_font("noto_sans");

    set_default_filter_mode(FilterMode::Linear);

    loop {
        engine.process_events();
        clear_background(DARKGRAY);
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
