use macroquad::prelude::*;
use rml_core::prelude::*;
use rml_macros::rml;
use std::collections::HashMap;

fn window_conf() -> Conf {
    Conf {
        window_title: "7GUIs – 3. Flight Booker".to_owned(),
        window_width: 400,
        window_height: 760,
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
        import "components"

        Node {
            id: root
            anchors: fill
            color: rgba(242, 242, 242, 255)

            Palette { id: palette }

            bool is_return: false
            string status_msg: ""

            Text {
                id: title_text
                text: "Flight Booker"
                anchors: horizontal_center | top
                top_margin: 20
                font_size: 22
                color: rgba(50, 50, 50, 255)
            }

            Row {
                id: toggle_row
                anchors: horizontal_center | top
                top_margin: 55
                spacing: 0

                Rectangle {
                    id: oneway_btn
                    width: 150
                    height: 36
                    radius: 4
                    color: { if !$.root.is_return { Color::from_rgba(70, 130, 180, 255) } else { Color::from_rgba(200, 200, 200, 255) } }
                    Text {
                        anchors: center
                        text: "One-way"
                        font_size: 14
                        color: rgba(255, 255, 255, 255)
                    }
                    MouseArea {
                        id: oneway_ma
                        anchors: fill
                        on_click: { $.root.is_return = false; }
                    }
                }

                Rectangle {
                    id: return_btn
                    width: 150
                    height: 36
                    radius: 4
                    color: { if $.root.is_return { Color::from_rgba(70, 130, 180, 255) } else { Color::from_rgba(200, 200, 200, 255) } }
                    Text {
                        anchors: center
                        text: "Return flight"
                        font_size: 14
                        color: rgba(255, 255, 255, 255)
                    }
                    MouseArea {
                        id: return_ma
                        anchors: fill
                        on_click: { $.root.is_return = true; }
                    }
                }
            }

            Text {
                id: t1_lbl
                text: "Date de départ :"
                number x: 60
                number y: 103
                font_size: 14
                color: rgba(60, 60, 60, 255)
            }

            DatePicker {
                id: t1_input
                number x: 60
                number y: 123
            }

            Text {
                id: t2_lbl
                text: "Date de retour :"
                number x: 60
                number y: 405
                font_size: 14
                color: { if $.root.is_return { Color::from_rgba(60, 60, 60, 255) } else { Color::from_rgba(160, 160, 160, 255) } }
            }

            DatePicker {
                id: t2_input
                number x: 60
                number y: 425
                enabled: { $.root.is_return }
            }

            Button {
                id: book_btn
                anchors: horizontal_center | top
                top_margin: 705
                radius: 6

                text: "Book"
                bool enabled: {
                    let t1 = $.t1_input.text;
                    let t2 = $.t2_input.text;
                    let is_ret = $.root.is_return;
                    if t1.is_empty() {
                        false
                    } else if is_ret {
                        if t2.is_empty() {
                            false
                        } else {
                            let t1s = format!("{}-{}-{}", &t1[6..], &t1[3..5], &t1[0..2]);
                            let t2s = format!("{}-{}-{}", &t2[6..], &t2[3..5], &t2[0..2]);
                            t2s >= t1s
                        }
                    } else {
                        true
                    }
                }
                on_click: {
                    $.root.status_msg = match $.root.is_return {
                        true  => format!("Réservé aller-retour : {} → {}", $.t1_input.text, $.t2_input.text),
                        false => format!("Réservé aller simple le {}", $.t1_input.text),
                    };
                }
            }

            Text {
                id: status_lbl
                anchors: horizontal_center | top
                top_margin: 755
                font_size: 14
                color: rgba(60, 160, 60, 255)
                text: { $.root.status_msg.clone() }
            }
        }
    );

    let font = load_ttf_font("./LiberationSerif-Regular.ttf").await.unwrap();
    engine.add_font("liberation".to_string(), font);
    engine.set_default_font("liberation");

    loop {
        engine.process_events();
        clear_background(engine.palette_color("background", Color::from_rgba(239, 241, 245, 255)));
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
