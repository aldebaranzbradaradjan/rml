use macroquad::prelude::*;
use rml_core::prelude::*;
use rml_macros::rml;
use std::collections::{HashMap, HashSet, VecDeque};

// ── Constants ─────────────────────────────────────────────────────────────────

const COLS: usize = 26;
const ROWS: usize = 100;
const CELL_W: f32 = 90.0;
const CELL_H: f32 = 24.0;
const HDR_W: f32 = 32.0;
const HDR_H: f32 = 24.0;
const SB_W: f32 = 12.0; // scrollbar thickness (matches TableView built-in)

// ── Formula engine ────────────────────────────────────────────────────────────

fn col_char(col: usize) -> char {
    (b'A' + col as u8) as char
}

fn parse_cell_ref(s: &str) -> Option<(usize, usize)> {
    let s = s.trim();
    if s.len() < 2 {
        return None;
    }
    let col_c = s.chars().next()?;
    if !col_c.is_ascii_uppercase() {
        return None;
    }
    let col = (col_c as u8 - b'A') as usize;
    let row: usize = s[1..].parse().ok()?;
    if col < COLS && row < ROWS {
        Some((row, col))
    } else {
        None
    }
}

fn expand_range(a: (usize, usize), b: (usize, usize)) -> Vec<(usize, usize)> {
    let (r0, c0) = (a.0.min(b.0), a.1.min(b.1));
    let (r1, c1) = (a.0.max(b.0), a.1.max(b.1));
    (r0..=r1)
        .flat_map(|r| (c0..=c1).map(move |c| (r, c)))
        .collect()
}

fn deps_of(formula: &str) -> Vec<(usize, usize)> {
    if !formula.starts_with('=') {
        return vec![];
    }
    let s = &formula[1..];
    let chars: Vec<char> = s.chars().collect();
    let mut refs: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_uppercase() {
            let col = (chars[i] as u8 - b'A') as usize;
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 1 {
                let row_s: String = chars[i + 1..j].iter().collect();
                if let Ok(row) = row_s.parse::<usize>() {
                    if col < COLS && row < ROWS {
                        if j < chars.len()
                            && chars[j] == ':'
                            && j + 1 < chars.len()
                            && chars[j + 1].is_ascii_uppercase()
                        {
                            let col2 = (chars[j + 1] as u8 - b'A') as usize;
                            let mut k = j + 2;
                            while k < chars.len() && chars[k].is_ascii_digit() {
                                k += 1;
                            }
                            if k > j + 2 {
                                let row2_s: String = chars[j + 2..k].iter().collect();
                                if let Ok(row2) = row2_s.parse::<usize>() {
                                    if col2 < COLS && row2 < ROWS {
                                        for rc in expand_range((row, col), (row2, col2)) {
                                            if !refs.contains(&rc) {
                                                refs.push(rc);
                                            }
                                        }
                                        i = k;
                                        continue;
                                    }
                                }
                            }
                        }
                        if !refs.contains(&(row, col)) {
                            refs.push((row, col));
                        }
                    }
                }
                i = j;
                continue;
            }
        }
        i += 1;
    }
    refs
}

fn split_args(s: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    for ch in s.chars() {
        match ch {
            '(' => {
                depth += 1;
                cur.push(ch);
            }
            ')' => {
                depth -= 1;
                cur.push(ch);
            }
            ',' if depth == 0 => {
                args.push(cur.trim().to_string());
                cur.clear();
            }
            _ => {
                cur.push(ch);
            }
        }
    }
    if !cur.trim().is_empty() {
        args.push(cur.trim().to_string());
    }
    args
}

