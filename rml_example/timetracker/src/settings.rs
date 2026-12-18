//! What the settings choose from: the languages and the themes. The settings themselves are
//! in the node `settings` (main.rs), kept in `parametres.toml`.

use rml_core::prelude::*;
pub use rml_core::system::{desktop_font_size, font_families, icon_themes, BUILT_IN_THEME};

/// The sizes of the texts to choose from, in points, after "Système".
pub const FONT_SIZES: [&str; 11] = ["6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16"];

/// The languages of the app: their code, and their own name.
pub const LANGUAGES: [(&str, &str); 2] = [("fr", "Français"), ("en", "English")];

pub const THEMES: [(&str, &str); 3] = [
    ("dracula", "Dracula"),
    ("alucard", "Alucard"),
    ("warm", "Warm"),
];

/// The language `chosen` (its code), or else ("") the one of the system; English when the app
/// doesn't have it.
pub fn language(chosen: &str) -> &'static str {
    let wanted = if chosen.is_empty() { system_language() } else { chosen.to_string() };
    (LANGUAGES.iter().map(|(code, _)| *code))
        .find(|code| *code == wanted)
        .unwrap_or("en")
}
