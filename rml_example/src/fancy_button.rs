//! FancyButton: a button in relief (gradient, two inner shadows, a light shadow), beside a
//! plain Button.

use macroquad::prelude::*;
use rml_core::prelude::*;
use rml_macros::rml;

fn window_conf() -> Conf {
    Conf {
        window_title: "FancyButton".to_owned(),
        window_width: 560,
        window_height: 400,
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
            number clicks: 0

            Palette { id: palette }

            Column {
                x: 40
                y: 40
                spacing: 24

                Row {
                    spacing: 20
                    FancyButton {
                        width: 140
                        height: 140
                        radius: 140/2
                        text: "Fancy"
                        on_click: $.root.clicks += 1.0
                        // The gradient turns, 60° a second, every frame; over the diameter
                        // whatever its angle.
                        gradient_length: 140
                        gradient_color: Color::from_rgba(241, 211, 255, 255)
                        Timer {
                            interval: 0
                            on_tick: $.parent.gradient_angle += 60.0 * $.this.frame_time
                        }
                    }
                    FancyButton { width: 140  text: "Green"  base_color: rgba(76, 175, 80, 255)  on_click: $.root.clicks += 1.0 }
                    FancyButton { width: 140  text: "Orange"  base_color: rgba(240, 140, 40, 255)  on_click: $.root.clicks += 1.0 }
                }
                Row {
                    spacing: 20
                    FancyButton { width: 140  height: 56  radius: 28  text: "Pill"  base_color: rgba(150, 90, 200, 255) }
                    FancyButton { width: 140  text: "Disabled"  enabled: false }
                    Button { width: 140  text: "Plain Button"  on_click: $.root.clicks += 1.0 }
                }
                Text {
                    font_size: 15
                    color: $.palette_color("text", BLACK)
                    text: format!("Clicks: {}", $.root.clicks)
                }
            }
        }
    );

    let font = load_ttf_font_from_bytes(include_bytes!("../NotoSans-Regular.ttf")).unwrap();
    engine.add_font("noto_sans".to_string(), font);
    engine.set_default_font("noto_sans");

    loop {
        engine.process_events();
        clear_background(engine.palette_color("background", Color::from_rgba(239, 241, 245, 255)));
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
