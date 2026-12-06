//! Drawing: the nodes laid out by [`RmlEngine::layout`], with the geometry and the text
//! lines it computed.
//!
//! Two passes: the nodes with `z_index` 0, then those above 0 (overlays) with their
//! subtrees, in tree order. An overlay escapes the clipping of its ancestors.

use crate::arena::NodeId;
use crate::layout::{Geometry, TextLines};
use crate::names::names;
use crate::{ItemTypeEnum, RmlEngine};
use macroquad::prelude::*;

/// Lay out the tree in the window ([`RmlEngine::layout`]), then draw it.
pub fn draw_root(engine: &mut RmlEngine) {
    // Left non-empty only if a previous frame was interrupted.
    engine.clip_stack.clear();

    let t_layout = std::time::Instant::now();
    engine.layout(miniquad::window::screen_size());
    engine.t_layout += t_layout.elapsed().as_micros() as u64;

    let Some(root) = engine.get_root_node_id() else {
        return;
    };
    let g = engine.arena.get_node(root).map(|n| n.geometry).unwrap_or_default();
    let color = engine.color_of(root, names().color, RED);
    draw_rectangle(g.x, g.y, g.width, g.height, color);

    let t_pass1 = std::time::Instant::now();
    paint_children(engine, root, false);
    engine.t_draw_pass1 += t_pass1.elapsed().as_micros() as u64;
    let t_pass2 = std::time::Instant::now();
    paint_children(engine, root, true);
    engine.t_draw_pass2 += t_pass2.elapsed().as_micros() as u64;
}

/// Lay out the children of `node_id` as if it were at `parent_pos`, then draw them (the
/// node itself is neither laid out nor drawn).
pub fn draw_childs(engine: &mut RmlEngine, node_id: &str, parent_pos: (f32, f32)) {
    let Some(&nid) = engine.arena.id_to_node_id.get(node_id) else {
        return;
    };
    engine.layout_subtree(nid, parent_pos);
    paint_children(engine, nid, false);
    paint_children(engine, nid, true);
}

/// Draw the children of `parent` and their subtrees: in the first pass (`overlay` false)
/// those with z 0; in the second one the overlays (z > 0), found through the nodes that
/// have one below them.
fn paint_children(engine: &mut RmlEngine, parent: NodeId, overlay: bool) {
    let n = names();
    let count = match engine.arena.get_node(parent) {
        Some(node) => node.children.len(),
        None => return,
    };
    // Drawing runs no user code: the tree doesn't change during it.
    for i in 0..count {
        let Some(nid) = engine.arena.get_node(parent).and_then(|p| p.children.get_index(i).copied())
        else {
            break;
        };
        let Some(node) = engine.arena.get_node(nid) else {
            continue;
        };
        let (kind, g, z, has_overlay) =
            (node.node_type, node.geometry, node.z_index_cache, node.has_overlay_descendant);

        if !engine.bool_of(nid, n.visible, true) {
            continue;
        }
        if overlay && z == 0.0 {
            if has_overlay {
                paint_children(engine, nid, true);
            }
            continue;
        }
        if !overlay && z > 0.0 {
            continue;
        }

        paint_node(engine, nid, kind, g);

        let clip = engine.bool_of(nid, n.clip, false);
        let radius = engine.number_of(nid, n.radius, 0.0);
        if clip && radius > 0.0 {
            paint_rounded_clip(engine, nid, g, radius);
        } else if clip {
            let dpi = screen_dpi_scale();
            push_scissor(engine, (
                (g.x * dpi) as i32, (g.y * dpi) as i32,
                (g.width * dpi).ceil() as i32, (g.height * dpi).ceil() as i32,
            ));
            paint_children(engine, nid, false);
            if overlay {
                paint_children(engine, nid, true);
            }
            pop_scissor(engine);
        } else {
            paint_children(engine, nid, false);
            if overlay {
                paint_children(engine, nid, true);
            }
        }
    }
}

/// Draw the node itself (not its children).
fn paint_node(engine: &RmlEngine, nid: NodeId, kind: ItemTypeEnum, g: Geometry) {
    let n = names();
    let Geometry { x, y, width, height } = g;
    match kind {
        ItemTypeEnum::Rectangle => {
            let color = engine.color_of(nid, n.color, WHITE);
            let radius = engine.number_of(nid, n.radius, 0.0);
            let border_width = engine.number_of(nid, n.border_width, 0.0);
            if border_width > 0.0 {
                let border_color = engine.color_of(nid, n.border_color, Color::from_rgba(0, 0, 0, 255));
                if radius > 0.0 {
                    draw_round_rect(x, y, width, height, radius, border_color);
                    let bw = border_width;
                    draw_round_rect(x + bw, y + bw, (width - 2.0*bw).max(0.0), (height - 2.0*bw).max(0.0), (radius - bw).max(0.0), color);
                } else {
                    draw_rectangle(x, y, width, height, color);
                    draw_rectangle_lines(x, y, width, height, border_width, border_color);
                }
            } else if radius > 0.0 {
                draw_round_rect(x, y, width, height, radius, color);
            } else {
                draw_rectangle(x, y, width, height, color);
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
                color: engine.color_of(nid, n.color, WHITE),
                ..Default::default()
            };
            paint_text(lines, x, y, &params);
        }
        ItemTypeEnum::TextInput => {
            // Pure functional node — no rendering. All visuals live in the wrapping component.
        }
        ItemTypeEnum::MouseArea => {
            if engine.bool_of(nid, n.debug, false) {
                let debug_color = engine.color_of(nid, n.debug_color, Color::from_rgba(255, 0, 0, 50));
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
                draw_texture_ex(texture, tx, ty, WHITE, DrawTextureParams { dest_size: Some(Vec2::new(tw, th)), ..Default::default() });
            }
        }
        _ => {}
    }
}

