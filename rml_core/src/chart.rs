//! What a chart reads from a table model, and the scale it draws it on. Used by the `Graph`
//! component.
//!
//! The model: a row per point of the X axis, its label in column 0 (role `display`, else
//! `value`), then a column per series, its number in role `value` (a number, or a text that
//! is one; anything else is a missing value) and the text of the number in role `display`
//! (optional). The name of a series is the horizontal header of its column (role `display`,
//! else `value`).
//!
//! The functions that read the model make a binding follow it, as
//! [`RmlEngine::model_text_width`]: rows added, removed or notified, another model attached.
//!
//! The series hidden are given as a text of their numbers (from 0), separated by commas:
//! "0,2".

use crate::{AbstractValue, RmlEngine};
use macroquad::color::Color;

/// Whether series `series` is among the `hidden`, "0,2".
pub fn is_hidden(hidden: &str, series: usize) -> bool {
    hidden.split(',').any(|s| s.trim().parse::<usize>() == Ok(series))
}

/// `hidden` with series `series` shown if it was hidden, hidden if it was shown.
pub fn toggle_hidden(hidden: &str, series: usize) -> String {
    let mut list: Vec<usize> = hidden.split(',').filter_map(|s| s.trim().parse().ok()).collect();
    if let Some(at) = list.iter().position(|&s| s == series) {
        list.remove(at);
    } else {
        list.push(series);
        list.sort_unstable();
    }
    list.iter().map(|s| s.to_string()).collect::<Vec<_>>().join(",")
}

/// The number of a value: a number, or a text that is one.
fn number(value: AbstractValue) -> Option<f32> {
    match value {
        AbstractValue::Number(n) if n.is_finite() => Some(n),
        AbstractValue::String(s) => s.trim().parse::<f32>().ok().filter(|n| n.is_finite()),
        _ => None,
    }
}

/// A text of a value: `None` for nothing (`Null`, "").
fn text(value: AbstractValue) -> Option<String> {
    match value {
        AbstractValue::Null => None,
        AbstractValue::String(s) if s.is_empty() => None,
        value => Some(value.to_string()),
    }
}

/// The step between the graduations of an axis from 0 to `max`, about `ticks` of them: 1, 2
/// or 5 times a power of 10.
pub fn nice_step(max: f32, ticks: f32) -> f32 {
    let ticks = ticks.max(1.0);
    if max.is_nan() || max <= 0.0 {
        return 1.0;
    }
    let raw = max / ticks;
    let power = 10f32.powf(raw.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0].into_iter().map(|m| m * power).find(|&s| s >= raw);
    step.unwrap_or(10.0 * power)
}

/// The top of an axis from 0 to `max`: the first graduation at or above it.
pub fn nice_top(max: f32, ticks: f32) -> f32 {
    let step = nice_step(max, ticks);
    ((max / step).ceil().max(1.0)) * step
}

/// The text of a graduation of `value` on an axis of `step`, with `unit` after it: as many
/// decimals as the step needs.
pub fn tick_text(value: f32, step: f32, unit: &str) -> String {
    tick_text_with(value, step, unit, -1.0)
}

/// [`tick_text`] with `decimals` decimals, when it is 0 or more.
pub fn tick_text_with(value: f32, step: f32, unit: &str, decimals: f32) -> String {
    let decimals = if decimals >= 0.0 {
        decimals.min(6.0) as usize
    } else if step >= 1.0 || step <= 0.0 {
        0
    } else {
        (-step.log10()).ceil().min(4.0) as usize
    };
    let value = if value.abs() < step * 1e-3 { 0.0 } else { value };
    let number = format!("{value:.decimals$}");
    if unit.is_empty() { number } else { format!("{number} {unit}") }
}

/// The colors of the series, one after the other (then again): hues apart, and readable on a
/// light background as on a dark one.
const SERIES_COLORS: [(u8, u8, u8); 8] = [
    (66, 133, 244),
    (240, 135, 40),
    (52, 168, 120),
    (220, 70, 90),
    (150, 110, 230),
    (40, 175, 200),
    (200, 160, 30),
    (225, 100, 180),
];

