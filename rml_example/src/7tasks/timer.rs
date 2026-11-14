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
            id: timer_root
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
                number x: 20
                number y: 60
                font_size: 15
                color: rgba(60, 60, 60, 255)
                text: {
                    format!("Elapsed: {:.1} s / {:.0} s",
                        $.timer_root.elapsed,
                        $.timer_root.duration)
                }
            }

            Rectangle {
                id: gauge_track
                number x: 20
                number y: 90
                number width: 400
                number height: 24
                color: rgba(220, 220, 220, 255)
                radius: 12

                Rectangle {
                    id: gauge_fill
                    number x: 0
                    number y: 0
                    number height: 24
                    number width: {
                        let ratio = $.timer_root.elapsed / $.timer_root.duration.max(0.001_f32);
                        (ratio.min(1.0_f32) * 400.0_f32)
                    }
                    color: rgba(70, 180, 100, 255)
                    radius: 12
                }
            }

            Text {
                id: dur_lbl
                number x: 20
                number y: 132
                font_size: 15
                color: rgba(60, 60, 60, 255)
                text: { format!("Duration: {:.0} s", $.timer_root.duration) }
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
                    number width: { ($.timer_root.duration / 30.0_f32) * 400.0_f32 }
                    color: rgba(70, 130, 180, 255)
                    radius: 6
                }

                Rectangle {
                    id: slider_thumb
                    number width: 22
                    number height: 22
                    number y: -5
                    number x: { ($.timer_root.duration / 30.0_f32) * 400.0_f32 - 11.0_f32 }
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
                        $.timer_root.duration = rel * 30.0;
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
                    $.timer_root.elapsed = 0.0;
                }
            }
        }
    );

    loop {
        engine.process_events();

        let elapsed = engine.get_number_property_of_node("timer_root", "elapsed", 0.0);
        let duration = engine.get_number_property_of_node("timer_root", "duration", 15.0);
        if elapsed < duration {
            let new_val = (elapsed + get_frame_time()).min(duration);
            engine.set_property_of_node("timer_root", "elapsed", AbstractValue::Number(new_val));
        }

        clear_background(Color::from_rgba(242, 242, 242, 255));
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
