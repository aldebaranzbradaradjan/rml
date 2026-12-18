//! Drawing: the nodes laid out by [`RmlEngine::layout`], with the geometry and the text
//! lines it computed, in the order of the paint list ([`crate::paint_list`]).

use crate::arena::NodeId;
use crate::layout::{Geometry, TextLines};
use crate::names::names;
use crate::paint_list::PaintOp;
use crate::timing::Stopwatch;
use crate::{ItemTypeEnum, RmlEngine};
use macroquad::miniquad::{BlendFactor, BlendState, BlendValue, Equation};
use macroquad::prelude::*;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;

/// Lay out the tree in the window ([`RmlEngine::layout`]), then draw it.
pub fn draw_root(engine: &mut RmlEngine) {
    // Left non-empty only if a previous frame was interrupted.
    engine.clip_stack.clear();
    // The window shows what is under it where nothing is drawn (`BorderlessWindow`): the
    // root isn't painted, its children are.
    let transparent = crate::window::transparent();
    if transparent {
        // macroquad cleared the window in black
        clear_background(Color::from_rgba(0, 0, 0, 0));
    }

    let layout = Stopwatch::start();
    engine.set_draw_dpi(screen_dpi_scale());
    engine.layout(miniquad::window::screen_size());
    layout.add_to(&mut engine.t_layout);

    let Some(root) = engine.get_root_node_id() else {
        return;
    };
    let g = draw_box(engine, root);
    let color = faded(engine.color_of(root, names().color, RED), engine.opacity_of(root));
    let mut painter = Painter::new();
    if !transparent {
        draw_rectangle(g.x, g.y, g.width, g.height, color);
    }

    engine.refresh_paint_list();
    let (overlays, end) = (engine.paint.overlays_start, engine.paint.ops.len());
    // Drawing runs no user code: the list doesn't change while it is drawn.
    let pass1 = Stopwatch::start();
    for i in 0..overlays {
        paint_op(engine, engine.paint.ops[i], &mut painter);
    }
    pass1.add_to(&mut engine.t_draw_pass1);
    let pass2 = Stopwatch::start();
    for i in overlays..end {
        paint_op(engine, engine.paint.ops[i], &mut painter);
    }
    pass2.add_to(&mut engine.t_draw_pass2);
    painter.finish();
    engine.publish_drive_state();
}

/// Lay out the children of `node_id` as if it were at `parent_pos`, then draw them (the
/// node itself is neither laid out nor drawn).
pub fn draw_childs(engine: &mut RmlEngine, node_id: &str, parent_pos: (f32, f32)) {
    let Some(&nid) = engine.arena.id_to_node_id.get(node_id) else {
        return;
    };
    engine.set_draw_dpi(screen_dpi_scale());
    engine.layout_subtree(nid, parent_pos);
    let mut ops = Vec::new();
    let mut opacity = 1.0;
    let mut above = Some(nid);
    while let Some(id) = above {
        opacity *= engine.opacity_of(id);
        above = engine.arena.get_node(id).and_then(|node| node.parent);
    }
    engine.paint_ops(nid, opacity, false, &mut ops);
    engine.paint_ops(nid, opacity, true, &mut ops);
    let mut painter = Painter::new();
    for op in ops {
        paint_op(engine, op, &mut painter);
    }
    painter.finish();
}

/// The state of a drawing from one step to the next.
struct Painter {
    /// The rounded clips being drawn, the innermost last.
    rounded_clips: Vec<RoundedClip>,
    /// The material in use. It is switched only when it changes: what follows with the same
    /// one goes in the same draw call, and macroquad isn't called before each text.
    material: InUse,
    /// The window is transparent ([`crate::window::transparent`]): what the compositor shows
    /// behind it depends on the alpha drawn, which macroquad's material gets wrong.
    transparent: bool,
}

/// The materials of the drawing.
#[derive(Clone, Copy, PartialEq)]
enum InUse {
    /// Macroquad's, for the shapes, the texts and the textures in the window.
    Macroquad,
    /// The same drawing in the texture of a rounded clip, or in a transparent window
    /// ([`TEXTURE_SHAPES`]).
    TextureShapes,
    RoundedRect,
    Shadow,
}

impl Painter {
    /// Start drawing, with macroquad's material.
    fn new() -> Self {
        gl_use_default_material();
        let transparent = crate::window::transparent();
        Self { rounded_clips: Vec::new(), material: InUse::Macroquad, transparent }
    }

    /// End the drawing: macroquad's material again, for what the application draws after.
    fn finish(self) {
        gl_use_default_material();
    }

