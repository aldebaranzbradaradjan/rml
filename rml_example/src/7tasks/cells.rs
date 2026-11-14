use macroquad::prelude::*;
use rml_core::prelude::*;
use rml_macros::rml;
use std::collections::HashMap;

fn window_conf() -> Conf {
    Conf {
        window_title: "7GUIs – 7. Cells".to_owned(),
        window_width: 520,
        window_height: 340,
        window_resizable: false,
        platform: miniquad::conf::Platform {
            linux_backend: miniquad::conf::LinuxBackend::WaylandOnly,
            ..Default::default()
        },
        ..Default::default()
    }
}

const COLS: usize = 5;
const ROWS: usize = 7;
const CELL_W: f32 = 90.0;
const CELL_H: f32 = 28.0;
const ROW_HDR_W: f32 = 32.0;
const COL_HDR_H: f32 = 24.0;
const GRID_X: f32 = 10.0;
const GRID_Y: f32 = 56.0;

fn col_name(col: usize) -> &'static str {
    &["A", "B", "C", "D", "E"][col]
}

fn cell_ref(row: usize, col: usize) -> String {
    format!("{}{}", col_name(col), row)
}

fn eval_atom(s: &str, display: &[Vec<String>]) -> f64 {
    let s = s.trim();
    if s.is_empty() {
        return 0.0;
    }
    if s.len() >= 2 {
        let first = s.chars().next().unwrap();
        if first.is_ascii_alphabetic() {
            let col = (first.to_ascii_uppercase() as u8).saturating_sub(b'A') as usize;
            if let Ok(row) = s[1..].parse::<usize>() {
                if row < ROWS && col < COLS {
                    return display[row][col].parse::<f64>().unwrap_or(0.0);
                }
            }
        }
    }
    s.parse::<f64>().unwrap_or(0.0)
}

fn eval_formula(formula: &str, display: &[Vec<String>]) -> String {
    if formula.is_empty() {
        return String::new();
    }
    if !formula.starts_with('=') {
        return formula.to_string();
    }
    let expr = formula[1..].trim();
    // Find first binary operator (skip position 0 so cell refs like A0 aren't split)
    for (i, ch) in expr.char_indices().skip(1) {
        if matches!(ch, '+' | '-' | '*' | '/') {
            let lhs = eval_atom(&expr[..i], display);
            let rhs = eval_atom(&expr[i + ch.len_utf8()..], display);
            let result = match ch {
                '+' => lhs + rhs,
                '-' => lhs - rhs,
                '*' => lhs * rhs,
                '/' => {
                    if rhs == 0.0 {
                        return "#DIV/0".to_string();
                    }
                    lhs / rhs
                }
                _ => unreachable!(),
            };
            return fmt_num(result);
        }
    }
    let val = eval_atom(expr, display);
    fmt_num(val)
}

