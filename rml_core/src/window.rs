//! The window of the application, for the components that draw its frame
//! (`BorderlessWindow`).
//!
//! Without the feature `borderless`, the system keeps its frame: `BORDERLESS` is false and
//! the functions that need it do nothing. The feature needs the fork of miniquad which
//! adds them (`[patch.crates-io]`); without the fork, it doesn't compile.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

#[cfg(feature = "borderless")]
use macroquad::miniquad::window as native;
use macroquad::miniquad::{window::set_mouse_cursor, CursorIcon};
use macroquad::window::Conf;

/// Whether the application draws the frame of its window.
pub const BORDERLESS: bool = cfg!(feature = "borderless");

/// The transparent margin around the frame drawn by the application, for its shadow
/// (pixels of the window). Not there when the window is maximized.
pub const SHADOW_MARGIN: f32 = 30.0;

/// The window has an alpha channel ([`conf`]).
static TRANSPARENT: AtomicBool = AtomicBool::new(false);
/// The frame of the system is removed ([`set_borderless`]).
static FRAMELESS: AtomicBool = AtomicBool::new(false);

/// The margin of [`set_frame_extents`] and the radius of [`set_frame_corner`] (bits of `f32`).
static FRAME_MARGIN: AtomicU32 = AtomicU32::new(0);
static FRAME_CORNER: AtomicU32 = AtomicU32::new(0);

/// What is behind the window is to be blurred ([`set_blur_behind`]).
static BLUR_BEHIND: AtomicBool = AtomicBool::new(false);

/// The configuration of the window for [`BorderlessWindow`]: without the frame of the
/// system from the start, with an alpha channel for the rounded corners and the shadow, and
/// larger by the margin of the shadow ([`SHADOW_MARGIN`]): `window_width` and
/// `window_height` stay the size of what is seen. To give to `#[macroquad::main]`; without
/// the feature `borderless`, `conf` unchanged.
pub fn conf(conf: Conf) -> Conf {
    #[cfg(feature = "borderless")]
    {
        let mut conf = conf;
        conf.borderless = true;
        conf.platform.framebuffer_alpha = true;
        // The applications are told apart by the task bar, which finds the `.desktop` file of
        // this name, if any: that of the program, when none is given.
        if conf.platform.linux_wm_class == macroquad::miniquad::conf::Platform::default().linux_wm_class {
            let program = std::env::current_exe().ok().and_then(|f| Some(f.file_stem()?.to_str()?.to_string()));
            if let Some(name) = program.filter(|name| !name.contains('\0')) {
                conf.platform.linux_wm_class = Box::leak(name.into_boxed_str());
            }
        }
        let margins = (2.0 * SHADOW_MARGIN) as i32;
        conf.window_width += margins;
        conf.window_height += margins;
        TRANSPARENT.store(true, Relaxed);
        conf
    }
    #[cfg(not(feature = "borderless"))]
    conf
}

/// Whether the window is drawn on a transparent background: what is not drawn shows what
/// is under the window (the rounded corners).
pub fn transparent() -> bool {
    TRANSPARENT.load(Relaxed) && FRAMELESS.load(Relaxed)
}

/// Remove the frame of the system, or put it back.
pub fn set_borderless(borderless: bool) {
    FRAMELESS.store(BORDERLESS && borderless, Relaxed);
    #[cfg(feature = "borderless")]
    native::set_borderless(borderless);
}

/// The transparent margin around what is seen of the window, which the system leaves out
/// to place, tile and maximize it.
pub fn set_frame_extents(margin: f32) {
    FRAME_MARGIN.store(margin.max(0.0).to_bits(), Relaxed);
    #[cfg(feature = "borderless")]
    {
        let m = margin.round().max(0.0) as u32;
        native::set_frame_extents(m, m, m, m);
    }
}

/// The radius of the corners of what is seen of the window.
pub fn set_frame_corner(radius: f32) {
    FRAME_CORNER.store(radius.max(0.0).to_bits(), Relaxed);
}

/// What is seen of a transparent window: the margin around it ([`set_frame_extents`]) and the
/// radius of its corners; zeros for the other windows. A `backdrop_blur` stops there.
pub(crate) fn frame_shape() -> (f32, f32) {
    if !transparent() {
        return (0.0, 0.0);
    }
    (f32::from_bits(FRAME_MARGIN.load(Relaxed)), f32::from_bits(FRAME_CORNER.load(Relaxed)))
}

/// The icon of the window in the task bar and the window switcher, in several sizes: each its
/// width, its height and its pixels (RGBA, not premultiplied). By name: see
/// [`crate::RmlEngine::set_window_icon`]. Nothing without the feature `borderless`, nor
/// elsewhere than on X11 for now.
pub fn set_icon(_images: Vec<(u32, u32, Vec<u8>)>) {
    #[cfg(feature = "borderless")]
    native::set_window_icon(_images);
}