    /// Draw shapes, texts and textures from now on.
    fn use_shapes_material(&mut self) {
        let in_window = self.rounded_clips.is_empty() && !self.transparent;
        let wanted = if in_window { InUse::Macroquad } else { InUse::TextureShapes };
        if self.material == wanted {
            return;
        }
        self.material = wanted;
        if wanted == InUse::Macroquad {
            gl_use_default_material();
        } else {
            gl_use_material(TEXTURE_SHAPES.get_or_init(|| {
                load_blended_material(TEXTURED_VERTEX, TEXTURED_FRAGMENT, Vec::new())
            }));
        }
    }

    /// Clip the drawing to the top of the engine's clip stack (window pixels): moved into the
    /// render target, when drawing into one.
    fn apply_scissor(&self, engine: &RmlEngine) {
        let (left, top) = self.rounded_clips.last().map_or((0, 0), |clip| clip.origin);
        set_scissor(engine.clip_stack.last().map(|&(x, y, w, h)| (x - left, y - top, w, h)));
    }
}

/// A rounded clip being drawn: its render target, and the clips around it (put aside while
/// drawing into the target).
struct RoundedClip {
    target: RenderTarget,
    /// Where the target is in the window, in pixels.
    origin: (i32, i32),
    clips: Vec<(i32, i32, i32, i32)>,
}

/// Do a step of the paint list.
fn paint_op(engine: &mut RmlEngine, op: PaintOp, painter: &mut Painter) {
    match op {
        PaintOp::Node(nid, opacity) => {
            if let Some(node) = engine.arena.get_node(nid) {
                let (kind, g) = (node.node_type, node.draw_box);
                if opacity > 0.0 {
                    paint_node(engine, nid, kind, g, opacity, painter);
                }
            }
        }
        PaintOp::Clip(nid) => {
            // The pixels the node's box covers when drawn.
            let dpi = screen_dpi_scale();
            let g = draw_box(engine, nid).on_pixels(dpi);
            let pixels = |v: f32| (v * dpi).round() as i32;
            push_scissor(engine, (pixels(g.x), pixels(g.y), pixels(g.width).max(0), pixels(g.height).max(0)));
            painter.apply_scissor(engine);
        }
        PaintOp::EndClip => {
            engine.clip_stack.pop();
            painter.apply_scissor(engine);
        }
        PaintOp::RoundedClip(nid) => {
            painter.use_shapes_material();
            let clip = begin_rounded_clip(engine, nid);
            painter.rounded_clips.push(clip);
        }
        PaintOp::EndRoundedClip(nid) => {
            painter.use_shapes_material();
            if let Some(clip) = painter.rounded_clips.pop() {
                end_rounded_clip(engine, nid, clip, painter);
                painter.material = InUse::Macroquad;
            }
        }
    }
}

/// Where `nid` is drawn (see [`crate::layout`]).
fn draw_box(engine: &RmlEngine, nid: NodeId) -> Geometry {
    engine.arena.get_node(nid).map(|n| n.draw_box).unwrap_or_default()
}

/// `color` seen through by `opacity` (0: not drawn, 1: as it is).
fn faded(color: Color, opacity: f32) -> Color {
    Color { a: color.a * opacity, ..color }
}

/// Draw the node itself (not its children). The rectangles with rounded corners have their
/// own material, the rest macroquad's. `opacity`: of the node with its ancestors.
fn paint_node(engine: &RmlEngine, nid: NodeId, kind: ItemTypeEnum, g: Geometry, opacity: f32, painter: &mut Painter) {
    let n = names();
    let color_of = |name, default| faded(engine.color_of(nid, name, default), opacity);
    let Geometry { x, y, width, height } = g;
    match kind {
        ItemTypeEnum::Rectangle => {
            let color = color_of(n.color, WHITE);
            let radius = engine.number_of(nid, n.radius, 0.0);
            let border_width = engine.number_of(nid, n.border_width, 0.0);
            let border = (border_width > 0.0).then(|| {
                (border_width, color_of(n.border_color, Color::from_rgba(0, 0, 0, 255)))
            });
            if let Some(shadow) = shadow_of(engine, nid, opacity) {
                // What is under the box shows through it.
                let see_through = color.a < 1.0 || border.is_some_and(|(_, color)| color.a < 1.0);
                draw_shadow(g, radius, &shadow, see_through, painter);
            }
            if radius > 0.0 {
                draw_rounded_rect(g, radius, border, color, painter);
            } else {
                painter.use_shapes_material();
                draw_rectangle(x, y, width, height, color);
                if let Some((border_width, border_color)) = border {
                    draw_rectangle_lines(x, y, width, height, border_width, border_color);
                }
            }
        }
        ItemTypeEnum::Text => {
            let Some(cache) = engine.arena.get_node(nid).and_then(|node| node.text.as_deref()) else {
                return;
            };
            // Not laid out yet (created by a binding of a layout loop): drawn next frame.
            let Some(lines) = cache.lines.as_ref() else {
                return;
            };
            let params = TextParams {
                font: engine.get_effective_font(&cache.font),
                font_size: lines.draw_size,
                font_scale: lines.scale,
                color: color_of(n.color, WHITE),
                ..Default::default()
            };
            painter.use_shapes_material();
            paint_text(lines, x, y, &params);
        }
        ItemTypeEnum::TextInput => {
            // Pure functional node — no rendering. All visuals live in the wrapping component.
        }
        ItemTypeEnum::MouseArea => {
            if engine.bool_of(nid, n.debug, false) {
                let debug_color = color_of(n.debug_color, Color::from_rgba(255, 0, 0, 50));
                painter.use_shapes_material();
                draw_rectangle(x, y, width, height, debug_color);
            }
        }
        ItemTypeEnum::Texture => {
            let texture_name = engine.str_of(nid, n.source).unwrap_or_default();
            let keep_aspect_ratio = engine.bool_of(nid, n.keep_aspect_ratio, false);
            let (mut tw, mut th, mut tx, mut ty) = (width, height, x, y);
            if keep_aspect_ratio {
                tw = tw.min(th); th = tw;
                tx += (width - tw) / 2.0; ty += (height - th) / 2.0;
            }
            if let Some(texture) = engine.get_texture(&texture_name) {
                painter.use_shapes_material();
                draw_texture_ex(texture, tx, ty, faded(WHITE, opacity), DrawTextureParams { dest_size: Some(Vec2::new(tw, th)), ..Default::default() });
            }
        }
        _ => {}
    }
}