/// The color of series `series`.
pub fn series_color(series: usize) -> Color {
    let (r, g, b) = SERIES_COLORS[series % SERIES_COLORS.len()];
    Color::from_rgba(r, g, b, 255)
}

/// The color of series `series`: the one at its place in `colors` ("#78aae1,#be6ef5…",
/// any color RML reads), else [`series_color`].
pub fn series_color_in(colors: &str, series: usize) -> Color {
    colors
        .split(',')
        .nth(series)
        .and_then(rml_types::color::parse_color)
        .map_or_else(|| series_color(series), |[r, g, b, a]| Color::new(r, g, b, a))
}

impl RmlEngine {
    /// The number of series of a chart's model `model`: its columns after the first.
    pub fn chart_series_count(&self, model: &str) -> usize {
        self.binds.track_name(model);
        self.model_col_count(model).saturating_sub(1)
    }

    /// The number of points of the X axis: the rows of `model`.
    pub fn chart_row_count(&self, model: &str) -> usize {
        self.binds.track_name(model);
        self.model_row_count(model)
    }

    /// The name of series `series` (see the module), else "".
    pub fn chart_series_name(&self, model: &str, series: usize) -> String {
        self.binds.track_name(model);
        let header = |role| text(self.model_header(model, series + 1, true, role));
        header("display").or_else(|| header("value")).unwrap_or_default()
    }

    /// The label of point `row` of the X axis, "" outside the model.
    pub fn chart_label(&self, model: &str, row: f32) -> String {
        self.binds.track_name(model);
        let Some(row) = self.chart_row(model, row) else { return String::new() };
        let cell = |role| text(self.model_get_cell(model, row, 0, role));
        cell("display").or_else(|| cell("value")).unwrap_or_default()
    }

    /// The row `row`, if it is one of `model`.
    fn chart_row(&self, model: &str, row: f32) -> Option<usize> {
        (row >= 0.0 && (row as usize) < self.model_row_count(model)).then_some(row as usize)
    }

    /// The value of series `series` at point `row`, `None` where it is missing.
    pub fn chart_value(&self, model: &str, row: f32, series: usize) -> Option<f32> {
        self.binds.track_name(model);
        let row = self.chart_row(model, row)?;
        number(self.model_get_cell(model, row, series + 1, "value"))
    }

    /// The text of the value of series `series` at point `row`: its role `display`, else its
    /// number with `unit` after it; "" where it is missing.
    pub fn chart_value_text(&self, model: &str, row: f32, series: usize, unit: &str) -> String {
        self.binds.track_name(model);
        let Some(at) = self.chart_row(model, row) else { return String::new() };
        if let Some(display) = text(self.model_get_cell(model, at, series + 1, "display")) {
            return display;
        }
        match self.chart_value(model, row, series) {
            Some(value) => tick_text(value, if value.fract() == 0.0 { 1.0 } else { 0.01 }, unit),
            None => String::new(),
        }
    }

    /// Where a bar or a point of series `series` at `row` starts, when the series are stacked:
    /// the sum of the values of the series shown before it there (the missing ones count 0).
    pub fn chart_stack_base(&self, model: &str, row: f32, series: usize, hidden: &str) -> f32 {
        (0..series)
            .filter(|&s| !is_hidden(hidden, s))
            .filter_map(|s| self.chart_value(model, row, s))
            .sum()
    }

    /// The highest value of the series shown over the rows `first` to `first + count` (or of
    /// their sums, `stacked`); 0 for none.
    pub fn chart_max(&self, model: &str, first: f32, count: f32, stacked: bool, hidden: &str) -> f32 {
        let series = self.chart_series_count(model);
        let rows = self.chart_row_count(model) as f32;
        let (start, end) = (first.max(0.0).floor(), (first + count).min(rows).ceil());
        let mut max = 0.0f32;
        let mut row = start;
        while row < end {
            let values = (0..series).filter(|&s| !is_hidden(hidden, s)).filter_map(|s| self.chart_value(model, row, s));
            let top = if stacked { values.sum() } else { values.fold(0.0, f32::max) };
            max = max.max(top);
            row += 1.0;
        }
        max
    }

