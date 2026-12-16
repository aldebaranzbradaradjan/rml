//! `opacity`.

use macroquad::prelude::*;
use rml_core::prelude::*;
use rml_macros::rml;

fn window_conf() -> Conf {
    Conf {
        window_title: "RML Animations".to_owned(),
        window_width: 560,
        window_height: 400,
        high_dpi: true,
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

            Palette { id: palette }

            Column {
                anchors: top | left
                margins: 24
                spacing: 20

                Slider {
                    id: fade
                    value: 0.5
                }

                // Its opacity applies to all it contains.
                Card {
                    id: card
                    width: 240
                    height: 160
                    title: "Opacity"
                    content: format!("{:.0} %", $.fade.value * 100.0)
                    opacity: $.fade.value

                    Button {
                        anchors: bottom | horizontal_center
                        margins: 12
                        width: 120
                        text: "Inside"
                    }
                }
            }
        }
    );

    loop {
        engine.process_events();
        rml_core::draw::draw_root(&mut engine);
        next_frame().await;
    }
}