fn get_vals(arg: &str, num: &HashMap<(usize, usize), f64>) -> Vec<f64> {
    let arg = arg.trim();
    if arg.is_empty() {
        return vec![];
    }
    if let Some(c) = arg.find(':') {
        if let (Some(a), Some(b)) = (parse_cell_ref(&arg[..c]), parse_cell_ref(&arg[c + 1..])) {
            return expand_range(a, b)
                .iter()
                .map(|&rc| *num.get(&rc).unwrap_or(&0.0))
                .collect();
        }
    }
    if let Some(rc) = parse_cell_ref(arg) {
        return vec![*num.get(&rc).unwrap_or(&0.0)];
    }
    vec![arg.parse::<f64>().unwrap_or(0.0)]
}

fn fmt_num(v: f64) -> String {
    if v.is_nan() || v.is_infinite() {
        return "#ERR".into();
    }
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{:.6}", v)
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
}

fn eval(formula: &str, num: &HashMap<(usize, usize), f64>) -> Result<f64, String> {
    let f = formula.trim();
    if f.is_empty() {
        return Ok(0.0);
    }
    if !f.starts_with('=') {
        return f.parse::<f64>().map_err(|_| "#VALUE".into());
    }
    let expr = f[1..].trim();
    if let Some(p) = expr.find('(') {
        if expr.ends_with(')') {
            let name = expr[..p].trim();
            let vals: Vec<f64> = split_args(&expr[p + 1..expr.len() - 1])
                .iter()
                .flat_map(|a| get_vals(a, num))
                .collect();
            return match name {
                "sum" => Ok(vals.iter().sum()),
                "prod" => Ok(vals.iter().product()),
                "add" => {
                    if vals.len() >= 2 {
                        Ok(vals[0] + vals[1])
                    } else {
                        Err("#ARG".into())
                    }
                }
                "sub" => {
                    if vals.len() >= 2 {
                        Ok(vals[0] - vals[1])
                    } else {
                        Err("#ARG".into())
                    }
                }
                "mul" => {
                    if vals.len() >= 2 {
                        Ok(vals[0] * vals[1])
                    } else {
                        Err("#ARG".into())
                    }
                }
                "div" => {
                    if vals.len() >= 2 {
                        if vals[1] == 0.0 {
                            Err("#DIV/0".into())
                        } else {
                            Ok(vals[0] / vals[1])
                        }
                    } else {
                        Err("#ARG".into())
                    }
                }
                "mod" => {
                    if vals.len() >= 2 {
                        if vals[1] == 0.0 {
                            Err("#MOD/0".into())
                        } else {
                            Ok(vals[0] % vals[1])
                        }
                    } else {
                        Err("#ARG".into())
                    }
                }
                _ => Err("#NAME".into()),
            };
        }
    }
    if let Some(rc) = parse_cell_ref(expr) {
        return Ok(*num.get(&rc).unwrap_or(&0.0));
    }
    expr.parse::<f64>().map_err(|_| "#VALUE".into())
}

/// (displayed text, numeric value) per cell.
type Evaluated = (HashMap<(usize, usize), String>, HashMap<(usize, usize), f64>);