/// Draw the lines of a Text at (`x`, `y`), on whole device pixels, each character on its own,
/// advanced by its width. Each one is put on a whole pixel too: between two, the texture of
/// its glyph would be interpolated, and blurred. Not in super mode, where the glyph is drawn
/// at twice the size and half the scale: interpolated anyway, for an even spacing. (Without
/// kerning, which macroquad draws but doesn't measure: the caret of a TextField would be off.)
fn paint_text(lines: &TextLines, x: f32, y: f32, params: &TextParams) {
    let dpi = screen_dpi_scale();
    let snap = |v: f32| (v * dpi).round() / dpi;
    let sx = snap(x);
    let mut buf = [0u8; 4];
    for (i, line) in lines.lines.iter().enumerate() {
        let ly = snap(y + lines.baseline + (i as f32 * lines.step));
        let mut cx = sx;
        for (ch, advance) in line.text.chars().zip(&line.advances) {
            let at = if lines.super_mode() { cx } else { snap(cx) };
            draw_text_ex(&*ch.encode_utf8(&mut buf), at, ly, params.clone());
            cx += advance;
        }
    }
}

/// Start drawing the children of a node with `clip` and a `radius` into a texture
/// ([`PaintOp::RoundedClip`]).
fn begin_rounded_clip(engine: &mut RmlEngine, nid: NodeId) -> RoundedClip {
    // The pixels of the node's box, as its rounded rectangle covers them: a texel per pixel.
    let dpi = screen_dpi_scale();
    let Geometry { x, y, width, height } = draw_box(engine, nid).on_pixels(dpi);
    let rt_w = ((width * dpi).round() as u32).max(1);
    let rt_h = ((height * dpi).round() as u32).max(1);
    let str_id = engine.arena.get_node(nid).map(|n| n.id.clone()).unwrap_or_default();
    let target = engine.get_or_create_clip_render_target(&str_id, rt_w, rt_h);
    // The size of the texture: the box's, or a pixel when the box covers none.
    let (width, height) = (rt_w as f32 / dpi, rt_h as f32 / dpi);
    push_camera_state();
    set_camera(&Camera2D {
        render_target: Some(target.clone()),
        zoom: vec2(2.0 / width, -2.0 / height),
        target: vec2(x + width / 2.0, y + height / 2.0),
        ..Default::default()
    });
    // The clips around the node apply to the texture, once drawn in the window.
    let clips = std::mem::take(&mut engine.clip_stack);
    set_scissor(None);
    clear_background(Color::from_rgba(0, 0, 0, 0));
    let origin = ((x * dpi).round() as i32, (y * dpi).round() as i32);
    RoundedClip { target, origin, clips }
}