/// Ask the system to blur what is behind the window, seen where the window is translucent: in
/// all of it but its margin and its cut corners. Only a transparent window ([`conf`]), and
/// where the system does it ([`blur_available`]).
pub fn set_blur_behind(blur: bool) {
    BLUR_BEHIND.store(blur, Relaxed);
}

/// Whether the system blurs what is behind the windows that ask it: for now KWin, with its
/// effect « Blur » on (false without the feature `borderless`). It may change while the
/// application runs, and is false at the first call.
pub fn blur_available() -> bool {
    #[cfg(feature = "borderless")]
    return native::is_blur_available();
    #[cfg(not(feature = "borderless"))]
    false
}

/// Give the system the region to blur when it changed, with the size of the window or its
/// frame. Called at each frame.
#[cfg(feature = "borderless")]
pub(crate) fn update_blur_region(width: f32, height: f32, dpi: f32) {
    /// The last region given: the width, the height, the margin and the radius, in pixels.
    static GIVEN: std::sync::Mutex<Option<[u32; 4]>> = std::sync::Mutex::new(None);
    let wanted = (BLUR_BEHIND.load(Relaxed) && transparent()).then(|| {
        let (margin, corner) = frame_shape();
        [width, height, margin, corner].map(|v| (v * dpi).round().max(0.0) as u32)
    });
    let Ok(mut given) = GIVEN.lock() else { return };
    if *given != wanted {
        *given = wanted;
        native::set_blur_region(wanted.map(|[w, h, margin, radius]| blur_rects(w, h, margin, radius)));
    }
}

/// The rectangles (x, y, width, height) of a window of `width` × `height` pixels without its
/// `margin` nor what its corners of `radius` cut: the rows of the corners one by one.
#[cfg(any(feature = "borderless", test))]
fn blur_rects(width: u32, height: u32, margin: u32, radius: u32) -> Vec<[u32; 4]> {
    let (w, h) = (width.saturating_sub(2 * margin), height.saturating_sub(2 * margin));
    if w == 0 || h == 0 {
        return Vec::new();
    }
    let radius = radius.min(w / 2).min(h / 2);
    let mut rects = vec![[margin, margin + radius, w, h - 2 * radius]];
    // From the middle to the top, and the same to the bottom: only the pixels all inside.
    for row in (0..radius).rev() {
        let (r, up) = (radius as f32, (radius - row) as f32);
        let cut = (r - (r * r - up * up).max(0.0).sqrt()).ceil() as u32;
        if 2 * cut < w {
            rects.push([margin + cut, margin + row, w - 2 * cut, 1]);
            rects.push([margin + cut, margin + h - 1 - row, w - 2 * cut, 1]);
        }
    }
    rects.retain(|r| r[3] > 0);
    rects
}

/// Whether the window is maximized (false without the feature `borderless`).
pub fn maximized() -> bool {
    #[cfg(feature = "borderless")]
    return native::is_window_maximized();
    #[cfg(not(feature = "borderless"))]
    false
}

/// Whether the window is the active one, that of the keyboard (true without the feature
/// `borderless`, and where the fork doesn't know).
pub fn focused() -> bool {
    #[cfg(feature = "borderless")]
    return native::is_window_focused();
    #[cfg(not(feature = "borderless"))]
    true
}

/// Let the system move the window with the mouse, until the button is released. To call
/// when a button is pressed.
pub fn start_move() {
    #[cfg(feature = "borderless")]
    native::start_window_move();
}

/// Let the system resize the window with the mouse by an edge or a corner: "top_left",
/// "top", "top_right", "right", "bottom_right", "bottom", "bottom_left" or "left". To call
/// when a button is pressed.
pub fn start_resize(_edge: &str) {
    #[cfg(feature = "borderless")]
    {
        use native::ResizeEdge::*;
        let edge = match _edge {
            "top_left" => TopLeft,
            "top" => Top,
            "top_right" => TopRight,
            "right" => Right,
            "bottom_right" => BottomRight,
            "bottom" => Bottom,
            "bottom_left" => BottomLeft,
            "left" => Left,
            _ => return,
        };
        native::start_window_resize(edge);
    }
}

pub fn minimize() {
    #[cfg(feature = "borderless")]
    native::minimize_window();
}

/// Maximize the window, or restore it if it is maximized.
pub fn toggle_maximize() {
    #[cfg(feature = "borderless")]
    native::toggle_maximize_window();
}

/// Close the window, as its close button would: `quit_requested_event` first.
pub fn close() {
    macroquad::miniquad::window::request_quit();
}

/// The shape of the mouse cursor: "default", "pointer", "text", "move", the arrows to
/// resize by an edge or a corner ("top", "top_left"…), or "not_allowed".
pub fn set_cursor(shape: &str) {
    set_mouse_cursor(match shape {
        "pointer" => CursorIcon::Pointer,
        "text" => CursorIcon::Text,
        "move" => CursorIcon::Move,
        "not_allowed" => CursorIcon::NotAllowed,
        "left" | "right" => CursorIcon::EWResize,
        "top" | "bottom" => CursorIcon::NSResize,
        "top_right" | "bottom_left" => CursorIcon::NESWResize,
        "top_left" | "bottom_right" => CursorIcon::NWSEResize,
        _ => CursorIcon::Default,
    });
}

