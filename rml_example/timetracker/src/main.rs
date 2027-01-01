//! The time spent on tasks, by report. A report is a name, a description, a file of the times
//! and a file of the tasks. Six screens, in `screens/`:
//! - `Reports`: the reports (reports/reports.toml), to open, create and edit;
//! - `Tracker`: the tasks of a report and the clock, which adds sessions to the times;
//! - `Times`: the files of the times of a report, in a sheet;
//! - `TimesChart`: those times as a chart, opened from `Times`;
//! - `Summary`: the time spent by project (category, activity, task), for the invoices,
//!   opened from `Times`;
//! - `SettingsPage`: the language, the theme, the version (parametres.toml).
//!
//! The files are in the current directory: `parametres.toml` and `reports/` (see
//! `tab_file.rs`).

mod dates;
mod series;
mod settings;
mod summary;
mod tab_file;
mod tasks;
mod times;

use dates::*;
use series::*;
use macroquad::prelude::*;
use rml_core::prelude::*;
use rml_core::GridColumns;
use rml_macros::rml;
use settings::*;
use summary::*;
use tab_file::*;
use tasks::*;
use times::*;

fn window_conf() -> Conf {
    let scale = window_scale();
    // Without the frame of the system: the application draws it (`BorderlessWindow`).
    rml_core::window::conf(Conf {
        window_title: "Suivi du temps".to_owned(),
        window_width: (760.0 * scale) as i32,
        window_height: (540.0 * scale) as i32,
        ..Default::default()
    })
}