/// Draw the texture of a rounded clip in the node's box, with rounded corners
/// ([`PaintOp::EndRoundedClip`]).
fn end_rounded_clip(engine: &mut RmlEngine, nid: NodeId, clip: RoundedClip, painter: &Painter) {
    let Geometry { x, y, width, height } = draw_box(engine, nid).on_pixels(screen_dpi_scale());
    let radius = engine.number_of(nid, names().radius, 0.0);
    pop_camera_state();
    engine.clip_stack = clip.clips;
    painter.apply_scissor(engine);
    let material = ROUNDED_CLIP.get_or_init(|| {
        let uniforms = vec![
            UniformDesc::new("u_size", UniformType::Float2),
            UniformDesc::new("u_radius", UniformType::Float1),
        ];
        // What was blended over the transparent texture is already multiplied by its alpha.
        load_premultiplied_material(TEXTURED_VERTEX, ROUNDED_CLIP_FRAGMENT, uniforms)
    });
    material.set_uniform("u_size", (width, height));
    material.set_uniform("u_radius", radius);
    gl_use_material(material);
    draw_texture_ex(&clip.target.texture, x, y, WHITE,
        DrawTextureParams { dest_size: Some(vec2(width, height)), flip_y: true, ..Default::default() });
    gl_use_default_material();
}

/// Draw a box with rounded corners and its border, if any, as one quad of the rounded-rect
/// material: its shader computes how much of each pixel is inside the box and inside the
/// border (antialiased corners). A translucent color is blended once everywhere, and the
/// border doesn't show through the fill.
fn draw_rounded_rect(g: Geometry, radius: f32, border: Option<(f32, Color)>, fill: Color, painter: &mut Painter) {
    let dpi = screen_dpi_scale();
    let Some(vertices) = rounded_rect_quad(g, dpi, radius, border, fill) else {
        return;
    };
    let material = ROUNDED_RECT.get_or_init(|| {
        let uniforms = vec![UniformDesc::new("u_dpi", UniformType::Float1)];
        load_blended_material(ROUNDED_RECT_VERTEX, ROUNDED_RECT_FRAGMENT, uniforms)
    });
    // Given again only when it changes: a uniform changed between two draws ends a draw call.
    if ROUNDED_RECT_DPI.swap(dpi.to_bits(), Ordering::Relaxed) != dpi.to_bits() {
        material.set_uniform("u_dpi", dpi);
    }
    if painter.material != InUse::RoundedRect {
        gl_use_material(material);
        painter.material = InUse::RoundedRect;
    }
    draw_quad(&vertices);
}

/// The quad of a box with rounded corners (see [`ROUNDED_RECT_VERTEX`]), `None` if it covers
/// no pixel. Its sides are on the pixel edges where a rectangle drawn without antialiasing
/// stops ([`Geometry::on_pixels`]): they stay sharp, and where they were.
fn rounded_rect_quad(g: Geometry, dpi: f32, radius: f32, border: Option<(f32, Color)>, fill: Color) -> Option<[Vertex; 4]> {
    let Geometry { x: x0, y: y0, width, height } = g.on_pixels(dpi);
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let (x1, y1) = (x0 + width, y0 + height);
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    // The radius can't exceed half the smallest side.
    let radius = radius.min(cx - x0).min(cy - y0);
    let (border_width, border_color) = border.unwrap_or((0.0, BLANK));
    let [red, green, blue, alpha]: [u8; 4] = border_color.into();
    let shape = vec4(
        radius,
        border_width,
        f32::from(red) * 256.0 + f32::from(green),
        f32::from(blue) * 256.0 + f32::from(alpha),
    );
    let corner = |x: f32, y: f32| Vertex {
        position: vec3(x, y, 0.0),
        uv: vec2(x - cx, y - cy),
        color: fill.into(),
        normal: shape,
    };
    Some([corner(x0, y0), corner(x1, y0), corner(x1, y1), corner(x0, y1)])
}

/// The shadow of a Rectangle, as the `box-shadow` of CSS: the box moved by (`x`, `y`), grown
/// by `spread` on each side, and blurred over `blur` (twice the standard deviation).
struct Shadow {
    blur: f32,
    spread: f32,
    x: f32,
    y: f32,
    color: Color,
}

/// The shadow of `nid`, `None` when it has none to show.
fn shadow_of(engine: &RmlEngine, nid: NodeId, opacity: f32) -> Option<Shadow> {
    let n = names();
    let number = |name| engine.number_of(nid, name, 0.0);
    let (blur, spread, x, y) =
        (number(n.shadow_blur).max(0.0), number(n.shadow_spread), number(n.shadow_x), number(n.shadow_y));
    if blur == 0.0 && spread == 0.0 && x == 0.0 && y == 0.0 {
        return None;
    }
    let color = faded(engine.color_of(nid, n.shadow_color, Color::from_rgba(0, 0, 0, 80)), opacity);
    (color.a > 0.0).then_some(Shadow { blur, spread, x, y, color })
}