fn recompute(formulas: &HashMap<(usize, usize), String>) -> Evaluated {
    let mut disp: HashMap<(usize, usize), String> = HashMap::new();
    let mut num: HashMap<(usize, usize), f64> = HashMap::new();
    for (&cell, f) in formulas {
        if !f.starts_with('=') {
            if let Ok(n) = f.parse::<f64>() {
                num.insert(cell, n);
                disp.insert(cell, f.clone());
            } else if !f.is_empty() {
                disp.insert(cell, f.clone());
            }
        }
    }
    let formula_cells: Vec<_> = formulas
        .keys()
        .filter(|&&c| formulas[&c].starts_with('='))
        .cloned()
        .collect();
    let mut in_deg: HashMap<(usize, usize), usize> = HashMap::new();
    let mut rdeps: HashMap<(usize, usize), Vec<(usize, usize)>> = HashMap::new();
    for &cell in &formula_cells {
        let d: Vec<_> = deps_of(&formulas[&cell])
            .into_iter()
            .filter(|&r| {
                formulas
                    .get(&r)
                    .map(|s| s.starts_with('='))
                    .unwrap_or(false)
            })
            .collect();
        in_deg.insert(cell, d.len());
        for dep in d {
            rdeps.entry(dep).or_default().push(cell);
        }
    }
    let mut queue: VecDeque<(usize, usize)> = in_deg
        .iter()
        .filter(|(_, &v)| v == 0)
        .map(|(&c, _)| c)
        .collect();
    let mut sorted: Vec<(usize, usize)> = Vec::new();
    while let Some(cell) = queue.pop_front() {
        sorted.push(cell);
        for &next in rdeps.get(&cell).map(|v| v.as_slice()).unwrap_or(&[]) {
            if let Some(d) = in_deg.get_mut(&next) {
                *d -= 1;
                if *d == 0 {
                    queue.push_back(next);
                }
            }
        }
    }
    for &cell in &sorted {
        match eval(&formulas[&cell], &num) {
            Ok(f) => {
                disp.insert(cell, fmt_num(f));
                num.insert(cell, f);
            }
            Err(e) => {
                disp.insert(cell, e);
            }
        }
    }
    let sorted_set: HashSet<_> = sorted.iter().cloned().collect();
    for &cell in &formula_cells {
        if !sorted_set.contains(&cell) {
            disp.insert(cell, "#CYCLE".into());
        }
    }
    (disp, num)
}

// ── Spreadsheet model ─────────────────────────────────────────────────────────

struct SpreadsheetModel {
    formulas: HashMap<(usize, usize), String>,
    values: HashMap<(usize, usize), String>,
}

impl SpreadsheetModel {
    fn new() -> Self {
        Self {
            formulas: HashMap::new(),
            values: HashMap::new(),
        }
    }
}

impl RmlTableModel for SpreadsheetModel {
    fn row_count(&self) -> usize {
        ROWS
    }
    fn col_count(&self) -> usize {
        COLS
    }

    fn data(&self, row: usize, col: usize, role: &str) -> AbstractValue {
        match role {
            "formula" => {
                AbstractValue::String(self.formulas.get(&(row, col)).cloned().unwrap_or_default())
            }
            "value" => {
                AbstractValue::String(self.values.get(&(row, col)).cloned().unwrap_or_default())
            }
            _ => AbstractValue::Null,
        }
    }

    fn set_data(&mut self, row: usize, col: usize, role: &str, value: AbstractValue) -> bool {
        if role == "formula" {
            if let AbstractValue::String(s) = value {
                if s.is_empty() {
                    self.formulas.remove(&(row, col));
                } else {
                    self.formulas.insert((row, col), s);
                }
                let (disp, _) = recompute(&self.formulas);
                self.values = disp;
                return true;
            }
        }
        false
    }
}

// ── Grid helpers ──────────────────────────────────────────────────────────────

fn commit_cell(engine: &mut RmlEngine, row: usize, col: usize) {
    let formula = engine.get_string_property_of_node("cell_editor", "text", String::new());
    engine.model_set_cell(
        "cells_model",
        row,
        col,
        "formula",
        AbstractValue::String(formula),
    );
    engine.virtual_grid_refresh("cells_grid");
}

// ── Window / main ─────────────────────────────────────────────────────────────

