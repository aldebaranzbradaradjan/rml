// Visual regression test runner for RML.
//
// Run:  cargo run --bin visual_tests
//       cargo run --bin visual_tests -- --update-golden   (regenerate references)
//       cargo run --bin visual_tests -- --save-actual     (export _actual + _diff for every test)
//
// Each test renders an RML scene into an offscreen 400×300 render-target,
// then either saves the PNG as the golden reference or pixel-diffs it against
// the stored reference and reports pass / fail.
//
// Golden PNGs live in tests/snapshots/. They are generated locally (`--update-golden`)
// and NOT committed (see .gitignore): rendering differs between GPUs/drivers, so
// references are only comparable on the machine that produced them.

use macroquad::prelude::*;
use rml_core::draw::{draw_childs, draw_root};
use rml_core::prelude::*;
use rml_macros::rml;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Config
// ---------------------------------------------------------------------------

const W: u32 = 400;
const H: u32 = 300;
const BG: Color = Color::new(0.12, 0.12, 0.12, 1.0); // dark background for contrast

/// Default tolerance for pure-geometry tests (must be pixel-perfect).
const GEO_TOLERANCE: f64 = 0.0001;
/// Tolerance for tests containing Text nodes: a small margin for glyph antialiasing.
/// It used to be 8 %, which hid the fact that goldens were compared upside down (see
/// `flip_vertically`); identical renders now give 0 %, and moving a single line break
/// already gives about 0.2 %.
const TEXT_TOLERANCE: f64 = 0.001;

fn conf() -> Conf {
    Conf {
        window_title: "RML Visual Tests".to_owned(),
        window_width: W as i32,
        window_height: H as i32,
        window_resizable: false,
        platform: miniquad::conf::Platform {
            linux_backend: miniquad::conf::LinuxBackend::WaylandWithX11Fallback,
            ..Default::default()
        },
        ..Default::default()
    }
}

fn snapshot_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots")
}

// ---------------------------------------------------------------------------
// Image utilities
// ---------------------------------------------------------------------------


/// Average per-channel absolute difference, normalised to [0, 1].
fn pixel_diff(a: &Image, b: &Image) -> f64 {
    if a.width != b.width || a.height != b.height {
        return 1.0;
    }
    let sum: u64 = a
        .bytes
        .iter()
        .zip(b.bytes.iter())
        .map(|(&p, &q)| (p as i32 - q as i32).unsigned_abs() as u64)
        .sum();
    sum as f64 / (a.bytes.len() as f64 * 255.0)
}

/// `Image::export_png` flips the rows (render-target data is stored bottom-up) and
/// `Image::from_file_with_format` doesn't flip them back: a golden read from disk must be
/// flipped to have the orientation of a capture.
fn flip_vertically(img: Image) -> Image {
    let row = img.width as usize * 4;
    let bytes = img.bytes.chunks_exact(row).rev().flatten().copied().collect();
    Image { bytes, width: img.width, height: img.height }
}

/// Save an amplified difference image (opaque, black where identical) to help diagnose
/// failures.
fn save_diff_image(a: &Image, b: &Image, path: &Path) {
    if a.width != b.width || a.height != b.height {
        return;
    }
    let bytes: Vec<u8> = a
        .bytes
        .chunks_exact(4)
        .zip(b.bytes.chunks_exact(4))
        .flat_map(|(p, q)| {
            let d = |i: usize| ((p[i] as i32 - q[i] as i32).unsigned_abs() * 8).min(255) as u8;
            [d(0), d(1), d(2), 255]
        })
        .collect();
    let diff = Image { bytes, width: a.width, height: a.height };
    diff.export_png(path.to_str().unwrap());
}

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

/// Render `root_id` and its subtree into an offscreen 400×300 texture, laid out by
/// `draw_childs` (all of it, at each call).
async fn capture(engine: &mut RmlEngine, root_id: &str) -> Image {
    render(|| draw_childs(engine, root_id, (0.0, 0.0))).await
}

/// Like [`capture`], with the whole tree drawn by `draw_root` in the 400×300 window: laid out
/// by `RmlEngine::layout`, which lays out only what changed since the previous frame.
async fn capture_root(engine: &mut RmlEngine) -> Image {
    render(|| draw_root(engine)).await
}

