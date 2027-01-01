//! Drawing: the nodes laid out by [`RmlEngine::layout`], with the geometry and the text
//! lines it computed, in the order of the paint list ([`crate::paint_list`]).

use crate::arena::NodeId;
use crate::layout::{Geometry, TextLines};
use crate::names::names;
use crate::paint_list::PaintOp;
use crate::timing::Stopwatch;
use crate::{AbstractValue, ItemTypeEnum, RmlEngine};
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
    #[cfg(feature = "borderless")]
    crate::window::update_blur_region(screen_width(), screen_height(), screen_dpi_scale());

    let Some(root) = engine.get_root_node_id() else {
        return;
    };
    let g = draw_box(engine, root);
    let color = faded(engine.color_of(root, names().color, RED), engine.opacity_of(root));
    let mut painter = Painter::new();
    engine.refresh_paint_list();
    if engine.paint.blurs_backdrop {
        begin_scene(engine, &mut painter);
    }
    if !transparent {
        painter.use_shapes_material();
        draw_rectangle(g.x, g.y, g.width, g.height, color);
    }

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
    end_scene(engine, &mut painter);
    pass2.add_to(&mut engine.t_draw_pass2);
    painter.finish();
    engine.publish_drive_state();
    #[cfg(feature = "timing")]
    engine.report_frames();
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
    if engine.blurs_backdrop(&ops) {
        begin_scene(engine, &mut painter);
    }
    for op in ops {
        paint_op(engine, op, &mut painter);
    }
    end_scene(engine, &mut painter);
    painter.finish();
}

/// The state of a drawing from one step to the next.
struct Painter {
    /// The texture all is drawn into, when a `backdrop_blur` reads what is drawn under it: a
    /// window can't be read.
    scene: Option<RoundedClip>,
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
    /// The same, for a box with a gradient, cut in pieces ([`GRADIENT_RECT_VERTEX`]).
    GradientRect,
    Shadow,
    InnerShadow,
    /// The `cut` Rectangles, which erase what is under them in a texture.
    Erase,
}

impl Painter {
    /// Start drawing, with macroquad's material.
    fn new() -> Self {
        gl_use_default_material();
        let transparent = crate::window::transparent();
        Self { scene: None, rounded_clips: Vec::new(), material: InUse::Macroquad, transparent }
    }

    /// End the drawing: macroquad's material again, for what the application draws after.
    fn finish(self) {
        gl_use_default_material();
    }

