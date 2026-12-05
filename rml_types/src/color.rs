//! Color parsing, shared by the engine (string values read as colors) and by the `rml!`
//! macro (string literals and `#hex` values on color properties are converted at compile
//! time, so an invalid color is a compile error). A color is `[r, g, b, a]`, in 0–1.

/// The color of 0–255 components (as macroquad's `Color::from_rgba`).
pub fn rgba(r: u8, g: u8, b: u8, a: u8) -> [f32; 4] {
    [r as f32 / 255., g as f32 / 255., b as f32 / 255., a as f32 / 255.]
}

/// Named colors, with their CSS values.
pub const NAMED_COLORS: &[(&str, [u8; 4])] = &[
    ("transparent", [0, 0, 0, 0]),
    ("black", [0, 0, 0, 255]),
    ("white", [255, 255, 255, 255]),
    ("red", [255, 0, 0, 255]),
    ("green", [0, 128, 0, 255]),
    ("lime", [0, 255, 0, 255]),
    ("blue", [0, 0, 255, 255]),
    ("yellow", [255, 255, 0, 255]),
    ("cyan", [0, 255, 255, 255]),
    ("aqua", [0, 255, 255, 255]),
    ("magenta", [255, 0, 255, 255]),
    ("fuchsia", [255, 0, 255, 255]),
    ("gray", [128, 128, 128, 255]),
    ("grey", [128, 128, 128, 255]),
    ("darkgray", [169, 169, 169, 255]),
    ("darkgrey", [169, 169, 169, 255]),
    ("lightgray", [211, 211, 211, 255]),
    ("lightgrey", [211, 211, 211, 255]),
    ("silver", [192, 192, 192, 255]),
    ("maroon", [128, 0, 0, 255]),
    ("olive", [128, 128, 0, 255]),
    ("navy", [0, 0, 128, 255]),
    ("purple", [128, 0, 128, 255]),
    ("teal", [0, 128, 128, 255]),
    ("orange", [255, 165, 0, 255]),
    ("pink", [255, 192, 203, 255]),
    ("brown", [165, 42, 42, 255]),
];

/// Parse a color string. Accepted forms (case-insensitive, surrounding spaces ignored):
/// - a name from [`NAMED_COLORS`]: `"red"`, `"transparent"`, …
/// - hex: `#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA`;
/// - `rgb(r, g, b)` / `rgba(r, g, b, a)`: r, g, b in 0–255; `a` follows [`parse_alpha`].
///
/// Returns `None` for anything else (never panics).
pub fn parse_color(s: &str) -> Option<[f32; 4]> {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix('#') {
        return parse_hex_color(hex);
    }
    let lower = s.to_ascii_lowercase();
    let (args, is_rgba) = if let Some(rest) = lower.strip_prefix("rgba(") {
        (rest.strip_suffix(')')?, true)
    } else if let Some(rest) = lower.strip_prefix("rgb(") {
        (rest.strip_suffix(')')?, false)
    } else {
        return NAMED_COLORS
            .iter()
            .find(|(name, _)| *name == lower)
            .map(|(_, [r, g, b, a])| rgba(*r, *g, *b, *a));
    };
    let parts: Vec<&str> = args.split(',').map(str::trim).collect();
    if parts.len() != if is_rgba { 4 } else { 3 } {
        return None;
    }
    let channel = |p: &str| {
        p.parse::<f32>()
            .ok()
            .filter(|v| (0.0..=255.0).contains(v))
            .map(|v| v / 255.0)
    };
    let (r, g, b) = (channel(parts[0])?, channel(parts[1])?, channel(parts[2])?);
    let a = if is_rgba { parse_alpha(parts[3])? } else { 1.0 };
    Some([r, g, b, a])
}

/// Alpha component of `rgba(...)`: in 0–255 when written as an integer (`128`, like r, g, b
/// and `Color::from_rgba`), in 0.0–1.0 when written with a decimal point (`0.5`).
pub fn parse_alpha(text: &str) -> Option<f32> {
    let text = text.trim();
    if !text.is_empty() && text.chars().all(|c| c.is_ascii_digit()) {
        text.parse::<u8>().ok().map(|v| v as f32 / 255.0)
    } else {
        text.parse::<f32>().ok().filter(|v| (0.0..=1.0).contains(v))
    }
}

/// Parse the digits of a hex color (without the `#`): `RGB`, `RGBA`, `RRGGBB` or `RRGGBBAA`.
pub fn parse_hex_color(hex: &str) -> Option<[f32; 4]> {
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let nibble = |i: usize| u8::from_str_radix(&hex[i..i + 1], 16).ok().map(|v| v * 17);
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    let [r, g, b, a] = match hex.len() {
        3 => [nibble(0)?, nibble(1)?, nibble(2)?, 255],
        4 => [nibble(0)?, nibble(1)?, nibble(2)?, nibble(3)?],
        6 => [byte(0)?, byte(2)?, byte(4)?, 255],
        8 => [byte(0)?, byte(2)?, byte(4)?, byte(6)?],
        _ => return None,
    };
    Some(rgba(r, g, b, a))
}
