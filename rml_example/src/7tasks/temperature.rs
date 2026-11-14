use macroquad::prelude::*;
use rml_core::prelude::*;
use rml_macros::rml;
use std::collections::HashMap;

fn window_conf() -> Conf {
    Conf {
        window_title: "7GUIs – 2. Temperature Converter".to_owned(),
        window_width: 540,
        window_height: 160,
        window_resizable: false,
        platform: miniquad::conf::Platform {
            linux_backend: miniquad::conf::LinuxBackend::WaylandOnly,
            ..Default::default()
        },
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
            color: rgba(242, 242, 242, 255)

            bool updating: false

            Text {
                id: title
                text: "Temperature Converter"
                anchors: horizontal_center | top
                top_margin: 20
                font_size: 20
                color: rgba(50, 50, 50, 255)
            }

            Row {
                id: conv_row
                anchors: horizontal_center | top
                top_margin: 72
                spacing: 10

                TextField {
                    id: celsius_input
                    width: 130
                    height: 36
                    placeholder: "Celsius"
                    text_color: rgba(30, 30, 30, 255)
                    font_size: 16
                    on_text_changed: {
                        if !$.root.updating {
                            $.root.updating = true;
                            let c_str = $.celsius_input.text.clone();
                            if let Ok(c) = c_str.parse::<f32>() {
                                $.fahrenheit_input.text = format!("{:.1}", c * 9.0 / 5.0 + 32.0);
                            } else if c_str.is_empty() {
                                $.fahrenheit_input.text = "".to_string();
                            }
                            $.root.updating = false;
                        }
                    }
                }

                Text {
                    id: eq_lbl
                    anchors: vertical_center
                    text: "Celsius ="
                    font_size: 16
                    color: rgba(60, 60, 60, 255)
                }

                TextField {
                    id: fahrenheit_input
                    width: 130
                    height: 36
                    placeholder: "Fahrenheit"
                    text_color: rgba(30, 30, 30, 255)
                    font_size: 16
                    on_text_changed: {
                        if !$.root.updating {
                            $.root.updating = true;
                            let f_str = $.fahrenheit_input.text.clone();
                            if let Ok(f) = f_str.parse::<f32>() {
                                $.celsius_input.text = format!("{:.1}", (f - 32.0) * 5.0 / 9.0);
                            } else if f_str.is_empty() {
                                $.celsius_input.text = "".to_string();
                            }
                            $.root.updating = false;
                        }
                    }
                }

                Text {
                    id: fahr_lbl
                    anchors: vertical_center
                    text: "Fahrenheit"
                    font_size: 16
                    color: rgba(60, 60, 60, 255)
                }
            }
        }
    );

    loop {
        engine.process_events();
        clear_background(Color::from_rgba(242, 242, 242, 255));
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
