//! What the settings choose from: the languages and the themes. The settings themselves are
//! in the node `settings` (main.rs), kept in `parametres.toml`.

use rml_core::prelude::*;
pub use rml_core::system::{desktop_font_size, font_families, icon_themes, BUILT_IN_THEME};

/// The sizes of the texts to choose from, in points, after "Système".
pub const FONT_SIZES: [&str; 11] = ["6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16"];

/// How much larger the window opens for the size of the texts, chosen in `parametres.toml` or
/// that of the desktop: made for texts of 15 pixels, no smaller, at most 1.6 times.
pub fn window_scale() -> f32 {
    let settings = std::fs::read_to_string("parametres.toml").unwrap_or_default();
    let chosen = settings.parse::<toml::Table>().ok()
        .and_then(|settings| settings.get("text_size")?.as_str()?.parse::<f32>().ok())
        .map(|points| points * 96.0 / 72.0);
    (chosen.or_else(desktop_font_size).unwrap_or(15.0) / 15.0).clamp(1.0, 1.6)
}

/// The languages of the app: their code, and their own name.
pub const LANGUAGES: [(&str, &str); 2] = [("fr", "Français"), ("en", "English")];


/// The language `chosen` (its code), or else ("") the one of the system; English when the app
/// doesn't have it.
pub fn language(chosen: &str) -> &'static str {
    let wanted = if chosen.is_empty() { system_language() } else { chosen.to_string() };
    (LANGUAGES.iter().map(|(code, _)| *code))
        .find(|code| *code == wanted)
        .unwrap_or("en")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_language_the_app_does_not_have_is_english() {
        assert_eq!([language("fr"), language("en"), language("de")], ["fr", "en", "en"]);
    }
}