    /// The points of the line of series `series` in a plot `height` high where each row has a
    /// slot `slot` wide, the first shown being `first`, and `top` the value at the top: "x,y …"
    /// for a Polyline. A point at the middle of its slot, a value missing a gap (`-`). The row
    /// before the first shown and the one after the last are given too, for the line to go on
    /// to the edges (clipped).
    #[allow(clippy::too_many_arguments)]
    pub fn chart_points(
        &self,
        model: &str,
        series: usize,
        first: f32,
        count: f32,
        slot: f32,
        height: f32,
        top: f32,
        stacked: bool,
        hidden: &str,
        steps: bool,
    ) -> String {
        if top <= 0.0 || is_hidden(hidden, series) {
            return String::new();
        }
        let rows = self.chart_row_count(model) as f32;
        let (start, end) = ((first.floor() - 1.0).max(0.0), (first + count + 1.0).min(rows).ceil());
        let value_at = |row: f32| {
            self.chart_value(model, row, series)
                .map(|v| if stacked { v + self.chart_stack_base(model, row, series, hidden) } else { v })
        };
        // More points than pixels: the least and the greatest value of each pixel.
        if slot > 0.0 && slot < 1.0 {
            let per_pixel = (1.0 / slot).ceil() as usize;
            let mut points = Vec::new();
            let mut row = start as usize;
            while (row as f32) < end {
                let last = (row + per_pixel).min(end as usize);
                let values = (row..last).filter_map(|r| value_at(r as f32));
                match values.fold(None, |m: Option<(f32, f32)>, v| Some(m.map_or((v, v), |(l, h)| (l.min(v), h.max(v))))) {
                    Some((low, high)) => {
                        let x = ((row + last) as f32 / 2.0 - first) * slot;
                        points.push(format!("{x:.2},{:.2}", height - high / top * height));
                        if low != high {
                            points.push(format!("{x:.2},{:.2}", height - low / top * height));
                        }
                    }
                    None => points.push("-".to_string()),
                }
                row = last;
            }
            return points.join(" ");
        }
        let mut points = Vec::new();
        let mut row = start;
        while row < end {
            let value = self.chart_value(model, row, series).map(|v| {
                if stacked { v + self.chart_stack_base(model, row, series, hidden) } else { v }
            });
            let y = |v: f32| height - v / top * height;
            points.push(match value {
                // Along the whole point, then up or down to the next one.
                Some(v) if steps => {
                    format!("{:.2},{:.2} {:.2},{:.2}", (row - first) * slot, y(v), (row - first + 1.0) * slot, y(v))
                }
                Some(v) => format!("{:.2},{:.2}", (row - first + 0.5) * slot, y(v)),
                None => "-".to_string(),
            });
            row += 1.0;
        }
        points.join(" ")
    }

    /// All the points of series `series` in a box of `width` × `height`, the values from 0 to
    /// `top`: the rows of each pixel give their least and their greatest value, for an
    /// overview of many rows (the navigator of a chart). "x,y x,y …" (see [`Self::chart_points`]).
    pub fn chart_overview_points(&self, model: &str, series: usize, width: f32, height: f32, top: f32, hidden: &str) -> String {
        let rows = self.chart_row_count(model);
        if rows == 0 || top <= 0.0 || width < 1.0 || is_hidden(hidden, series) {
            return String::new();
        }
        let y = |v: f32| height - v.clamp(0.0, top) / top * height;
        let columns = (width.floor() as usize).min(rows).max(1);
        let mut points = Vec::with_capacity(columns * 2);
        for column in 0..columns {
            let (first, last) = (column * rows / columns, ((column + 1) * rows / columns).max(column * rows / columns + 1));
            let values = (first..last).filter_map(|row| self.chart_value(model, row as f32, series));
            let Some((low, high)) = values.fold(None, |m: Option<(f32, f32)>, v| Some(m.map_or((v, v), |(l, h)| (l.min(v), h.max(v))))) else {
                points.push("-".to_string());
                continue;
            };
            let x = (column as f32 + 0.5) * width / columns as f32;
            points.push(format!("{x:.1},{:.1}", y(high)));
            if low != high {
                points.push(format!("{x:.1},{:.1}", y(low)));
            }
        }
        points.join(" ")
    }