#[macroquad::main(window_conf)]
async fn main() {
    let mut engine = rml!(
        // doc:begin tt-imports
        import "../../rml_components"
        import "screens"
        // doc:end tt-imports

        Node {
            id: root
            anchors: fill
            color: $.palette.background

            // The screen shown: "reports", "tracker", "times", "chart", "summary" or "settings"; and the one
            // "times" goes back to. Each is created when shown and removed after: what outlives
            // it is here.
            string screen: "reports"
            string back: "reports"

            // The report open (a row of the model `reports`), and the file its sessions are
            // added to.
            number report: -1
            string times_file: ""

            fn open(screen: &str, report: f32) {
                $.root.report = report;
                // The date of the opening names the file until the report is closed.
                $.root.times_file = dated_now(&report_file("times", &$.reports.get(report, "times")));
                $.session.selected = -1.0;
                $.root.back = "reports";
                $.root.screen = screen;
            }

            Palette { id: palette }

            // The settings, kept in parametres.toml: the language, the theme, the icon theme
            // (a folder of /usr/share/icons), the font (a family) and its size (in points);
            // "": those of the system.
            Settings {
                id: settings
                file: "parametres.toml"
                string language: ""
                string theme: "system"
                string icons: ""
                string font_family: ""
                string text_size: ""
                // The hours of a day of work, for the days of the summary.
                number hours_per_day: 7

                on_ready: {
                    $.settings.apply_theme();
                    engine.set_icon_theme(&$.settings.icons);
                }
                on_text_size_changed: $.settings.apply_size()

                // The texts are made for the font_size_md of the palette (that of the desktop
                // with the theme of the system): scaled to the size chosen, else to that of
                // the desktop.
                fn apply_size() {
                    let chosen = $.settings.text_size.parse::<f32>().ok().map(|pt| pt * 96.0 / 72.0);
                    let px = chosen.or_else(desktop_font_size).unwrap_or($.palette.font_size_md);
                    engine.set_text_scale(px / $.palette.font_size_md);
                }
                on_language_changed: engine.set_language(language(&$.settings.language))
                on_theme_changed: $.settings.apply_theme()
                on_icons_changed: engine.set_icon_theme(&$.settings.icons)
                on_font_family_changed: $.settings.apply_font()

                // The font chosen, else that of the desktop, else the sans-serif of the
                // system, else Noto Sans, built in.
                fn apply_font() {
                    let family = $.settings.font_family;
                    let loaded = (!family.is_empty() && engine.load_system_font("ui", &family))
                        || (family.is_empty() && engine.load_system_ui_font("ui"))
                        || engine.load_system_font("ui", "sans-serif");
                    if !loaded {
                        let font = load_ttf_font_from_bytes(include_bytes!("../../NotoSans-Regular.ttf")).unwrap();
                        engine.add_font("ui".to_string(), font);
                    }
                    engine.set_default_font("ui");
                }

                // Then the size of the texts, made for the font_size_md of the theme, and the
                // font: that of the desktop which the theme of the system sets.
                fn apply_theme() {
                    // A theme of Palette (ThemeSystemSelector), else that of the system.
                    if !$.palette.preset($.settings.theme.clone()) {
                        $.palette.preset_system();
                    }
                    $.settings.apply_size();
                    $.settings.apply_font();
                }
            }

            // The task chosen (a row of the model `tasks`, -1: none), and the session: its
            // task (the fields separated by tabs) and its start.
            Node {
                id: session
                number selected: -1
                bool running: false
                string task: ""
                string start: ""
            }

            // The frame of the window, drawn here (rml_core with the feature `borderless`).
            BorderlessWindow {
                title: tr("Suivi du temps")
                icon: "timetracker" // added below

                Loader {
                    id: reports_loader
                    anchors: fill
                    active: $.root.screen == "reports"

                    Reports {
                        id: reports_page
                        on_open: open("tracker", $.reports_page.row)
                        on_open_times: open("times", $.reports_page.row)
                        on_open_settings: $.root.screen = "settings"
                    }
                }

                Loader {
                    id: tracker_loader
                    anchors: fill
                    active: $.root.screen == "tracker"
                    on_loaded: $.tracker_page.open($.root.report, $.root.times_file)

                    Tracker {
                        id: tracker_page
                        on_close: $.root.screen = "reports"
                        on_open_times: {
                            $.root.back = "tracker";
                            $.root.screen = "times";
                        }
                    }
                }

                // doc:begin tt-loader
                Loader {
                    id: times_loader
                    anchors: fill
                    active: $.root.screen == "times"
                    on_loaded: $.times_page.open($.root.report, $.root.times_file)

                    Times {
                        id: times_page
                        on_close: $.root.screen = $.root.back
                        on_open_chart: $.root.screen = "chart"
                        on_open_summary: $.root.screen = "summary"
                    }
                }
                // doc:end tt-loader

                Loader {
                    id: chart_loader
                    anchors: fill
                    active: $.root.screen == "chart"
                    on_loaded: $.chart_page.open($.root.report, $.root.times_file)

                    TimesChart { id: chart_page  on_close: $.root.screen = "times" }
                }

                Loader {
                    id: summary_loader
                    anchors: fill
                    active: $.root.screen == "summary"
                    on_loaded: $.summary_page.open($.root.report, $.root.times_file)

                    Summary { id: summary_page  on_close: $.root.screen = "times" }
                }

                Loader {
                    id: settings_loader
                    anchors: fill
                    active: $.root.screen == "settings"

                    SettingsPage { id: settings_page  on_close: $.root.screen = "reports" }
                }
            }
        }
    );

    engine.attach_table_model(
        "reports",
        Box::new(TabFile::load(REPORTS_FILE, &REPORT)),
    );

    let names = LANGUAGES.map(|(_, name)| name.to_string()).to_vec();
    engine.attach_table_model("languages", Box::new(Labels(names)));

    // The texts of the code are in French.
    // doc:begin tt-languages
    for (language, texts) in [
        ("en", include_str!("../../../rml_components/lang/en.toml")),
        ("en", include_str!("../lang/en.toml")),
        ("fr", include_str!("../lang/fr.toml")),
    ] {
        engine.add_language(language, texts).unwrap();
    }
    let saved = engine.get_string_property_of_node("settings", "language", String::new());
    engine.set_language(language(&saved));
    // doc:end tt-languages

    // Its own icon, in the title bar and the task bar.
    engine.add_icon("timetracker", include_bytes!("../icon.svg"));

    loop {
        engine.process_events();
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