/// Draw the shadow of a box as one quad of the shadow material, under the box to be drawn.
/// `see_through`: the box is translucent, the shadow isn't drawn under it.
fn draw_shadow(g: Geometry, radius: f32, shadow: &Shadow, see_through: bool, painter: &mut Painter) {
    let dpi = screen_dpi_scale();
    let Some(vertices) = shadow_quad(g, dpi, radius, shadow, see_through) else {
        return;
    };
    let material = SHADOW.get_or_init(|| {
        let uniforms = vec![UniformDesc::new("u_dpi", UniformType::Float1)];
        load_blended_material(SHADOW_VERTEX, SHADOW_FRAGMENT, uniforms)
    });
    // As for the rounded rectangles.
    if SHADOW_DPI.swap(dpi.to_bits(), Ordering::Relaxed) != dpi.to_bits() {
        material.set_uniform("u_dpi", dpi);
    }
    if painter.material != InUse::Shadow {
        gl_use_material(material);
        painter.material = InUse::Shadow;
    }
    draw_quad(&vertices);
}

/// The quad of a shadow (see [`SHADOW_VERTEX`]), `None` if there is nothing to draw.
fn shadow_quad(g: Geometry, dpi: f32, radius: f32, shadow: &Shadow, see_through: bool) -> Option<[Vertex; 4]> {
    let Geometry { x, y, width, height } = g.on_pixels(dpi);
    let half = vec2(width / 2.0 + shadow.spread, height / 2.0 + shadow.spread);
    if width <= 0.0 || height <= 0.0 || half.x <= 0.0 || half.y <= 0.0 {
        return None;
    }
    let center = vec2(x + width / 2.0 + shadow.x, y + height / 2.0 + shadow.y);
    let radius = radius.max(0.0).min(width / 2.0).min(height / 2.0);
    // The shader needs a deviation above 0 for its sign; this one is drawn sharp.
    let deviation = (shadow.blur / 2.0).max(0.001);
    // Nothing is left of the shadow three deviations away from its edge.
    let reach = half + 3.0 * deviation + 1.0;
    let shape = vec4(radius, if see_through { -deviation } else { deviation }, shadow.x, shadow.y);
    let corner = |sx: f32, sy: f32| {
        let from_center = vec2(sx, sy) * reach;
        Vertex {
            position: (center + from_center).extend(shadow.spread),
            uv: from_center,
            color: shadow.color.into(),
            normal: shape,
        }
    };
    Some([corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)])
}

/// Draw a quad with the material in use.
fn draw_quad(vertices: &[Vertex; 4]) {
    // SAFETY: no other reference to macroquad's context is held here.
    let gl = unsafe { get_internal_gl() }.quad_gl;
    gl.texture(None);
    gl.draw_mode(DrawMode::Triangles);
    gl.geometry(vertices, &[0, 1, 2, 0, 2, 3]);
}

// The materials are shared by the engines and never dropped: macroquad panics at the end of
// the frame if a material is dropped while draws using it wait (an engine dropped between its
// drawing and `next_frame`).
static ROUNDED_RECT: OnceLock<Material> = OnceLock::new();
/// The size of the pixels last given to [`ROUNDED_RECT`] (bits of an `f32`, 0 at first).
static ROUNDED_RECT_DPI: AtomicU32 = AtomicU32::new(0);
static SHADOW: OnceLock<Material> = OnceLock::new();
/// As [`ROUNDED_RECT_DPI`], for [`SHADOW`].
static SHADOW_DPI: AtomicU32 = AtomicU32::new(0);
static ROUNDED_CLIP: OnceLock<Material> = OnceLock::new();
static TEXTURE_SHAPES: OnceLock<Material> = OnceLock::new();

/// The vertex shader of the boxes with rounded corners, one quad per box. Each corner has its
/// position from the center of the box in `texcoord` (so the half size of the box, once its
/// sign is dropped), the fill color in `color0`, and in `normal` the radius of the corners,
/// the width of the border and the border color, two bytes in each of z and w.
const ROUNDED_RECT_VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
attribute vec4 normal;

uniform mat4 Model;
uniform mat4 Projection;

varying vec2 v_pos;
varying vec4 v_shape;
varying vec4 v_fill;
varying vec4 v_border;

void main() {
    gl_Position = Projection * Model * vec4(position, 1.0);
    v_pos = texcoord;
    v_shape = vec4(abs(texcoord), normal.xy);
    v_fill = color0 / 255.0;
    vec2 high = floor(normal.zw / 256.0);
    v_border = vec4(high.x, normal.z - high.x * 256.0, high.y, normal.w - high.y * 256.0) / 255.0;
}
"#;

/// The fragment shader of the boxes with rounded corners: the part of the pixel inside the
/// box and inside the border, from the distance to the edge of the box (`u_dpi`: device
/// pixels per unit).
const ROUNDED_RECT_FRAGMENT: &str = r#"#version 100
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif

varying vec2 v_pos;
varying vec4 v_shape;
varying vec4 v_fill;
varying vec4 v_border;

uniform float u_dpi;

