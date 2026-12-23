//! The look of the system in the palette: what the crate `system_look` reads of it (which
//! system, dark, its accent, the scheme of KDE, its font), turned into the colors and the
//! names of Palette. `Palette.preset_system()` applies it, and Palette starts with it.

pub use system_look::{kde_color_schemes, look as system_look, with_kde_scheme, Look, Platform, Rgba, Scheme, TitleBar};
use macroquad::color::Color;

/// A color of `system_look`.
pub fn color(c: Rgba) -> Color {
    Color::from_rgba(c.r, c.g, c.b, c.a)
}

/// The preset of Palette that looks like the desktop: "kde_breeze", "gnome3" (and the
/// desktops built on GTK), "windows10", "macos", "" for another desktop.
pub fn preset(platform: Platform) -> &'static str {
    match platform {
        Platform::Kde => "kde_breeze",
        Platform::Windows => "windows10",
        Platform::MacOs => "macos",
        d if d.is_gtk() => "gnome3",
        _ => "",
    }
}

/// `a` mixed with `b`: `t` of `b`.
/// `c` lighter as Qt makes it (`QColor::lighter`): its value times `factor` (1.5: Qt's
/// default), the saturation lowered by what goes over the top.
pub fn lighter(c: Color, factor: f32) -> Color {
    let max = c.r.max(c.g).max(c.b);
    let min = c.r.min(c.g).min(c.b);
    let (mut s, mut v) = (if max > 0.0 { (max - min) / max } else { 0.0 }, max * factor);
    if v > 1.0 {
        s = (s - (v - 1.0)).max(0.0);
        v = 1.0;
    }
    // The hue kept: the channels placed again between v·(1 - s) and v.
    let (lo, hi) = (v * (1.0 - s), v);
    let at = |x: f32| if max > min { lo + (x - min) / (max - min) * (hi - lo) } else { v };
    Color::new(at(c.r), at(c.g), at(c.b), c.a)
}

pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let m = |x: f32, y: f32| x + (y - x) * t;
    Color::new(m(a.r, b.r), m(a.g, b.g), m(a.b, b.b), m(a.a, b.a))
}

/// The colors of the palette for this look, by name, over those of its preset: the scheme of
/// KDE whole, or else the colors of a dark desktop (chosen for RML) and the accent.
pub fn palette_colors(look: &Look) -> Vec<(&'static str, Color)> {
    let mut colors = Vec::new();
    if let Some(s) = &look.scheme {
        let (window, text) = (color(s.window), color(s.text));
        colors.extend([
            ("background", window),
            ("surface", color(s.view)),
            ("surface_hover", color(s.window_alternate)),
            ("border", mix(window, text, 0.25)),
            ("text", text),
            ("text_muted", color(s.text_inactive)),
            ("text_disabled", mix(text, window, 0.6)),
            ("danger", color(s.negative)),
            ("success", color(s.positive)),
            ("border_active", color(s.focus)),
            ("overlay", Color { a: 0.45, ..mix(text, Color::new(0.0, 0.0, 0.0, 1.0), 0.5) }),
        ]);
    } else if look.dark == Some(true) {
        let rgb = |r, g, b| Color::from_rgba(r, g, b, 255);
        colors.extend([
            ("background", rgb(36, 36, 38)),
            ("surface", rgb(48, 48, 52)),
            ("surface_hover", rgb(62, 62, 68)),
            ("border", rgb(82, 82, 90)),
            ("text", rgb(236, 236, 240)),
            ("text_muted", rgb(160, 160, 170)),
            ("text_disabled", rgb(110, 110, 118)),
            ("overlay", Color::from_rgba(0, 0, 0, 160)),
        ]);
    }
    if let Some(accent) = look.accent.map(color) {
        let shade = |amount: f32| {
            let to = if amount > 0.0 { Color::new(1.0, 1.0, 1.0, 1.0) } else { Color::new(0.0, 0.0, 0.0, 1.0) };
            mix(accent, to, amount.abs())
        };
        colors.extend([("accent", accent), ("accent_hover", shade(0.15)), ("accent_pressed", shade(-0.18))]);
        if look.scheme.is_none() {
            colors.push(("border_active", accent));
        }
    }
    colors
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn the_palette_takes_the_scheme_or_the_dark_colors() {
        let rgb = Rgba::rgb;
        let scheme = Scheme {
            window: rgb(182, 168, 188),
            window_alternate: rgb(160, 147, 164),
            view: rgb(159, 146, 164),
            view_alternate: rgb(150, 137, 154),
            button: rgb(215, 201, 224),
            text: rgb(0, 0, 0),
            text_inactive: rgb(102, 90, 107),
            selection: rgb(168, 99, 134),
            negative: rgb(154, 21, 89),
            positive: rgb(55, 104, 51),
            focus: rgb(177, 77, 122),
        };
        let look = Look { accent: Some(rgb(177, 77, 122)), scheme: Some(scheme), ..Look::empty(Platform::Kde) };
        let colors: HashMap<_, _> = palette_colors(&look).into_iter().collect();
        assert_eq!(colors["background"], Color::from_rgba(182, 168, 188, 255));
        assert_eq!(colors["accent"], Color::from_rgba(177, 77, 122, 255));
        assert_eq!(colors["border_active"], Color::from_rgba(177, 77, 122, 255));
        let dark = Look { dark: Some(true), ..Look::empty(Platform::Gnome) };
        let colors: HashMap<_, _> = palette_colors(&dark).into_iter().collect();
        let lum = |c: Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
        assert!(lum(colors["background"]) < 0.2 && lum(colors["text"]) > 0.8);
        assert!(!colors.contains_key("accent"));
        // Light, no scheme, no accent: the preset as it is.
        assert!(palette_colors(&Look::empty(Platform::Other)).is_empty());
        assert_eq!(preset(Platform::Cinnamon), "gnome3");
        assert_eq!(preset(Platform::Other), "");
    }
}
