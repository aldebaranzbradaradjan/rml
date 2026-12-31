//! The files of the times: a line per session.

use crate::dates::*;
use crate::tab_file::*;
use rml_core::prelude::*;
use std::io::Write;

/// The columns of a file of the times: activity, start, end, minutes, category, description,
/// tags.
const COLUMNS: usize = 7;

/// The columns of the start, of the end and of the minutes between them.
const START: usize = 1;
const END: usize = 2;
pub const MINUTES: usize = 3;

/// Add a session (its fields in the order of the columns) at the end of the file.
pub fn add_session(path: &str, fields: [String; COLUMNS]) -> std::io::Result<()> {
    println!("{}", fields.join(" "));
    // A folder of the path (`{yyyy}/temps_{mm}.csv`) is made with the first line.
    make_folder(path);
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all((fields.join("\t") + "\n").as_bytes())
}

/// Make the start, the end and the minutes of a line agree once its `changed` column was
/// written: the minutes follow the start and the end; the end follows the minutes (the start
/// does, in a line without a start). A field missing is found from the two others. A text
/// that is no time or no number changes nothing else.
fn link_times(fields: &mut Vec<String>, changed: usize) {
    if ![START, END, MINUTES].contains(&changed) {
        return;
    }
    if fields.len() <= MINUTES {
        fields.resize(MINUTES + 1, String::new());
    }
    let (start, end) = (parse_time(&fields[START]), parse_time(&fields[END]));
    let length = (fields[MINUTES].trim().parse::<f64>().ok())
        .filter(|minutes| *minutes >= 0.0)
        .and_then(|minutes| chrono::Duration::try_seconds((minutes * 60.0).round() as i64));
    match (start, end, length) {
        (Some(_), Some(_), _) if changed != MINUTES => {
            fields[MINUTES] = minutes_between(&fields[START], &fields[END]).to_string();
        }
        (Some(start), _, Some(length)) if changed != END => {
            if let Some(end) = start.checked_add_signed(length) {
                fields[END] = time_text(end);
            }
        }
        (None, Some(end), Some(length)) if changed != START => {
            if let Some(start) = end.checked_sub_signed(length) {
                fields[START] = time_text(start);
            }
        }
        _ => {}
    }
}

/// A file of the times as a sheet: a row per line, a column per field (role `value`). A
/// first line whose minutes are no number titles the columns. The file is written again at
/// each change; the fields past the seventh are kept, not shown.
pub struct TimesSheet {
    path: String,
    titles: Option<Vec<String>>,
    rows: Rows,
}

impl TimesSheet {
    pub fn load(path: &str) -> Self {
        let mut rows = read_rows(path);
        let titled = (rows.first())
            .and_then(|first| first.get(MINUTES))
            .is_some_and(|minutes| minutes.trim().parse::<f64>().is_err());
        let titles = titled.then(|| rows.remove(0));
        TimesSheet { path: path.to_string(), titles, rows }
    }

    /// The titles of the columns, separated by tabs, if the file has a title line.
    pub fn titles(&self) -> Option<String> {
        let mut titles = self.titles.clone()?;
        titles.resize(COLUMNS, String::new());
        Some(titles.join("\t"))
    }

    fn save(&self) {
        write_rows(&self.path, self.titles.iter().chain(&self.rows));
    }
}

impl RmlTableModel for TimesSheet {
    fn row_count(&self) -> usize {
        self.rows.len()
    }

    fn col_count(&self) -> usize {
        COLUMNS
    }

    fn data(&self, row: usize, column: usize, role: &str) -> AbstractValue {
        match role {
            "value" => AbstractValue::String(self.rows[row].get(column).cloned().unwrap_or_default()),
            _ => AbstractValue::Null,
        }
    }

    fn set_data(&mut self, row: usize, column: usize, role: &str, value: AbstractValue) -> bool {
        if role != "value" {
            return false;
        }
        let fields = &mut self.rows[row];
        if fields.len() <= column {
            fields.resize(column + 1, String::new());
        }
        let text = value.to_string();
        // An edition that changes nothing leaves the line as it is.
        if fields[column] != text {
            fields[column] = text;
            link_times(fields, column);
            self.save();
        }
        true
    }

    /// An empty line.
    fn insert_row(&mut self, at: usize, _: &[(&str, AbstractValue)]) -> bool {
        self.rows.insert(at, vec![String::new(); COLUMNS]);
        self.save();
        true
    }

