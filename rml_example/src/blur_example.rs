//! `backdrop_blur`, what is under a Rectangle blurred, and `layer_blur`, a node blurred with
//! all it contains. The glass is dragged with the mouse.

use macroquad::prelude::*;
use rml_core::prelude::*;
use rml_macros::rml;

fn window_conf() -> Conf {
    Conf {
        window_title: "Blur".to_owned(),
        window_width: 820,
        window_height: 560,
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

        Rectangle {
            id: root
            anchors: fill
            color: $.palette_color("background", WHITE)
            number blur: 20
            bool dialog: false

            Palette { id: palette }

            Texture { x: 20  y: 20  width: 480  height: 440  source: "painting" }
            Column {
                x: 520
                y: 24
                spacing: 8
                Text { font_size: 30  color: $.palette.text  text: "Ce texte passe" }
                Text { font_size: 30  color: $.palette.text  text: "sous la vitre" }
                Row {
                    spacing: 0
                    Rectangle { width: 70  height: 70  color: rgba(230, 60, 60, 255) }
                    Rectangle { width: 70  height: 70  color: rgba(250, 200, 40, 255) }
                    Rectangle { width: 70  height: 70  color: rgba(40, 160, 90, 255) }
                    Rectangle { width: 70  height: 70  color: rgba(50, 90, 220, 255) }
                }
            }

            // A node blurred with what it contains, under the shadow of the blurred shape.
            Node {
                x: 540
                y: 210
                width: 240
                height: 70
                layer: true
                layer_blur: $.root.blur / 4.0
                layer_shadow_y: 6
                layer_shadow_blur: 10
                Rectangle { anchors: fill  radius: 16  color: $.palette.accent }
                Text { anchors: center  font_size: 26  color: WHITE  text: "layer_blur" }
            }

            // In a rounded clip, a texture of its own: the glass sees what is under the clip too.
            Rectangle {
                id: clipped
                x: 540
                y: 310
                width: 240
                height: 150
                radius: 30
                clip: true
                color: rgba(50, 90, 220, 255)
                Rectangle { x: 90  y: -20  width: 60  height: 200  color: rgba(250, 200, 40, 255) }
                Rectangle {
                    anchors: bottom | left | right
                    height: 70
                    backdrop_blur: $.root.blur
                    color: rgba(255, 255, 255, 60)
                    Text { anchors: center  font_size: 18  color: WHITE  text: "clip" }
                }
            }

            // doc:begin backdrop-blur
            Rectangle {
                id: glass
                x: 330
                y: 60
                width: 300
                height: 150
                radius: 24
                backdrop_blur: $.root.blur
                color: rgba(255, 255, 255, 70)
                border_width: 1
                border_color: rgba(255, 255, 255, 140)
                shadow_blur: 24
                shadow_y: 8
                // doc:end backdrop-blur

                Text { anchors: center  font_size: 24  color: BLACK  text: "backdrop_blur" }

                MouseArea {
                    id: glass_area
                    anchors: fill
                    // The mouse in the glass where it was taken.
                    number grip_x: 0
                    number grip_y: 0
                    bool is_dragging: false
                    on_mouse_down: {
                        let (x, y) = engine.get_mouse_position();
                        $.glass_area.grip_x = x - $.glass.x;
                        $.glass_area.grip_y = y - $.glass.y;
                        $.glass_area.is_dragging = true;
                    }
                    on_mouse_move: if $.glass_area.is_dragging {
                        let (x, y) = engine.get_mouse_position();
                        $.glass.x = x - $.glass_area.grip_x;
                        $.glass.y = y - $.glass_area.grip_y;
                    }
                }
            }

            Row {
                x: 20
                y: 490
                spacing: 20
                Slider { id: amount  anchors: vertical_center  width: 260  max: 80  value: 20  on_change: $.root.blur = $.amount.value }
                Text { anchors: vertical_center  width: 90  font_size: 15  color: $.palette.text  text: format!("Flou : {:.0}", $.root.blur) }
                Button { id: open  text: "Dialogue"  on_click: $.root.dialog = true }
            }

            // Over all the rest, the glass included.
            Rectangle {
                id: veil
                anchors: fill
                z_index: 10
                visible: $.root.dialog
                opacity: if $.root.dialog { 1.0 } else { 0.0 }
                animate opacity: 250
                backdrop_blur: $.root.blur
                color: rgba(0, 0, 0, 70)
                MouseShield { anchors: fill }
                Rectangle {
                    anchors: center
                    width: 320
                    height: 140
                    radius: 12
                    color: $.palette.surface
                    Text { anchors: top | horizontal_center  top_margin: 30  font_size: 17  color: $.palette.text  text: "Tout est flou derrière" }
                    Button { id: close  anchors: bottom | horizontal_center  bottom_margin: 20  text: "Fermer"  on_click: $.root.dialog = false }
                }
            }
        }
    );

    let font = load_ttf_font_from_bytes(include_bytes!("../NotoSans-Regular.ttf")).unwrap();
    engine.add_font("noto_sans".to_string(), font);
    engine.set_default_font("noto_sans");
    let painting = Texture2D::from_file_with_format(include_bytes!("../Adriaen_van_Ostade_006.png"), None);
    engine.add_texture("painting".to_string(), painting);

    loop {
        engine.process_events();
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
