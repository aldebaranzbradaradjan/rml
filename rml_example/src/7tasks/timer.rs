use macroquad::prelude::*;
use rml_core::prelude::*;
use rml_macros::rml;

fn window_conf() -> Conf {
    Conf {
        window_title: "7GUIs – 4. Timer".to_owned(),
        window_width: 440,
        window_height: 280,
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

            // doc:begin timer-bindings
            Text {
                id: elapsed_lbl
                x: 20
                y: 60
                font_size: 15
                color: rgba(60, 60, 60, 255)
                text: format!("Elapsed: {:.1} s / {:.0} s",
                        $.root.elapsed,
                        $.root.duration)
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
                        ratio.min(1.0) * 400.0
                    }
                    color: rgba(70, 180, 100, 255)
                }
            }
            // doc:end timer-bindings

            Text {
                id: dur_lbl
                x: 20
                y: 132
                font_size: 15
                color: rgba(60, 60, 60, 255)
                text: format!("Duration: {:.0} s", $.root.duration)
            }

            // doc:begin timer-handlers
            Slider {
                id: dur_slider
                x: 20
                y: 154
                width: 400
                value: 15
                min: 0
                max: 30
                on_change: $.root.duration = $.dur_slider.value
            }

            Button {
                id: reset_btn
                anchors: horizontal_center | top
                top_margin: 200
                width: 120
                height: 40
                text: "Reset"
                base_color: rgba(70, 130, 180, 255)
                on_click: $.root.elapsed = 0.0
            }
            // doc:end timer-handlers

            // doc:begin timer-timer
            Timer {
                id: tick
                running: $.root.elapsed < $.root.duration
                on_tick: {
                    let dt = $.tick.frame_time;
                    $.root.elapsed = ($.root.elapsed + dt).min($.root.duration);
                }
            }
            // doc:end timer-timer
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
