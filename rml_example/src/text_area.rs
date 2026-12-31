//! TextArea: texts of several lines.
//! - Left: a form whose comment grows with its text (3 to 8 lines, then it scrolls).
//! - Middle: a document of 20 000 lines in a model, not wrapped: only the lines shown are
//!   measured.
//! - Right: a log filled by a thread (a shared model); it follows the new lines unless you
//!   scroll up.

use macroquad::prelude::*;
use rml_core::prelude::*;
use rml_macros::rml;

/// Lines of text: the rows of a model, role `text`. Shared with a thread, so `Send`.
struct Lines(Vec<String>);

impl RmlTableModel for Lines {
    fn row_count(&self) -> usize {
        self.0.len()
    }
    fn col_count(&self) -> usize {
        1
    }
    fn data(&self, row: usize, _col: usize, _role: &str) -> AbstractValue {
        AbstractValue::String(self.0[row].clone())
    }
    fn set_data(&mut self, row: usize, _col: usize, _role: &str, value: AbstractValue) -> bool {
        self.0[row] = value.to_string();
        true
    }
    fn insert_row(&mut self, at: usize, roles: &[(&str, AbstractValue)]) -> bool {
        let line = roles.first().map(|(_, value)| value.to_string()).unwrap_or_default();
        self.0.insert(at, line);
        true
    }
    fn remove_row(&mut self, row: usize) -> bool {
        self.0.remove(row);
        true
    }
}

fn window_conf() -> Conf {
    Conf {
        window_title: "TextArea".to_owned(),
        window_width: 1280,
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

        Node {
            id: root
            anchors: fill

            Palette { id: palette }

            // ── 1. A form ────────────────────────────────────────────────────────
            Card {
                id: form
                x: 20
                y: 20
                width: 400
                height: 520

                string sent: ""

                Column {
                    x: 20
                    y: 20
                    width: 360
                    spacing: 10

                    Text { font_size: 20  color: $.palette_color("text", BLACK)  text: "A form" }
                    TextField { id: name  width: 360  placeholder: "Name" }
                    TextArea {
                        id: comment
                        width: 360
                        placeholder: "Comment (Ctrl+Enter sends it)"
                        on_submit: $.form.send()
                    }
                    Text {
                        font_size: 13
                        color: $.palette_color("text_muted", GRAY)
                        text: format!("{} lines — line {}, column {}", $.comment.line_count, $.comment.cursor_line + 1.0, $.comment.cursor_col + 1.0)
                    }
                    Button { width: 120  text: "Send"  on_click: $.form.send() }
                    Text {
                        width: 360
                        font_size: 14
                        max_lines: 6
                        elide: right
                        color: $.palette_color("text", BLACK)
                        text: $.form.sent.clone()
                    }
                }

                fn send() {
                    $.form.sent = format!("{} wrote: {}", $.name.text, $.comment.text);
                    $.comment.text = String::new();
                }
            }

            // ── 2. A document ────────────────────────────────────────────────────
            Card {
                x: 440
                y: 20
                width: 400
                height: 520

                Text { x: 20  y: 20  font_size: 20  color: $.palette_color("text", BLACK)  text: "A document of 20 000 lines" }
                Text {
                    x: 20
                    y: 52
                    font_size: 13
                    color: $.palette_color("text_muted", GRAY)
                    text: format!("Not wrapped, Tab inserts a tab — line {} of {}", $.doc_area.cursor_line + 1.0, $.doc_area.line_count)
                }
                TextArea {
                    id: doc_area
                    x: 20
                    y: 80
                    width: 360
                    height: 420
                    model: "doc"
                    wrap: "none"
                    tab_inserts: true
                    font_size: 14
                }
            }

            // ── 3. A log ─────────────────────────────────────────────────────────
            Card {
                x: 860
                y: 20
                width: 400
                height: 520

                Text { x: 20  y: 20  font_size: 20  color: $.palette_color("text", BLACK)  text: "A log, written by a thread" }
                Button {
                    x: 20
                    y: 52
                    width: 120
                    text: if $.writer.running { "Stop" } else { "Start" }
                    on_click: if $.writer.running { $.writer.cancel() } else { $.writer.start() }
                }
                Text {
                    x: 156
                    y: 62
                    font_size: 13
                    color: $.palette_color("text_muted", GRAY)
                    text: format!("{} lines (the last 2 000 kept)", $.log_area.line_count)
                }
                TextArea {
                    id: log_area
                    x: 20
                    y: 100
                    width: 360
                    height: 400
                    model: "log"
                    read_only: true
                    follow: true
                    font_size: 13
                }

                ThreadRunner {
                    id: writer
                    run: {
                        let mut n = 0u64;
                        loop {
                            if $.writer.cancelled() {
                                return Ok(());
                            }
                            n += 1;
                            let level = ["info", "info", "info", "warning", "error"][(n % 5) as usize];
                            $.log.add("text", format!("{n:>6}  {level:<7}  event number {n}, of a long line that wraps in the box"));
                            if $.log.row_count() > 2000 {
                                $.log.remove(0);
                            }
                            std::thread::sleep(std::time::Duration::from_millis(80));
                        }
                    }
                }
            }
        }
    );

    let doc: Vec<String> = (1..=20_000)
        .map(|n| match n % 4 {
            0 => format!("{n:>5}\tfn line_{n}() -> u32 {{ {n} }}"),
            1 => format!("{n:>5}\t// A comment on line {n}, longer than the box: it scrolls sideways to show its end."),
            2 => format!("{n:>5}"),
            _ => format!("{n:>5}\tlet value = line_{}() * 2;", n - 3),
        })
        .collect();
    engine.attach_table_model("doc", Box::new(Lines(doc)));
    engine.attach_shared_model("log", Lines(Vec::new()));

    let font = load_ttf_font_from_bytes(include_bytes!("../NotoSans-Regular.ttf")).unwrap();
    engine.add_font("noto_sans".to_string(), font);
    engine.set_default_font("noto_sans");

    loop {
        engine.process_events();
        clear_background(engine.palette_color("background", Color::from_rgba(239, 241, 245, 255)));
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
