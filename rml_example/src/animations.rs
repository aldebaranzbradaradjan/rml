//! `opacity`, and `animate`: properties that go to their new values over a duration.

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

            Row {
                anchors: top | left
                margins: 24
                spacing: 40

                // `opacity` applies to the card and all it contains.
                Column {
                    anchors: top
                    spacing: 20

                    Slider {
                        id: fade
                        anchors: left
                        value: 0.5
                    }

                    Card {
                        width: 230
                        height: 160
                        opacity: $.fade.value

                        Text {
                            anchors: horizontal_center | top
                            margins: 10
                            text: "Opacity"
                            font_size: 18
                            color: $.palette.text
                        }

                        Text {
                            anchors: center
                            text: format!("{:.0} %", $.fade.value * 100.0)
                            font_size: 15
                            color: $.palette.text_muted
                        }

                        Button {
                            anchors: bottom | horizontal_center
                            margins: 12
                            width: 120
                            text: "Inside"
                        }
                    }
                }

                // `animate`: a new value is reached over a duration (ms).
                Column {
                    anchors: top
                    spacing: 20

                    // doc:begin animate
                    Button {
                        anchors: left
                        text: if $.panel.open { "Close" } else { "Open" }
                        on_click: $.panel.open = !$.panel.open
                    }

                    Rectangle {
                        id: panel
                        anchors: left
                        bool open: false
                        width: if $.panel.open { 230.0 } else { 60.0 }
                        animate width: 400
                        height: 160
                        radius: 8
                        color: if $.panel.open { $.palette.accent } else { $.palette.success }
                        animate color: 400 linear
                    }
                    // doc:end animate

                    // Some components have their own animations.
                    Button {
                        anchors: left
                        text: "Popup"
                        on_click: $.popup.visible = true
                    }

                    // Turns all the animations on or off.
                    Row {
                        anchors: left
                        spacing: 10

                        CheckBox {
                            id: animated
                            checked: engine.animations_enabled()
                            on_change: {
                                let on = !$.animated.checked;
                                engine.set_animations_enabled(on);
                                $.animated.checked = on;
                            }
                        }

                        Text {
                            text: "Animations"
                            color: $.palette.text
                        }
                    }
                }
            }

            Popup {
                id: popup
                title: "Fades in"
                box_top: 100
                box_height: 140
                confirm_label: "OK"
                cancel_label: "Cancel"
                on_confirm: $.popup.visible = false
                on_cancel: $.popup.visible = false
            }
        }
    );

    loop {
        engine.process_events();
        rml_core::draw::draw_root(&mut engine);
        next_frame().await;
    }
}
