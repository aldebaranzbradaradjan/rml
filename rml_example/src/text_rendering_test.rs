use rml_core::prelude::*;
use rml_macros::rml;

fn window_conf() -> Conf {
    Conf {
        window_title: "RML – Text Rendering Test".to_owned(),
        window_width: 860,
        window_height: 760,
        window_resizable: true,
        high_dpi: true,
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
        Node {
            id: root
            anchors: fill
            bool dark_mode: true
            color color: { if $.root.dark_mode { Color::from_rgba(28,28,36,255) } else { Color::from_rgba(245,245,250,255) } }

            // ── Top bar ───────────────────────────────────────────────────────
            Rectangle {
                id: topbar
                anchors: top | left | right
                height: 36
                color color: { if $.root.dark_mode { Color::from_rgba(45,45,60,255) } else { Color::from_rgba(215,215,232,255) } }

                Text {
                    id: lbl_left
                    text: "smooth (Linear 1x)"
                    font: "regular"
                    font_size: 13
                    anchors: vertical_center | left
                    left_margin: 20
                    color color: { Color::from_rgba(255,160,100,255) }
                }

                Text {
                    id: lbl_center
                    text: "<-- smooth  |  super -->"
                    font: "regular"
                    font_size: 13
                    anchors: center
                    color color: { if $.root.dark_mode { Color::from_rgba(170,170,195,255) } else { Color::from_rgba(90,90,120,255) } }
                }

                Text {
                    id: lbl_right
                    text: "super (Linear 2x)"
                    font: "regular"
                    font_size: 13
                    anchors: vertical_center | right
                    right_margin: 170
                    color color: { Color::from_rgba(100,220,140,255) }
                }

                // toggle button
                Rectangle {
                    id: toggle_btn
                    anchors: vertical_center | right
                    right_margin: 16
                    width: 148
                    height: 22
                    radius: 4
                    color color: { if $.root.dark_mode { Color::from_rgba(60,60,95,255) } else { Color::from_rgba(180,180,220,255) } }

                    MouseArea {
                        anchors: fill
                        on_click: {
                            $.root.dark_mode = !$.root.dark_mode;
                        }
                    }

                    Text {
                        id: toggle_lbl
                        anchors: center
                        font: "regular"
                        font_size: 12
                        text: { if $.root.dark_mode { "switch to light mode".to_string() } else { "switch to dark mode".to_string() } }
                        color color: { if $.root.dark_mode { Color::from_rgba(200,200,235,255) } else { Color::from_rgba(40,40,80,255) } }
                    }
                }
            }

            // ── Vertical divider ──────────────────────────────────────────────
            Rectangle {
                id: divider
                anchors: vertical_center | horizontal_center
                top_margin: 18
                width: 1
                height: 800
                color color: { if $.root.dark_mode { Color::from_rgba(70,70,100,255) } else { Color::from_rgba(185,185,215,255) } }
            }

            // ── LEFT column  (smooth) ─────────────────────────────────────────
            Column {
                id: col_left
                anchors: top | left
                top_margin: 48
                left_margin: 16
                spacing: 4

                Text { id: l_sz8   text: "8px  — Sphinx of black quartz" font: "regular" font_size: 8  rendering: "smooth" color color: { if $.root.dark_mode { WHITE } else { Color::from_rgba(20,20,30,255) } } }
                Text { id: l_sz11  text: "11px — Sphinx of black quartz" font: "regular" font_size: 11 rendering: "smooth" color color: { if $.root.dark_mode { WHITE } else { Color::from_rgba(20,20,30,255) } } }
                Text { id: l_sz14  text: "14px — Sphinx of black quartz" font: "regular" font_size: 14 rendering: "smooth" color color: { if $.root.dark_mode { WHITE } else { Color::from_rgba(20,20,30,255) } } }
                Text { id: l_sz18  text: "18px — Sphinx of black quartz" font: "regular" font_size: 18 rendering: "smooth" color color: { if $.root.dark_mode { WHITE } else { Color::from_rgba(20,20,30,255) } } }
                Text { id: l_sz24  text: "24px — Sphinx of black"       font: "regular" font_size: 24 rendering: "smooth" color color: { if $.root.dark_mode { WHITE } else { Color::from_rgba(20,20,30,255) } } }
                Text { id: l_sz32  text: "32px — Sphinx"                font: "regular" font_size: 32 rendering: "smooth" color color: { if $.root.dark_mode { WHITE } else { Color::from_rgba(20,20,30,255) } } }
                Text { id: l_sz48  text: "48px — Sp"                    font: "regular" font_size: 48 rendering: "smooth" color color: { if $.root.dark_mode { WHITE } else { Color::from_rgba(20,20,30,255) } } }

                Rectangle { id: l_rule1 width: 390 height: 1 color color: { if $.root.dark_mode { Color::from_rgba(70,70,100,255) } else { Color::from_rgba(185,185,215,255) } } }

                Text { id: l_kern1 text: "AV  VA  WA  AW  YA  AT  To  Tr"  font: "regular" font_size: 22 rendering: "smooth" color color: { if $.root.dark_mode { Color::from_rgba(255,210,80,255) } else { Color::from_rgba(155,85,0,255) } } }
                Text { id: l_kern2 text: "TYPOGRAPHY  Quartz  Flyweight"    font: "regular" font_size: 20 rendering: "smooth" color color: { if $.root.dark_mode { Color::from_rgba(255,210,80,255) } else { Color::from_rgba(155,85,0,255) } } }

                Rectangle { id: l_rule2 width: 390 height: 1 color color: { if $.root.dark_mode { Color::from_rgba(70,70,100,255) } else { Color::from_rgba(185,185,215,255) } } }

                Text { id: l_up  text: "ABCDEFGHIJKLMNOPQRSTUVWXYZ"    font: "regular" font_size: 18 rendering: "smooth" color color: { if $.root.dark_mode { Color::from_rgba(140,220,140,255) } else { Color::from_rgba(0,110,40,255) } } }
                Text { id: l_lo  text: "abcdefghijklmnopqrstuvwxyz"    font: "regular" font_size: 18 rendering: "smooth" color color: { if $.root.dark_mode { Color::from_rgba(140,220,140,255) } else { Color::from_rgba(0,110,40,255) } } }
                Text { id: l_dig text: "0123456789  ! # $ % & * ( ) +" font: "regular" font_size: 18 rendering: "smooth" color color: { if $.root.dark_mode { Color::from_rgba(140,220,140,255) } else { Color::from_rgba(0,110,40,255) } } }

                Rectangle { id: l_rule3 width: 390 height: 1 color color: { if $.root.dark_mode { Color::from_rgba(70,70,100,255) } else { Color::from_rgba(185,185,215,255) } } }

                Text {
                    id: l_para
                    width: 390
                    text: "The quick brown fox jumps over the lazy dog. Pack my box with five dozen liquor jugs. How vexingly quick daft zebras jump!"
                    font: "regular"
                    font_size: 16
                    rendering: "smooth"
                    color color: { if $.root.dark_mode { Color::from_rgba(190,220,255,255) } else { Color::from_rgba(20,60,165,255) } }
                }
            }

            // ── RIGHT column  (super) ─────────────────────────────────────────
            Column {
                id: col_right
                anchors: top | right
                top_margin: 48
                right_margin: 16
                spacing: 4

                Text { id: r_sz8   text: "8px  — Sphinx of black quartz" font: "regular" font_size: 8  rendering: "super" color color: { if $.root.dark_mode { WHITE } else { Color::from_rgba(20,20,30,255) } } }
                Text { id: r_sz11  text: "11px — Sphinx of black quartz" font: "regular" font_size: 11 rendering: "super" color color: { if $.root.dark_mode { WHITE } else { Color::from_rgba(20,20,30,255) } } }
                Text { id: r_sz14  text: "14px — Sphinx of black quartz" font: "regular" font_size: 14 rendering: "super" color color: { if $.root.dark_mode { WHITE } else { Color::from_rgba(20,20,30,255) } } }
                Text { id: r_sz18  text: "18px — Sphinx of black quartz" font: "regular" font_size: 18 rendering: "super" color color: { if $.root.dark_mode { WHITE } else { Color::from_rgba(20,20,30,255) } } }
                Text { id: r_sz24  text: "24px — Sphinx of black"       font: "regular" font_size: 24 rendering: "super" color color: { if $.root.dark_mode { WHITE } else { Color::from_rgba(20,20,30,255) } } }
                Text { id: r_sz32  text: "32px — Sphinx"                font: "regular" font_size: 32 rendering: "super" color color: { if $.root.dark_mode { WHITE } else { Color::from_rgba(20,20,30,255) } } }
                Text { id: r_sz48  text: "48px — Sp"                    font: "regular" font_size: 48 rendering: "super" color color: { if $.root.dark_mode { WHITE } else { Color::from_rgba(20,20,30,255) } } }

                Rectangle { id: r_rule1 width: 390 height: 1 color color: { if $.root.dark_mode { Color::from_rgba(70,70,100,255) } else { Color::from_rgba(185,185,215,255) } } }

                Text { id: r_kern1 text: "AV  VA  WA  AW  YA  AT  To  Tr"  font: "regular" font_size: 22 rendering: "super" color color: { if $.root.dark_mode { Color::from_rgba(255,210,80,255) } else { Color::from_rgba(155,85,0,255) } } }
                Text { id: r_kern2 text: "TYPOGRAPHY  Quartz  Flyweight"    font: "regular" font_size: 20 rendering: "super" color color: { if $.root.dark_mode { Color::from_rgba(255,210,80,255) } else { Color::from_rgba(155,85,0,255) } } }

                Rectangle { id: r_rule2 width: 390 height: 1 color color: { if $.root.dark_mode { Color::from_rgba(70,70,100,255) } else { Color::from_rgba(185,185,215,255) } } }

                Text { id: r_up  text: "ABCDEFGHIJKLMNOPQRSTUVWXYZ"    font: "regular" font_size: 18 rendering: "super" color color: { if $.root.dark_mode { Color::from_rgba(140,220,140,255) } else { Color::from_rgba(0,110,40,255) } } }
                Text { id: r_lo  text: "abcdefghijklmnopqrstuvwxyz"    font: "regular" font_size: 18 rendering: "super" color color: { if $.root.dark_mode { Color::from_rgba(140,220,140,255) } else { Color::from_rgba(0,110,40,255) } } }
                Text { id: r_dig text: "0123456789  ! # $ % & * ( ) +" font: "regular" font_size: 18 rendering: "super" color color: { if $.root.dark_mode { Color::from_rgba(140,220,140,255) } else { Color::from_rgba(0,110,40,255) } } }

                Rectangle { id: r_rule3 width: 390 height: 1 color color: { if $.root.dark_mode { Color::from_rgba(70,70,100,255) } else { Color::from_rgba(185,185,215,255) } } }

                Text {
                    id: r_para
                    width: 390
                    text: "The quick brown fox jumps over the lazy dog. Pack my box with five dozen liquor jugs. How vexingly quick daft zebras jump!"
                    font: "regular"
                    font_size: 16
                    rendering: "super"
                    color color: { if $.root.dark_mode { Color::from_rgba(190,220,255,255) } else { Color::from_rgba(20,60,165,255) } }
                }
            }
        }
    );

    let font = load_ttf_font("./LiberationSerif-Regular.ttf").await.unwrap();
    engine.add_font("regular".to_string(), font);

    loop {
        engine.process_events();
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
