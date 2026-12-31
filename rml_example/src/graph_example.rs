//! A chart of a table model: `Graph`, its kinds, its legend and its navigation.

use macroquad::prelude::*;
use rml_core::prelude::*;
use rml_macros::rml;

/// Hours a month for three teams, over two years: a row per month, its name in column 0,
/// then a column per team.
struct Hours {
    months: Vec<String>,
    teams: [&'static str; 3],
}

impl Hours {
    fn new() -> Self {
        let names = ["jan", "fév", "mar", "avr", "mai", "juin", "juil", "août", "sep", "oct", "nov", "déc"];
        let months = (0..24).map(|m| format!("{} {}", names[m % 12], 25 + m / 12)).collect();
        Hours { months, teams: ["Dev", "Support", "Réunions"] }
    }
}

impl RmlTableModel for Hours {
    fn row_count(&self) -> usize {
        self.months.len()
    }

    fn col_count(&self) -> usize {
        1 + self.teams.len()
    }

    fn data(&self, row: usize, col: usize, role: &str) -> AbstractValue {
        if role != "value" {
            return AbstractValue::Null;
        }
        let m = row as f32;
        match col {
            0 => AbstractValue::String(self.months[row].clone()),
            1 => AbstractValue::Number((60.0 + 25.0 * (m * 0.5).sin() + m).round()),
            2 => AbstractValue::Number((30.0 + 12.0 * (m * 0.9 + 1.0).cos()).round()),
            // Missing in August.
            3 if row % 12 == 7 => AbstractValue::Null,
            3 => AbstractValue::Number((15.0 + 6.0 * (m * 1.7).sin()).round()),
            _ => AbstractValue::Null,
        }
    }

    fn header_data(&self, section: usize, horizontal: bool, _role: &str) -> AbstractValue {
        match (horizontal, section) {
            (true, 1..=3) => AbstractValue::String(self.teams[section - 1].to_string()),
            _ => AbstractValue::Null,
        }
    }
}

fn window_conf() -> Conf {
    Conf {
        window_title: "RML Graph".to_owned(),
        window_width: 820,
        window_height: 520,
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
        import "../rml_components"

        Node {
            id: root
            anchors: fill
            color: $.palette.background

            Palette { id: palette }

            Column {
                anchors: fill
                margins: 20
                spacing: 12

                Row {
                    spacing: 8
                    Button { id: bar_btn  width: 110  height: 32  text: "Barres"  on_click: $.chart.kind = "bar".to_string() }
                    Button { id: stacked_btn  width: 110  height: 32  text: "Empilées"  on_click: $.chart.kind = "stacked".to_string() }
                    Button { id: line_btn  width: 110  height: 32  text: "Courbes"  on_click: $.chart.kind = "line".to_string() }
                    Button { id: area_btn  width: 110  height: 32  text: "Aires"  on_click: $.chart.kind = "area".to_string() }
                    Button { id: all_btn  width: 110  height: 32  text: "Tout"  on_click: $.chart.visible_count = 0.0 }
                }

                Card {
                    anchors: left | right
                    stretch: 1

                    Graph {
                        id: chart
                        anchors: fill
                        margins: 16
                        model: "hours"
                        unit: "h"
                        visible_count: 12
                        show_end: true
                    }
                }

                Text {
                    font_size: $.palette.font_size_sm
                    color: $.palette.text_muted
                    text: if $.chart.selected >= 0.0 {
                        format!("Sélection : {}", engine.chart_label("hours", $.chart.selected))
                    } else {
                        "Glisser : zoomer sur une partie · clic droit : revenir · molette, Maj + glisser : défiler · clic : choisir un mois".to_string()
                    }
                }
            }
        }
    );

    engine.attach_table_model("hours", Box::new(Hours::new()));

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
