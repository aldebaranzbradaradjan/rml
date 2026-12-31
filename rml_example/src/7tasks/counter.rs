use macroquad::prelude::*;
use rml_core::prelude::*;
use rml_macros::rml;

fn window_conf() -> Conf {
    Conf {
        window_title: "7GUIs – 1. Counter".to_owned(),
        window_width: 320,
        window_height: 120,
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
    // doc:begin counter
    let mut engine = rml!(
        import "../rml_components"

        Node {
            id: root
            anchors: fill
            color: rgba(242, 242, 242, 255)

            Palette { id: palette }

            number count: 0

            Rectangle {
                id: count_display
                x: 20
                y: 40
                width: 170
                height: 40
                color: rgba(255, 255, 255, 255)
                border_width: 1
                border_color: rgba(200, 200, 200, 255)
                radius: 4
                Text {
                    id: count_text
                    anchors: center
                    font_size: 20
                    text: format!("{}", $.root.count as i32)
                    color: rgba(30, 30, 30, 255)
                }
            }

            Button {
                id: count_btn
                x: 210
                y: 40
                width: 90
                height: 40
                text: "Count"
                base_color: rgba(70, 130, 180, 255)
                on_click: $.root.count = $.root.count + 1.0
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
    // doc:end counter
}
