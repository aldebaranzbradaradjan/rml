//! The styles of the texts: bold and italic, underlined and struck out, letter spacing; and
//! their lines: aligned (`align`), broken (`wrap`), at most so many (`max_lines`, with an
//! ellipsis with `elide`), the height of the Text following them, `truncated` when text is
//! left out.
//!
//! The font "noto" is that of the application (a file of its own): without its bold and
//! italic faces, its bold is drawn thicker and it has no italic; the characters it lacks are
//! drawn with fonts of the system that have them (feature `system`). "system" is the font of the
//! desktop: its faces are found on the system (feature `system`), as they would be for
//! "noto" after `engine.set_font_family("noto", "Noto Sans")`.
//!
//!     cargo run --bin text_styles
use rml_core::prelude::*;
use rml_macros::rml;

fn window_conf() -> Conf {
    Conf { window_title: "RML – text styles".to_owned(), window_width: 900, window_height: 620, ..Default::default() }
}

#[macroquad::main(window_conf)]
async fn main() {
    let mut engine = rml!(
        Rectangle {
            id: root
            anchors: fill
            color: rgba(250, 250, 252, 255)

            Column {
                anchors: top | left
                margins: 24
                spacing: 10

                Text { text: "noto (its file only)"  font: "noto"  font_size: 13  color: rgba(120, 120, 130, 255) }
                Text { text: "Regular: the quick brown fox"  font: "noto"  font_size: 20  color: BLACK }
                Text { text: "Bold: the quick brown fox"  font: "noto"  font_size: 20  bold: true  color: BLACK }
                Text { text: "Italic: the quick brown fox"  font: "noto"  font_size: 20  italic: true  color: BLACK }
                Text { text: "Bold italic: the quick brown fox"  font: "noto"  font_size: 20  bold: true  italic: true  color: BLACK }
                Text { text: "Not in Noto Sans: ♞ ⚙ ☂ ⌘ ∰ ⏰ 🙂"  font: "noto"  font_size: 20  color: BLACK }

                Text { text: "system (the font of the desktop, its faces)"  font: "system"  font_size: 13  color: rgba(120, 120, 130, 255) }
                Text { text: "Regular: the quick brown fox"  font: "system"  font_size: 20  color: BLACK }
                Text { text: "Bold: the quick brown fox"  font: "system"  font_size: 20  bold: true  color: BLACK }
                Text { text: "Italic: the quick brown fox"  font: "system"  font_size: 20  italic: true  color: BLACK }
                Text { text: "Bold italic: the quick brown fox"  font: "system"  font_size: 20  bold: true  italic: true  color: BLACK }
                Text { text: "Underlined"  font: "system"  font_size: 20  underline: true  color: BLACK }
                Text { text: "Struck out"  font: "system"  font_size: 20  strikeout: true  color: rgba(200, 40, 40, 255) }
                Text { text: "LETTER SPACING"  font: "system"  font_size: 14  letter_spacing: 3  color: BLACK }
            }

            // The same paragraph 300 wide: the height of each Text is that of its lines.
            Column {
                anchors: top | right
                margins: 24
                spacing: 14

                Text { width: 300  font: "system"  font_size: 14  color: BLACK  text: "Left: a paragraph broken into lines for its width, which takes the height of its lines; a word too wide, https://example.org/a/very/long/address, is cut too." }
                Text { width: 300  font: "system"  font_size: 14  color: BLACK  align: center  text: "Center: a paragraph broken into lines for its width, which takes the height of its lines; a word too wide, https://example.org/a/very/long/address, is cut too." }
                Text { width: 300  font: "system"  font_size: 14  color: BLACK  align: justify  text: "Justify: a paragraph broken into lines for its width, which takes the height of its lines; a word too wide, https://example.org/a/very/long/address, is cut too." }
                Text { width: 300  font: "system"  font_size: 14  color: BLACK  align: right  text: "Right: a paragraph broken into lines for its width, which takes the height of its lines; a word too wide, https://example.org/a/very/long/address, is cut too." }
                Text {
                    id: three_lines
                    width: 300
                    font: "system"
                    font_size: 14
                    color: BLACK
                    max_lines: 3
                    elide: right
                    text: "At most 3 lines, an ellipsis at the end: a paragraph broken into lines for its width, which takes the height of its lines; a word too wide, https://example.org/a/very/long/address, is cut too. a paragraph broken into lines for its width, which takes the height of its lines; a word too wide, https://example.org/a/very/long/address, is cut too."
                }
                Text {
                    font: "system"
                    font_size: 12
                    color: rgba(120, 120, 130, 255)
                    text: if $.three_lines.truncated { "truncated: text was left out" } else { "all shown" }
                }
            }
        }
    );

    // From its bytes: its characters are known, those it lacks drawn with a font of the system.
    engine.add_font_bytes("noto", include_bytes!("../NotoSans-Regular.ttf"));
    if !engine.load_system_ui_font("system") && !engine.load_system_font("system", "sans-serif") {
        engine.add_font("system".to_string(), load_ttf_font_from_bytes(include_bytes!("../NotoSans-Regular.ttf")).unwrap());
    }

    loop {
        engine.process_events();
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