void main() {
    // Distance to the edge of the box, in device pixels, negative inside.
    vec2 q = abs(v_pos) - v_shape.xy + v_shape.z;
    float d = (length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - v_shape.z) * u_dpi;
    float inside = clamp(0.5 - d, 0.0, 1.0);
    float inside_border = clamp(0.5 - d - v_shape.w * u_dpi, 0.0, 1.0);
    float fill = v_fill.a * inside_border;
    float border = v_border.a * (inside - inside_border);
    float alpha = fill + border;
    if (alpha <= 0.0) {
        discard;
    }
    gl_FragColor = vec4(mix(v_fill.rgb, v_border.rgb, border / alpha), alpha);
}
"#;

/// The vertex shader of the shadows, one quad per shadow, as far as the blur goes. Each corner
/// has its position from the center of the shadow in `texcoord`, the color in `color0`, the
/// spread in the z of `position`, and in `normal` the radius of the box, the deviation of the
/// blur (negative: nothing is drawn under the box) and the offset of the shadow.
const SHADOW_VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
attribute vec4 normal;

uniform mat4 Model;
uniform mat4 Projection;

varying vec2 v_pos;
varying vec4 v_boxes;
varying vec4 v_shape;
varying vec4 v_color;

void main() {
    gl_Position = Projection * Model * vec4(position.xy, 0.0, 1.0);
    v_pos = texcoord;
    // The half size of the shadow, then of the box.
    vec2 size = abs(texcoord) - 3.0 * abs(normal.y) - 1.0;
    v_boxes = vec4(size, size - position.z);
    v_shape = normal;
    v_color = color0 / 255.0;
}
"#;

/// The fragment shader of the shadows: a rounded box blurred by a Gaussian, without a texture
/// (Evan Wallace, « Fast Rounded Rectangle Shadows »). The blur is exact along x, and the sum
/// of four samples along y.
const SHADOW_FRAGMENT: &str = r#"#version 100
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif

varying vec2 v_pos;
varying vec4 v_boxes;
varying vec4 v_shape;
varying vec4 v_color;

uniform float u_dpi;

// Distance to the edge of a rounded box, in device pixels, negative inside.
float distance_to(vec2 p, vec2 size, float radius) {
    vec2 q = abs(p) - size + radius;
    return (length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius) * u_dpi;
}

vec2 erf(vec2 x) {
    vec2 s = sign(x);
    vec2 a = abs(x);
    x = 1.0 + (0.278393 + (0.230389 + 0.078108 * (a * a)) * a) * a;
    x *= x;
    return s - s / (x * x);
}

// The row of the box at `y`, blurred along x.
float blurred_row(float x, float y, vec2 size, float radius, float deviation) {
    float into_corner = min(size.y - radius - abs(y), 0.0);
    float row = size.x - radius + sqrt(max(0.0, radius * radius - into_corner * into_corner));
    vec2 edges = 0.5 + 0.5 * erf((x + vec2(-row, row)) * (0.70710678 / deviation));
    return edges.y - edges.x;
}

void main() {
    vec2 size = v_boxes.xy;
    float spread = size.x - v_boxes.z;
    // Sharp corners stay sharp when the box grows.
    float radius = v_shape.x > 0.0 ? clamp(v_shape.x + spread, 0.0, min(size.x, size.y)) : 0.0;
    float deviation = abs(v_shape.y);

    float shown = 1.0;
    if (v_shape.y < 0.0) {
        // Outside the translucent box.
        shown = clamp(0.5 + distance_to(v_pos + v_shape.zw, v_boxes.zw, v_shape.x), 0.0, 1.0);
    }

    float shadow = 0.0;
    if (deviation * u_dpi < 0.5) {
        shadow = clamp(0.5 - distance_to(v_pos, size, radius), 0.0, 1.0);
    } else {
        float reach = 3.0 * deviation;
        float start = clamp(-reach, v_pos.y - size.y, v_pos.y + size.y);
        float end = clamp(reach, v_pos.y - size.y, v_pos.y + size.y);
        float step_y = (end - start) / 4.0;
        float y = start + step_y * 0.5;
        for (int i = 0; i < 4; i++) {
            float weight = exp(-(y * y) / (2.0 * deviation * deviation)) / (2.50662827 * deviation);
            shadow += blurred_row(v_pos.x, v_pos.y - y, size, radius, deviation) * weight * step_y;
            y += step_y;
        }
    }
    gl_FragColor = vec4(v_color.rgb, v_color.a * clamp(shadow, 0.0, 1.0) * shown);
}
"#;

/// The vertex shader of the textured shapes, as macroquad's: those drawn in the texture of a
/// rounded clip, and this texture drawn in the box of the node.
const TEXTURED_VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
attribute vec4 normal;
varying lowp vec2 uv;
varying lowp vec4 color;
uniform mat4 Model;
uniform mat4 Projection;
void main() {
    gl_Position = Projection * Model * vec4(position, 1);
    color = color0 / 255.0;
    uv = texcoord;
}"#;