/// Where the button `name` (`close`, `minimize`, `maximize`, `icon`) goes in a title bar
/// `width` wide, from its left, after the buttons `layout` (as GNOME writes them: those on the
/// left, a colon, those on the right, `"icon:minimize,maximize,close"`): buttons `size` wide,
/// the icon `icon` wide, `gap` between them, `margin` from the sides. Negative: the layout
/// doesn't have it.
pub fn button_x(layout: &str, name: &str, width: f32, size: f32, icon: f32, gap: f32, margin: f32) -> f32 {
    let (left, right) = sides(layout);
    let wide = |n: &str| if n == "icon" { icon } else { size };
    if let Some(i) = left.iter().position(|n| *n == name) {
        return margin + left[..i].iter().map(|n| wide(n) + gap).sum::<f32>();
    }
    match right.iter().position(|n| *n == name) {
        Some(i) => width - margin - right[i..].iter().map(|n| wide(n) + gap).sum::<f32>() + gap,
        None => -1.0,
    }
}

/// How wide the buttons of `layout` (see [`button_x`]) are on its left and on its right,
/// margin included: what the title must not cover.
pub fn buttons_width(layout: &str, size: f32, icon: f32, gap: f32, margin: f32) -> (f32, f32) {
    let (left, right) = sides(layout);
    let width = |side: &[&str]| match side.len() {
        0 => 0.0,
        _ => margin + side.iter().map(|n| if *n == "icon" { icon } else { size } + gap).sum::<f32>() - gap,
    };
    (width(&left), width(&right))
}

/// `layout` (see [`button_x`]) without the button `name`.
pub fn without(layout: &str, name: &str) -> String {
    let (left, right) = sides(layout);
    let keep = |side: &[&str]| side.iter().filter(|n| **n != name).copied().collect::<Vec<_>>().join(",");
    format!("{}:{}", keep(&left), keep(&right))
}

fn sides(layout: &str) -> (Vec<&str>, Vec<&str>) {
    let (left, right) = layout.split_once(':').unwrap_or(("", layout));
    (
        left.split(',').map(str::trim).filter(|n| !n.is_empty()).collect(),
        right.split(',').map(str::trim).filter(|n| !n.is_empty()).collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_region_blurred_is_the_window_without_its_margin_and_its_corners() {
        assert_eq!(blur_rects(200, 100, 0, 0), [[0, 0, 200, 100]]);
        assert_eq!(blur_rects(200, 100, 30, 0), [[30, 30, 140, 40]]);
        assert_eq!(blur_rects(50, 100, 30, 8), Vec::<[u32; 4]>::new());
        let rects = blur_rects(200, 100, 30, 8);
        assert_eq!(rects[0], [30, 38, 140, 24]);
        assert_eq!(rects.len(), 1 + 2 * 8);
        for [x, y, w, h] in rects {
            // Each corner of each rectangle in the rounded box.
            for (px, py) in [(x, y), (x + w, y), (x, y + h), (x + w, y + h)] {
                let (dx, dy) = ((38.0 - px as f32).max(px as f32 - 162.0), (38.0 - py as f32).max(py as f32 - 62.0));
                assert!(dx.max(0.0).hypot(dy.max(0.0)) <= 8.001, "{px}, {py}");
            }
        }
    }

    #[test]
    fn the_buttons_take_their_places() {
        // Windows: 46 wide, against the right side.
        let layout = "icon:minimize,maximize,close";
        assert_eq!(button_x(layout, "close", 600.0, 46.0, 30.0, 0.0, 0.0), 554.0);
        assert_eq!(button_x(layout, "minimize", 600.0, 46.0, 30.0, 0.0, 0.0), 462.0);
        assert_eq!(button_x(layout, "icon", 600.0, 46.0, 30.0, 0.0, 0.0), 0.0);
        assert_eq!(buttons_width(layout, 46.0, 30.0, 0.0, 0.0), (30.0, 138.0));
        assert_eq!(without(layout, "icon"), ":minimize,maximize,close");
        // macOS: on the left, 12 wide, 8 between, 8 from the side.
        let layout = "close,minimize,maximize:";
        assert_eq!(button_x(layout, "close", 600.0, 12.0, 12.0, 8.0, 8.0), 8.0);
        assert_eq!(button_x(layout, "maximize", 600.0, 12.0, 12.0, 8.0, 8.0), 48.0);
        assert_eq!(buttons_width(layout, 12.0, 12.0, 8.0, 8.0), (60.0, 0.0));
        // GNOME: only close.
        assert_eq!(button_x(":close", "close", 600.0, 24.0, 24.0, 6.0, 10.0), 566.0);
        assert_eq!(button_x(":close", "minimize", 600.0, 24.0, 24.0, 6.0, 10.0), -1.0);
    }
}
