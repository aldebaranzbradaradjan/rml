use macroquad::prelude::*;
use rml_core::prelude::*;
use rml_macros::rml;
use std::collections::HashMap;

fn window_conf() -> Conf {
    Conf {
        window_title: "7GUIs – 4. Timer".to_owned(),
        window_width: 440,
        window_height: 280,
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

            number elapsed: 0
            number duration: 15

            Text {
                id: title
                text: "Timer"
                anchors: horizontal_center | top
                top_margin: 20
                font_size: 22
                color: rgba(50, 50, 50, 255)
            }

            Text {
                id: elapsed_lbl
                x: 20
                y: 60
                font_size: 15
                color: rgba(60, 60, 60, 255)
                text: {
                    format!("Elapsed: {:.1} s / {:.0} s",
                        $.root.elapsed,
                        $.root.duration)
                }
            }

            Rectangle {
                id: gauge_track
                x: 20
                y: 90
                width: 400
                height: 24
                color: rgba(220, 220, 220, 255)
                radius: 12
                clip: true

                Rectangle {
                    id: gauge_fill
                    height: 24
                    width: {
                        let ratio = $.root.elapsed / $.root.duration.max(0.001);
                        (ratio.min(1.0) * 400.0)
                    }
                    color: rgba(70, 180, 100, 255)
                }
            }

            Text {
                id: dur_lbl
                number x: 20
                number y: 132
                font_size: 15
                color: rgba(60, 60, 60, 255)
                text: { format!("Duration: {:.0} s", $.root.duration) }
            }

            Rectangle {
                id: slider_track
                number x: 20
                number y: 154
                number width: 400
                number height: 12
                color: rgba(200, 200, 200, 255)
                radius: 6

                Rectangle {
                    id: slider_fill
                    number x: 0
                    number y: 0
                    number height: 12
                    number width: { ($.root.duration / 30.0_f32) * 400.0_f32 }
                    color: rgba(70, 130, 180, 255)
                    radius: 6
                }

                Rectangle {
                    id: slider_thumb
                    number width: 22
                    number height: 22
                    number y: -5
                    number x: { ($.root.duration / 30.0_f32) * 400.0_f32 - 11.0_f32 }
                    color: rgba(70, 130, 180, 255)
                    radius: 11
                }

                MouseArea {
                    id: slider_ma
                    anchors: fill

                    on_click: {
                        let (mx, _my) = macroquad::input::mouse_position();
                        let tx = $.slider_track.computed_x;
                        let tw = $.slider_track.computed_width;
                        let rel = ((mx - tx) / tw).max(0.0_f32).min(1.0_f32);
                        $.root.duration = rel * 30.0;
                    }
                }
            }

            Button {
                id: reset_btn
                anchors: horizontal_center | top
                top_margin: 200
                width: 120
                height: 40
                text: "Reset"
                base_color: rgba(70, 130, 180, 255)
                on_click: {
                    $.root.elapsed = 0.0;
                }
            }

            Timer {
                id: tick
                bool running: { $.root.elapsed < $.root.duration }
                on_tick: {
                    let dt = $.tick.frame_time;
                    $.root.elapsed = ($.root.elapsed + dt).min($.root.duration);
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