fn window_conf() -> Conf {
    Conf {
        window_title: "7GUIs – 7. Cells".into(),
        window_width: 1050,
        window_height: 600,
        window_resizable: true,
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
            color: rgba(242, 243, 248, 255)

            number sel_row: 0
            number sel_col: 0
            number editing_row: 0
            number editing_col: 0
            bool   editing: false
            number last_click_time: -10
            number last_click_row: -1
            number last_click_col: -1

            on_sel_row_changed: {
                let row      = $.root.sel_row;
                let cell_top = row * CELL_H;
                let cell_bot = cell_top + CELL_H;
                let scroll_y = $.cells_grid.scroll_y;
                let view_h   = $.cells_grid.computed_height - SB_W;
                if cell_top < scroll_y {
                    $.cells_grid.scroll_y = cell_top;
                } else if cell_bot > scroll_y + view_h {
                    $.cells_grid.scroll_y = (cell_bot - view_h).max(0.0);
                }
            }
            on_sel_col_changed: {
                let col        = $.root.sel_col;
                let cell_left  = col * CELL_W;
                let cell_right = cell_left + CELL_W;
                let scroll_x   = $.cells_grid.scroll_x;
                let view_w     = $.cells_grid.computed_width - SB_W;
                if cell_left < scroll_x {
                    $.cells_grid.scroll_x = cell_left;
                } else if cell_right > scroll_x + view_w {
                    $.cells_grid.scroll_x = (cell_right - view_w).max(0.0);
                }
            }

            on_ready: {
                engine.set_focused_node("nav_sink");
            }

            // ── Fixed corner ──────────────────────────────────────────────────
            Rectangle {
                id: corner
                x: 0
                y: 0
                width:  { HDR_W }
                height: { HDR_H }
                color: rgba(218, 220, 230, 255)
                border_width: 1
                border_color: rgba(190, 192, 202, 255)
                z_index: 10
            }

            // ── Column headers (clipped, scroll with cells_grid.scroll_x) ─────
            Rectangle {
                id: col_hdr_clip
                x: { HDR_W }
                y: 0
                width:  { $.root.computed_width - HDR_W - SB_W }
                height: { HDR_H }
                clip: true
                color: rgba(0, 0, 0, 0)
                z_index: 10

                Node {
                    id: col_hdr_content
                    x: { -$.cells_grid.scroll_x }
                    y: 0
                    width:  { COLS as f32 * CELL_W }
                    height: { HDR_H }

                    Repeater {
                        id: col_hdr_rep
                        item_count: 26

                        Rectangle {
                            id: col_hdr
                            x: { $.this.index as f32 * CELL_W }
                            y: 0
                            width:  { CELL_W }
                            height: { HDR_H }
                            border_width: 1
                            border_color: rgba(190, 192, 202, 255)
                            color: {
                                if $.root.sel_col == $.this.index as f32 {
                                    Color::from_rgba(170, 195, 240, 255)
                                } else {
                                    Color::from_rgba(218, 220, 230, 255)
                                }
                            }
                            Text {
                                anchors: center
                                font_size: 13
                                text: { col_char($.this.index as usize).to_string() }
                                color: rgba(60, 62, 72, 255)
                            }
                        }
                    }
                }
            }

            // ── Row headers (clipped, scroll with cells_grid.scroll_y) ─────────
            Rectangle {
                id: row_hdr_clip
                x: 0
                y: { HDR_H }
                width:  { HDR_W }
                height: { $.root.computed_height - HDR_H - SB_W }
                clip: true
                color: rgba(0, 0, 0, 0)
                z_index: 10

                Node {
                    id: row_hdr_content
                    x: 0
                    y: { -$.cells_grid.scroll_y }
                    width:  { HDR_W }
                    height: { ROWS as f32 * CELL_H }

                    Repeater {
                        id: row_hdr_rep
                        item_count: 100

                        Rectangle {
                            id: row_hdr
                            x: 0
                            y: { $.this.index as f32 * CELL_H }
                            width:  { HDR_W }
                            height: { CELL_H }
                            border_width: 1
                            border_color: rgba(190, 192, 202, 255)
                            color: {
                                if $.root.sel_row == $.this.index as f32 {
                                    Color::from_rgba(170, 195, 240, 255)
                                } else {
                                    Color::from_rgba(218, 220, 230, 255)
                                }
                            }
                            Text {
                                anchors: center
                                font_size: 11
                                text: { $.this.index.to_string() }
                                color: rgba(60, 62, 72, 255)
                            }
                        }
                    }
                }
            }

            // ── Virtual grid (TableView component) ───────────────────────────
            TableView {
                id: cells_grid
                x: { HDR_W }
                y: { HDR_H }
                width:  { $.root.computed_width  - HDR_W }
                height: { $.root.computed_height - HDR_H }
                model: cells_model
                model.formula: string
                model.value:   string
                item_width:  { CELL_W }
                item_height: { CELL_H }

                Rectangle {
                    id: cell
                    width:  { CELL_W }
                    height: { CELL_H }
                    number row: 0
                    number col: 0
                    bool _h:   false
                    bool _sel: {
                        $.root.sel_row == $.cell.row && $.root.sel_col == $.cell.col
                    }
                    bool _editing: {
                        $.root.editing
                            && $.root.editing_row == $.cell.row
                            && $.root.editing_col == $.cell.col
                    }
                    color: {
                        if $.cell._editing || $.cell._sel {
                            Color::from_rgba(190, 215, 255, 255)
                        } else if $.cell._h {
                            Color::from_rgba(240, 245, 255, 255)
                        } else {
                            Color::from_rgba(255, 255, 255, 255)
                        }
                    }
                    border_color: {
                        if $.cell._editing || $.cell._sel {
                            Color::from_rgba(66, 133, 244, 255)
                        } else {
                            Color::from_rgba(190, 192, 202, 255)
                        }
                    }
                    border_width: {
                        if $.cell._editing || $.cell._sel { 2.0 } else { 1.0 }
                    }

                    Text {
                        id: cell_lbl
                        x: 4
                        y: 6
                        font_size: 12
                        visible: { !$.cell._editing }
                        text: { $.cells_grid.model.value.clone() }
                        color: {
                            if $.cells_grid.model.value.starts_with('#') {
                                Color::from_rgba(190, 40, 40, 255)
                            } else {
                                Color::from_rgba(28, 30, 36, 255)
                            }
                        }
                    }

                    MouseArea {
                        id: cell_ma
                        anchors: fill
                        on_mouse_enter: { $.cell._h = true;  }
                        on_mouse_leave: { $.cell._h = false; }
                        on_click: {
                            let row = $.cell.row;
                            let col = $.cell.col;

                            if $.root.editing
                                && $.root.editing_row == row
                                && $.root.editing_col == col
                            { return; }

                            if $.root.editing {
                                let er = $.root.editing_row as usize;
                                let ec = $.root.editing_col as usize;
                                commit_cell(engine, er, ec);
                                $.root.editing = false;
                            }

                            $.root.sel_row = row;
                            $.root.sel_col = col;

                            let now       = get_time() as f32;
                            let last_time = $.root.last_click_time;
                            let last_row  = $.root.last_click_row;
                            let last_col  = $.root.last_click_col;
                            let is_dbl = last_row == row
                                && last_col == col
                                && now - last_time < 0.5;

                            $.root.last_click_time = now;
                            $.root.last_click_row  = row;
                            $.root.last_click_col  = col;

                            if is_dbl {
                                let formula = $.cells_grid.model.formula.clone();
                                $.cell_editor.text = formula;
                                $.root.editing_row = row;
                                $.root.editing_col = col;
                                $.root.editing = true;
                                $.cell_editor.focus();
                            } else {
                                engine.set_focused_node("nav_sink");
                            }
                        }
                    }
                }
            }

            // ── Cell editor overlay (clipped to grid viewport) ────────────────
            Node {
                id: cells_editor_clip
                x: { HDR_W }
                y: { HDR_H }
                width:  { $.root.computed_width  - HDR_W }
                height: { $.root.computed_height - HDR_H }
                clip: true
                z_index: 2

                TextField {
                    id: cell_editor
                    visible: { $.root.editing }
                    x: { $.root.editing_col * CELL_W - $.cells_grid.scroll_x }
                    y: { $.root.editing_row * CELL_H - $.cells_grid.scroll_y }
                    width:     { CELL_W }
                    height:    { CELL_H }
                    font_size: 12
                    on_submit: {
                        let edit_row = $.root.editing_row as usize;
                        let edit_col = $.root.editing_col as usize;
                        commit_cell(engine, edit_row, edit_col);
                        $.root.editing = false;
                        engine.set_focused_node("nav_sink");
                        let new_r = (edit_row + 1).min(ROWS - 1) as f32;
                        $.root.sel_row = new_r;
                        $.root.sel_col = $.root.editing_col;
                    }
                    on_cancel: {
                        let edit_row = $.root.editing_row as usize;
                        let edit_col = $.root.editing_col as usize;
                        let orig = engine.model_get_cell("cells_model", edit_row, edit_col, "formula");
                        let orig = if let AbstractValue::String(s) = orig { s } else { String::new() };
                        $.cell_editor.text = orig;
                        $.root.editing = false;
                        engine.set_focused_node("nav_sink");
                    }
                }
            }

            // ── Keyboard sink ─────────────────────────────────────────────────
            TextInput {
                id: nav_sink
                width: 0
                height: 0
                on_key_pressed: {
                    if let Some(key) = get_key_event!(engine) {
                        let sr = $.root.sel_row as isize;
                        let sc = $.root.sel_col as isize;
                        let (mut nr, mut nc) = (sr, sc);
                        match key {
                            KeyCode::Up    => nr -= 1,
                            KeyCode::Down  => nr += 1,
                            KeyCode::Left  => nc -= 1,
                            KeyCode::Right => nc += 1,
                            KeyCode::Tab   => nc += 1,
                            _ => {}
                        }
                        let nr = nr.clamp(0, (ROWS - 1) as isize) as f32;
                        let nc = nc.clamp(0, (COLS - 1) as isize) as f32;
                        $.root.sel_row = nr;
                        $.root.sel_col = nc;
                    }
                }
            }

            FpsCounter {
                anchors: top | right
                top_margin: 2
                right_margin: { SB_W + 4.0 }
                z_index: 20
            }

            Text {
                id: cells_dbg
                anchors: bottom | right
                bottom_margin: 4
                right_margin: { SB_W + 6.0 }
                z_index: 20
                text: ""
                font_size: 11
                color: Color::from_rgba(100, 100, 120, 200)
            }

        }
    );

    engine.attach_table_model("cells_model", Box::new(SpreadsheetModel::new()));

    let font = load_ttf_font("./LiberationSerif-Regular.ttf")
        .await
        .unwrap();
    engine.add_font("liberation".to_string(), font);
    engine.set_default_font("liberation");

    let mut frame: u32 = 0;
    let mut acc_ev = 0u128;
    let mut acc_draw = 0u128;
    loop {
        let t0 = std::time::Instant::now();
        engine.process_events();
        let t1 = std::time::Instant::now();

        let model_count = engine.model_item_count("cells_model");
        let pool_count = engine.virtual_pool_size("cells_grid");
        engine.set_property_of_node(
            "cells_dbg",
            "text",
            format!("model: {}  pool: {}", model_count, pool_count).into(),
        );

        clear_background(Color::from_rgba(242, 243, 248, 255));
        rml_core::draw::draw_root(&mut engine);
        let t2 = std::time::Instant::now();

        acc_ev += t1.duration_since(t0).as_micros();
        acc_draw += t2.duration_since(t1).as_micros();
        frame += 1;
        if frame.is_multiple_of(60) {
            let (inp, ent, evt, cb, p1, p2) = engine.take_timing();
            let f = 60_000.0_f64;
            eprintln!(
                "pool={pool_count}  ev={:.1}ms [inp={:.1} ent={:.1} evt={:.1} cb={:.1}]  draw={:.1}ms [p1={:.1} p2={:.1}]",
                acc_ev as f64 / f,
                inp as f64 / f, ent as f64 / f, evt as f64 / f, cb as f64 / f,
                acc_draw as f64 / f,
                p1 as f64 / f, p2 as f64 / f,
            );
            acc_ev = 0;
            acc_draw = 0;
        }

        next_frame().await
    }
}
