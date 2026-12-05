use crate::{ItemTypeEnum, RmlEngine};
use macroquad::prelude::*;

// Both measure_text and draw_text_ex handle DPI scaling internally in macroquad 0.4+,
// so pass the logical font_size to both.
fn dpi_measure(text: &str, font: Option<&Font>, font_size_logical: f32) -> TextDimensions {
    measure_text(text, font, font_size_logical as u16, 1.0)
}

#[derive(Debug, Clone, PartialEq)]
enum Anchor {
    Top,
    Bottom,
    Left,
    Right,
    HorizontalCenter,
    VerticalCenter,
    Center,
    Fill,
}

impl Anchor {
    fn from_str(s: &str) -> Option<Self> {
        match s {
            "top" => Some(Anchor::Top),
            "bottom" => Some(Anchor::Bottom),
            "left" => Some(Anchor::Left),
            "right" => Some(Anchor::Right),
            "horizontal_center" => Some(Anchor::HorizontalCenter),
            "vertical_center" => Some(Anchor::VerticalCenter),
            "center" => Some(Anchor::Center),
            "fill" => Some(Anchor::Fill),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
struct Margins {
    top: f32,
    bottom: f32,
    left: f32,
    right: f32,
}

impl Margins {
    fn new(engine: &RmlEngine, node_id: &str) -> Self {
        let base_margin = engine.get_number_property_of_node(node_id, "margins", 0.0);
        // Specific margins are registered with 0.0 by default, so the get_number fallback
        // is never reached. Fall back to base_margin explicitly when value is still 0.
        let use_or_base = |v: f32| if v == 0.0 { base_margin } else { v };
        Self {
            top: use_or_base(engine.get_number_property_of_node(node_id, "top_margin", 0.0)),
            bottom: use_or_base(engine.get_number_property_of_node(node_id, "bottom_margin", 0.0)),
            left: use_or_base(engine.get_number_property_of_node(node_id, "left_margin", 0.0)),
            right: use_or_base(engine.get_number_property_of_node(node_id, "right_margin", 0.0)),
        }
    }

    fn new_nid(engine: &RmlEngine, nid: crate::arena::NodeId) -> Self {
        let base_margin = engine.get_number_prop_nid(nid, "margins", 0.0);
        let use_or_base = |v: f32| if v == 0.0 { base_margin } else { v };
        Self {
            top:    use_or_base(engine.get_number_prop_nid(nid, "top_margin",    0.0)),
            bottom: use_or_base(engine.get_number_prop_nid(nid, "bottom_margin", 0.0)),
            left:   use_or_base(engine.get_number_prop_nid(nid, "left_margin",   0.0)),
            right:  use_or_base(engine.get_number_prop_nid(nid, "right_margin",  0.0)),
        }
    }

    fn apply_anchor_constraints(&mut self, anchors: &[Anchor]) {
        for anchor in anchors {
            match anchor {
                Anchor::HorizontalCenter => {
                    self.left = 0.0;
                    self.right = 0.0;
                }
                Anchor::VerticalCenter => {
                    self.top = 0.0;
                    self.bottom = 0.0;
                }
                Anchor::Center if anchors.len() == 1 => {
                    self.left = 0.0;
                    self.right = 0.0;
                    self.top = 0.0;
                    self.bottom = 0.0;
                }
                _ => {} // other anchors keep their margins
            }
        }

        // if fill is specified, don't alter margins
        if anchors.contains(&Anchor::Fill) {
            return;
        }

        // special logic: if we don't have the corresponding anchor, no margin
        if !anchors.contains(&Anchor::Left) {
            self.left = 0.0;
        }
        if !anchors.contains(&Anchor::Right) {
            self.right = 0.0;
        }
        if !anchors.contains(&Anchor::Top) {
            self.top = 0.0;
        }
        if !anchors.contains(&Anchor::Bottom) {
            self.bottom = 0.0;
        }
    }
}

#[derive(Debug, Clone)]
struct Geometry {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl Geometry {
    fn new(engine: &RmlEngine, node_id: &str) -> Self {
        let mut geometry = Self {
            x: engine.get_number_property_of_node(node_id, "x", 0.0),
            y: engine.get_number_property_of_node(node_id, "y", 0.0),
            width: engine.get_number_property_of_node(node_id, "width", 0.0),
            height: engine.get_number_property_of_node(node_id, "height", 0.0),
        };

        // Column/Repeater: compute size from children's last-frame computed positions.
        // We read absolute computed_x/y but only use the bounding-box SIZE (max-min),
        // never the absolute position — that is handled by anchors + apply_margins below.
        if let Some(node) = engine.get_node_by_id(node_id) {
            if node.node_type == ItemTypeEnum::Column
                || node.node_type == ItemTypeEnum::Row
                || node.node_type == ItemTypeEnum::Repeater
            {
                // Column sees through Repeater children; Repeater uses its direct children.
                let children_ids = if node.node_type == ItemTypeEnum::Column
                    || node.node_type == ItemTypeEnum::Row
                {
                    engine.get_flat_children_str_ids_by_id(node_id)
                } else {
                    engine
                        .get_children_str_ids_by_id(node_id)
                        .unwrap_or_default()
                };

                let mut min_x = f32::MAX;
                let mut min_y = f32::MAX;
                let mut max_x = f32::MIN;
                let mut max_y = f32::MIN;

                for child_id in &children_ids {
                    let child_x = engine.get_number_property_of_node(child_id, "computed_x", 0.0);
                    let child_y = engine.get_number_property_of_node(child_id, "computed_y", 0.0);
                    let child_width =
                        engine.get_number_property_of_node(child_id, "computed_width", 0.0);
                    let child_height =
                        engine.get_number_property_of_node(child_id, "computed_height", 0.0);

                    if child_x < min_x {
                        min_x = child_x;
                    }
                    if child_y < min_y {
                        min_y = child_y;
                    }
                    if child_x + child_width > max_x {
                        max_x = child_x + child_width;
                    }
                    if child_y + child_height > max_y {
                        max_y = child_y + child_height;
                    }
                }

                if min_x < f32::MAX && min_y < f32::MAX {
                    // Only update size; x/y come from the node's own x/y properties,
                    // anchors, and margins — not from children's bounding box position.
                    geometry.width = max_x - min_x;
                    geometry.height = max_y - min_y;
                }
            }
        }

        // if the node is a text, and don't have a width or height, we need to measure its size
        if let Some(node) = engine.get_node_by_id(node_id) {
            if node.node_type == ItemTypeEnum::Text {
                let text = engine.get_string_property_of_node(node_id, "text", String::new());
                let font_size = engine.get_number_property_of_node(node_id, "font_size", 20.0);
                let wanted_font =
                    engine.get_string_property_of_node(node_id, "font", String::new());

                // mesure the text dimensions
                let text_dimensions =
                    dpi_measure(&text, engine.get_effective_font(&wanted_font), font_size);
                if geometry.width == 0.0 {
                    geometry.width = text_dimensions.width;
                }
                if geometry.height == 0.0 {
                    geometry.height = text_dimensions.height;
                }
            }
        }

        geometry
    }

    fn apply_anchors(&mut self, anchors: &[Anchor], parent_size: (f32, f32)) {
        let (parent_width, parent_height) = parent_size;

        for anchor in anchors {
            match anchor {
                Anchor::Top => self.y = 0.0,
                Anchor::Bottom => self.y = parent_height - self.height,
                Anchor::Left => self.x = 0.0,
                Anchor::Right => self.x = parent_width - self.width,
                Anchor::HorizontalCenter => self.x = (parent_width - self.width) / 2.0,
                Anchor::VerticalCenter => self.y = (parent_height - self.height) / 2.0,
                Anchor::Center => {
                    self.x = (parent_width - self.width) / 2.0;
                    self.y = (parent_height - self.height) / 2.0;
                }
                Anchor::Fill => {
                    self.x = 0.0;
                    self.y = 0.0;
                    self.width = parent_width;
                    self.height = parent_height;
                }
            }
        }

        // Gestion des cas spéciaux pour le remplissage
        if anchors.contains(&Anchor::Top) && anchors.contains(&Anchor::Bottom) {
            self.y = 0.0;
            self.height = parent_height;
        }
        if anchors.contains(&Anchor::Left) && anchors.contains(&Anchor::Right) {
            self.x = 0.0;
            self.width = parent_width;
        }
    }

    fn apply_margins(&mut self, margins: &Margins, anchors: &[Anchor], parent_pos: (f32, f32)) {
        let (parent_x, parent_y) = parent_pos;

        // fill special case; if fill is specified, also alter the width and height
        if anchors.contains(&Anchor::Fill) {
            self.x = parent_x + self.x + margins.left;
            self.y = parent_y + self.y + margins.top;
            self.width = self.width - margins.left - margins.right;
            self.height = self.height - margins.top - margins.bottom;
        } else {
            self.x = parent_x + self.x + margins.left - margins.right;
            self.y = parent_y + self.y + margins.top - margins.bottom;
        }
    }
}

fn parse_anchors(anchor_string: &str) -> Vec<Anchor> {
    anchor_string
        .split("__")
        .filter_map(|s| Anchor::from_str(s.trim()))
        .collect()
}

fn get_parent_size(engine: &RmlEngine, node_id: &str) -> (f32, f32) {
    match engine.get_parent_by_id(node_id) {
        Some(parent) => {
            let width = engine.get_number_property_of_node(&parent.id, "computed_width", 0.0);
            let height = engine.get_number_property_of_node(&parent.id, "computed_height", 0.0);
            (width, height)
        }
        None => (0.0, 0.0),
    }
}

// ── NodeId-based geometry helpers (hot path — no id_to_node_id string lookup) ─

impl Geometry {
    fn new_nid(engine: &RmlEngine, nid: crate::arena::NodeId) -> Self {
        let mut geometry = Self {
            x:      engine.get_number_prop_nid(nid, "x",      0.0),
            y:      engine.get_number_prop_nid(nid, "y",      0.0),
            width:  engine.get_number_prop_nid(nid, "width",  0.0),
            height: engine.get_number_prop_nid(nid, "height", 0.0),
        };

        if let Some(node) = engine.arena.get_node(nid) {
            if node.node_type == ItemTypeEnum::Column
                || node.node_type == ItemTypeEnum::Row
                || node.node_type == ItemTypeEnum::Repeater
            {
                let node_str_id = node.id.clone();
                let children_ids = if node.node_type == ItemTypeEnum::Column
                    || node.node_type == ItemTypeEnum::Row
                {
                    engine.get_flat_children_str_ids_by_id(&node_str_id)
                } else {
                    engine.get_children_str_ids_by_id(&node_str_id).unwrap_or_default()
                };
                let mut min_x = f32::MAX; let mut min_y = f32::MAX;
                let mut max_x = f32::MIN; let mut max_y = f32::MIN;
                for child_id in &children_ids {
                    let cx = engine.get_number_property_of_node(child_id, "computed_x",      0.0);
                    let cy = engine.get_number_property_of_node(child_id, "computed_y",      0.0);
                    let cw = engine.get_number_property_of_node(child_id, "computed_width",  0.0);
                    let ch = engine.get_number_property_of_node(child_id, "computed_height", 0.0);
                    if cx      < min_x { min_x = cx;      }
                    if cy      < min_y { min_y = cy;      }
                    if cx + cw > max_x { max_x = cx + cw; }
                    if cy + ch > max_y { max_y = cy + ch; }
                }
                if min_x < f32::MAX && min_y < f32::MAX {
                    geometry.width  = max_x - min_x;
                    geometry.height = max_y - min_y;
                }
            }

            if node.node_type == ItemTypeEnum::Text {
                let text        = engine.get_string_prop_nid(nid, "text",      String::new());
                let font_size   = engine.get_number_prop_nid(nid, "font_size", 20.0);
                let wanted_font = engine.get_string_prop_nid(nid, "font",      String::new());
                let dims = dpi_measure(&text, engine.get_effective_font(&wanted_font), font_size);
                if geometry.width  == 0.0 { geometry.width  = dims.width;  }
                if geometry.height == 0.0 { geometry.height = dims.height; }
            }
        }

        geometry
    }
}

fn get_parent_size_nid(engine: &RmlEngine, nid: crate::arena::NodeId) -> (f32, f32) {
    match engine.arena.get_node(nid).and_then(|n| n.parent) {
        Some(parent_nid) => {
            let w = engine.get_number_prop_nid(parent_nid, "computed_width",  0.0);
            let h = engine.get_number_prop_nid(parent_nid, "computed_height", 0.0);
            (w, h)
        }
        None => (0.0, 0.0),
    }
}

fn compute_geometry_nid(
    engine: &RmlEngine,
    parent_pos: (f32, f32),
    nid: crate::arena::NodeId,
) -> (f32, f32, f32, f32) {
    let mut geometry    = Geometry::new_nid(engine, nid);
    let parent_size     = get_parent_size_nid(engine, nid);
    let anchor_string   = engine.get_string_prop_nid(nid, "anchors", String::new());
    let anchors         = parse_anchors(&anchor_string);
    geometry.apply_anchors(&anchors, parent_size);
    let mut margins = Margins::new_nid(engine, nid);
    margins.apply_anchor_constraints(&anchors);
    geometry.apply_margins(&margins, &anchors, parent_pos);
    (geometry.x, geometry.y, geometry.width, geometry.height)
}

fn compute_root_geometry(
    window_width: f32,
    window_height: f32,
    engine: &RmlEngine,
    node_id: &str,
) -> (f32, f32, f32, f32) {
    let mut geometry = Geometry::new(engine, node_id);

    let anchor_string = engine.get_string_property_of_node(node_id, "anchors", String::new());
    let anchors = parse_anchors(&anchor_string);
    geometry.apply_anchors(&anchors, (window_width, window_height));

    let mut margins = Margins::new(engine, node_id);
    margins.apply_anchor_constraints(&anchors);
    geometry.apply_margins(&margins, &anchors, (0.0, 0.0));

    (geometry.x, geometry.y, geometry.width, geometry.height)
}

fn compute_geometry(
    engine: &RmlEngine,
    parent_pos: (f32, f32),
    node_id: &str,
) -> (f32, f32, f32, f32) {
    let mut geometry = Geometry::new(engine, node_id);
    let parent_size = get_parent_size(engine, node_id);

    let anchor_string = engine.get_string_property_of_node(node_id, "anchors", String::new());
    let anchors = parse_anchors(&anchor_string);
    geometry.apply_anchors(&anchors, parent_size);

    let mut margins = Margins::new(engine, node_id);
    margins.apply_anchor_constraints(&anchors);
    geometry.apply_margins(&margins, &anchors, parent_pos);

    (geometry.x, geometry.y, geometry.width, geometry.height)
}

// Draw `text` with 2× atlas but 1× advance metrics for consistent character spacing.
// draw_text_ex at 2× has integer glyph offsets that don't halve perfectly, so we draw
// each character individually and advance by the 1× measured width instead.
fn draw_text_super(text: &str, x: f32, y: f32, params: &TextParams) -> TextDimensions {
    if text.is_empty() {
        return TextDimensions::default();
    }
    let visual_font_size = params.font_size as f32 * params.font_scale;
    let mut cx = x;
    let mut max_height = 0.0_f32;
    let mut max_offset_y = 0.0_f32;
    let mut buf = [0u8; 4];
    for ch in text.chars() {
        let s = ch.encode_utf8(&mut buf);
        let drawn = draw_text_ex(s as &str, cx, y, params.clone());
        if drawn.height > max_height { max_height = drawn.height; }
        if drawn.offset_y > max_offset_y { max_offset_y = drawn.offset_y; }
        // Advance by 1× metrics so spacing matches smooth mode.
        cx += dpi_measure(s, params.font, visual_font_size).width;
    }
    TextDimensions { width: cx - x, height: max_height, offset_y: max_offset_y }
}

// Returns the TextDimensions of the first line.
// font_scale=0.5 with font_size*2 → 2× supersampling (draw_text_super for consistent spacing).
fn draw_text_with_wrap(
    text: &str,
    x: f32,
    y: f32,
    max_width: f32,
    line_height_override: f32,
    text_params: &TextParams,
) -> TextDimensions {
    // Visual size = atlas size × scale (e.g. 40px atlas × 0.5 scale = 20px visual).
    let visual_font_size = text_params.font_size as f32 * text_params.font_scale;
    let ref_dims = dpi_measure("A", text_params.font, visual_font_size);
    let baseline_offset = ref_dims.offset_y;
    let line_height = if line_height_override > 0.0 {
        line_height_override
    } else {
        visual_font_size * 1.2
    };

    let dpi = screen_dpi_scale();
    let snap = |v: f32| (v * dpi).round() / dpi;
    let sx = snap(x);
    let sy = snap(y + baseline_offset);

    let draw_line = |line: &str, lx: f32, ly: f32| -> TextDimensions {
        if text_params.font_scale != 1.0 {
            // super: draw at 2× atlas, advance by 1× metrics for consistent spacing.
            draw_text_super(line, lx, ly, text_params)
        } else {
            draw_text_ex(line, lx, ly, text_params.clone())
        }
    };

    if max_width <= 0.0 {
        return draw_line(text, sx, sy);
    }

    let total_width = dpi_measure(text, text_params.font, visual_font_size).width;
    if total_width <= max_width {
        return draw_line(text, sx, sy);
    }

    let words: Vec<&str> = text.split_whitespace().collect();
    let mut lines: Vec<String> = Vec::new();
    let mut current_line = String::new();

    for word in words {
        let test_line = if current_line.is_empty() {
            word.to_string()
        } else {
            format!("{} {}", current_line, word)
        };

        let test_width = dpi_measure(&test_line, text_params.font, visual_font_size).width;

        if test_width <= max_width {
            current_line = test_line;
        } else if !current_line.is_empty() {
            lines.push(current_line.clone());
            current_line = word.to_string();
        } else {
            lines.push(word.to_string());
        }
    }

    if !current_line.is_empty() {
        lines.push(current_line);
    }

    let mut first_dims = TextDimensions::default();
    for (i, line) in lines.iter().enumerate() {
        let adjusted_y = snap(y + baseline_offset + (i as f32 * line_height));
        let dims = draw_line(line, sx, adjusted_y);
        if i == 0 {
            first_dims = dims;
        }
    }
    first_dims
}

pub fn draw_round_rect(x: f32, y: f32, w: f32, h: f32, r: f32, color: Color) {
    // rectangle central
    draw_rectangle(x + r, y, w - 2.0 * r, h, color);
    draw_rectangle(x, y + r, w, h - 2.0 * r, color);

    // 4 coins arrondis (cercles)
    draw_circle(x + r, y + r, r, color);
    draw_circle(x + w - r, y + r, r, color);
    draw_circle(x + r, y + h - r, r, color);
    draw_circle(x + w - r, y + h - r, r, color);
}

pub fn draw_root(engine: &mut RmlEngine) {

    // draw the root node,
    // then draw chils
    if let Some(root_node) = engine.get_root_node_str_id() {
        // get  macroquad window size
        let (window_width, window_height) = miniquad::window::screen_size();
        let (x, y, width, height) =
            compute_root_geometry(window_width, window_height, engine, &root_node);

        engine.set_property_of_node(&root_node, "x", crate::AbstractValue::Number(x));
        engine.set_property_of_node(&root_node, "y", crate::AbstractValue::Number(y));
        engine.set_property_of_node(&root_node, "width", crate::AbstractValue::Number(width));
        engine.set_property_of_node(&root_node, "height", crate::AbstractValue::Number(height));
        engine.set_property_of_node(&root_node, "computed_x", crate::AbstractValue::Number(x));
        engine.set_property_of_node(&root_node, "computed_y", crate::AbstractValue::Number(y));
        engine.set_property_of_node(
            &root_node,
            "computed_width",
            crate::AbstractValue::Number(width),
        );
        engine.set_property_of_node(
            &root_node,
            "computed_height",
            crate::AbstractValue::Number(height),
        );

        let color = engine.get_color_property_of_node(&root_node, "color", RED);
        draw_rectangle(x, y, width, height, color);

        let _tp1 = std::time::Instant::now();
        draw_childs_impl(engine, "root", (0.0, 0.0), false, false);
        engine.t_draw_pass1 += _tp1.elapsed().as_micros() as u64;
        let _tp2 = std::time::Instant::now();
        draw_childs_impl(engine, "root", (0.0, 0.0), false, true);
        engine.t_draw_pass2 += _tp2.elapsed().as_micros() as u64;
    }
}

pub fn draw_childs(engine: &mut RmlEngine, node_id: &str, parent_pos: (f32, f32)) {
    draw_childs_impl(engine, node_id, parent_pos, false, false);
    draw_childs_impl(engine, node_id, parent_pos, false, true);
}

fn draw_childs_impl(engine: &mut RmlEngine, node_id: &str, parent_pos: (f32, f32), layout_only: bool, overlay_mode: bool) {
    // Column/Row layout: position flat children before computing geometry (non-hot path).
    match engine.get_node_type(node_id) {
        Some(ItemTypeEnum::Column) => {
            let spacing = engine.get_number_property_of_node(node_id, "spacing", 10.0);
            let flat_children = engine.get_flat_children_str_ids_by_id(node_id);
            let mut y = 0.0;
            for child_id in flat_children {
                engine.set_property_of_node(
                    &child_id, "anchors",
                    crate::AbstractValue::String("horizontal_center__top".to_string()),
                );
                engine.set_property_of_node(&child_id, "top_margin", crate::AbstractValue::Number(y));
                let h = engine.get_number_property_of_node(&child_id, "height", 0.0);
                let h = if h == 0.0 { engine.get_number_property_of_node(&child_id, "computed_height", 0.0) } else { h };
                y += h + spacing;
            }
        }
        Some(ItemTypeEnum::Row) => {
            let spacing = engine.get_number_property_of_node(node_id, "spacing", 10.0);
            let flat_children = engine.get_flat_children_str_ids_by_id(node_id);
            let mut x = 0.0;
            for child_id in flat_children {
                engine.set_property_of_node(
                    &child_id, "anchors",
                    crate::AbstractValue::String("vertical_center__left".to_string()),
                );
                engine.set_property_of_node(&child_id, "left_margin", crate::AbstractValue::Number(x));
                let w = engine.get_number_property_of_node(&child_id, "width", 0.0);
                let w = if w == 0.0 { engine.get_number_property_of_node(&child_id, "computed_width", 0.0) } else { w };
                x += w + spacing;
            }
        }
        _ => {}
    }

    // One string lookup to get the parent NodeId, then delegate to the NodeId-based hot path.
    if let Some(&parent_nid) = engine.arena.id_to_node_id.get(node_id) {
        draw_childs_by_nid(engine, parent_nid, parent_pos, layout_only, overlay_mode);
    }
}

/// Hot-path draw loop: works entirely with NodeId — no id_to_node_id string lookups
/// inside the per-node iteration.
fn draw_childs_by_nid(
    engine: &mut RmlEngine,
    parent_nid: crate::arena::NodeId,
    parent_pos: (f32, f32),
    layout_only: bool,
    overlay_mode: bool,
) {
    // Collect children NodeIds (IndexSet is not Clone-safe to hold a ref through the mut borrow).
    let children: Vec<crate::arena::NodeId> = match engine.arena.get_node(parent_nid) {
        Some(node) => node.children.iter().copied().collect(),
        None => return,
    };
    if children.is_empty() { return; }

    for nid in children {
        let (x, y, width, height) = {
            let (x, y, w, h) = compute_geometry_nid(engine, parent_pos, nid);
            engine.set_prop_nid(nid, "computed_x",      crate::AbstractValue::Number(x));
            engine.set_prop_nid(nid, "computed_y",      crate::AbstractValue::Number(y));
            engine.set_prop_nid(nid, "computed_width",  crate::AbstractValue::Number(w));
            engine.set_prop_nid(nid, "computed_height", crate::AbstractValue::Number(h));
            (x, y, w, h)
        };

        let node_type = match engine.arena.get_node(nid) {
            Some(n) => n.node_type.clone(),
            None => continue,
        };

        // Measure text even when invisible (implicit_width/height used by cursor/selection).
        if node_type == ItemTypeEnum::Text {
            let text        = engine.get_string_prop_nid(nid, "text",      String::new());
            let font_size   = engine.get_number_prop_nid(nid, "font_size", 20.0);
            let wanted_font = engine.get_string_prop_nid(nid, "font",      String::new());
            let dims = dpi_measure(&text, engine.get_effective_font(&wanted_font), font_size);
            engine.set_prop_nid(nid, "implicit_width",  dims.width.into());
            engine.set_prop_nid(nid, "implicit_height", dims.height.into());
        }

        let visible = engine.get_bool_prop_nid(nid, "visible", true);
        if !visible {
            draw_childs_by_nid(engine, nid, (x, y), true, false);
            continue;
        }
        if layout_only {
            draw_childs_by_nid(engine, nid, (x, y), true, false);
            continue;
        }

        // z_index_cache and has_overlay_descendant are direct ArenaNode fields — no HashMap lookup.
        let (z, has_overlay) = engine.arena.get_node(nid)
            .map(|n| (n.z_index_cache, n.has_overlay_descendant))
            .unwrap_or((0.0, false));

        if overlay_mode && z == 0.0 {
            if has_overlay {
                draw_childs_by_nid(engine, nid, (x, y), false, true);
            }
            continue;
        }
        if !overlay_mode && z > 0.0 {
            draw_childs_by_nid(engine, nid, (x, y), true, false);
            continue;
        }

        match node_type {
            ItemTypeEnum::Rectangle => {
                let color        = engine.get_color_prop_nid(nid, "color",        WHITE);
                let radius       = engine.get_number_prop_nid(nid, "radius",       0.0);
                let border_width = engine.get_number_prop_nid(nid, "border_width", 0.0);
                if border_width > 0.0 {
                    let border_color = engine.get_color_prop_nid(nid, "border_color", Color::from_rgba(0, 0, 0, 255));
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
                let text        = engine.get_string_prop_nid(nid, "text",       String::new());
                let color       = engine.get_color_prop_nid(nid,  "color",      WHITE);
                let font_size   = engine.get_number_prop_nid(nid, "font_size",  20.0);
                let wanted_font = engine.get_string_prop_nid(nid, "font",       String::new());
                let max_width   = engine.get_number_prop_nid(nid, "max_width",  f32::MAX);
                let line_height = engine.get_number_prop_nid(nid, "line_height", 0.0);
                let rendering   = engine.get_string_prop_nid(nid, "rendering",  "super".to_string());
                let (draw_font_size, draw_font_scale) = if rendering == "super" {
                    ((font_size * 2.0) as u16, 0.5_f32)
                } else {
                    (font_size as u16, 1.0_f32)
                };
                let text_params = TextParams {
                    font: engine.get_effective_font(&wanted_font),
                    font_size: draw_font_size,
                    font_scale: draw_font_scale,
                    color,
                    ..Default::default()
                };
                let minimal_width = if max_width < width { max_width } else { width };
                let render_dims = draw_text_with_wrap(&text, x, y, minimal_width, line_height, &text_params);
                engine.set_prop_nid(nid, "implicit_width",  render_dims.width.into());
                engine.set_prop_nid(nid, "implicit_height", render_dims.height.into());
            }
            ItemTypeEnum::TextInput => {
                // Pure functional node — no rendering. All visuals live in the wrapping component.
            }
            ItemTypeEnum::MouseArea => {
                let debug = engine.get_bool_prop_nid(nid, "debug", false);
                if debug {
                    let debug_color = engine.get_color_prop_nid(nid, "debug_color", Color::from_rgba(255, 0, 0, 50));
                    draw_rectangle(x, y, width, height, debug_color);
                }
            }
            ItemTypeEnum::Texture => {
                let texture_name     = engine.get_string_prop_nid(nid, "source",           String::new());
                let keep_aspect_ratio = engine.get_bool_prop_nid(nid, "keep_aspect_ratio", false);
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

        let clip   = engine.get_bool_prop_nid(nid, "clip",   false);
        let radius = engine.get_number_prop_nid(nid, "radius", 0.0);

        // Row/Column nodes need their layout algorithm (child positioning) to run first.
        // draw_childs_impl handles that; plain draw_childs_by_nid skips it.
        let needs_layout_pass = node_type == ItemTypeEnum::Row || node_type == ItemTypeEnum::Column;
        let str_id_for_layout = if needs_layout_pass {
            engine.arena.get_node(nid).map(|n| n.id.clone())
        } else {
            None
        };

        // Macro to call either draw_childs_impl (Row/Column) or draw_childs_by_nid.
        macro_rules! draw_children {
            ($lo:expr, $ov:expr) => {
                if let Some(ref sid) = str_id_for_layout {
                    draw_childs_impl(engine, sid, (x, y), $lo, $ov);
                } else {
                    draw_childs_by_nid(engine, nid, (x, y), $lo, $ov);
                }
            };
        }

        if clip && radius > 0.0 {
            let dpi  = screen_dpi_scale();
            let rt_w = (width  * dpi).ceil() as u32;
            let rt_h = (height * dpi).ceil() as u32;
            let str_id = engine.arena.get_node(nid).map(|n| n.id.clone()).unwrap_or_default();
            let rt = engine.get_or_create_clip_render_target(&str_id, rt_w, rt_h);
            macroquad::prelude::push_camera_state();
            macroquad::prelude::set_camera(&macroquad::prelude::Camera2D {
                render_target: Some(rt.clone()),
                zoom:   macroquad::math::vec2(2.0 / width, -2.0 / height),
                target: macroquad::math::vec2(x + width / 2.0, y + height / 2.0),
                ..Default::default()
            });
            macroquad::prelude::clear_background(macroquad::prelude::Color::from_rgba(0, 0, 0, 0));
            draw_children!(layout_only, false);
            macroquad::prelude::pop_camera_state();
            engine.ensure_clip_material();
            let material = engine.clip_material.clone().unwrap();
            material.set_uniform("u_size", (width, height));
            material.set_uniform("u_radius", radius);
            macroquad::prelude::gl_use_material(&material);
            macroquad::prelude::draw_texture_ex(&rt.texture, x, y, macroquad::prelude::WHITE,
                macroquad::prelude::DrawTextureParams { dest_size: Some(macroquad::math::vec2(width, height)), flip_y: true, ..Default::default() });
            macroquad::prelude::gl_use_default_material();
        } else if clip {
            let dpi = screen_dpi_scale();
            unsafe {
                macroquad::window::get_internal_gl().quad_gl.scissor(Some((
                    (x * dpi) as i32, (y * dpi) as i32,
                    (width * dpi).ceil() as i32, (height * dpi).ceil() as i32,
                )));
            }
            draw_children!(layout_only, false);
            if overlay_mode { draw_children!(layout_only, true); }
            unsafe { macroquad::window::get_internal_gl().quad_gl.scissor(None); }
        } else {
            draw_children!(layout_only, false);
            if overlay_mode { draw_children!(layout_only, true); }
        }
    }
}
