use macroquad::prelude::*;
use rml_core::prelude::*;
use rml_macros::rml;

fn window_conf() -> Conf {
    Conf {
        window_title: "7GUIs – 2. Temperature Converter".to_owned(),
        window_width: 540,
        window_height: 220,
        window_resizable: false,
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
            color: rgba(242, 242, 242, 255)

            Palette { id: palette }

            fn add(a: f64, b: f64) -> f64 {
                $.title.text = "Temperature Converter Yeah !";
                a+b
            }

            // doc:begin temperature-fns
            fn fmt_a(v: f64) -> String {
                format!("{:.6}", v)
            }

            fn fmt_temp(v: f64) -> String {
                let s = fmt_a(v);
                let s = s.trim_end_matches('0').trim_end_matches('.');
                s.to_string()
            }
            // doc:end temperature-fns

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

                // doc:begin temperature-field
                TextField {
                    id: celsius_input
                    width: 130
                    height: 36
                    placeholder: "Celsius"
                    text_color: rgba(30, 30, 30, 255)
                    font_size: 15

                    on_text_changed: {
                        if !$.celsius_input.focused { return; }
                        if let Ok(c) = $.celsius_input.text.parse::<f64>() {
                            $.fahrenheit_input.text = fmt_temp(add(c * 9.0 / 5.0, 32.0));
                        } else {
                            $.fahrenheit_input.text = String::new();
                        }
                    }
                }
                // doc:end temperature-field

                Text {
                    id: eq_lbl
                    anchors: vertical_center
                    text: "Celsius ="
                    font_size: 15
                    color: rgba(60, 60, 60, 255)
                }

                TextField {
                    id: fahrenheit_input
                    width: 130
                    height: 36
                    placeholder: "Fahrenheit"
                    text_color: rgba(30, 30, 30, 255)
                    font_size: 15

                    on_text_changed: {
                        if !$.fahrenheit_input.focused { return; }
                        if let Ok(f) = $.fahrenheit_input.text.parse::<f64>() {
                            $.celsius_input.text = fmt_temp((f - 32.0) * 5.0 / 9.0);
                        } else {
                            $.celsius_input.text = String::new();
                        }
                    }
                }

                Text {
                    id: fahr_lbl
                    anchors: vertical_center
                    text: "Fahrenheit"
                    font_size: 15
                    color: rgba(60, 60, 60, 255)
                }
            }
        }
    );

    let font = load_ttf_font_from_bytes(include_bytes!("../../NotoSans-Regular.ttf")).unwrap();
    engine.add_font("noto_sans".to_string(), font);
    engine.set_default_font("noto_sans");

    loop {
        engine.process_events();
        clear_background(engine.palette_color("background", Color::from_rgba(239, 241, 245, 255)));
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
