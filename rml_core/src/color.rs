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

/// A number usable as a component of [`rgb`] and [`rgba`], whatever its type.
pub trait ColorChannel: Copy {
    /// The component in 0–1, from 0–255.
    fn channel(self) -> f32;
    /// The alpha in 0–1: from 0–255 for an integer (`90`, like the other components and
    /// `Color::from_rgba`), as it is for a decimal (`0.5`). As in color strings
    /// ([`parse_alpha`]).
    fn alpha(self) -> f32;
}

macro_rules! integer_channels {
    ($($t:ty),*) => {$(
        impl ColorChannel for $t {
            fn channel(self) -> f32 {
                self as f32 / 255.0
            }
            fn alpha(self) -> f32 {
                self as f32 / 255.0
            }
        }
    )*};
}
integer_channels!(u8, u16, u32, u64, usize, i8, i16, i32, i64, isize);

impl ColorChannel for f32 {
    fn channel(self) -> f32 {
        self / 255.0
    }
    fn alpha(self) -> f32 {
        self
    }
}

impl ColorChannel for f64 {
    fn channel(self) -> f32 {
        self as f32 / 255.0
    }
    fn alpha(self) -> f32 {
        self as f32
    }
}

/// `rgb(r, g, b)` of RML, opaque: r, g, b in 0–255. A property value, or a function in
/// code (`if hovered { rgb(66, 133, 244) } else { … }`).
pub fn rgb(r: impl ColorChannel, g: impl ColorChannel, b: impl ColorChannel) -> Color {
    Color::new(r.channel(), g.channel(), b.channel(), 1.0)
}

/// `rgba(r, g, b, a)` of RML: r, g, b in 0–255; `a` in 0–255 when it is an integer
/// (`rgba(0, 0, 0, 90)`), in 0.0–1.0 when it is a decimal (`rgba(0, 0, 255, 0.5)`).
pub fn rgba(r: impl ColorChannel, g: impl ColorChannel, b: impl ColorChannel, a: impl ColorChannel) -> Color {
    Color::new(r.channel(), g.channel(), b.channel(), a.alpha())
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
    fn functions_follow_the_rules_of_strings() {
        // Integers: the inferred type of a literal is i32.
        assert_eq!(Some(super::rgb(255, 0, 0)), parse_color("rgb(255, 0, 0)"));
        assert_eq!(Some(super::rgba(0, 0, 0, 90)), parse_color("rgba(0, 0, 0, 90)"));
        // A decimal alpha is in 0–1, decimal components still in 0–255.
        assert_eq!(super::rgba(0, 0, 255, 0.5), Color::new(0.0, 0.0, 1.0, 0.5));
        assert_eq!(super::rgb(127.5, 0.0, 0.0f32).r, 0.5);
        // Whatever the integer type.
        let (r, a): (u8, usize) = (51, 255);
        assert_eq!(super::rgba(r, 0u32, 0i64, a), Color::new(0.2, 0.0, 0.0, 1.0));
    }

    #[test]
    fn hex_round_trip() {
        let c = Color::from_rgba(12, 34, 56, 78);
        assert_eq!(parse_color(&color_to_hex(c)), Some(c));
    }
}
