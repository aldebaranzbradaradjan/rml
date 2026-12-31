//! The files: a line per row, its fields separated by tabs (a description can hold commas and
//! semicolons; a TextField takes no tab or line break); or TOML for a `.toml` file, its rows
//! an array of tables (`[[task]]`).
//!
//! The files of the reports are in `reports/`: the list `reports/reports.toml`, and for each
//! report its times in `reports/times/` and its tasks in `reports/tasks/`.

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

pub const REPORTS_FILE: &str = "reports/reports.toml";

/// The path of `file`, a file of a report (`kind`: "times" or "tasks"): in `reports/<kind>/`,
/// unless it is absolute.
pub fn report_file(kind: &str, file: &str) -> String {
    match file.starts_with('/') {
        true => file.to_string(),
        false => format!("reports/{kind}/{file}"),
    }
}

/// The inverse of [`report_file`]: `path` without the folder `reports/<kind>/`, the name given
/// in the report.
pub fn report_file_name(kind: &str, path: &str) -> String {
    let folder = format!("reports/{kind}/");
    path.strip_prefix(&folder).unwrap_or(path).to_string()
}

/// What the rows of a file are: in TOML, the name of their array of tables; their fields.
pub struct Kind {
    pub table: &'static str,
    pub roles: &'static [&'static str],
}

/// A report: the last two fields are its files.
pub const REPORT: Kind = Kind { table: "report", roles: &["name", "description", "times", "tasks"] };
pub const TASK: Kind = Kind { table: "task", roles: &["activity", "category", "tag"] };

/// The rows of a TOML file: the tables of the array `kind.table`, a field per role ("" if
/// missing). An error if the file is there but can't be read.
fn read_toml(path: &str, kind: &Kind) -> Result<Rows, String> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Ok(Rows::new());
    };
    let document = text.parse::<toml::Table>().map_err(|e| e.to_string())?;
    let Some(tables) = document.get(kind.table) else {
        return Ok(Rows::new());
    };
    let tables = tables.as_array().ok_or(format!("`{}` is not an array of tables", kind.table))?;
    let field = |table: &toml::Table, role: &str| match table.get(role) {
        Some(toml::Value::String(s)) => s.clone(),
        Some(value) => value.to_string(),
        None => String::new(),
    };
    (tables.iter())
        .map(|table| match table.as_table() {
            Some(table) => Ok(kind.roles.iter().map(|role| field(table, role)).collect()),
            None => Err(format!("`{}` holds something else than tables", kind.table)),
        })
        .collect()
}

fn write_toml(path: &str, kind: &Kind, rows: &Rows) {
    let tables = (rows.iter())
        .map(|row| {
            let fields = kind.roles.iter().zip(row).map(|(role, field)| (role.to_string(), field.clone().into()));
            toml::Value::Table(fields.collect())
        })
        .collect();
    let mut document = toml::Table::new();
    document.insert(kind.table.to_string(), toml::Value::Array(tables));
    make_folder(path);
    if let Err(e) = std::fs::write(path, document.to_string()) {
        eprintln!("{path}: {e}");
    }
}

/// The rows of a file as a list, their fields named by the roles of its kind in their order.
/// The file is written again at each change; never if it couldn't be read, not to lose it.
pub struct TabFile {
    path: String,
    kind: &'static Kind,
    rows: Rows,
    toml: bool,
    read_only: bool,
}

impl TabFile {
    pub fn load(path: &str, kind: &'static Kind) -> Self {
        let toml = path.ends_with(".toml");
        let (mut rows, read_only) = match toml {
            true => match read_toml(path, kind) {
                Ok(rows) => (rows, false),
                Err(e) => {
                    eprintln!("{path}: {e}; the file is left as it is.");
                    (Rows::new(), true)
                }
            },
            false => (read_rows(path), false),
        };
        for row in &mut rows {
            row.resize(kind.roles.len(), String::new());
        }
        TabFile { path: path.to_string(), kind, rows, toml, read_only }
    }

    fn column(&self, role: &str) -> Option<usize> {
        self.kind.roles.iter().position(|name| *name == role)
    }

    fn write(&self) {
        match (self.read_only, self.toml) {
            (true, _) => eprintln!("{}: not written, it couldn't be read.", self.path),
            (false, true) => write_toml(&self.path, self.kind, &self.rows),
            (false, false) => write_rows(&self.path, &self.rows),
        }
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
        self.write();
        true
    }

    fn insert_row(&mut self, at: usize, roles: &[(&str, AbstractValue)]) -> bool {
        let value = |role: &&str| {
            let given = roles.iter().find(|(name, _)| name == role);
            given.map(|(_, value)| value.to_string()).unwrap_or_default()
        };
        self.rows.insert(at, self.kind.roles.iter().map(value).collect());
        self.write();
        true
    }

    fn remove_row(&mut self, row: usize) -> bool {
        self.rows.remove(row);
        self.write();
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A directory of its own for a test, removed at its end.
    struct Folder(std::path::PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("timetracker_{name}_{}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            Folder(folder)
        }

        fn file(&self, name: &str) -> String {
            self.0.join(name).to_str().unwrap().to_string()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn text(value: &str) -> AbstractValue {
        AbstractValue::String(value.into())
    }

    #[test]
    fn the_rows_of_a_toml_file_are_kept_at_each_change() {
        let folder = Folder::new("toml");
        // In a folder that isn't there yet.
        let path = folder.file("tasks/t.toml");
        let mut file = TabFile::load(&path, &TASK);
        assert_eq!(file.row_count(), 0);
        file.insert_row(0, &[("activity", text("Dev \"x\"\\y")), ("tag", text("web"))]);
        file.insert_row(1, &[("activity", text("Tests"))]);
        assert!(file.set_data(1, 0, "category", text("Qualité")));
        assert!(!file.set_data(1, 0, "colour", text("red")), "no such role");
        let rows = |file: &TabFile| file.rows.clone();
        assert_eq!(rows(&file), [["Dev \"x\"\\y", "", "web"], ["Tests", "Qualité", ""]]);
        assert_eq!(rows(&TabFile::load(&path, &TASK)), rows(&file));
        file.remove_row(0);
        assert_eq!(rows(&TabFile::load(&path, &TASK)), [["Tests", "Qualité", ""]]);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_never_written() {
        let folder = Folder::new("broken");
        for broken in ["[[task]\nactivity = ", "task = 3", "task = [1, 2]"] {
            let path = folder.file("t.toml");
            std::fs::write(&path, broken).unwrap();
            let mut file = TabFile::load(&path, &TASK);
            assert_eq!(file.row_count(), 0);
            file.insert_row(0, &[("activity", text("Dev"))]);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);
        }
    }

    #[test]
    fn a_short_line_is_filled_and_the_files_of_a_report_are_in_its_folders() {
        let folder = Folder::new("lines");
        let path = folder.file("t.csv");
        std::fs::write(&path, "Dev\n\nTests\tQualité\tweb\n").unwrap();
        assert_eq!(TabFile::load(&path, &TASK).rows, [["Dev", "", ""], ["Tests", "Qualité", "web"]]);

        assert_eq!(report_file("times", "a/t.csv"), "reports/times/a/t.csv");
        assert_eq!(report_file("times", "/data/t.csv"), "/data/t.csv");
        assert_eq!(report_file_name("times", "reports/times/a/t.csv"), "a/t.csv");
        assert_eq!(report_file_name("times", "/data/t.csv"), "/data/t.csv");
    }
}