/// The fragment shader of macroquad's shapes. Macroquad's material blends the alpha as a
/// color, which makes a texture (or a transparent window) see-through under a translucent
/// shape or the edge of a letter: it is used with the blending of [`load_blended_material`]
/// instead.
const TEXTURED_FRAGMENT: &str = r#"#version 100
varying lowp vec2 uv;
varying lowp vec4 color;
uniform sampler2D Texture;
void main() {
    gl_FragColor = color * texture2D(Texture, uv);
}"#;

/// The fragment shader of the rounded clips: the texture outside the rounded corners of the
/// box (`u_size`, `u_radius`) is transparent.
const ROUNDED_CLIP_FRAGMENT: &str = r#"#version 100
varying lowp vec2 uv;
varying lowp vec4 color;
uniform sampler2D Texture;
uniform mediump vec2 u_size;
uniform mediump float u_radius;

mediump float rounded_sdf(mediump vec2 p, mediump vec2 b, mediump float r) {
    mediump vec2 d = abs(p) - b + r;
    return length(max(d, 0.0)) + min(max(d.x, d.y), 0.0) - r;
}

void main() {
    mediump vec2 p = (uv - 0.5) * u_size;
    mediump float d = rounded_sdf(p, u_size * 0.5, u_radius);
    mediump float alpha = 1.0 - smoothstep(-0.5, 0.5, d);
    // All of it by the alpha: the colors are premultiplied.
    gl_FragColor = texture2D(Texture, uv) * alpha;
}"#;

/// Load a material blended over what is drawn, whose alpha stays right (the texture of a
/// rounded clip is drawn with it).
fn load_blended_material(vertex: &str, fragment: &str, uniforms: Vec<UniformDesc>) -> Material {
    load_material_with(vertex, fragment, uniforms, BlendFactor::Value(BlendValue::SourceAlpha))
}

/// The same for colors already multiplied by their alpha.
fn load_premultiplied_material(vertex: &str, fragment: &str, uniforms: Vec<UniformDesc>) -> Material {
    load_material_with(vertex, fragment, uniforms, BlendFactor::One)
}

fn load_material_with(vertex: &str, fragment: &str, uniforms: Vec<UniformDesc>, source: BlendFactor) -> Material {
    load_material(
        ShaderSource::Glsl { vertex, fragment },
        MaterialParams {
            pipeline_params: PipelineParams {
                color_blend: Some(BlendState::new(
                    Equation::Add,
                    source,
                    BlendFactor::OneMinusValue(BlendValue::SourceAlpha),
                )),
                alpha_blend: Some(BlendState::new(
                    Equation::Add,
                    BlendFactor::One,
                    BlendFactor::OneMinusValue(BlendValue::SourceAlpha),
                )),
                ..Default::default()
            },
            uniforms,
            ..Default::default()
        },
    )
    .expect("RML shader")
}

/// Add `rect` (window pixels) to the clip stack, intersected with the current clip: nested
/// clipped nodes stay clipped by their clipped ancestors.
fn push_scissor(engine: &mut RmlEngine, rect: (i32, i32, i32, i32)) {
    let clipped = match engine.clip_stack.last() {
        Some(&top) => intersect_rects(top, rect),
        None => rect,
    };
    engine.clip_stack.push(clipped);
}

fn set_scissor(rect: Option<(i32, i32, i32, i32)>) {
    unsafe {
        macroquad::window::get_internal_gl().quad_gl.scissor(rect);
    }
}

