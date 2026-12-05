//! Color parsing (see [`rml_types::color`]), on macroquad colors: shared by the engine
//! (string values read as colors) and by the `rml!` macro, which converts the colors known
//! at compile time.

use macroquad::color::Color;

pub use rml_types::color::{parse_alpha, NAMED_COLORS};

/// Parse a color string. Accepted forms (case-insensitive, surrounding spaces ignored):
/// - a name from [`NAMED_COLORS`]: `"red"`, `"transparent"`, …
/// - hex: `#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA`;
/// - `rgb(r, g, b)` / `rgba(r, g, b, a)`: r, g, b in 0–255; `a` follows [`parse_alpha`].
///
/// Returns `None` for anything else (never panics).
pub fn parse_color(s: &str) -> Option<Color> {
    rml_types::color::parse_color(s).map(Color::from)
}

/// Parse the digits of a hex color (without the `#`): `RGB`, `RGBA`, `RRGGBB` or `RRGGBBAA`.
pub fn parse_hex_color(hex: &str) -> Option<Color> {
    rml_types::color::parse_hex_color(hex).map(Color::from)
}

/// `#rrggbbaa` representation of a color (round-trips through [`parse_color`]).
pub fn color_to_hex(c: Color) -> String {
    let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}{:02x}",
        to_u8(c.r),
        to_u8(c.g),
        to_u8(c.b),
        to_u8(c.a)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgba(r: u8, g: u8, b: u8, a: u8) -> Option<Color> {
        Some(Color::from_rgba(r, g, b, a))
    }

    #[test]
    fn names() {
        assert_eq!(parse_color("red"), rgba(255, 0, 0, 255));
        assert_eq!(parse_color(" Transparent "), rgba(0, 0, 0, 0));
        assert_eq!(parse_color("not-a-color"), None);
        assert_eq!(parse_color(""), None);
    }

    #[test]
    fn hex() {
        assert_eq!(parse_color("#1e1e1e"), rgba(0x1e, 0x1e, 0x1e, 255));
        assert_eq!(parse_color("#0000FF"), rgba(0, 0, 255, 255));
        assert_eq!(parse_color("#ff000080"), rgba(255, 0, 0, 0x80));
        assert_eq!(parse_color("#f00"), rgba(255, 0, 0, 255));
        assert_eq!(parse_color("#f008"), rgba(255, 0, 0, 0x88));
        assert_eq!(parse_color("#12345"), None);
        assert_eq!(parse_color("#gg0000"), None);
    }

    #[test]
    fn functional() {
        assert_eq!(parse_color("rgb(255, 0, 0)"), rgba(255, 0, 0, 255));
        assert_eq!(parse_color("rgba(0, 0, 0, 90)"), rgba(0, 0, 0, 90));
        assert_eq!(parse_color("rgba(0, 0, 255, 0.5)"), Some(Color::new(0.0, 0.0, 1.0, 0.5)));
        assert_eq!(parse_color("rgba(0, 0, 0)"), None);
        assert_eq!(parse_color("rgb(300, 0, 0)"), None);
        assert_eq!(parse_color("rgba(0, 0, 0, 1.5)"), None);
        assert_eq!(parse_color("rgb(0, 0, 0"), None);
    }

    #[test]
    fn hex_round_trip() {
        let c = Color::from_rgba(12, 34, 56, 78);
        assert_eq!(parse_color(&color_to_hex(c)), Some(c));
    }
}