    /// Draw shapes, texts and textures from now on.
    fn use_shapes_material(&mut self) {
        let in_window = self.scene.is_none() && self.rounded_clips.is_empty() && !self.transparent;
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
    /// For a rounded clip, the pixels of the window that are surely in it, its corners left
    /// out: what a `backdrop_blur` in it reads. `None`: a layer, which cuts nothing.
    inside: Option<(i32, i32, i32, i32)>,
}

/// The shadow of a layer: that of the shape its texture shows, blurred over `blur` (twice the
/// standard deviation) and moved by (`x`, `y`).
struct LayerShadow {
    blur: f32,
    x: f32,
    y: f32,
    color: Color,
}

/// Do a step of the paint list.
fn paint_op(engine: &mut RmlEngine, op: PaintOp, painter: &mut Painter) {
    match op {
        PaintOp::Node(nid, opacity) => {
            if let Some(node) = engine.arena.get_node(nid) {
                let (kind, g) = (node.node_type, node.draw_box);
                if opacity > 0.0 && kind == ItemTypeEnum::TextEdit {
                    paint_text_edit(engine, nid, g, opacity, painter);
                } else if opacity > 0.0 {
                    if let Some(blur) = engine.backdrop_blur_of(nid, opacity) {
                        paint_backdrop(engine, nid, g, blur, opacity, painter);
                    }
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
        PaintOp::Layer(nid, opacity) => {
            painter.use_shapes_material();
            let region = layer_region(draw_box(engine, nid), layer_blur_of(engine, nid), layer_shadow_of(engine, nid, opacity).as_ref());
            let key = target_key(engine, nid, "layer");
            let layer = begin_target(engine, &key, region);
            painter.rounded_clips.push(layer);
        }
        PaintOp::EndLayer(nid, opacity) => {
            painter.use_shapes_material();
            if let Some(layer) = painter.rounded_clips.pop() {
                end_layer(engine, nid, opacity, layer, painter);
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
            if engine.bool_of(nid, n.cut, false) {
                // Only in a texture: in the window, nothing would show through.
                if !painter.rounded_clips.is_empty() {
                    erase_rounded_rect(g, radius, color.a, painter);
                }
                return;
            }
            let border_width = engine.number_of(nid, n.border_width, 0.0);
            let border = (border_width > 0.0).then(|| {
                (border_width, color_of(n.border_color, Color::from_rgba(0, 0, 0, 255)))
            });
            if let Some(shadow) = shadow_of(engine, nid, opacity) {
                // What is under the box shows through it.
                let see_through = color.a < 1.0 || border.is_some_and(|(_, color)| color.a < 1.0);
                draw_shadow(g, radius, &shadow, see_through, painter);
            }
            let gradient = (engine.value_of(nid, n.gradient_color).and_then(AbstractValue::to_color))
                .map(|to| {
                    let length = engine.number_of(nid, n.gradient_length, 0.0);
                    (faded(to, opacity), engine.number_of(nid, n.gradient_angle, 180.0), (length > 0.0).then_some(length))
                });
            if radius > 0.0 || gradient.is_some() {
                let fill = match gradient {
                    Some((to, angle, length)) => Fill::Gradient { from: color, to, angle, length },
                    None => Fill::Plain(color),
                };
                draw_rounded_rect(g, radius, border, fill, painter);
            } else {
                painter.use_shapes_material();
                draw_rectangle(x, y, width, height, color);
                if let Some((border_width, border_color)) = border {
                    draw_rectangle_lines(x, y, width, height, border_width, border_color);
                }
            }
            if let Some(shadow) = inner_shadow_of(engine, nid, opacity) {
                draw_inner_shadow(g, radius, &shadow, painter);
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
            // One for each font of its characters: its own, those of last resort.
            let params: Vec<TextParams> = (lines.face_names.iter())
                .map(|name| TextParams {
                    font: engine.get_effective_font(name),
                    font_size: lines.draw_size,
                    font_scale: lines.scale,
                    color: color_of(n.color, WHITE),
                    ..Default::default()
                })
                .collect();
            painter.use_shapes_material();
            paint_text(lines, x, y, &params);
            let underline = engine.bool_of(nid, n.underline, false);
            let strikeout = engine.bool_of(nid, n.strikeout, false);
            if underline || strikeout {
                paint_text_lines(lines, x, y, underline, strikeout, params[0].color);
            }
        }
        // Drawn by paint_text_edit, which clips it to its box.
        ItemTypeEnum::TextEdit => {}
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
        ItemTypeEnum::Polyline => paint_polyline(engine, nid, g, opacity, painter),
        _ => {}
    }
}

/// Draw a Polyline in its box `g`: what its `fill_color` fills under the line, then the line.
fn paint_polyline(engine: &RmlEngine, nid: NodeId, g: Geometry, opacity: f32, painter: &mut Painter) {
    use crate::polyline::{fill_under, parse_runs, stroke, Triangles};
    let n = names();
    let Some(points) = engine.str_of(nid, n.points) else {
        return;
    };
    let runs = parse_runs(&points);
    if runs.is_empty() {
        return;
    }
    painter.use_shapes_material();
    let draw = |pieces: Vec<Triangles>, color: Color| {
        for piece in pieces {
            let vertices = (piece.vertices.iter())
                .map(|v| Vertex::new(g.x + v.x, g.y + v.y, 0.0, 0.0, 0.0, Color { a: color.a * v.alpha, ..color }))
                .collect();
            draw_mesh(&Mesh { vertices, indices: piece.indices, texture: None });
        }
    };
    let fill = faded(engine.color_of(nid, n.fill_color, Color::from_rgba(0, 0, 0, 0)), opacity);
    if fill.a > 0.0 {
        for run in &runs {
            draw(fill_under(run, g.height), fill);
        }
    }
    // A line thinner than a pixel is a pixel wide, as faint as it is thin.
    let pixel = 1.0 / screen_dpi_scale();
    let width = engine.number_of(nid, n.line_width, 1.0);
    let mut color = faded(engine.color_of(nid, n.color, WHITE), opacity);
    if width <= 0.0 || color.a <= 0.0 {
        return;
    }
    color.a *= (width / pixel).min(1.0);
    // The fringe is half a pixel on each side of the edge, which is half a pixel in.
    let half = (width.max(pixel) - pixel) / 2.0;
    for run in &runs {
        draw(stroke(run, half, pixel), color);
    }
}

/// Draw the lines of a Text at (`x`, `y`), on whole device pixels, each character on its own,
/// advanced by its width. Each one is put on a whole pixel too: between two, the texture of
/// its glyph would be interpolated, and blurred. Not in super mode, where the glyph is drawn
/// at twice the size and half the scale: interpolated anyway, for an even spacing. (Without
/// kerning, which macroquad draws but doesn't measure: the caret of a TextField would be off.)
fn paint_text(lines: &TextLines, x: f32, y: f32, params: &[TextParams]) {
    let dpi = screen_dpi_scale();
    let snap = |v: f32| (v * dpi).round() / dpi;
    let mut buf = [0u8; 4];
    for (i, line) in lines.lines.iter().enumerate() {
        let ly = snap(y + lines.baseline + (i as f32 * lines.step));
        let mut cx = snap(x + line.x);
        for ((ch, advance), face) in line.text.chars().zip(&line.advances).zip(&line.faces) {
            let params = &params[(*face as usize).min(params.len() - 1)];
            let at = if lines.super_mode() { cx } else { snap(cx) };
            let ch: &str = ch.encode_utf8(&mut buf);
            draw_text_ex(ch, at, ly, params.clone());
            // A bold without its face: drawn again, a little to the right.
            if lines.embolden > 0.0 {
                draw_text_ex(ch, at + lines.embolden, ly, params.clone());
            }
            cx += advance;
        }
    }
}

/// Draw TextEdit `nid` in its box `g`, clipped to it: the selection, the rows shown, the
/// placeholder of an empty text, the cursor.
fn paint_text_edit(engine: &mut RmlEngine, nid: NodeId, g: Geometry, opacity: f32, painter: &mut Painter) {
    let Some(paint) = engine.edit_paint(nid, g.x, g.y, g.width, g.height) else {
        return;
    };
    let n = names();
    let color_of = |name, default| faded(engine.color_of(nid, name, default), opacity);
    let text_color = color_of(n.color, WHITE);
    let selection_color = color_of(n.selection_color, Color::from_rgba(74, 144, 217, 90));
    let placeholder_color = color_of(n.placeholder_color, Color::from_rgba(128, 128, 144, 255));
    let dpi = screen_dpi_scale();
    let snap = |v: f32| (v * dpi).round() / dpi;
    let pixels = |v: f32| (v * dpi).round() as i32;
    let clip = g.on_pixels(dpi);
    push_scissor(engine, (pixels(clip.x), pixels(clip.y), pixels(clip.width).max(0), pixels(clip.height).max(0)));
    painter.apply_scissor(engine);
    let params: Vec<TextParams> = (paint.faces.iter())
        .map(|name| TextParams {
            font: engine.get_effective_font(name),
            font_size: paint.size,
            font_scale: 1.0,
            color: text_color,
            ..Default::default()
        })
        .collect();
    painter.use_shapes_material();
    for &(x, y, w, h) in &paint.selection {
        draw_rectangle(x, y, w, h, selection_color);
    }
    let mut buf = [0u8; 4];
    for row in &paint.rows {
        let (chars, advances, faces) = (&row.chars, &row.advances, &row.faces);
        let ly = snap(row.baseline);
        let mut cx = row.x;
        for ((ch, advance), face) in chars.iter().zip(advances).zip(faces) {
            // Beyond the box: not drawn.
            if cx > g.x + g.width {
                break;
            }
            if cx + advance >= g.x && !ch.is_control() && *ch != ' ' {
                let params = &params[(*face as usize).min(params.len() - 1)];
                let s: &str = ch.encode_utf8(&mut buf);
                draw_text_ex(s, snap(cx), ly, params.clone());
                if paint.embolden > 0.0 {
                    draw_text_ex(s, snap(cx) + paint.embolden, ly, params.clone());
                }
            }
            cx += advance;
        }
    }
    if let Some((text, x, baseline)) = &paint.placeholder {
        let params = TextParams { color: placeholder_color, ..params[0].clone() };
        draw_text_ex(text, snap(*x), snap(*baseline), params);
    }
    if let Some((x, y, w, h)) = paint.cursor {
        draw_rectangle(x, snap(y), w, h, text_color);
    }
    drop(params);
    engine.clip_stack.pop();
    painter.apply_scissor(engine);
}

/// The lines under (`underline`) and through (`strikeout`) the lines of a Text at (`x`, `y`),
/// as wide as each line without its spaces at the end. macroquad doesn't give where the font
/// puts them: under the baseline by a tenth of the size, through at a third of it above, a
/// fifteenth of the size thick, at least a pixel, on whole pixels.
fn paint_text_lines(lines: &TextLines, x: f32, y: f32, underline: bool, strikeout: bool, color: Color) {
    let dpi = screen_dpi_scale();
    let snap = |v: f32| (v * dpi).round() / dpi;
    let size = lines.draw_size as f32 * lines.scale;
    let thickness = snap((size / 15.0).max(1.0 / dpi)).max(1.0 / dpi);
    for (i, line) in lines.lines.iter().enumerate() {
        if line.width <= 0.0 {
            continue;
        }
        let baseline = y + lines.baseline + i as f32 * lines.step;
        let (left, right) = (snap(x + line.x), snap(x + line.x + line.width));
        if underline {
            draw_rectangle(left, snap(baseline + size / 10.0), right - left, thickness, color);
        }
        if strikeout {
            draw_rectangle(left, snap(baseline - size / 3.0), right - left, thickness, color);
        }
    }
}

/// Start drawing the children of a node with `clip` and a `radius` into a texture
/// ([`PaintOp::RoundedClip`]).
fn begin_rounded_clip(engine: &mut RmlEngine, nid: NodeId) -> RoundedClip {
    let str_id = engine.arena.get_node(nid).map(|n| n.id.clone()).unwrap_or_default();
    let g = draw_box(engine, nid);
    let inside = without_corners(g, engine.number_of(nid, names().radius, 0.0), screen_dpi_scale());
    RoundedClip { inside: Some(inside), ..begin_target(engine, &str_id, g) }
}

/// Start drawing into the texture `key` of the engine what is drawn in `region` of the window
/// (a rounded clip, a layer).
fn begin_target(engine: &mut RmlEngine, key: &str, region: Geometry) -> RoundedClip {
    // The pixels of the region, as a rectangle covers them: a texel per pixel.
    let dpi = screen_dpi_scale();
    let Geometry { x, y, width, height } = region.on_pixels(dpi);
    let rt_w = ((width * dpi).round() as u32).max(1);
    let rt_h = ((height * dpi).round() as u32).max(1);
    let target = engine.get_or_create_clip_render_target(key, rt_w, rt_h);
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
    RoundedClip { target, origin, clips, inside: None }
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

/// The shadow of the layer `nid`, `None` when it has none to show.
fn layer_shadow_of(engine: &RmlEngine, nid: NodeId, opacity: f32) -> Option<LayerShadow> {
    let n = names();
    let number = |name| engine.number_of(nid, name, 0.0);
    let (blur, x, y) = (number(n.layer_shadow_blur).max(0.0), number(n.layer_shadow_x), number(n.layer_shadow_y));
    if blur == 0.0 && x == 0.0 && y == 0.0 {
        return None;
    }
    let color = faded(engine.color_of(nid, n.layer_shadow_color, Color::from_rgba(0, 0, 0, 80)), opacity);
    (color.a > 0.0).then_some(LayerShadow { blur, x, y, color })
}

/// The blur of the layer `nid` itself (twice the standard deviation), 0 without.
fn layer_blur_of(engine: &RmlEngine, nid: NodeId) -> f32 {
    engine.number_of(nid, names().layer_blur, 0.0).max(0.0)
}

/// The key of a texture of node `nid`, for `what` (see `clip_render_targets`).
fn target_key(engine: &RmlEngine, nid: NodeId, what: &str) -> String {
    format!("{}\u{0}{what}", engine.arena.get_node(nid).map_or("", |n| n.id.as_str()))
}

/// What a layer of box `g` draws into its texture: the box, and around it as far as its
/// `blur` and its shadow go (three deviations, and the offset of the shadow).
fn layer_region(g: Geometry, blur: f32, shadow: Option<&LayerShadow>) -> Geometry {
    let (shadow_blur, offset) = shadow.map_or((0.0, 0.0), |s| (s.blur, s.x.abs().max(s.y.abs())));
    let pad = if blur == 0.0 && shadow.is_none() { 0.0 } else { (1.5 * blur.hypot(shadow_blur) + offset).ceil() + 1.0 };
    Geometry { x: g.x - pad, y: g.y - pad, width: g.width + 2.0 * pad, height: g.height + 2.0 * pad }
}

/// Draw the texture of a layer in the window ([`PaintOp::EndLayer`]): first the shadow of
/// what it shows, its alpha blurred along x, then along y, and tinted; then the texture,
/// blurred over `layer_blur`.
fn end_layer(engine: &mut RmlEngine, nid: NodeId, opacity: f32, layer: RoundedClip, painter: &Painter) {
    let dpi = screen_dpi_scale();
    let shadow = layer_shadow_of(engine, nid, opacity);
    let blur = layer_blur_of(engine, nid);
    let region = layer_region(draw_box(engine, nid), blur, shadow.as_ref()).on_pixels(dpi);
    pop_camera_state();
    engine.clip_stack = layer.clips;
    let material = PREMULTIPLIED.get_or_init(|| load_premultiplied_material(TEXTURED_VERTEX, TEXTURED_FRAGMENT, Vec::new()));
    let draw = |texture: &Texture2D, x: f32, y: f32| {
        gl_use_material(material);
        draw_texture_ex(texture, x, y, WHITE,
            DrawTextureParams { dest_size: Some(vec2(region.width, region.height)), flip_y: true, ..Default::default() });
    };
    if let Some(shadow) = shadow {
        let (across, blurred) = (target_key(engine, nid, "across"), target_key(engine, nid, "shadow"));
        let (w, h) = (layer.target.texture.width(), layer.target.texture.height());
        let across = engine.get_or_create_clip_render_target(&across, w as u32, h as u32);
        let blurred = engine.get_or_create_clip_render_target(&blurred, w as u32, h as u32);
        // The shadow of the blurred shape: the deviations of two blurs add up so.
        let deviation = (shadow.blur.hypot(blur) / 2.0 * dpi).max(0.01);
        blur_pass(&layer.target.texture, &across, vec2(1.0 / w, 0.0), deviation, None);
        blur_pass(&across.texture, &blurred, vec2(0.0, 1.0 / h), deviation, Some(shadow.color));
        painter.apply_scissor(engine);
        draw(&blurred.texture, region.x + shadow.x, region.y + shadow.y);
    }
    let deviation = blur / 2.0 * dpi;
    if deviation > 0.0 {
        let (w, h) = (layer.target.texture.width(), layer.target.texture.height());
        let factor = blur_reduction(deviation);
        let blurred = blur_reduced(engine, nid, "layer_blur", &layer.target.texture, factor, deviation / factor as f32);
        painter.apply_scissor(engine);
        gl_use_material(material);
        let f = factor as f32;
        draw_target(&blurred.texture, Rect::new(region.x, region.y, region.width, region.height), Rect::new(0.0, 0.0, w / f, h / f));
    } else {
        painter.apply_scissor(engine);
        draw(&layer.target.texture, region.x, region.y);
    }
    gl_use_default_material();
}

/// Draw all that follows into a texture of the size of the window, for the nodes that blur
/// what is under them.
fn begin_scene(engine: &mut RmlEngine, painter: &mut Painter) {
    let window = Geometry { x: 0.0, y: 0.0, width: screen_width(), height: screen_height() };
    painter.scene = Some(begin_target(engine, "\u{0}scene", window));
}

/// Draw the texture of [`begin_scene`], if any, in the window.
fn end_scene(engine: &mut RmlEngine, painter: &mut Painter) {
    let Some(scene) = painter.scene.take() else {
        return;
    };
    pop_camera_state();
    engine.clip_stack = scene.clips;
    painter.apply_scissor(engine);
    gl_use_material(PREMULTIPLIED.get_or_init(|| load_premultiplied_material(TEXTURED_VERTEX, TEXTURED_FRAGMENT, Vec::new())));
    let (dpi, texture) = (screen_dpi_scale(), &scene.target.texture);
    let (w, h) = (texture.width(), texture.height());
    draw_target(texture, Rect::new(0.0, 0.0, w / dpi, h / dpi), Rect::new(0.0, 0.0, w, h));
    gl_use_default_material();
    painter.material = InUse::Macroquad;
}

/// Replace what is drawn under the box `g` of node `nid`, in its rounded corners, by the same
/// blurred over `blur` (twice the standard deviation): all that was drawn before it, in the
/// window and in the textures (rounded clips, layers) it is drawn in.
fn paint_backdrop(engine: &mut RmlEngine, nid: NodeId, g: Geometry, blur: f32, opacity: f32, painter: &mut Painter) {
    let Some(scene) = &painter.scene else {
        return;
    };
    let dpi = screen_dpi_scale();
    let radius = engine.number_of(nid, names().radius, 0.0);
    let Some(quad) = rounded_rect_quad(g, dpi, radius, None, Fill::Plain(WHITE)) else {
        return;
    };
    // What may be read: the window, without the transparent margin of its shadow, in the clips
    // around the node. Past it, its last pixels go on, as for the edges of a window.
    let (margin, corner) = crate::window::frame_shape();
    let frame = Geometry { x: margin, y: margin, width: screen_width() - 2.0 * margin, height: screen_height() - 2.0 * margin };
    let mut inside = without_corners(frame, corner, dpi);
    for clip in &painter.rounded_clips {
        for rect in clip.clips.last().copied().into_iter().chain(clip.inside) {
            inside = intersect_rects(inside, rect);
        }
    }
    if let Some(&clip) = engine.clip_stack.last() {
        inside = intersect_rects(inside, clip);
    }
    let shown = intersect_rects(without_corners(g, 0.0, dpi), inside);
    if shown.2 == 0 || shown.3 == 0 {
        return;
    }
    let deviation = blur / 2.0 * dpi;
    let factor = blur_reduction(deviation);
    let (rx, ry, rw, rh) = backdrop_region(shown, inside, deviation, factor);

    // What is under the box, at half the size when it is reduced: a texel for four pixels.
    let half = factor.min(2);
    let (tw, th) = (rw / half, rh / half);
    let under = engine.get_or_create_clip_render_target(&target_key(engine, nid, "under"), tw as u32, th as u32);
    begin_pass(&under);
    gl_use_material(PREMULTIPLIED.get_or_init(|| load_premultiplied_material(TEXTURED_VERTEX, TEXTURED_FRAGMENT, Vec::new())));
    draw_target(&scene.target.texture, Rect::new(0.0, 0.0, tw as f32, th as f32), Rect::new(rx as f32, ry as f32, rw as f32, rh as f32));
    let to_texels = |v: i32| v as f32 / half as f32;
    for clip in &painter.rounded_clips {
        // Shown only in the clips around it.
        set_scissor(clip.clips.last().map(|&(x, y, w, h)| {
            let (x0, y0) = ((x - rx).div_euclid(half), (y - ry).div_euclid(half));
            (x0, y0, (x + w - rx).div_euclid(half) - x0, (y + h - ry).div_euclid(half) - y0)
        }));
        let (w, h) = (clip.target.texture.width(), clip.target.texture.height());
        let place = Rect::new(to_texels(clip.origin.0 - rx), to_texels(clip.origin.1 - ry), w / half as f32, h / half as f32);
        draw_target(&clip.target.texture, place, Rect::new(0.0, 0.0, w, h));
    }
    end_pass();
    let blurred = blur_reduced(engine, nid, "backdrop", &under.texture, factor / half, deviation / factor as f32);

    // It takes the place of what is there, which its alpha alone wouldn't hide in a
    // transparent window: erased, then added.
    painter.apply_scissor(engine);
    let load = |blend: BlendState| {
        let uniforms = vec![
            UniformDesc::new("u_dpi", UniformType::Float1),
            UniformDesc::new("u_opacity", UniformType::Float1),
            UniformDesc::new("u_part", UniformType::Float4),
            UniformDesc::new("u_frame", UniformType::Float4),
            UniformDesc::new("u_corner", UniformType::Float1),
            UniformDesc::new("u_erase", UniformType::Float1),
        ];
        load_material_blending(BACKDROP_VERTEX, BACKDROP_FRAGMENT, uniforms, blend.clone(), blend)
    };
    let erase = BACKDROP_ERASE.get_or_init(|| {
        load(BlendState::new(Equation::Add, BlendFactor::Zero, BlendFactor::OneMinusValue(BlendValue::SourceAlpha)))
    });
    let add = BACKDROP.get_or_init(|| load(BlendState::new(Equation::Add, BlendFactor::One, BlendFactor::One)));
    let (rx, ry, rw, rh) = (rx as f32, ry as f32, rw as f32, rh as f32);
    for (material, erases) in [(erase, 1.0f32), (add, 0.0)] {
        material.set_uniform("u_dpi", dpi);
        material.set_uniform("u_opacity", opacity);
        // From a position in the window to the texture, whose rows go up.
        material.set_uniform("u_part", vec4(-rx / rw, 1.0 + ry / rh, dpi / rw, -dpi / rh));
        // The center of what is seen of the window, and half its size.
        let (half_w, half_h) = (frame.width / 2.0, frame.height / 2.0);
        material.set_uniform("u_frame", vec4(frame.x + half_w, frame.y + half_h, half_w, half_h));
        material.set_uniform("u_corner", corner);
        material.set_uniform("u_erase", erases);
        gl_use_material(material);
        // SAFETY: no other reference to macroquad's context is held here.
        let gl = unsafe { get_internal_gl() }.quad_gl;
        gl.texture(Some(&blurred.texture));
        gl.draw_mode(DrawMode::Triangles);
        gl.geometry(&quad, &[0, 1, 2, 0, 2, 3]);
    }
    gl_use_default_material();
    painter.material = InUse::Macroquad;
}

/// The pixels of box `g`, less on each side what its rounded corners cut of it on their
/// diagonal: a rectangle that is all inside.
fn without_corners(g: Geometry, radius: f32, dpi: f32) -> (i32, i32, i32, i32) {
    let Geometry { x, y, width, height } = g.on_pixels(dpi);
    let pixels = |v: f32| (v * dpi).round() as i32;
    let cut = (radius.min(width / 2.0).min(height / 2.0).max(0.0) * dpi * (1.0 - std::f32::consts::FRAC_1_SQRT_2)).ceil() as i32;
    (pixels(x) + cut, pixels(y) + cut, (pixels(width) - 2 * cut).max(0), (pixels(height) - 2 * cut).max(0))
}

/// The pixels of the window to blur for a box of which `shown` is seen: as far around as the
/// blur reads (three deviations), in `inside`, and on multiples of `factor`, so that what is
/// blurred doesn't shimmer when the box moves.
fn backdrop_region(shown: (i32, i32, i32, i32), inside: (i32, i32, i32, i32), deviation: f32, factor: i32) -> (i32, i32, i32, i32) {
    let pad = (3.0 * deviation).ceil() as i32;
    let down = |v: i32| v.div_euclid(factor) * factor;
    let up = |v: i32| down(v + factor - 1);
    // Along x or y: the texels of the box, those that are all inside, one at least.
    let side = |from: i32, length: i32, first: i32, all: i32| {
        let start = down(from - pad).max(up(first));
        let end = up(from + length + pad).min(down(first + all));
        if start < end { (start, end - start) } else { (down(from), factor) }
    };
    let ((x, w), (y, h)) = (side(shown.0, shown.2, inside.0, inside.2), side(shown.1, shown.3, inside.1, inside.3));
    (x, y, w, h)
}

/// How many times smaller a texture is blurred: what a blur of `deviation` pixels erases
/// doesn't need its pixels. 1, 2, 4… up to 16, with a deviation of 2 to 4 texels left.
fn blur_reduction(deviation: f32) -> i32 {
    let mut factor = 1;
    while factor < 16 && deviation / factor as f32 > 4.0 {
        factor *= 2;
    }
    factor
}

/// `source` made `factor` times smaller, then blurred by `deviation` (in texels of the
/// result). The textures used are those of node `nid`, for `what`.
fn blur_reduced(engine: &mut RmlEngine, nid: NodeId, what: &str, source: &Texture2D, factor: i32, deviation: f32) -> RenderTarget {
    let mut source = source.clone();
    let mut left = factor;
    while left > 1 {
        left /= 2;
        // Halved each time: a texel is the average of four, none is left out.
        let (w, h) = ((source.width() / 2.0).ceil(), (source.height() / 2.0).ceil());
        let smaller = engine.get_or_create_clip_render_target(&target_key(engine, nid, &format!("{what}/{left}")), w as u32, h as u32);
        begin_pass(&smaller);
        gl_use_material(PREMULTIPLIED.get_or_init(|| load_premultiplied_material(TEXTURED_VERTEX, TEXTURED_FRAGMENT, Vec::new())));
        draw_target(&source, Rect::new(0.0, 0.0, w, h), Rect::new(0.0, 0.0, 2.0 * w, 2.0 * h));
        end_pass();
        source = smaller.texture.clone();
    }
    let (w, h) = (source.width(), source.height());
    let across = engine.get_or_create_clip_render_target(&target_key(engine, nid, &format!("{what}/x")), w as u32, h as u32);
    let blurred = engine.get_or_create_clip_render_target(&target_key(engine, nid, &format!("{what}/y")), w as u32, h as u32);
    let deviation = deviation.max(0.01);
    blur_pass(&source, &across, vec2(1.0 / w, 0.0), deviation, None);
    blur_pass(&across.texture, &blurred, vec2(0.0, 1.0 / h), deviation, None);
    blurred
}

/// Draw into `into`, cleared, until [`end_pass`]: a unit per texel, from its top left corner.
fn begin_pass(into: &RenderTarget) {
    let (w, h) = (into.texture.width(), into.texture.height());
    push_camera_state();
    set_camera(&Camera2D {
        render_target: Some(into.clone()),
        zoom: vec2(2.0 / w, -2.0 / h),
        target: vec2(w / 2.0, h / 2.0),
        ..Default::default()
    });
    set_scissor(None);
    clear_background(Color::from_rgba(0, 0, 0, 0));
}

fn end_pass() {
    gl_use_default_material();
    pop_camera_state();
}

/// Draw the part `source` (in texels, from the top left corner of what it shows) of the
/// texture of a render target, whose rows go up, in `place`, with the material in use.
fn draw_target(texture: &Texture2D, place: Rect, source: Rect) {
    let (w, h) = (texture.width(), texture.height());
    let corner = |x: f32, y: f32| {
        let (u, v) = ((source.x + x * source.w) / w, 1.0 - (source.y + y * source.h) / h);
        Vertex::new(place.x + x * place.w, place.y + y * place.h, 0.0, u, v, WHITE)
    };
    // SAFETY: no other reference to macroquad's context is held here.
    let gl = unsafe { get_internal_gl() }.quad_gl;
    gl.texture(Some(texture));
    gl.draw_mode(DrawMode::Triangles);
    gl.geometry(&[corner(0.0, 0.0), corner(1.0, 0.0), corner(1.0, 1.0), corner(0.0, 1.0)], &[0, 1, 2, 0, 2, 3]);
}

/// The taps of a pass of blur on each side of a texel: more deviations take a texel in more.
const BLUR_TAPS: f32 = 24.0;

/// Draw `source` blurred along `step` (a texel along x or y) into `into`, of the same size: its
/// colors, or with `tint`, this color by its alpha.
fn blur_pass(source: &Texture2D, into: &RenderTarget, step: Vec2, deviation: f32, tint: Option<Color>) {
    let (w, h) = (into.texture.width(), into.texture.height());
    begin_pass(into);
    // Three deviations on each side, a texel in `stride`.
    let stride = (3.0 * deviation / BLUR_TAPS).ceil().max(1.0);
    let material = BLUR.get_or_init(|| {
        let uniforms = vec![
            UniformDesc::new("u_step", UniformType::Float2),
            UniformDesc::new("u_deviation", UniformType::Float1),
            UniformDesc::new("u_color", UniformType::Float4),
            UniformDesc::new("u_tint", UniformType::Float1),
        ];
        load_premultiplied_material(TEXTURED_VERTEX, BLUR_FRAGMENT, uniforms)
    });
    let color = tint.map_or((0.0, 0.0, 0.0, 0.0), |c| (c.r * c.a, c.g * c.a, c.b * c.a, c.a));
    material.set_uniform("u_step", step * stride);
    material.set_uniform("u_deviation", deviation / stride);
    material.set_uniform("u_color", color);
    material.set_uniform("u_tint", if tint.is_some() { 1.0f32 } else { 0.0 });
    gl_use_material(material);
    draw_texture_ex(source, 0.0, 0.0, WHITE,
        DrawTextureParams { dest_size: Some(vec2(w, h)), flip_y: true, ..Default::default() });
    end_pass();
}

/// Erase a box with rounded corners from the texture being drawn, by `amount` (0 to 1).
fn erase_rounded_rect(g: Geometry, radius: f32, amount: f32, painter: &mut Painter) {
    let dpi = screen_dpi_scale();
    let Some(vertices) = rounded_rect_quad(g, dpi, radius, None, Fill::Plain(Color::new(0.0, 0.0, 0.0, amount))) else {
        return;
    };
    let material = ERASE.get_or_init(|| {
        let uniforms = vec![UniformDesc::new("u_dpi", UniformType::Float1)];
        let erase = BlendState::new(Equation::Add, BlendFactor::Zero, BlendFactor::OneMinusValue(BlendValue::SourceAlpha));
        load_material_blending(ROUNDED_RECT_VERTEX, ROUNDED_RECT_FRAGMENT, uniforms, erase, erase)
    });
    if painter.material != InUse::Erase {
        material.set_uniform("u_dpi", dpi);
        gl_use_material(material);
        painter.material = InUse::Erase;
    }
    draw_quad(&vertices);
}

/// Draw a box with rounded corners and its border, if any, as one quad of the rounded-rect
/// material: its shader computes how much of each pixel is inside the box and inside the
/// border (antialiased corners). A translucent color is blended once everywhere, and the
/// border doesn't show through the fill.
fn draw_rounded_rect(g: Geometry, radius: f32, border: Option<(f32, Color)>, fill: Fill, painter: &mut Painter) {
    let dpi = screen_dpi_scale();
    let Some(quad) = rounded_rect_quad(g, dpi, radius, border, fill) else {
        return;
    };
    let (vertices, indices) = gradient_pieces(quad, fill);
    if vertices.len() != 4 || indices.len() != 6 {
        // Its pieces have corners that are not those of the box: the size of the box is given
        // apart (once per box, which ends a draw call).
        let material = GRADIENT_RECT.get_or_init(|| {
            let uniforms =
                vec![UniformDesc::new("u_dpi", UniformType::Float1), UniformDesc::new("u_half", UniformType::Float2)];
            load_blended_material(GRADIENT_RECT_VERTEX, ROUNDED_RECT_FRAGMENT, uniforms)
        });
        material.set_uniform("u_dpi", dpi);
        material.set_uniform("u_half", quad[2].uv);
        if painter.material != InUse::GradientRect {
            gl_use_material(material);
            painter.material = InUse::GradientRect;
        }
    } else {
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
    }
    // SAFETY: no other reference to macroquad's context is held here.
    let gl = unsafe { get_internal_gl() }.quad_gl;
    gl.texture(None);
    gl.draw_mode(DrawMode::Triangles);
    gl.geometry(&vertices, &indices);
}

/// The quad of a box cut where its gradient starts and ends: before, the first color, after,
/// the last, and between, the colors of the corners of the piece. The colors of the corners
/// of a piece give a gradient exactly only where it is linear: not across these lines (a
/// `gradient_length` shorter than the box). As triangles, with their indices.
fn gradient_pieces(quad: [Vertex; 4], fill: Fill) -> (Vec<Vertex>, Vec<u16>) {
    let whole = (quad.to_vec(), vec![0, 1, 2, 0, 2, 3]);
    let Fill::Gradient { from, to, .. } = fill else {
        return whole;
    };
    let size = (quad[2].uv - quad[0].uv).abs();
    let t = |p: Vec2| fill.t(p, size);
    // The whole box in the gradient (from corner to corner, the usual case): its quad, whose
    // corners have their colors, drawn with the other boxes.
    if quad.iter().all(|v| (-1e-3..=1.0 + 1e-3).contains(&t(v.uv))) {
        return whole;
    }
    let corners: Vec<Vec2> = quad.iter().map(|v| v.uv).collect();
    let center = quad[0].position.truncate() - quad[0].uv;
    let pieces = [
        clip(&corners, |p| -t(p)),
        clip(&clip(&corners, t), |p| 1.0 - t(p)),
        clip(&corners, |p| t(p) - 1.0),
    ];
    let (mut vertices, mut indices) = (Vec::new(), Vec::new());
    // (A corner just where the gradient starts leaves a piece of no area.)
    for piece in pieces.iter().filter(|piece| area(piece) > 1e-3) {
        let first = vertices.len() as u16;
        for &p in piece {
            vertices.push(Vertex {
                position: (center + p).extend(0.0),
                uv: p,
                color: mix(from, to, t(p).clamp(0.0, 1.0)).into(),
                normal: quad[0].normal,
            });
        }
        for i in 1..piece.len() as u16 - 1 {
            indices.extend([first, first + i, first + i + 1]);
        }
    }
    (vertices, indices)
}

/// The part of the convex polygon `points` where `side` is 0 or more (Sutherland–Hodgman).
fn clip(points: &[Vec2], side: impl Fn(Vec2) -> f32) -> Vec<Vec2> {
    let mut kept = Vec::new();
    for (i, &a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        let (sa, sb) = (side(a), side(b));
        if sa >= 0.0 {
            kept.push(a);
        }
        if (sa >= 0.0) != (sb >= 0.0) {
            kept.push(a + (b - a) * (sa / (sa - sb)));
        }
    }
    kept
}

/// The area of a polygon.
fn area(points: &[Vec2]) -> f32 {
    let n = points.len();
    (0..n).map(|i| points[i].perp_dot(points[(i + 1) % n])).sum::<f32>().abs() / 2.0
}

fn mix(from: Color, to: Color, t: f32) -> Color {
    let mix = |a: f32, b: f32| a + (b - a) * t;
    Color::new(mix(from.r, to.r), mix(from.g, to.g), mix(from.b, to.b), mix(from.a, to.a))
}

/// The quad of a box with rounded corners (see [`ROUNDED_RECT_VERTEX`]), `None` if it covers
/// no pixel. Its sides are on the pixel edges where a rectangle drawn without antialiasing
/// stops ([`Geometry::on_pixels`]): they stay sharp, and where they were.
fn rounded_rect_quad(g: Geometry, dpi: f32, radius: f32, border: Option<(f32, Color)>, fill: Fill) -> Option<[Vertex; 4]> {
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
        color: fill.at(vec2(x - cx, y - cy), vec2(width, height)).into(),
        normal: shape,
    };
    Some([corner(x0, y0), corner(x1, y0), corner(x1, y1), corner(x0, y1)])
}

/// How a box is filled.
#[derive(Clone, Copy)]
enum Fill {
    Plain(Color),
    /// From `from` to `to`, along `angle` (degrees, as in CSS: 0 to the top, 90 to the right),
    /// over `length` pixels around the center, or else from corner to corner.
    Gradient { from: Color, to: Color, angle: f32, length: Option<f32> },
}

impl Fill {
    /// Where `p`, from the center of a box of `size`, is on the gradient: 0 at its start, 1 at
    /// its end, beyond them out of it (0 for a plain fill).
    fn t(self, p: Vec2, size: Vec2) -> f32 {
        let Fill::Gradient { angle, length, .. } = self else {
            return 0.0;
        };
        let angle = angle.to_radians();
        let direction = vec2(angle.sin(), -angle.cos());
        // Else as in CSS: the line through the center whose ends see the corners at 0 and 1.
        // Its length changes with the angle; a given one doesn't (a gradient that turns).
        let length = length.unwrap_or((size.x * direction.x).abs() + (size.y * direction.y).abs());
        if length > 0.0 { 0.5 + p.dot(direction) / length } else { 0.0 }
    }

    /// The color at `p`, from the center of a box of `size`.
    fn at(self, p: Vec2, size: Vec2) -> Color {
        match self {
            Fill::Plain(color) => color,
            Fill::Gradient { from, to, .. } => mix(from, to, self.t(p, size).clamp(0.0, 1.0)),
        }
    }
}

/// A shadow inside a Rectangle, as `box-shadow: inset` in CSS: what is left of the box once
/// a copy of it, moved by (`x`, `y`), shrunk by `spread` and blurred over `blur`, is taken away.
struct InnerShadow {
    blur: f32,
    spread: f32,
    x: f32,
    y: f32,
    color: Color,
}

/// The inner shadow of `nid`, `None` when it has none to show.
fn inner_shadow_of(engine: &RmlEngine, nid: NodeId, opacity: f32) -> Option<InnerShadow> {
    let n = names();
    let number = |name| engine.number_of(nid, name, 0.0);
    let (blur, spread, x, y) = (
        number(n.inner_shadow_blur).max(0.0),
        number(n.inner_shadow_spread),
        number(n.inner_shadow_x),
        number(n.inner_shadow_y),
    );
    if blur == 0.0 && spread == 0.0 && x == 0.0 && y == 0.0 {
        return None;
    }
    let color = faded(engine.color_of(nid, n.inner_shadow_color, Color::from_rgba(0, 0, 0, 80)), opacity);
    (color.a > 0.0).then_some(InnerShadow { blur, spread, x, y, color })
}

/// Draw the inner shadow of a box, over its fill, as one quad of the box.
fn draw_inner_shadow(g: Geometry, radius: f32, shadow: &InnerShadow, painter: &mut Painter) {
    let dpi = screen_dpi_scale();
    let Some(vertices) = inner_shadow_quad(g, dpi, radius, shadow) else {
        return;
    };
    let material = INNER_SHADOW.get_or_init(|| {
        let uniforms = vec![UniformDesc::new("u_dpi", UniformType::Float1)];
        load_blended_material(INNER_SHADOW_VERTEX, INNER_SHADOW_FRAGMENT, uniforms)
    });
    if INNER_SHADOW_DPI.swap(dpi.to_bits(), Ordering::Relaxed) != dpi.to_bits() {
        material.set_uniform("u_dpi", dpi);
    }
    if painter.material != InUse::InnerShadow {
        gl_use_material(material);
        painter.material = InUse::InnerShadow;
    }
    draw_quad(&vertices);
}

/// The quad of an inner shadow (see [`INNER_SHADOW_VERTEX`]): the box itself.
fn inner_shadow_quad(g: Geometry, dpi: f32, radius: f32, shadow: &InnerShadow) -> Option<[Vertex; 4]> {
    let Geometry { x: x0, y: y0, width, height } = g.on_pixels(dpi);
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let (x1, y1) = (x0 + width, y0 + height);
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let radius = radius.max(0.0).min(width / 2.0).min(height / 2.0);
    // The shader needs a deviation above 0; this one is drawn sharp.
    let deviation = (shadow.blur / 2.0).max(0.001);
    let shape = vec4(radius, deviation, shadow.x, shadow.y);
    let corner = |x: f32, y: f32| Vertex {
        position: vec3(x, y, shadow.spread),
        uv: vec2(x - cx, y - cy),
        color: shadow.color.into(),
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
static GRADIENT_RECT: OnceLock<Material> = OnceLock::new();
static SHADOW: OnceLock<Material> = OnceLock::new();
/// As [`ROUNDED_RECT_DPI`], for [`SHADOW`].
static SHADOW_DPI: AtomicU32 = AtomicU32::new(0);
static INNER_SHADOW: OnceLock<Material> = OnceLock::new();
/// As [`ROUNDED_RECT_DPI`], for [`INNER_SHADOW`].
static INNER_SHADOW_DPI: AtomicU32 = AtomicU32::new(0);
static ROUNDED_CLIP: OnceLock<Material> = OnceLock::new();
static TEXTURE_SHAPES: OnceLock<Material> = OnceLock::new();
static PREMULTIPLIED: OnceLock<Material> = OnceLock::new();
static BLUR: OnceLock<Material> = OnceLock::new();
static ERASE: OnceLock<Material> = OnceLock::new();
static BACKDROP: OnceLock<Material> = OnceLock::new();
static BACKDROP_ERASE: OnceLock<Material> = OnceLock::new();

/// The vertex shader of a blurred backdrop, a quad as those of [`ROUNDED_RECT_VERTEX`]: where
/// the texture is read comes from the position (`u_part`: an offset, then a scale).
const BACKDROP_VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
attribute vec4 normal;

uniform mat4 Model;
uniform mat4 Projection;
uniform vec4 u_part;

varying vec2 v_pos;
varying vec3 v_shape;
varying vec2 v_uv;
varying vec2 v_at;

void main() {
    gl_Position = Projection * Model * vec4(position, 1.0);
    v_at = position.xy;
    v_pos = texcoord;
    v_shape = vec3(abs(texcoord), normal.x);
    v_uv = u_part.xy + position.xy * u_part.zw;
}
"#;

/// The fragment shader of a blurred backdrop: the texture (premultiplied) inside the box, whose
/// edge is that of [`ROUNDED_RECT_FRAGMENT`], and inside what is seen of the window (`u_frame`,
/// `u_corner`: a node over the window doesn't show in its cut corners). With `u_erase` 1, only
/// how much of the pixel is inside.
const BACKDROP_FRAGMENT: &str = r#"#version 100
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif

varying vec2 v_pos;
varying vec3 v_shape;
varying vec2 v_uv;
varying vec2 v_at;

uniform sampler2D Texture;
uniform float u_dpi;
uniform float u_opacity;
uniform vec4 u_frame;
uniform float u_corner;
uniform float u_erase;

// How much of the pixel is in the box of half size `half_size`, `p` from its center.
float covered(vec2 p, vec2 half_size, float radius) {
    vec2 q = abs(p) - half_size + radius;
    float d = (length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius) * u_dpi;
    return clamp(0.5 - d, 0.0, 1.0);
}

void main() {
    float inside = covered(v_pos, v_shape.xy, v_shape.z) * covered(v_at - u_frame.xy, u_frame.zw, u_corner);
    vec4 color = u_erase > 0.5 ? vec4(1.0) : texture2D(Texture, v_uv);
    gl_FragColor = color * inside * u_opacity;
}
"#;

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

/// The vertex shader of the boxes with a gradient shorter than them: as
/// [`ROUNDED_RECT_VERTEX`], but the box is cut in pieces whose corners are not its own: its half size is the uniform `u_half`.
const GRADIENT_RECT_VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
attribute vec4 normal;

uniform mat4 Model;
uniform mat4 Projection;
uniform vec2 u_half;

varying vec2 v_pos;
varying vec4 v_shape;
varying vec4 v_fill;
varying vec4 v_border;

void main() {
    gl_Position = Projection * Model * vec4(position, 1.0);
    v_pos = texcoord;
    v_shape = vec4(u_half, normal.xy);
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

/// The vertex shader of the inner shadows, one quad per box. Each corner has its position from
/// the center of the box in `texcoord` (so its half size, once the sign is dropped), the color
/// in `color0`, the spread in the z of `position`, and in `normal` the radius of the box, the
/// deviation of the blur and the offset of the shadow.
const INNER_SHADOW_VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
attribute vec4 normal;

uniform mat4 Model;
uniform mat4 Projection;

varying vec2 v_pos;
varying vec3 v_box;
varying vec4 v_shape;
varying vec4 v_color;

void main() {
    gl_Position = Projection * Model * vec4(position.xy, 0.0, 1.0);
    v_pos = texcoord;
    // The half size of the box, the same at each corner, and the spread.
    v_box = vec3(abs(texcoord), position.z);
    v_shape = normal;
    v_color = color0 / 255.0;
}
"#;

/// The fragment shader of the inner shadows: inside the box, the part a blurred copy of it,
/// moved and shrunk, doesn't cover (the blur as in [`SHADOW_FRAGMENT`]).
const INNER_SHADOW_FRAGMENT: &str = r#"#version 100
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif

varying vec2 v_pos;
varying vec3 v_box;
varying vec4 v_shape;
varying vec4 v_color;

uniform float u_dpi;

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

float blurred_row(float x, float y, vec2 size, float radius, float deviation) {
    float into_corner = min(size.y - radius - abs(y), 0.0);
    float row = size.x - radius + sqrt(max(0.0, radius * radius - into_corner * into_corner));
    vec2 edges = 0.5 + 0.5 * erf((x + vec2(-row, row)) * (0.70710678 / deviation));
    return edges.y - edges.x;
}

void main() {
    vec2 half_box = v_box.xy;
    float radius = v_shape.x;
    float inside = clamp(0.5 - distance_to(v_pos, half_box, radius), 0.0, 1.0);
    if (inside <= 0.0) {
        discard;
    }
    // The copy that is taken away: moved, shrunk by the spread.
    vec2 size = max(half_box - v_box.z, vec2(0.0));
    float hole_radius = radius > 0.0 ? clamp(radius - v_box.z, 0.0, min(size.x, size.y)) : 0.0;
    vec2 p = v_pos - v_shape.zw;
    float deviation = v_shape.y;
    float hole = 0.0;
    if (size.x > 0.0 && size.y > 0.0) {
        if (deviation * u_dpi < 0.5) {
            hole = clamp(0.5 - distance_to(p, size, hole_radius), 0.0, 1.0);
        } else {
            float reach = 3.0 * deviation;
            float start = clamp(-reach, p.y - size.y, p.y + size.y);
            float end = clamp(reach, p.y - size.y, p.y + size.y);
            float step_y = (end - start) / 4.0;
            float y = start + step_y * 0.5;
            for (int i = 0; i < 4; i++) {
                float weight = exp(-(y * y) / (2.0 * deviation * deviation)) / (2.50662827 * deviation);
                hole += blurred_row(p.x, p.y - y, size, hole_radius, deviation) * weight * step_y;
                y += step_y;
            }
        }
    }
    float alpha = v_color.a * inside * (1.0 - clamp(hole, 0.0, 1.0));
    if (alpha <= 0.0) {
        discard;
    }
    gl_FragColor = vec4(v_color.rgb, alpha);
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

/// The fragment shader of a pass of a blur: the texture (premultiplied) around the texel
/// along `u_step`, weighted by a Gaussian of `u_deviation` steps; or `u_color` (premultiplied)
/// by its alpha when `u_tint` is 1.
const BLUR_FRAGMENT: &str = r#"#version 100
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
varying vec2 uv;
varying vec4 color;
uniform sampler2D Texture;
uniform vec2 u_step;
uniform float u_deviation;
uniform vec4 u_color;
uniform float u_tint;

void main() {
    vec4 sum = vec4(0.0);
    float total = 0.0;
    for (int i = -24; i <= 24; i++) {
        float x = float(i);
        float weight = exp(-(x * x) / (2.0 * u_deviation * u_deviation));
        sum += weight * texture2D(Texture, uv + u_step * x);
        total += weight;
    }
    vec4 blurred = sum / total;
    gl_FragColor = u_tint > 0.5 ? u_color * blurred.a : blurred;
}
"#;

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
    let over = |source| BlendState::new(Equation::Add, source, BlendFactor::OneMinusValue(BlendValue::SourceAlpha));
    load_material_blending(vertex, fragment, uniforms, over(source), over(BlendFactor::One))
}

fn load_material_blending(vertex: &str, fragment: &str, uniforms: Vec<UniformDesc>, color: BlendState, alpha: BlendState) -> Material {
    load_material(
        ShaderSource::Glsl { vertex, fragment },
        MaterialParams {
            pipeline_params: PipelineParams {
                color_blend: Some(color),
                alpha_blend: Some(alpha),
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
    fn a_gradient_goes_from_corner_to_corner() {
        let (from, to) = (Color::new(1.0, 0.0, 0.0, 1.0), Color::new(0.0, 0.0, 1.0, 1.0));
        let near = |a: Color, b: Color| {
            let d = (a.r - b.r).abs() + (a.g - b.g).abs() + (a.b - b.b).abs() + (a.a - b.a).abs();
            assert!(d < 1e-4, "{a:?} is not {b:?}");
        };
        let size = vec2(200.0, 40.0);
        let fill = Fill::Gradient { from, to, angle: 135.0, length: None };
        // At 135°, the top left corner has the first color, the bottom right the last.
        near(fill.at(vec2(-100.0, -20.0), size), from);
        near(fill.at(vec2(100.0, 20.0), size), to);
        near(fill.at(vec2(0.0, 0.0), size), Color::new(0.5, 0.0, 0.5, 1.0));
        // At 180°, from top to bottom: the same color along a row.
        let down = Fill::Gradient { from, to, angle: 180.0, length: None };
        near(down.at(vec2(-100.0, -20.0), size), from);
        near(down.at(vec2(100.0, -20.0), size), from);
        near(down.at(vec2(0.0, 20.0), size), to);
        // A given length, the same at every angle: past it, the colors of its ends.
        let square = vec2(140.0, 140.0);
        for angle in [0.0, 30.0, 45.0, 135.0, 200.0] {
            let fixed = Fill::Gradient { from, to, angle, length: Some(140.0) };
            let r = (angle as f32).to_radians();
            let edge = vec2(r.sin(), -r.cos()) * 70.0;
            near(fixed.at(-edge, square), from);
            near(fixed.at(edge, square), to);
            near(fixed.at(edge / 2.0, square), Color::new(0.25, 0.0, 0.75, 1.0));
        }
        near(Fill::Gradient { from, to, angle: 180.0, length: Some(20.0) }.at(vec2(0.0, 20.0), size), to);
    }

    #[test]
    fn a_gradient_shorter_than_its_box_is_cut_where_it_starts_and_ends() {
        let (from, to) = (Color::new(1.0, 0.0, 0.0, 1.0), Color::new(0.0, 0.0, 1.0, 1.0));
        let g = Geometry { x: 0.0, y: 0.0, width: 140.0, height: 140.0 };
        // At 45°, the corners are 99 px from the center: past the 140 px of the gradient.
        let fill = Fill::Gradient { from, to, angle: 45.0, length: Some(140.0) };
        let quad = rounded_rect_quad(g, 1.0, 70.0, None, fill).unwrap();
        let (vertices, indices) = gradient_pieces(quad, fill);
        assert_eq!(indices.len() % 3, 0);
        // Every vertex has the exact color of its place, none clamped inside a piece.
        for v in &vertices {
            let want: [u8; 4] = fill.at(v.uv, vec2(140.0, 140.0)).into();
            assert_eq!(v.color, want, "at {:?}", v.uv);
        }
        // Three pieces: the corner before the start, the gradient, the corner after the end.
        assert_eq!(indices.len() / 3, 1 + 4 + 1, "{} triangles", indices.len() / 3);
        // A gradient over its whole box is left a quad.
        let whole = Fill::Gradient { from, to, angle: 45.0, length: None };
        let (_, indices) = gradient_pieces(rounded_rect_quad(g, 1.0, 70.0, None, whole).unwrap(), whole);
        assert_eq!(indices.len(), 6);
    }

    #[test]
    fn a_rounded_rect_is_one_quad_with_its_shape_in_each_corner() {
        let g = Geometry { x: 10.3, y: 20.5, width: 50.0, height: 30.0 };
        let fill = Color::from_rgba(10, 20, 30, 128);
        let border = Color::from_rgba(1, 2, 3, 255);
        let quad = rounded_rect_quad(g, 1.0, 100.0, Some((2.0, border)), Fill::Plain(fill)).unwrap();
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
        let quad = rounded_rect_quad(g, 1.0, 4.0, None, Fill::Plain(fill)).unwrap();
        assert_eq!((quad[0].normal.x, quad[0].normal.y), (4.0, 0.0));
        // A box that covers no pixel center draws nothing (10.6 to 10.9).
        let thin = Geometry { x: 10.6, width: 0.3, ..g };
        assert!(rounded_rect_quad(thin, 1.0, 4.0, None, Fill::Plain(fill)).is_none());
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
    fn a_layer_draws_as_far_as_its_shadow_goes() {
        let g = Geometry { x: 10.0, y: 20.0, width: 50.0, height: 30.0 };
        assert_eq!(layer_region(g, 0.0, None), g);
        // Three deviations of 5 (a blur of 10), the offset of 4, and a pixel more.
        let shadow = LayerShadow { blur: 10.0, x: -4.0, y: 2.0, color: BLACK };
        let region = layer_region(g, 0.0, Some(&shadow));
        assert_eq!(region, Geometry { x: -10.0, y: 0.0, width: 90.0, height: 70.0 });
        // Its own blur, without a shadow.
        assert_eq!(layer_region(g, 10.0, None), Geometry { x: -6.0, y: 4.0, width: 82.0, height: 62.0 });

        let mut engine = RmlEngine::new();
        let node = engine.create_node("shape", ItemTypeEnum::Node).unwrap();
        assert!(layer_shadow_of(&engine, node, 1.0).is_none());
        engine.create_property(node, "layer_shadow_blur", crate::AbstractValue::Number(12.0));
        let shadow = layer_shadow_of(&engine, node, 0.5).unwrap();
        assert_eq!((shadow.blur, shadow.x, shadow.color.a), (12.0, 0.0, 80.0 / 255.0 * 0.5));
    }

    #[test]
    fn a_backdrop_is_blurred_from_around_what_is_seen_of_it_on_fixed_texels() {
        let window = (0, 0, 401, 300);
        // A deviation of 10: a texel for 4 pixels, 30 pixels more on each side.
        assert_eq!(blur_reduction(10.0), 4);
        assert_eq!(backdrop_region((101, 102, 50, 50), window, 10.0, 4), (68, 72, 116, 112));
        // In the window: its last column, not a whole texel, is left out.
        assert_eq!(backdrop_region((0, 0, 401, 20), window, 10.0, 4), (0, 0, 400, 52));
        // In a clip: the texels that are all in it, one at least.
        assert_eq!(backdrop_region((101, 102, 50, 50), (99, 99, 60, 60), 10.0, 4), (100, 100, 56, 56));
        assert_eq!(backdrop_region((101, 102, 2, 50), (101, 99, 2, 60), 10.0, 4), (100, 100, 4, 56));
        // The corners of a radius of 10 cut 2.9 pixels on each side.
        let g = Geometry { x: 10.0, y: 20.0, width: 50.0, height: 30.0 };
        assert_eq!((without_corners(g, 10.0, 1.0), without_corners(g, 0.0, 2.0)), ((13, 23, 44, 24), (20, 40, 100, 60)));
        assert_eq!((blur_reduction(0.5), blur_reduction(4.0), blur_reduction(5.0), blur_reduction(1000.0)), (1, 1, 2, 16));
    }

    #[test]
    fn a_rectangle_has_a_shadow_when_one_of_its_numbers_is_given() {
        let mut engine = RmlEngine::new();
        let node = engine.create_node("box", ItemTypeEnum::Rectangle).unwrap();
        assert!(shadow_of(&engine, node, 1.0).is_none());
        engine.create_property(node, "shadow_color", crate::AbstractValue::Color(RED));
        assert!(shadow_of(&engine, node, 1.0).is_none());
        engine.create_property(node, "shadow_y", crate::AbstractValue::Number(4.0));
        let shadow = shadow_of(&engine, node, 0.5).unwrap();
        assert_eq!((shadow.y, shadow.blur, shadow.color.a), (4.0, 0.0, 0.5));
        assert!(shadow_of(&engine, node, 0.0).is_none());
    }
}
