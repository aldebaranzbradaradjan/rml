use macroquad::prelude::*;
use rml_core::prelude::*;
use rml_macros::rml;
use std::collections::HashMap;

fn window_conf() -> Conf {
    Conf {
        window_title: "7GUIs – 3. Flight Booker".to_owned(),
        window_width: 400,
        window_height: 400,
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
            id: flight_root
            anchors: fill
            color: rgba(242, 242, 242, 255)

            bool is_return: false
            string status_msg: ""

            fn is_valid_date(s: String) -> bool {
                if s.len() != 10 { return false; }
                let b = s.as_bytes();
                if b[2] != b'.' || b[5] != b'.' { return false; }
                let d_ok = s[0..2].parse::<u32>().map_or(false, |x| x >= 1 && x <= 31);
                let m_ok = s[3..5].parse::<u32>().map_or(false, |x| x >= 1 && x <= 12);
                let y_ok = s[6..10].parse::<u32>().map_or(false, |y| y >= 2000 && y <= 2099);
                d_ok && m_ok && y_ok
            }

            fn can_book() -> bool {
                let t1 = $.t1_input.text.clone();
                let t2 = $.t2_input.text.clone();
                let is_ret = $.flight_root.is_return;
                let t1v = $.flight_root.is_valid_date(t1.clone());
                if !t1v { return false; }
                if is_ret {
                    let t2v = $.flight_root.is_valid_date(t2.clone());
                    if !t2v { return false; }
                    let t1s = format!("{}-{}-{}", &t1[6..], &t1[3..5], &t1[0..2]);
                    let t2s = format!("{}-{}-{}", &t2[6..], &t2[3..5], &t2[0..2]);
                    t2s >= t1s
                } else {
                    true
                }
            }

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
                top_margin: 60
                spacing: 0

                Rectangle {
                    id: oneway_btn
                    width: 150
                    height: 36
                    radius: 4
                    color: { if !$.flight_root.is_return { Color::from_rgba(70, 130, 180, 255) } else { Color::from_rgba(200, 200, 200, 255) } }
                    Text {
                        anchors: center
                        text: "One-way"
                        font_size: 14
                        color: rgba(255, 255, 255, 255)
                    }
                    MouseArea {
                        id: oneway_ma
                        anchors: fill
                        on_click: { $.flight_root.is_return = false; }
                    }
                }

                Rectangle {
                    id: return_btn
                    width: 150
                    height: 36
                    radius: 4
                    color: { if $.flight_root.is_return { Color::from_rgba(70, 130, 180, 255) } else { Color::from_rgba(200, 200, 200, 255) } }
                    Text {
                        anchors: center
                        text: "Return flight"
                        font_size: 14
                        color: rgba(255, 255, 255, 255)
                    }
                    MouseArea {
                        id: return_ma
                        anchors: fill
                        on_click: { $.flight_root.is_return = true; }
                    }
                }
            }

            Text {
                id: t1_lbl
                text: "Departure date (DD.MM.YYYY):"
                number x: 60
                number y: 118
                font_size: 14
                color: rgba(60, 60, 60, 255)
            }

            TextField {
                id: t1_input
                number x: 60
                number y: 138
                width: 280
                height: 36
                placeholder: "DD.MM.YYYY"
                font_size: 15
            }

            Text {
                id: t1_error
                number x: 60
                number y: 180
                font_size: 12
                color: rgba(200, 50, 50, 255)
                text: {
                    let t = $.t1_input.text.clone();
                    if !t.is_empty() && t.len() != 10 {
                        "Format attendu: DD.MM.YYYY".to_string()
                    } else {
                        "".to_string()
                    }
                }
            }

            Text {
                id: t2_lbl
                text: "Return date (DD.MM.YYYY):"
                number x: 60
                number y: 202
                font_size: 14
                color: { if $.flight_root.is_return { Color::from_rgba(60, 60, 60, 255) } else { Color::from_rgba(160, 160, 160, 255) } }
            }

            TextField {
                id: t2_input
                number x: 60
                number y: 222
                width: 280
                height: 36
                placeholder: "DD.MM.YYYY"
                font_size: 15
            }

            Text {
                id: t2_error
                number x: 60
                number y: 264
                font_size: 12
                color: rgba(200, 50, 50, 255)
                text: {
                    if !$.flight_root.is_return {
                        "".to_string()
                    } else {
                        let t = $.t2_input.text.clone();
                        if !t.is_empty() && t.len() != 10 {
                            "Format attendu: DD.MM.YYYY".to_string()
                        } else {
                            "".to_string()
                        }
                    }
                }
            }

            Rectangle {
                id: book_btn
                anchors: horizontal_center | top
                top_margin: 292
                width: 200
                height: 40
                radius: 6
                color: {
                    let t1_ok = $.t1_input.text.len() == 10;
                    let is_ret = $.flight_root.is_return;
                    let t2_ok = !is_ret || $.t2_input.text.len() == 10;
                    if t1_ok && t2_ok { Color::from_rgba(70, 130, 180, 255) } else { Color::from_rgba(180, 180, 180, 255) }
                }
                Text {
                    anchors: center
                    text: "Book"
                    font_size: 16
                    color: rgba(255, 255, 255, 255)
                }
                MouseArea {
                    id: book_ma
                    anchors: fill
                    on_click: {
                        if $.flight_root.can_book() {
                            if $.flight_root.is_return {
                                $.flight_root.status_msg = format!("Booked return: {} \u{2192} {}", $.t1_input.text, $.t2_input.text);
                            } else {
                                $.flight_root.status_msg = format!("Booked one-way on {}", $.t1_input.text);
                            }
                        }
                    }
                }
            }

            Text {
                id: status_lbl
                anchors: horizontal_center | top
                top_margin: 352
                font_size: 14
                color: rgba(60, 160, 60, 255)
                text: { $.flight_root.status_msg.clone() }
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
