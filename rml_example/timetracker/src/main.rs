//! The time spent on tasks, by report. A report is a name, a description, a file of the times
//! and a file of the tasks. Three screens, in `screens/`:
//! - `Reports`: the reports (rapports.csv), to open, create and edit;
//! - `Tracker`: the tasks of a report and the clock, which adds sessions to the times;
//! - `Times`: the files of the times of a report, in a sheet.
//!
//! The files are in the current directory, unless their path says otherwise.

mod dates;
mod tab_file;
mod times;

use dates::*;
use macroquad::prelude::*;
use rml_core::prelude::*;
use rml_macros::rml;
use tab_file::*;
use times::*;

fn window_conf() -> Conf {
    Conf {
        window_title: "Suivi du temps".to_owned(),
        window_width: 640,
        window_height: 540,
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
        import "../../rml_components"
        import "screens"

        Node {
            id: root
            anchors: fill
            color: $.palette.background

            // The screen shown: "reports", "tracker" or "times"; and the one "times" goes
            // back to.
            string screen: "reports"
            string back: "reports"

            on_ready: $.palette.preset_alucard()

            fn open_times(row: f32, file: String) {
                $.times_page.open(row, file);
                $.root.back = $.root.screen;
                $.root.screen = "times";
            }

            Palette { id: palette }

            Reports {
                id: reports_page
                visible: $.root.screen == "reports"
                on_open: {
                    $.tracker_page.open($.reports_page.row);
                    $.root.screen = "tracker";
                }
                on_open_times: open_times($.reports_page.row, dated_now(&$.reports.get($.reports_page.row, "times")))
            }

            Tracker {
                id: tracker_page
                visible: $.root.screen == "tracker"
                on_close: $.root.screen = "reports"
                on_open_times: open_times($.tracker_page.report, $.tracker_page.times_file)
            }

            Times {
                id: times_page
                visible: $.root.screen == "times"
                on_close: $.root.screen = $.root.back
            }
        }
    );

    engine.attach_table_model("reports", Box::new(TabFile::load("rapports.csv", REPORT_ROLES)));

    let font = load_ttf_font_from_bytes(include_bytes!("../../NotoSans-Regular.ttf")).unwrap();
    engine.add_font("noto_sans".to_string(), font);
    engine.set_default_font("noto_sans");

    loop {
        engine.process_events();
        rml_core::draw::draw_root(&mut engine);
        next_frame().await
    }
}