/// Draw with `draw` into an offscreen 400×300 texture.
///
/// The Camera2D zoom has a negative Y component which maps Y-down screen
/// coordinates onto the render-target and also compensates for OpenGL's
/// row-0-at-bottom convention, so `get_texture_data()` returns pixels in
/// correct top-to-bottom order without any extra flip.
/// The texture is read **before** `next_frame()` to avoid macroquad reusing
/// the GL texture object for the next frame.
/// `set_default_camera()` triggers a batcher flush so the render-target
/// texture already contains the draw output at that point.
async fn render(draw: impl FnOnce()) -> Image {
    let rt = render_target(W, H);
    set_camera(&Camera2D {
        zoom: vec2(2.0 / W as f32, -2.0 / H as f32),
        target: vec2(W as f32 / 2.0, H as f32 / 2.0),
        render_target: Some(rt.clone()),
        ..Default::default()
    });
    clear_background(BG);
    draw();
    // Switching back to the default camera flushes the batcher: all draw calls
    // above are now committed to the render-target's texture.
    set_default_camera();
    let image = rt.texture.get_texture_data();
    next_frame().await; // keep window alive; does NOT affect rt anymore
    image
}

// ---------------------------------------------------------------------------
// Test case type
// ---------------------------------------------------------------------------

struct Snap {
    name: &'static str,
    image: Image,
    /// Per-test tolerance; use GEO_TOLERANCE for geometry, TEXT_TOLERANCE for text.
    tolerance: f64,
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------

#[macroquad::main(conf)]
async fn main() {
    let update_golden = std::env::args().any(|a| a == "--update-golden");
    let save_actual = std::env::args().any(|a| a == "--save-actual");
    std::fs::create_dir_all(snapshot_dir()).unwrap();

    let mut snaps: Vec<Snap> = Vec::new();

    // -----------------------------------------------------------------------
    // Scene 1 – basic_rectangle
    // A single blue rectangle: validates Rectangle rendering and color.
    // -----------------------------------------------------------------------
    {
        let mut engine = rml!(
            Node {
                id: scene
                Rectangle {
                    id: rect
                    x: 50
                    y: 50
                    width: 300
                    height: 200
                    color: { BLUE }
                }
            }
        );
        snaps.push(Snap {
            name: "basic_rectangle",
            image: capture(&mut engine, "scene").await,
            tolerance: GEO_TOLERANCE,
        });
    }

    // -----------------------------------------------------------------------
    // Scene 2 – three_colored_rectangles
    // Red / Green / Blue rectangles side by side: validates multiple children.
    // -----------------------------------------------------------------------
    {
        let mut engine = rml!(
            Node {
                id: scene
                Rectangle {
                    id: r1
                    x: 10
                    y: 100
                    width: 110
                    height: 100
                    color: { RED }
                }
                Rectangle {
                    id: r2
                    x: 145
                    y: 100
                    width: 110
                    height: 100
                    color: { GREEN }
                }
                Rectangle {
                    id: r3
                    x: 280
                    y: 100
                    width: 110
                    height: 100
                    color: { BLUE }
                }
            }
        );
        snaps.push(Snap {
            name: "three_colored_rectangles",
            image: capture(&mut engine, "scene").await,
            tolerance: GEO_TOLERANCE,
        });
    }

    // -----------------------------------------------------------------------
    // Scene 3 – text_rendering
    // Text node with a string: validates font rendering pipeline.
    // -----------------------------------------------------------------------
    {
        let mut engine = rml!(
            Node {
                id: scene
                Text {
                    id: lbl
                    x: 20
                    y: 80
                    text: "Hello, RML!"
                    font_size: 36
                }
            }
        );
        snaps.push(Snap {
            name: "text_rendering",
            image: capture(&mut engine, "scene").await,
            tolerance: TEXT_TOLERANCE,
        });
    }

    // -----------------------------------------------------------------------
    // Scene 4 – text_number_binding
    // Text whose content is a reactive binding to a number property.
    // Validates that AbstractValue::Number renders via Display as "0".
    // -----------------------------------------------------------------------
    {
        let mut engine = rml!(
            Node {
                id: scene
                Rectangle {
                    id: box1
                    x: 50
                    y: 80
                    width: 300
                    height: 80
                    number counter: 0
                    color: { DARKGRAY }
                    Text {
                        id: lbl
                        anchors: center
                        text: { $.box1.counter }
                        font_size: 40
                        color: { WHITE }
                    }
                }
            }
        );
        snaps.push(Snap {
            name: "text_number_binding_initial",
            image: capture(&mut engine, "scene").await,
            tolerance: TEXT_TOLERANCE,
        });
    }

    // -----------------------------------------------------------------------
    // Scene 5 – counter_after_click
    // Same scene as 4, but after clicking the MouseArea the counter becomes 1.
    // Validates on_click callback + reactive binding propagation into text.
    // -----------------------------------------------------------------------
    {
        let mut engine = rml!(
            Node {
                id: scene
                Rectangle {
                    id: box2
                    x: 50
                    y: 80
                    width: 300
                    height: 80
                    number counter: 0
                    color: { DARKGRAY }
                    Text {
                        id: lbl2
                        anchors: center
                        text: { $.box2.counter }
                        font_size: 40
                        color: { WHITE }
                    }
                    MouseArea {
                        id: ma
                        anchors: fill
                        on_click: { $.box2.counter += 1.0 }
                    }
                }
            }
        );
        engine.fire_click_on_node("ma");
        engine.run_callbacks(); // propagate counter → text binding
        snaps.push(Snap {
            name: "counter_after_click",
            image: capture(&mut engine, "scene").await,
            tolerance: TEXT_TOLERANCE,
        });
    }

    // -----------------------------------------------------------------------
    // Scene 6 – counter_three_clicks
    // Counter incremented three times → shows 3.
    // Validates that on_click can be fired multiple times reliably.
    // -----------------------------------------------------------------------
    {
        let mut engine = rml!(
            Node {
                id: scene
                Rectangle {
                    id: box3
                    x: 50
                    y: 80
                    width: 300
                    height: 80
                    number counter: 0
                    color: { DARKBLUE }
                    Text {
                        id: lbl3
                        anchors: center
                        text: { $.box3.counter }
                        font_size: 40
                        color: { WHITE }
                    }
                    MouseArea {
                        id: ma3
                        anchors: fill
                        on_click: { $.box3.counter += 1.0 }
                    }
                }
            }
        );
        engine.fire_click_on_node("ma3");
        engine.fire_click_on_node("ma3");
        engine.fire_click_on_node("ma3");
        engine.run_callbacks();
        snaps.push(Snap {
            name: "counter_three_clicks",
            image: capture(&mut engine, "scene").await,
            tolerance: TEXT_TOLERANCE,
        });
    }

    // -----------------------------------------------------------------------
    // Scene 7 – bool_visibility
    // Two rectangles: one visible (bool visible: true) one invisible (false).
    // Validates that the `visible` property hides nodes in draw_childs.
    // -----------------------------------------------------------------------
    {
        let mut engine = rml!(
            Node {
                id: scene
                Rectangle {
                    id: shown
                    x: 50
                    y: 100
                    width: 130
                    height: 100
                    color: { GREEN }
                    visible: true
                }
                Rectangle {
                    id: hidden
                    x: 220
                    y: 100
                    width: 130
                    height: 100
                    color: { RED }
                    visible: false
                }
            }
        );
        snaps.push(Snap {
            name: "bool_visibility",
            image: capture(&mut engine, "scene").await,
            tolerance: GEO_TOLERANCE,
        });
    }

    // -----------------------------------------------------------------------
    // Scene 8 – reactive_binding_propagation
    // Rectangle B's color binding depends on a bool flag on rectangle A.
    // Toggling the flag should change B's color; we render after the toggle.
    // -----------------------------------------------------------------------
    {
        let mut engine = rml!(
            Node {
                id: scene
                Rectangle {
                    id: src
                    x: 10
                    y: 100
                    width: 100
                    height: 100
                    bool flag: false
                    color: { GRAY }
                }
                Rectangle {
                    id: dst
                    x: 130
                    y: 100
                    width: 100
                    height: 100
                    color: {
                        if $.src.flag { YELLOW } else { PURPLE }
                    }
                }
                MouseArea {
                    id: toggle_ma
                    x: 10
                    y: 100
                    width: 100
                    height: 100
                    on_click: { $.src.flag = true }
                }
            }
        );

        // Before toggle: dst should be PURPLE
        snaps.push(Snap {
            name: "reactive_binding_initial",
            image: capture(&mut engine, "scene").await,
            tolerance: GEO_TOLERANCE,
        });

        // After toggle: dst should be YELLOW
        engine.fire_click_on_node("toggle_ma");
        engine.run_callbacks();
        snaps.push(Snap {
            name: "reactive_binding_after_toggle",
            image: capture(&mut engine, "scene").await,
            tolerance: GEO_TOLERANCE,
        });
    }

    // -----------------------------------------------------------------------
    // Scene 9 – nested_rectangles
    // Nested rectangles using explicit child offsets.
    // Validates that children are drawn at parent + child offset.
    // -----------------------------------------------------------------------
    {
        let mut engine = rml!(
            Node {
                id: scene
                Rectangle {
                    id: outer
                    x: 40
                    y: 40
                    width: 320
                    height: 220
                    color: { DARKBLUE }
                    Rectangle {
                        id: inner
                        x: 40
                        y: 40
                        width: 240
                        height: 140
                        color: { SKYBLUE }
                        Rectangle {
                            id: core
                            x: 40
                            y: 40
                            width: 160
                            height: 60
                            color: { WHITE }
                        }
                    }
                }
            }
        );
        snaps.push(Snap {
            name: "nested_rectangles",
            image: capture(&mut engine, "scene").await,
            tolerance: GEO_TOLERANCE,
        });
    }

    // -----------------------------------------------------------------------
    // Scene 10 – string_setter_in_callback
    // A text node whose string property is updated by an on_click callback.
    // Validates that string setters reach the draw pipeline.
    // -----------------------------------------------------------------------
    {
        let mut engine = rml!(
            Node {
                id: scene
                Rectangle {
                    id: bg
                    x: 50
                    y: 100
                    width: 300
                    height: 80
                    color: { DARKGRAY }
                    string label: "initial"
                    Text {
                        id: msg
                        anchors: center
                        text: { $.bg.label }
                        font_size: 24
                        color: { WHITE }
                    }
                    MouseArea {
                        id: click_ma
                        anchors: fill
                        on_click: { $.bg.label = "clicked!".to_string() }
                    }
                }
            }
        );

        // initial state
        snaps.push(Snap {
            name: "string_setter_initial",
            image: capture(&mut engine, "scene").await,
            tolerance: TEXT_TOLERANCE,
        });

        // after click
        engine.fire_click_on_node("click_ma");
        engine.run_callbacks();
        snaps.push(Snap {
            name: "string_setter_after_click",
            image: capture(&mut engine, "scene").await,
            tolerance: TEXT_TOLERANCE,
        });
    }

    // -----------------------------------------------------------------------
    // Scene 11 – function_call_visual
    // Simple-name function modifies a property; result is visible in render.
    // -----------------------------------------------------------------------
    {
        let mut engine = rml!(
            Node {
                id: scene

                fn set_orange() {
                    $.color_box.color = ORANGE
                }

                Rectangle {
                    id: color_box
                    x: 100
                    y: 100
                    width: 200
                    height: 100
                    color: { GRAY }
                    MouseArea {
                        id: fn_ma
                        anchors: fill
                        on_click: { $.scene.set_orange() }
                    }
                }
            }
        );

        snaps.push(Snap {
            name: "function_call_initial",
            image: capture(&mut engine, "scene").await,
            tolerance: GEO_TOLERANCE,
        });

        engine.fire_click_on_node("fn_ma");
        snaps.push(Snap {
            name: "function_call_after_click",
            image: capture(&mut engine, "scene").await,
            tolerance: GEO_TOLERANCE,
        });
    }

    // -----------------------------------------------------------------------
    // Scene – rounded_rect_translucent
    // Translucent rounded rectangles must be blended once everywhere (no darker
    // overlaps), and a radius larger than half the height is clamped.
    // -----------------------------------------------------------------------
    {
        let mut engine = rml!(
            Node {
                id: scene
                Rectangle {
                    id: rr1
                    x: 30
                    y: 30
                    width: 340
                    height: 110
                    radius: 30
                    color: rgba(255, 255, 255, 128)
                }
                Rectangle {
                    id: rr2
                    x: 30
                    y: 170
                    width: 340
                    height: 100
                    radius: 200
                    color: rgba(80, 160, 255, 255)
                }
            }
        );
        snaps.push(Snap {
            name: "rounded_rect_translucent",
            image: capture(&mut engine, "scene").await,
            tolerance: GEO_TOLERANCE,
        });
    }

    // -----------------------------------------------------------------------
    // Scene – rounded_rect_border
    // Rounded rectangles with a border, drawn by a shader with smoothed corners:
    // a transparent fill shows what is behind it (not the border color), a
    // circle, and a box at half pixels whose straight sides stay on the pixels
    // a rectangle covers.
    // -----------------------------------------------------------------------
    {
        let mut engine = rml!(
            Node {
                id: scene
                Rectangle {
                    id: behind
                    x: 20
                    y: 20
                    width: 360
                    height: 40
                    color: rgba(200, 40, 40, 255)
                }
                Rectangle {
                    id: outline
                    x: 40
                    y: 30
                    width: 200
                    height: 100
                    radius: 16
                    border_width: 3
                    border_color: rgba(255, 200, 0, 255)
                    color: rgba(255, 255, 255, 0)
                }
                Rectangle {
                    id: circle
                    x: 270
                    y: 40
                    width: 90
                    height: 90
                    radius: 45
                    border_width: 2
                    border_color: rgba(255, 255, 255, 255)
                    color: rgba(60, 120, 220, 255)
                }
                Rectangle {
                    id: half_pixels
                    x: 40.5
                    y: 170.5
                    width: 320
                    height: 90
                    radius: 12
                    border_width: 1
                    border_color: rgba(0, 0, 0, 255)
                    color: rgba(255, 255, 255, 160)
                }
            }
        );
        snaps.push(Snap {
            name: "rounded_rect_border",
            image: capture(&mut engine, "scene").await,
            tolerance: GEO_TOLERANCE,
        });
    }

    // -----------------------------------------------------------------------
    // Scene – polyline
    // Lines through points, antialiased: a curve filled under it (an area
    // chart), a line with a gap where a value is missing, a sharp corner cut by
    // the miter limit, a line thinner than a pixel, and one in a rounded clip.
    // -----------------------------------------------------------------------
    {
        let mut engine = rml!(
            Node {
                id: scene
                Polyline {
                    id: area
                    x: 20  y: 20  width: 360  height: 100
                    points: "0,80 60,40 120,60 180,10 240,50 300,30 360,70"
                    line_width: 3
                    color: rgba(80, 160, 255, 255)
                    fill_color: rgba(80, 160, 255, 80)
                }
                Polyline {
                    id: gap
                    x: 20  y: 140  width: 170  height: 60
                    points: "0,50 40,10 80,40 - 120,20 170,50"
                    line_width: 2
                    color: rgba(255, 200, 0, 255)
                }
                Polyline {
                    id: sharp
                    x: 210  y: 140  width: 170  height: 60
                    points: "0,55 85,5 170,55"
                    line_width: 6
                    color: rgba(255, 90, 90, 255)
                }
                Polyline {
                    id: thin
                    x: 20  y: 220  width: 170  height: 60
                    points: "0,60 170,0"
                    line_width: 0.5
                    color: rgba(255, 255, 255, 255)
                }
                Rectangle {
                    id: rounded
                    x: 210  y: 220  width: 170  height: 60
                    radius: 12
                    clip: true
                    color: rgba(50, 50, 70, 255)
                    Polyline {
                        id: clipped
                        anchors: fill
                        points: "-10,50 60,0 120,60 180,10"
                        line_width: 4
                        color: rgba(120, 230, 120, 255)
                        fill_color: rgba(120, 230, 120, 255)
                    }
                }
            }
        );
        snaps.push(Snap {
            name: "polyline",
            image: capture(&mut engine, "scene").await,
            tolerance: GEO_TOLERANCE,
        });
    }

    // -----------------------------------------------------------------------
    // Scene – blur
    // What is under a Rectangle blurred: over the nodes, in a rounded clip, over
    // a translucent node only (its alpha is blurred too); and a layer blurred.
    // -----------------------------------------------------------------------
    {
        let mut engine = rml!(
            Node {
                id: scene
                Rectangle { x: 20  y: 20  width: 170  height: 110  color: rgba(230, 60, 60, 255) }
                Rectangle { x: 70  y: 60  width: 60  height: 110  color: rgba(250, 200, 40, 255) }
                Rectangle { x: 40  y: 40  width: 130  height: 110  radius: 20  backdrop_blur: 16  color: rgba(255, 255, 255, 40) }
                Rectangle {
                    x: 210  y: 20  width: 170  height: 110
                    radius: 30
                    clip: true
                    color: rgba(50, 90, 220, 255)
                    Rectangle { x: 60  width: 40  height: 110  color: rgba(250, 200, 40, 255) }
                    Rectangle { y: 50  width: 170  height: 60  backdrop_blur: 16  color: rgba(0, 0, 0, 0) }
                }
                Rectangle { x: 20  y: 200  width: 90  height: 80  color: rgba(80, 220, 120, 128) }
                Rectangle { x: 60  y: 180  width: 120  height: 80  backdrop_blur: 16  color: rgba(0, 0, 0, 0) }
                Node {
                    x: 230  y: 180  width: 130  height: 80
                    layer: true
                    layer_blur: 12
                    Rectangle { anchors: fill  radius: 14  color: rgba(80, 160, 255, 255) }
                    Rectangle { x: 45  y: 20  width: 40  height: 40  radius: 20  cut: true }
                }
            }
        );
        snaps.push(Snap {
            name: "blur",
            image: capture(&mut engine, "scene").await,
            tolerance: GEO_TOLERANCE,
        });
    }

    // -----------------------------------------------------------------------
    // Scene – nested_clip
    // A clipped node inside a clipped node: the content drawn after the inner
    // clipped node must still be clipped by the outer one.
    // -----------------------------------------------------------------------
    {
        let mut engine = rml!(
            Node {
                id: scene
                Rectangle {
                    id: outer
                    x: 50
                    y: 50
                    width: 300
                    height: 150
                    clip: true
                    color: rgba(60, 60, 60, 255)
                    Rectangle {
                        id: inner
                        x: 20
                        y: 20
                        width: 100
                        height: 60
                        clip: true
                        color: rgba(0, 120, 0, 255)
                        Rectangle {
                            id: inner_child
                            x: 50
                            y: 30
                            width: 400
                            height: 400
                            color: rgba(0, 220, 0, 255)
                        }
                    }
                    Rectangle {
                        id: after_inner
                        x: 200
                        y: 100
                        width: 400
                        height: 400
                        color: rgba(220, 60, 60, 255)
                    }
                }
            }
        );
        snaps.push(Snap {
            name: "nested_clip",
            image: capture(&mut engine, "scene").await,
            tolerance: GEO_TOLERANCE,
        });
    }

    // -----------------------------------------------------------------------
    // Scene – multiline_text
    // `\n` starts a new line; a long text wraps to the node width.
    // -----------------------------------------------------------------------
    {
        let mut engine = rml!(
            Node {
                id: scene
                Text {
                    id: t1
                    x: 20
                    y: 20
                    width: 360
                    text: "first line\nsecond line"
                    font_size: 20
                    color: WHITE
                }
                Text {
                    id: t2
                    x: 20
                    y: 120
                    width: 200
                    text: "a longer sentence that has to wrap on several lines"
                    font_size: 20
                    color: WHITE
                }
            }
        );
        snaps.push(Snap {
            name: "multiline_text",
            image: capture(&mut engine, "scene").await,
            tolerance: TEXT_TOLERANCE,
        });
    }

    // -----------------------------------------------------------------------
    // Scene – overlay_shown_later
    // Drawn by `draw_root`, whose layout lays out only what changed: an overlay
    // hidden in the first frame, then shown, has its text broken into lines and
    // drawn.
    // -----------------------------------------------------------------------
    {
        let mut engine = rml!(
            Node {
                id: scene
                Rectangle {
                    id: popup
                    x: 50
                    y: 100
                    width: 300
                    height: 100
                    z_index: 1
                    visible: false
                    color: rgba(230, 230, 230, 255)
                    Text {
                        anchors: center
                        font_size: 24
                        text: "shown later"
                        color: BLACK
                    }
                }
            }
        );
        capture_root(&mut engine).await;
        engine.set_property_of_node("popup", "visible", AbstractValue::Bool(true));
        snaps.push(Snap {
            name: "overlay_shown_later",
            image: capture_root(&mut engine).await,
            tolerance: TEXT_TOLERANCE,
        });
    }

    // -----------------------------------------------------------------------
    // Shadows: blurred, sharp, grown, under a translucent box (not seen through it), in a clip
    // and of an overlay.
    // -----------------------------------------------------------------------
    {
        let mut engine = rml!(
            Node {
                id: scene
                Rectangle {
                    width: 400
                    height: 300
                    color: "#eff1f5"
                }
                Rectangle {
                    x: 30  y: 30  width: 90  height: 70
                    radius: 10
                    shadow_blur: 20
                    shadow_y: 6
                }
                Rectangle {
                    x: 155  y: 30  width: 90  height: 70
                    shadow_x: 8
                    shadow_y: 8
                    shadow_color: "#4a90d9"
                }
                Rectangle {
                    x: 280  y: 30  width: 90  height: 70
                    radius: 35
                    shadow_blur: 12
                    shadow_spread: 6
                    shadow_color: "#d9444480"
                }
                Rectangle {
                    x: 30  y: 170  width: 90  height: 70
                    radius: 10
                    color: "#4a90d940"
                    shadow_blur: 24
                    shadow_color: "#000000c0"
                }
                Rectangle {
                    x: 155  y: 170  width: 90  height: 70
                    color: "#ffffff"
                    clip: true
                    Rectangle {
                        x: 45  y: 35  width: 90  height: 70
                        shadow_blur: 20
                        shadow_color: "#000000c0"
                    }
                }
                Rectangle {
                    x: 280  y: 170  width: 90  height: 70
                    z_index: 1
                    radius: 6
                    opacity: 0.5
                    border_width: 1
                    border_color: "#d1d3dc"
                    shadow_blur: 30
                    shadow_y: 10
                    shadow_color: "#000000a0"
                }
            }
        );
        snaps.push(Snap {
            name: "shadows",
            image: capture(&mut engine, "scene").await,
            tolerance: TEXT_TOLERANCE,
        });
    }

    // -----------------------------------------------------------------------
    // Compare or save snapshots
    // -----------------------------------------------------------------------

    let mut passed = 0usize;
    let mut failed = 0usize;
    let mut generated = 0usize;

    for snap in &snaps {
        let golden_path = snapshot_dir().join(format!("{}.png", snap.name));

        if update_golden || !golden_path.exists() {
            snap.image.export_png(golden_path.to_str().unwrap());
            println!("[GOLDEN] {}", snap.name);
            generated += 1;
        } else {
            let golden_bytes = match std::fs::read(&golden_path) {
                Ok(b) => b,
                Err(e) => {
                    println!("[ERROR]  {} — could not read golden: {}", snap.name, e);
                    failed += 1;
                    continue;
                }
            };
            match Image::from_file_with_format(&golden_bytes, None).map(flip_vertically) {
                Ok(golden) => {
                    let diff = pixel_diff(&snap.image, &golden);
                    if diff <= snap.tolerance {
                        println!("[PASS]   {} (diff: {:.4}%)", snap.name, diff * 100.0);
                        passed += 1;
                    } else {
                        println!("[FAIL]   {} (diff: {:.4}%)", snap.name, diff * 100.0);
                        failed += 1;
                    }
                    if save_actual || diff > snap.tolerance {
                        let actual = snapshot_dir().join(format!("{}_actual.png", snap.name));
                        let diff_p = snapshot_dir().join(format!("{}_diff.png", snap.name));
                        snap.image.export_png(actual.to_str().unwrap());
                        save_diff_image(&snap.image, &golden, &diff_p);
                    }
                }
                Err(e) => {
                    println!("[ERROR]  {} — could not decode golden: {}", snap.name, e);
                    failed += 1;
                }
            }
        }
    }

    println!(
        "\n{} passed  {}  {}",
        passed,
        if failed > 0 { format!("{} FAILED", failed) } else { "0 failed".to_string() },
        if generated > 0 { format!("({} golden images generated)", generated) } else { String::new() }
    );

    std::process::exit(if failed > 0 { 1 } else { 0 });
}
