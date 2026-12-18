//! The window of the application, for the components that draw its frame
//! (`BorderlessWindow`).
//!
//! Without the feature `borderless`, the system keeps its frame: `BORDERLESS` is false and
//! the functions that need it do nothing. The feature needs the fork of miniquad which
//! adds them (`[patch.crates-io]`); without the fork, it doesn't compile.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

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
pub fn set_frame_extents(_margin: f32) {
    #[cfg(feature = "borderless")]
    {
        let m = _margin.round().max(0.0) as u32;
        native::set_frame_extents(m, m, m, m);
    }
}

/// Whether the window is maximized (false without the feature `borderless`).
pub fn maximized() -> bool {
    #[cfg(feature = "borderless")]
    return native::is_window_maximized();
    #[cfg(not(feature = "borderless"))]
    false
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
