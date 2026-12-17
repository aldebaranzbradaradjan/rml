//! The settings, kept in `parametres.csv`: a line per setting, its name and its value. The file
//! is made when one is changed.

use crate::tab_file::*;
use rml_core::prelude::*;

const FILE: &str = "parametres.csv";

/// The languages of the app: their code, and their own name.
pub const LANGUAGES: [(&str, &str); 2] = [("fr", "Français"), ("en", "English")];

/// The language chosen, or else the one of the system; English when the app doesn't have it.
pub fn language() -> &'static str {
    let saved = (read_rows(FILE).into_iter())
        .find(|row| row[0] == "langue")
        .and_then(|row| row.get(1).cloned());
    let wanted = saved.unwrap_or_else(system_language);
    (LANGUAGES.iter().map(|(code, _)| *code))
        .find(|code| *code == wanted)
        .unwrap_or("en")
}

pub fn save_language(code: &str) {
    let mut rows = read_rows(FILE);
    rows.retain(|row| row[0] != "langue");
    rows.push(vec!["langue".to_string(), code.to_string()]);
    write_rows(FILE, &rows);
}