fn fmt_num(v: f64) -> String {
    if v.is_nan() || v.is_infinite() {
        return "#ERR".to_string();
    }
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        let s = format!("{:.4}", v);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn recompute(formulas: &[Vec<String>], display: &mut Vec<Vec<String>>) {
    for _ in 0..2 {
        for row in 0..ROWS {
            for col in 0..COLS {
                display[row][col] = eval_formula(&formulas[row][col], display);
            }
        }
    }
}

fn screen_to_cell(mx: f32, my: f32) -> Option<(usize, usize)> {
    let cx = GRID_X + ROW_HDR_W;
    let cy = GRID_Y + COL_HDR_H;
    if mx < cx || my < cy {
        return None;
    }
    let col = ((mx - cx) / CELL_W) as usize;
    let row = ((my - cy) / CELL_H) as usize;
    if col < COLS && row < ROWS {
        Some((row, col))
    } else {
        None
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    let mut engine = rml!(
        import "components"

        Node {
            id: cells_root
            anchors: fill
            color: rgba(248, 248, 248, 255)

            string selected_ref: "A0"
            bool pending_edit: false

            Row {
                id: formula_bar
                number x: 10
                number y: 10
                spacing: 6

                Rectangle {
                    id: ref_box
                    width: 42
                    height: 32
                    color: rgba(230, 230, 230, 255)
                    border_width: 1
                    border_color: rgba(190, 190, 190, 255)
                    radius: 3
                    Text {
                        id: ref_text
                        anchors: center
                        font_size: 13
                        text: { $.cells_root.selected_ref.clone() }
                        color: rgba(50, 50, 50, 255)
                    }
                }

                TextField {
                    id: formula_input
                    width: 440
                    height: 32
                    placeholder: "value or =formula"
                    font_size: 14
                    on_submit: {
                        $.cells_root.pending_edit = true;
                    }
                }
            }
        }
    );

    let mut formulas: Vec<Vec<String>> = vec![vec!["".to_string(); COLS]; ROWS];
    let mut display: Vec<Vec<String>> = vec![vec!["".to_string(); COLS]; ROWS];
    let mut selected: Option<(usize, usize)> = Some((0, 0));

    let header_bg = Color::from_rgba(220, 220, 230, 255);
    let cell_bg = WHITE;
    let sel_bg = Color::from_rgba(190, 215, 255, 255);
    let border_col = Color::from_rgba(190, 190, 190, 255);
    let text_col = Color::from_rgba(30, 30, 30, 255);

    loop {
        engine.process_events();

        // Left-click on grid
        if is_mouse_button_pressed(MouseButton::Left) {
            let (mx, my) = mouse_position();
            if let Some((row, col)) = screen_to_cell(mx, my) {
                selected = Some((row, col));
                let r = cell_ref(row, col);
                engine.set_property_of_node(
                    "cells_root",
                    "selected_ref",
                    AbstractValue::String(r),
                );
                // Populate formula bar with current formula
                let formula = formulas[row][col].clone();
                engine.set_property_of_node(
                    "formula_input",
                    "text",
                    AbstractValue::String(formula),
                );
            }
        }

        // Arrow key navigation (when formula bar not being edited)
        if let Some((row, col)) = selected {
            let mut nr = row as isize;
            let mut nc = col as isize;
            if is_key_pressed(KeyCode::Up) { nr -= 1; }
            if is_key_pressed(KeyCode::Down) { nr += 1; }
            if is_key_pressed(KeyCode::Left) { nc -= 1; }
            if is_key_pressed(KeyCode::Right) { nc += 1; }
            if is_key_pressed(KeyCode::Tab) { nc += 1; }
            let nr = nr.clamp(0, (ROWS - 1) as isize) as usize;
            let nc = nc.clamp(0, (COLS - 1) as isize) as usize;
            if nr != row || nc != col {
                selected = Some((nr, nc));
                let r = cell_ref(nr, nc);
                engine.set_property_of_node(
                    "cells_root",
                    "selected_ref",
                    AbstractValue::String(r),
                );
                let formula = formulas[nr][nc].clone();
                engine.set_property_of_node(
                    "formula_input",
                    "text",
                    AbstractValue::String(formula),
                );
            }
        }

        // Handle pending edit (Enter pressed in formula bar)
        if engine.get_bool_property_of_node("cells_root", "pending_edit", false) {
            engine.set_property_of_node("cells_root", "pending_edit", AbstractValue::Bool(false));
            if let Some((row, col)) = selected {
                let formula = engine.get_string_property_of_node("formula_input", "text", String::new());
                formulas[row][col] = formula;
                recompute(&formulas, &mut display);
                // Move selection down after Enter
                if row + 1 < ROWS {
                    let new_row = row + 1;
                    selected = Some((new_row, col));
                    let r = cell_ref(new_row, col);
                    engine.set_property_of_node(
                        "cells_root",
                        "selected_ref",
                        AbstractValue::String(r),
                    );
                    let next_formula = formulas[new_row][col].clone();
                    engine.set_property_of_node(
                        "formula_input",
                        "text",
                        AbstractValue::String(next_formula),
                    );
                }
            }
        }

        // Draw
        clear_background(Color::from_rgba(248, 248, 248, 255));

        // Column headers
        for col in 0..COLS {
            let x = GRID_X + ROW_HDR_W + col as f32 * CELL_W;
            let y = GRID_Y;
            draw_rectangle(x, y, CELL_W, COL_HDR_H, header_bg);
            draw_rectangle_lines(x, y, CELL_W, COL_HDR_H, 1.0, border_col);
            draw_text(col_name(col), x + CELL_W / 2.0 - 5.0, y + 16.0, 14.0, text_col);
        }

        // Row headers
        for row in 0..ROWS {
            let x = GRID_X;
            let y = GRID_Y + COL_HDR_H + row as f32 * CELL_H;
            draw_rectangle(x, y, ROW_HDR_W, CELL_H, header_bg);
            draw_rectangle_lines(x, y, ROW_HDR_W, CELL_H, 1.0, border_col);
            draw_text(&row.to_string(), x + 10.0, y + 19.0, 13.0, text_col);
        }

        // Cells
        for row in 0..ROWS {
            for col in 0..COLS {
                let x = GRID_X + ROW_HDR_W + col as f32 * CELL_W;
                let y = GRID_Y + COL_HDR_H + row as f32 * CELL_H;
                let bg = if selected == Some((row, col)) { sel_bg } else { cell_bg };
                draw_rectangle(x, y, CELL_W, CELL_H, bg);
                draw_rectangle_lines(x, y, CELL_W, CELL_H, 1.0, border_col);
                let val = &display[row][col];
                if !val.is_empty() {
                    draw_text(val, x + 4.0, y + 19.0, 13.0, text_col);
                }
            }
        }

        // RML formula bar on top
        rml_core::draw::draw_root(&mut engine);

        next_frame().await
    }
}
