//! The time spent on tasks, by report. A report is a name, a description, a file of the times
//! and a file of the tasks. Four screens, in `screens/`:
//! - `Reports`: the reports (rapports.csv), to open, create and edit;
//! - `Tracker`: the tasks of a report and the clock, which adds sessions to the times;
//! - `Times`: the files of the times of a report, in a sheet;
//! - `Settings`: the language, the version.
//!
//! The files are in the current directory, unless their path says otherwise.

mod dates;
mod settings;
mod tab_file;
mod times;

use dates::*;
use macroquad::prelude::*;
use rml_core::prelude::*;
use rml_macros::rml;
use settings::*;
use tab_file::*;
use times::*;

fn window_conf() -> Conf {
    // Without the frame of the system: the application draws it (`BorderlessWindow`).
    rml_core::window::conf(Conf {
        window_title: "Suivi du temps".to_owned(),
        window_width: 640,
        window_height: 540,
        ..Default::default()
    })
}

#[macroquad::main(window_conf)]
async fn main() {
    let mut engine = rml!(
        import "../../rml_components"
        import "screens"

        Node {
            id: root
            anchors: fill
            color: $.palette.background

            // The screen shown: "reports", "tracker", "times" or "settings"; and the one "times" goes
            // back to. Each is created when shown and removed after: what outlives it is here.
            string screen: "reports"
            string back: "reports"

            // The report open (a row of the model `reports`), and the file its sessions are
            // added to.
            number report: -1
            string times_file: ""

            on_ready: $.palette.preset_dracula()

            fn open(screen: &str, report: f32) {
                $.root.report = report;
                // The date of the opening names the file until the report is closed.
                $.root.times_file = dated_now(&$.reports.get(report, "times"));
                $.session.selected = -1.0;
                $.root.back = "reports";
                $.root.screen = screen;
            }

            Palette { id: palette }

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

                Loader {
                    id: times_loader
                    anchors: fill
                    active: $.root.screen == "times"
                    on_loaded: $.times_page.open($.root.report, $.root.times_file)

                    Times { id: times_page  on_close: $.root.screen = $.root.back }
                }

                Loader {
                    id: settings_loader
                    anchors: fill
                    active: $.root.screen == "settings"

                    Settings { id: settings_page  on_close: $.root.screen = "reports" }
                }
            }
        }
    );

    engine.attach_table_model(
        "reports",
        Box::new(TabFile::load("rapports.csv", REPORT_ROLES)),
    );

    let names = LANGUAGES.map(|(_, name)| name.to_string()).to_vec();
    engine.attach_table_model("languages", Box::new(Labels(names)));

    // The texts of the code are in French.
    for (language, texts) in [
        ("en", include_str!("../../../rml_components/lang/en.toml")),
        ("en", include_str!("../lang/en.toml")),
        ("fr", include_str!("../lang/fr.toml")),
    ] {
        engine.add_language(language, texts).unwrap();
    }
    engine.set_language(language());

    let font = load_ttf_font_from_bytes(include_bytes!("../../NotoSans-Regular.ttf")).unwrap();
    engine.add_font("noto_sans".to_string(), font);
    engine.set_default_font("noto_sans");

    loop {
        engine.process_events();
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