    /// The width of the widest label of the X axis in `font` at `font_size`, a label on
    /// several lines measured by its widest line. Of many rows, 256 spread over them are
    /// measured (the labels of a chart have about the same length).
    pub fn chart_label_width(&self, model: &str, font: &str, font_size: f32) -> f32 {
        let rows = self.chart_row_count(model);
        let step = rows.div_ceil(256).max(1);
        (0..rows)
            .step_by(step)
            .flat_map(|row| self.chart_label(model, row as f32).split('\n').map(|l| self.text_width(l, font, font_size)).collect::<Vec<_>>())
            .fold(0.0, f32::max)
    }

    /// The text of the tooltip of point `row`: its label, then a line per series shown with a
    /// value there other than 0, "name : value".
    pub fn chart_tooltip(&self, model: &str, row: f32, hidden: &str, unit: &str) -> String {
        let mut lines = vec![self.chart_label(model, row)];
        for series in 0..self.chart_series_count(model) {
            if is_hidden(hidden, series) || self.chart_value(model, row, series) == Some(0.0) {
                continue;
            }
            let value = self.chart_value_text(model, row, series, unit);
            if !value.is_empty() {
                lines.push(format!("{} : {value}", self.chart_series_name(model, series)));
            }
        }
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RmlTableModel;

    /// Months and two series, a value missing.
    struct Months;

    impl RmlTableModel for Months {
        fn row_count(&self) -> usize {
            3
        }
        fn col_count(&self) -> usize {
            3
        }
        fn data(&self, row: usize, col: usize, role: &str) -> AbstractValue {
            let rows = [("jan", "10", "4"), ("fév", "x", "6"), ("mar", "30", "2.5")];
            let (label, a, b) = rows[row];
            match (col, role) {
                (0, "value") => AbstractValue::String(label.into()),
                (1, "value") => AbstractValue::String(a.into()),
                (2, "value") => AbstractValue::Number(b.parse().unwrap()),
                (2, "display") => AbstractValue::String(format!("{b} h")),
                _ => AbstractValue::Null,
            }
        }
        fn header_data(&self, section: usize, horizontal: bool, role: &str) -> AbstractValue {
            match (section, horizontal, role) {
                (1, true, "display") => AbstractValue::String("Dev".into()),
                (2, true, "value") => AbstractValue::String("Réunions".into()),
                _ => AbstractValue::Null,
            }
        }
    }

    fn engine() -> RmlEngine {
        let mut engine = RmlEngine::new();
        engine.attach_table_model("m", Box::new(Months));
        engine
    }

    #[test]
    fn the_colors_given_go_first() {
        assert_eq!(series_color_in("#ff0000, blue", 1), Color::new(0.0, 0.0, 1.0, 1.0));
        assert_eq!(series_color_in("#ff0000", 2), series_color(2));
        assert_eq!(series_color_in("", 0), series_color(0));
    }

    #[test]
    fn the_decimals_of_a_graduation_can_be_fixed() {
        assert_eq!(tick_text_with(104.0, 26.0, "", 1.0), "104.0");
        assert_eq!(tick_text_with(0.5, 0.25, "km/h", -1.0), "0.5 km/h");
    }

    #[test]
    fn the_series_and_the_values_are_read_from_the_model() {
        let engine = engine();
        assert_eq!(engine.chart_series_count("m"), 2);
        assert_eq!(engine.chart_series_count("none"), 0);
        assert_eq!(engine.chart_series_name("m", 0), "Dev");
        assert_eq!(engine.chart_series_name("m", 1), "Réunions");
        assert_eq!(engine.chart_label("m", 1.0), "fév");
        assert_eq!(engine.chart_label("m", 3.0), "");
        assert_eq!(engine.chart_value("m", 0.0, 0), Some(10.0));
        assert_eq!(engine.chart_value("m", 1.0, 0), None);
        assert_eq!(engine.chart_value("m", -1.0, 0), None);
        assert_eq!(engine.chart_value_text("m", 2.0, 0, "h"), "30 h");
        assert_eq!(engine.chart_value_text("m", 2.0, 1, "x"), "2.5 h");
        assert_eq!(engine.chart_tooltip("m", 1.0, "", "h"), "fév\nRéunions : 6 h");
        assert_eq!(engine.chart_tooltip("m", 0.0, "1", "h"), "jan\nDev : 10 h");
    }

    #[test]
    fn the_highest_value_of_the_rows_shown() {
        let engine = engine();
        assert_eq!(engine.chart_max("m", 0.0, 3.0, false, ""), 30.0);
        assert_eq!(engine.chart_max("m", 0.0, 2.0, false, ""), 10.0);
        assert_eq!(engine.chart_max("m", 0.0, 3.0, true, ""), 32.5);
        assert_eq!(engine.chart_max("m", 0.0, 3.0, true, "0"), 6.0);
        assert_eq!(engine.chart_stack_base("m", 2.0, 1, ""), 30.0);
        assert_eq!(engine.chart_stack_base("m", 1.0, 1, ""), 0.0);
    }

    #[test]
    fn the_points_of_a_line() {
        let engine = engine();
        // Slots 10 wide, 100 high, 40 at the top.
        assert_eq!(engine.chart_points("m", 0, 0.0, 3.0, 10.0, 100.0, 40.0, false, "", false), "5.00,75.00 - 25.00,25.00");
        // From the second row: the first one is given too, at the left of the plot.
        assert_eq!(engine.chart_points("m", 1, 1.0, 1.0, 10.0, 100.0, 40.0, false, "", false), "-5.00,90.00 5.00,85.00 15.00,93.75");
        assert_eq!(engine.chart_points("m", 1, 0.0, 1.0, 10.0, 100.0, 40.0, true, "", false), "5.00,65.00 15.00,85.00");
        assert_eq!(engine.chart_points("m", 1, 0.0, 3.0, 10.0, 100.0, 40.0, false, "1", false), "");
        // In steps: each value along its point.
        assert_eq!(engine.chart_points("m", 0, 0.0, 1.0, 10.0, 100.0, 40.0, false, "", true), "0.00,75.00 10.00,75.00 -");
        // More rows than pixels: their least and greatest values.
        assert_eq!(engine.chart_points("m", 1, 0.0, 3.0, 0.5, 100.0, 40.0, false, "", false), "0.50,85.00 0.50,90.00 1.25,93.75");
        // The overview: a column a row here, the missing value cutting the line.
        assert_eq!(engine.chart_overview_points("m", 0, 3.0, 100.0, 40.0, ""), "0.5,75.0 - 2.5,25.0");
        assert_eq!(engine.chart_overview_points("m", 0, 1.0, 100.0, 40.0, ""), "0.5,25.0 0.5,75.0");
    }

    #[test]
    fn a_scale_of_round_numbers() {
        assert_eq!(nice_step(437.0, 5.0), 100.0);
        assert_eq!(nice_top(437.0, 5.0), 500.0);
        assert_eq!(nice_step(9.0, 4.0), 2.5);
        assert_eq!(nice_top(9.0, 4.0), 10.0);
        assert_eq!(nice_step(0.7, 5.0), 0.2);
        assert_eq!(nice_top(0.0, 5.0), 1.0);
        assert_eq!(tick_text(0.4, 0.2, "h"), "0.4 h");
        assert_eq!(tick_text(250.0, 50.0, ""), "250");
        assert_eq!(tick_text(1e-9, 0.2, ""), "0.0");
    }

    #[test]
    fn hidden_series() {
        assert!(is_hidden("0,2", 2));
        assert!(!is_hidden("0,12", 1));
        assert!(!is_hidden("", 0));
        assert_eq!(toggle_hidden("", 1), "1");
        assert_eq!(toggle_hidden("3,1", 2), "1,2,3");
        assert_eq!(toggle_hidden("1,2", 1), "2");
    }
}
