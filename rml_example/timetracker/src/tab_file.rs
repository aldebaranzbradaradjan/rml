//! The files: a line per row, its fields separated by tabs (a description can hold commas and
//! semicolons; a TextField takes no tab or line break).

use rml_core::prelude::*;
use std::path::Path;

pub type Rows = Vec<Vec<String>>;

/// The lines of a file, none if it can't be read.
pub fn read_rows(path: &str) -> Rows {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    (text.lines().filter(|line| !line.is_empty()))
        .map(|line| line.split('\t').map(String::from).collect())
        .collect()
}

/// Write a file again, in a folder made if needed.
pub fn write_rows<'a>(path: &str, rows: impl IntoIterator<Item = &'a Vec<String>>) {
    let text: String = rows.into_iter().map(|row| row.join("\t") + "\n").collect();
    make_folder(path);
    if let Err(e) = std::fs::write(path, text) {
        eprintln!("{path}: {e}");
    }
}

pub fn make_folder(path: &str) {
    if let Some(folder) = Path::new(path).parent() {
        let _ = std::fs::create_dir_all(folder);
    }
}

/// The fields of a report: the last two are its files.
pub const REPORT_ROLES: &[&str] = &["name", "description", "times", "tasks"];
pub const TASK_ROLES: &[&str] = &["activity", "category", "tag"];

/// The rows of a file as a list, their fields named by `roles` in their order. The file is
/// written again at each change.
pub struct TabFile {
    path: String,
    roles: &'static [&'static str],
    rows: Rows,
}

impl TabFile {
    pub fn load(path: &str, roles: &'static [&'static str]) -> Self {
        let mut rows = read_rows(path);
        for row in &mut rows {
            row.resize(roles.len(), String::new());
        }
        TabFile { path: path.to_string(), roles, rows }
    }

    fn column(&self, role: &str) -> Option<usize> {
        self.roles.iter().position(|name| *name == role)
    }
}

impl RmlTableModel for TabFile {
    fn row_count(&self) -> usize {
        self.rows.len()
    }

    fn col_count(&self) -> usize {
        1
    }

    fn data(&self, row: usize, _: usize, role: &str) -> AbstractValue {
        match self.column(role) {
            Some(column) => AbstractValue::String(self.rows[row][column].clone()),
            None => AbstractValue::Null,
        }
    }

    fn set_data(&mut self, row: usize, _: usize, role: &str, value: AbstractValue) -> bool {
        let Some(column) = self.column(role) else {
            return false;
        };
        self.rows[row][column] = value.to_string();
        write_rows(&self.path, &self.rows);
        true
    }

    fn insert_row(&mut self, at: usize, roles: &[(&str, AbstractValue)]) -> bool {
        let value = |role: &&str| {
            let given = roles.iter().find(|(name, _)| name == role);
            given.map(|(_, value)| value.to_string()).unwrap_or_default()
        };
        self.rows.insert(at, self.roles.iter().map(value).collect());
        write_rows(&self.path, &self.rows);
        true
    }

    fn remove_row(&mut self, row: usize) -> bool {
        self.rows.remove(row);
        write_rows(&self.path, &self.rows);
        true
    }
}

/// The labels of a ComboBox.
pub struct Labels(pub Vec<String>);

impl RmlTableModel for Labels {
    fn row_count(&self) -> usize {
        self.0.len()
    }

    fn col_count(&self) -> usize {
        1
    }

    fn data(&self, row: usize, _: usize, role: &str) -> AbstractValue {
        match role {
            "label" => AbstractValue::String(self.0[row].clone()),
            _ => AbstractValue::Null,
        }
    }
}