/// Draw the lines of a Text at (`x`, `y`), on whole device pixels. In super mode, each
/// character is drawn on its own at twice the size and half the scale, and advanced by its
/// width at the visual size, for an even spacing.
fn paint_text(lines: &TextLines, x: f32, y: f32, params: &TextParams) {
    let dpi = screen_dpi_scale();
    let snap = |v: f32| (v * dpi).round() / dpi;
    let sx = snap(x);
    let mut buf = [0u8; 4];
    for (i, line) in lines.lines.iter().enumerate() {
        let ly = snap(y + lines.baseline + (i as f32 * lines.step));
        if lines.super_mode() {
            let mut cx = sx;
            for (ch, advance) in line.text.chars().zip(&line.advances) {
                draw_text_ex(&*ch.encode_utf8(&mut buf), cx, ly, params.clone());
                cx += advance;
            }
        } else {
            draw_text_ex(&line.text, sx, ly, params.clone());
        }
    }
}

/// The children of a node with `clip` and a `radius`: drawn into a texture, then drawn with
/// rounded corners. The overlays among them are not drawn here.
fn paint_rounded_clip(engine: &mut RmlEngine, nid: NodeId, g: Geometry, radius: f32) {
    let Geometry { x, y, width, height } = g;
    let dpi = screen_dpi_scale();
    let rt_w = (width * dpi).ceil() as u32;
    let rt_h = (height * dpi).ceil() as u32;
    let str_id = engine.arena.get_node(nid).map(|n| n.id.clone()).unwrap_or_default();
    let rt = engine.get_or_create_clip_render_target(&str_id, rt_w, rt_h);
    push_camera_state();
    set_camera(&Camera2D {
        render_target: Some(rt.clone()),
        zoom: vec2(2.0 / width, -2.0 / height),
        target: vec2(x + width / 2.0, y + height / 2.0),
        ..Default::default()
    });
    // The scissor rectangles are in window coordinates: not valid in the render target.
    let saved_clips = std::mem::take(&mut engine.clip_stack);
    set_scissor(None);
    clear_background(Color::from_rgba(0, 0, 0, 0));
    paint_children(engine, nid, false);
    pop_camera_state();
    engine.clip_stack = saved_clips;
    set_scissor(engine.clip_stack.last().copied());
    engine.ensure_clip_material();
    let material = engine.clip_material.clone().unwrap();
    material.set_uniform("u_size", (width, height));
    material.set_uniform("u_radius", radius);
    gl_use_material(&material);
    draw_texture_ex(&rt.texture, x, y, WHITE,
        DrawTextureParams { dest_size: Some(vec2(width, height)), flip_y: true, ..Default::default() });
    gl_use_default_material();
}

pub fn draw_round_rect(x: f32, y: f32, w: f32, h: f32, r: f32, color: Color) {
    use std::f32::consts::{FRAC_PI_2, PI};
    // The radius can't exceed half the smallest side.
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    if r <= 0.0 {
        draw_rectangle(x, y, w, h, color);
        return;
    }
    // Non-overlapping pieces, so that a translucent color is blended only once everywhere:
    // a full-height central band, two side bands, four quarter discs.
    draw_rectangle(x + r, y, w - 2.0 * r, h, color);
    draw_rectangle(x, y + r, r, h - 2.0 * r, color);
    draw_rectangle(x + w - r, y + r, r, h - 2.0 * r, color);
    let segments = ((r * 0.75) as usize).clamp(5, 32);
    for (cx, cy, start) in [
        (x + r, y + r, PI),               // top-left: left → up
        (x + w - r, y + r, 1.5 * PI),     // top-right: up → right
        (x + w - r, y + h - r, 0.0),      // bottom-right: right → down
        (x + r, y + h - r, FRAC_PI_2),    // bottom-left: down → left
    ] {
        let center = vec2(cx, cy);
        let mut prev = vec2(cx + r * start.cos(), cy + r * start.sin());
        for i in 1..=segments {
            let a = start + FRAC_PI_2 * i as f32 / segments as f32;
            let p = vec2(cx + r * a.cos(), cy + r * a.sin());
            draw_triangle(center, prev, p, color);
            prev = p;
        }
    }
}

/// Clip the drawing to `rect` (window pixels) intersected with the current clip, until the
/// matching `pop_scissor`: nested clipped nodes stay clipped by their clipped ancestors.
fn push_scissor(engine: &mut RmlEngine, rect: (i32, i32, i32, i32)) {
    let clipped = match engine.clip_stack.last() {
        Some(&top) => intersect_rects(top, rect),
        None => rect,
    };
    engine.clip_stack.push(clipped);
    set_scissor(Some(clipped));
}

/// Restore the clip that was active before the matching `push_scissor`.
fn pop_scissor(engine: &mut RmlEngine) {
    engine.clip_stack.pop();
    set_scissor(engine.clip_stack.last().copied());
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
    use super::intersect_rects;

    #[test]
    fn rect_intersection() {
        assert_eq!(intersect_rects((0, 0, 100, 100), (50, 20, 100, 30)), (50, 20, 50, 30));
        assert_eq!(intersect_rects((0, 0, 10, 10), (20, 20, 5, 5)), (20, 20, 0, 0));
        assert_eq!(intersect_rects((10, 10, 50, 50), (0, 0, 200, 200)), (10, 10, 50, 50));
    }
}