/// Intersection of two (x, y, w, h) rectangles (empty → zero size).
pub(crate) fn intersect_rects(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    let x0 = a.0.max(b.0);
    let y0 = a.1.max(b.1);
    let x1 = (a.0 + a.2).min(b.0 + b.2);
    let y1 = (a.1 + a.3).min(b.1 + b.3);
    (x0, y0, (x1 - x0).max(0), (y1 - y0).max(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_intersection() {
        assert_eq!(intersect_rects((0, 0, 100, 100), (50, 20, 100, 30)), (50, 20, 50, 30));
        assert_eq!(intersect_rects((0, 0, 10, 10), (20, 20, 5, 5)), (20, 20, 0, 0));
        assert_eq!(intersect_rects((10, 10, 50, 50), (0, 0, 200, 200)), (10, 10, 50, 50));
    }

    #[test]
    fn a_box_is_drawn_on_the_pixels_a_rectangle_covers() {
        let edges = |g: Geometry| (g.x, g.y, g.x + g.width, g.y + g.height);
        // A pixel is covered when its center is inside: the closest pixel edge.
        let g = Geometry { x: 10.3, y: 10.3, width: 0.4, height: 0.4 };
        assert_eq!(edges(g.on_pixels(1.0)), (10.0, 10.0, 11.0, 11.0));
        // A center exactly on a side: the pixel of 10.5 is right of x and above y.
        let g = Geometry { x: 10.5, y: 10.5, width: 1.0, height: 1.0 };
        assert_eq!(edges(g.on_pixels(1.0)), (10.0, 11.0, 11.0, 12.0));
        // On a screen with two device pixels per unit, edges are half units apart.
        let g = Geometry { x: 10.3, y: 10.25, width: 1.0, height: 1.0 };
        assert_eq!(edges(g.on_pixels(2.0)), (10.5, 10.5, 11.5, 11.5));
        let g = Geometry { x: 10.25, ..g };
        assert_eq!(edges(g.on_pixels(2.0)).0, 10.0);
    }

    #[test]
    fn a_rounded_rect_is_one_quad_with_its_shape_in_each_corner() {
        let g = Geometry { x: 10.3, y: 20.5, width: 50.0, height: 30.0 };
        let fill = Color::from_rgba(10, 20, 30, 128);
        let border = Color::from_rgba(1, 2, 3, 255);
        let quad = rounded_rect_quad(g, 1.0, 100.0, Some((2.0, border)), fill).unwrap();
        let corners: Vec<_> = quad.iter().map(|v| (v.position.x, v.position.y)).collect();
        assert_eq!(corners, [(10.0, 21.0), (60.0, 21.0), (60.0, 51.0), (10.0, 51.0)]);
        for v in &quad {
            // From the center: the half size at every corner.
            assert_eq!((v.uv.x.abs(), v.uv.y.abs()), (25.0, 15.0));
            assert_eq!(v.color, [10, 20, 30, 128]);
            // The radius is limited to half the smallest side; the border color is in two
            // bytes per number.
            assert_eq!(v.normal, vec4(15.0, 2.0, 1.0 * 256.0 + 2.0, 3.0 * 256.0 + 255.0));
        }
        // Without border: a border of width 0.
        let quad = rounded_rect_quad(g, 1.0, 4.0, None, fill).unwrap();
        assert_eq!((quad[0].normal.x, quad[0].normal.y), (4.0, 0.0));
        // A box that covers no pixel center draws nothing (10.6 to 10.9).
        let thin = Geometry { x: 10.6, width: 0.3, ..g };
        assert!(rounded_rect_quad(thin, 1.0, 4.0, None, fill).is_none());
    }

    #[test]
    fn a_shadow_is_one_quad_around_the_moved_box() {
        let g = Geometry { x: 10.0, y: 20.0, width: 50.0, height: 30.0 };
        let shadow = Shadow { blur: 8.0, spread: 2.0, x: 3.0, y: 5.0, color: Color::from_rgba(0, 0, 0, 80) };
        let quad = shadow_quad(g, 1.0, 100.0, &shadow, true).unwrap();
        // Moved by (3, 5), grown by 2, then by three deviations of 4 and one more.
        let corners: Vec<_> = quad.iter().map(|v| (v.position.x, v.position.y)).collect();
        assert_eq!(corners, [(-2.0, 10.0), (78.0, 10.0), (78.0, 70.0), (-2.0, 70.0)]);
        for v in &quad {
            assert_eq!((v.uv.x.abs(), v.uv.y.abs()), (40.0, 30.0));
            assert_eq!(v.position.z, 2.0);
            // The radius limited as the box's; a negative deviation under a translucent box.
            assert_eq!(v.normal, vec4(15.0, -4.0, 3.0, 5.0));
        }
        assert_eq!(shadow_quad(g, 1.0, 0.0, &shadow, false).unwrap()[0].normal.y, 4.0);
        // A spread that takes the whole box leaves no shadow.
        let gone = Shadow { spread: -15.0, ..shadow };
        assert!(shadow_quad(g, 1.0, 0.0, &gone, false).is_none());
    }

    #[test]
    fn a_rectangle_has_a_shadow_when_one_of_its_numbers_is_given() {
        let mut engine = RmlEngine::new();
        let node = engine.create_node("box".into(), ItemTypeEnum::Rectangle).unwrap();
        assert!(shadow_of(&engine, node, 1.0).is_none());
        engine.create_property(node, "shadow_color", crate::AbstractValue::Color(RED));
        assert!(shadow_of(&engine, node, 1.0).is_none());
        engine.create_property(node, "shadow_y", crate::AbstractValue::Number(4.0));
        let shadow = shadow_of(&engine, node, 0.5).unwrap();
        assert_eq!((shadow.y, shadow.blur, shadow.color.a), (4.0, 0.0, 0.5));
        assert!(shadow_of(&engine, node, 0.0).is_none());
    }
}