    fn remove_row(&mut self, row: usize) -> bool {
        self.rows.remove(row);
        self.save();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_line_titles_the_columns_and_stays_in_the_file() {
        let path =
            std::env::temp_dir().join(format!("timetracker_sheet_{}.csv", std::process::id()));
        let path = path.to_str().unwrap();
        std::fs::write(
            path,
            "act\tdébut\tfin\tdurée\tcat\tdesc\téti\nDev\ta\tb\t12\tc\td\te\textra\n",
        )
        .unwrap();
        let mut sheet = TimesSheet::load(path);
        assert_eq!(sheet.titles().unwrap(), "act\tdébut\tfin\tdurée\tcat\tdesc\téti");
        assert_eq!(sheet.row_count(), 1);
        sheet.set_data(0, 3, "value", AbstractValue::String("13".into()));
        let text = std::fs::read_to_string(path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(
            text,
            "act\tdébut\tfin\tdurée\tcat\tdesc\téti\nDev\ta\tb\t13\tc\td\te\textra\n"
        );
    }

    #[test]
    fn the_minutes_follow_the_start_and_the_end_and_the_end_follows_the_minutes() {
        // The start, the end and the minutes of a line once `column` is changed to `text`.
        let change = |line: [&str; 3], column: usize, text: &str| {
            let mut fields: Vec<String> = ["Dev", line[0], line[1], line[2]]
                .map(String::from)
                .to_vec();
            fields[column] = text.to_string();
            link_times(&mut fields, column);
            fields[1..].join(" | ")
        };
        let line = [" 2026-12-01 14:00:00 ", "2026-12-01 15:30:20", "90"];
        assert_eq!(
            change(line, START, "2026-12-01 13:00"),
            "2026-12-01 13:00 | 2026-12-01 15:30:20 | 150"
        );
        assert_eq!(
            change(line, END, "2026-12-02 00:10:00"),
            " 2026-12-01 14:00:00  | 2026-12-02 00:10:00 | 610"
        );
        assert_eq!(
            change(line, END, "2026-12-01 13:00:00"),
            " 2026-12-01 14:00:00  | 2026-12-01 13:00:00 | 0"
        );
        assert_eq!(
            change(line, MINUTES, "600"),
            " 2026-12-01 14:00:00  | 2026-12-02 00:00:00 | 600"
        );
        // A field missing.
        assert_eq!(
            change(["", "", "30"], START, "2026-12-01 14:00:00"),
            "2026-12-01 14:00:00 | 2026-12-01 14:30:00 | 30"
        );
        assert_eq!(
            change(["", "2026-12-01 14:00:00", ""], MINUTES, "30"),
            "2026-12-01 13:30:00 | 2026-12-01 14:00:00 | 30"
        );
        // No time, no number, too many minutes.
        assert_eq!(
            change(line, START, "midi"),
            "midi | 2026-12-01 15:30:20 | 90"
        );
        assert_eq!(change(line, END, ""), " 2026-12-01 14:00:00  |  | 90");
        for minutes in ["", "x", "-5", "NaN", "1e300"] {
            assert_eq!(
                change(line, MINUTES, minutes),
                format!(" 2026-12-01 14:00:00  | 2026-12-01 15:30:20 | {minutes}")
            );
        }
    }

    #[test]
    fn sessions_are_added_at_the_end_and_lines_added_or_removed_are_written() {
        let dir = std::env::temp_dir().join(format!("timetracker_sessions_{}", std::process::id()));
        // In the folder of the year, made with the first session.
        let path = dir.join("2026/t_12.csv").to_str().unwrap().to_string();
        let session = |activity: &str| [activity, "2026-12-01 10:00:00", "2026-12-01 10:30:00", "30", "c", "d", ""].map(String::from);
        add_session(&path, session("Dev")).unwrap();
        add_session(&path, session("Tests")).unwrap();
        let mut sheet = TimesSheet::load(&path);
        assert_eq!((sheet.titles(), sheet.row_count()), (None, 2));
        sheet.insert_row(2, &[]);
        sheet.set_data(2, 0, "value", AbstractValue::String("Revue".into()));
        sheet.remove_row(0);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "Tests\t2026-12-01 10:00:00\t2026-12-01 10:30:00\t30\tc\td\t\nRevue\t\t\t\t\t\t\n"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
