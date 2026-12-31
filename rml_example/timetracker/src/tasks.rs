//! The tasks of a report, with how much they were used: the sessions of the files of its
//! times, a task being its activity, its category and its tag.

use crate::dates::dated_files;
use crate::series::hours_text;
use crate::tab_file::*;
use rml_core::prelude::*;
use std::collections::HashMap;

/// The columns of a line of the times that name its task, its start and its minutes.
const ACTIVITY: usize = 0;
const START: usize = 1;
const MINUTES: usize = 3;
const CATEGORY: usize = 4;
const TAG: usize = 6;

/// How much a task was used.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Usage {
    pub sessions: u32,
    pub minutes: f64,
    /// The start of its last session ("" for none): its text sorts as its time.
    pub last: String,
}

impl Usage {
    fn add(&mut self, start: &str, minutes: f64) {
        self.sessions += 1;
        self.minutes += minutes;
        if start > self.last.as_str() {
            self.last = start.to_string();
        }
    }
}

/// The key of a task: its fields, separated by tabs.
fn key(activity: &str, category: &str, tag: &str) -> String {
    [activity, category, tag].join("\t")
}

/// The usage of each task in `lines`, lines of the times.
pub fn usage_of(lines: &Rows) -> HashMap<String, Usage> {
    let mut usage: HashMap<String, Usage> = HashMap::new();
    for line in lines {
        let field = |column: usize| line.get(column).map_or("", |f| f.trim());
        let Ok(minutes) = field(MINUTES).parse::<f64>() else { continue };
        let task = key(field(ACTIVITY), field(CATEGORY), field(TAG));
        usage.entry(task).or_default().add(field(START), minutes);
    }
    usage
}

/// The tasks of a file, with roles `activity`, `category`, `tag` (from the file) and
/// `sessions`, `minutes`, `last` (their usage), `usage` (a text of it). Setting role
/// `session` to "start\tminutes" counts a session more.
pub struct TaskList {
    file: TabFile,
    usage: HashMap<String, Usage>,
}

impl TaskList {
    /// The tasks of `tasks`, their usage read in the files `times` (a path with fields of a
    /// date) names.
    pub fn load(tasks: &str, times: &str) -> Self {
        let lines: Rows = dated_files(times).iter().flat_map(|file| read_rows(file)).collect();
        TaskList { file: TabFile::load(tasks, &TASK), usage: usage_of(&lines) }
    }

    fn text(&self, row: usize, role: &str) -> String {
        self.file.data(row, 0, role).to_string()
    }

    fn usage(&self, row: usize) -> Option<&Usage> {
        self.usage.get(&key(&self.text(row, "activity"), &self.text(row, "category"), &self.text(row, "tag")))
    }
}

impl RmlTableModel for TaskList {
    fn row_count(&self) -> usize {
        self.file.row_count()
    }

    fn col_count(&self) -> usize {
        1
    }

    fn data(&self, row: usize, col: usize, role: &str) -> AbstractValue {
        let usage = self.usage(row);
        match role {
            "sessions" => AbstractValue::Number(usage.map_or(0, |u| u.sessions) as f32),
            "minutes" => AbstractValue::Number(usage.map_or(0.0, |u| u.minutes) as f32),
            "last" => AbstractValue::String(usage.map_or(String::new(), |u| u.last.clone())),
            "usage" => AbstractValue::String(match usage {
                Some(u) if u.sessions > 0 => format!("{} × · {}", u.sessions, hours_text(u.minutes)),
                _ => String::new(),
            }),
            _ => self.file.data(row, col, role),
        }
    }

    fn set_data(&mut self, row: usize, col: usize, role: &str, value: AbstractValue) -> bool {
        if role != "session" {
            return self.file.set_data(row, col, role, value);
        }
        let value = value.to_string();
        let (start, minutes) = value.split_once('\t').unwrap_or((&value, "0"));
        let task = key(&self.text(row, "activity"), &self.text(row, "category"), &self.text(row, "tag"));
        self.usage.entry(task).or_default().add(start, minutes.parse().unwrap_or(0.0));
        true
    }

    fn insert_row(&mut self, at: usize, roles: &[(&str, AbstractValue)]) -> bool {
        self.file.insert_row(at, roles)
    }

    fn remove_row(&mut self, row: usize) -> bool {
        self.file.remove_row(row)
    }
}

/// `filter` is in `field`, case aside: the filter of a column of the tasks ("" lets all
/// through).
pub fn field_matches(field: &str, filter: &str) -> bool {
    let filter = filter.trim();
    filter.is_empty() || field.to_lowercase().contains(&filter.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usage_of_a_task_is_that_of_its_sessions() {
        let line = |fields: [&str; 7]| fields.map(String::from).to_vec();
        let lines = vec![
            line(["Dev", "2026-12-01 10:00:00", "", "30", "Client", "x", "web"]),
            line(["Dev", "2026-12-03 09:00:00", "", "90", "Client", "y", "web"]),
            line(["Dev", "2026-12-02 09:00:00", "", "15", "Client", "", ""]),
            // Titles: no minutes.
            line(["activité", "début", "fin", "durée", "catégorie", "", ""]),
        ];
        let usage = usage_of(&lines);
        assert_eq!(usage.len(), 2);
        let web = &usage[&key("Dev", "Client", "web")];
        assert_eq!((web.sessions, web.minutes, web.last.as_str()), (2, 120.0, "2026-12-03 09:00:00"));
        assert!(field_matches("Réunion client", "CLIENT"));
        assert!(field_matches("x", " "));
        assert!(!field_matches("Dev", "ops"));
    }

    #[test]
    fn a_session_counts_for_its_task_and_a_task_renamed_has_none() {
        let dir = std::env::temp_dir().join(format!("timetracker_tasks_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str| dir.join(name).to_str().unwrap().to_string();
        std::fs::write(file("t.toml"), "[[task]]\nactivity = \"Dev\"\ncategory = \"Client\"\ntag = \"\"\n").unwrap();
        std::fs::write(file("t_11.csv"), "Dev\t2026-11-30 10:00:00\t\t45\tClient\t\t\n").unwrap();
        std::fs::write(file("t_12.csv"), "Dev\t2026-12-01 10:00:00\t\t30\tClient\t\t\n").unwrap();
        let mut tasks = TaskList::load(&file("t.toml"), &file("t_{mm}.csv"));
        let shown = |tasks: &TaskList| ["usage", "last"].map(|role| tasks.data(0, 0, role).to_string());
        assert_eq!(shown(&tasks), ["2 × · 1 h 15", "2026-12-01 10:00:00"]);
        // A session just recorded, not written in the file of the tasks.
        let before = std::fs::read_to_string(file("t.toml")).unwrap();
        tasks.set_data(0, 0, "session", AbstractValue::String("2026-12-02 09:00:00\t60".into()));
        assert_eq!(shown(&tasks), ["3 × · 2 h 15", "2026-12-02 09:00:00"]);
        assert_eq!(std::fs::read_to_string(file("t.toml")).unwrap(), before);
        tasks.set_data(0, 0, "activity", AbstractValue::String("Développement".into()));
        assert_eq!(shown(&tasks), ["", ""]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
