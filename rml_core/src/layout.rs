//! Layout: the geometry of every node, computed before drawing.
//!
//! [`RmlEngine::layout`] walks the tree once, parents before children, and gives each node
//! its absolute geometry ([`ArenaNode::geometry`](crate::ArenaNode::geometry), also in the
//! `computed_*` properties that bindings read): its `x`, `y`, `width` and `height`, placed
//! by its anchors and margins in its parent. A Row, Column or Repeater is as large as its
//! children; a Row or Column places them one after the other. A Text without width or
//! height takes the size of its text on one line (also in `implicit_width` and
//! `implicit_height`), and its text is broken into lines for its width; both are kept until
//! the text, its font or its width change.
//!
//! The bindings that read a geometry are then evaluated, and the tree is laid out again
//! while they change something. Drawing ([`crate::draw`]) only reads the result.
//!
//! Each node also gets the box where it is drawn (`draw_box`): placed the same way, but in
//! its parent's box as drawn, whose edges are on whole device pixels, where a rectangle drawn
//! without antialiasing stops ([`Geometry::on_pixels`]). A child centered in its parent stays
//! centered in what is drawn, and a child that fills it keeps its edges, whatever the
//! fractions of their positions: put on pixels each on its own, a centered child could land
//! half a pixel off. The geometry, which bindings and the mouse see, is not rounded.
//!
//! macroquad rasterizes a glyph into an atlas the first time it measures or draws it. The
//! whole atlas is then sent again to the GPU before the next text is drawn; when a glyph
//! doesn't fit (sometimes with room left), the atlas doubles and takes its glyphs back in a
//! random order. So the glyphs are all rasterized here, before drawing: the texts are broken
//! into lines in the order they are drawn, each character measured at its drawing size then
//! at its visual size, as drawing did before. Their places in the atlas, hence the drawing,
//! stay the same.

use std::borrow::Cow;

use macroquad::prelude::{measure_text, Font};

use crate::arena::NodeId;
use crate::names::names;
use crate::{AbstractValue, ItemTypeEnum, RmlEngine};

/// Max number of layouts of one [`RmlEngine::layout`]: what is left is done at the next
/// frame. Starting the examples takes up to 5 (the size of a list gives the number of its
/// rows, which are created, then laid out...).
pub const MAX_LAYOUT_PASSES: usize = 8;

/// A layout loop is reported when this many frames in a row still have changes after
/// [`MAX_LAYOUT_PASSES`] layouts.
const LOOP_FRAMES: u32 = 3;

/// The geometry of a node: its position in the window and its size, in logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Geometry {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Geometry {
    /// Whether the point is inside, edges included.
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.width && y >= self.y && y <= self.y + self.height
    }

    /// The part of the box inside `other`: a point is in it when it is in both. Boxes that
    /// don't meet give a negative width or height, which contains no point.
    pub fn intersection(&self, other: &Geometry) -> Geometry {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        Geometry {
            x,
            y,
            width: (self.x + self.width).min(other.x + other.width) - x,
            height: (self.y + self.height).min(other.y + other.height) - y,
        }
    }

    /// The box with its edges moved to the pixel edges where a rectangle drawn without
    /// antialiasing stops, with `dpi` device pixels per logical pixel: a pixel is covered when
    /// its center is inside, and a center exactly on a side belongs to the box on its right,
    /// or to the box above it (as Mesa draws, on screen and in a render target: the rule of
    /// OpenGL's lower left origin). A box that covers no pixel gets a width or a height of 0
    /// or less.
    pub(crate) fn on_pixels(&self, dpi: f32) -> Geometry {
        let edge_x = |x: f32| (x * dpi - 0.5).ceil() / dpi;
        let edge_y = |y: f32| (y * dpi + 0.5).floor() / dpi;
        let (left, top) = (edge_x(self.x), edge_y(self.y));
        Geometry {
            x: left,
            y: top,
            width: edge_x(self.x + self.width) - left,
            height: edge_y(self.y + self.height) - top,
        }
    }

    /// Place the box in its parent of size `parent` by its anchors, in their order.
    fn anchor(&mut self, anchors: &[Anchor], (parent_width, parent_height): (f32, f32)) {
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
        // Anchored on both sides of an axis: stretched along it.
        if anchors.contains(&Anchor::Top) && anchors.contains(&Anchor::Bottom) {
            self.y = 0.0;
            self.height = parent_height;
        }
        if anchors.contains(&Anchor::Left) && anchors.contains(&Anchor::Right) {
            self.x = 0.0;
            self.width = parent_width;
        }
    }

    /// Move the box, relative to its parent, to the window: the parent is at `parent_pos`.
    fn add_margins(&mut self, margins: &Margins, anchors: &[Anchor], (parent_x, parent_y): (f32, f32)) {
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

/// One value of the `anchors` property.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Anchor {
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
    fn parse(name: &str) -> Option<Self> {
        match name {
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

/// The anchors of an `anchors` value, in their order (the `rml!` macro writes `top | left`
/// as `"top__left"`); unknown names are ignored.
pub(crate) fn parse_anchors(value: &str) -> Box<[Anchor]> {
    value.split("__").filter_map(|name| Anchor::parse(name.trim())).collect()
}

/// The anchors of a value of the `anchors` property, which the engine keeps parsed in the
/// node (see [`crate::RmlEngine::set_prop_nid`]).
pub(crate) fn anchors_of(value: &AbstractValue) -> Box<[Anchor]> {
    match value {
        AbstractValue::String(s) => parse_anchors(s),
        other => parse_anchors(&other.to_string()),
    }
}

/// The place a Row or Column gives one of its children, instead of the child's anchors and
/// of its margin along the axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Positioned {
    /// In a Column: centered horizontally, `offset` below the top.
    Column(f32),
    /// In a Row: centered vertically, `offset` right of the left side.
    Row(f32),
}

const COLUMN_ANCHORS: [Anchor; 2] = [Anchor::HorizontalCenter, Anchor::Top];
const ROW_ANCHORS: [Anchor; 2] = [Anchor::VerticalCenter, Anchor::Left];

/// The margins of a node.
struct Margins {
    top: f32,
    bottom: f32,
    left: f32,
    right: f32,
}

impl Margins {
    /// `top_margin`, `bottom_margin`... or `margins` for a side whose own margin is 0 (the
    /// default). A Row or Column sets the margin along its axis.
    fn of(engine: &RmlEngine, nid: NodeId, positioned: Option<Positioned>) -> Self {
        let n = names();
        let own = |name| engine.number_of(nid, name, 0.0);
        let base = own(n.margins);
        let side = |margin: f32| if margin == 0.0 { base } else { margin };
        let (top, left) = match positioned {
            Some(Positioned::Column(offset)) => (offset, own(n.left_margin)),
            Some(Positioned::Row(offset)) => (own(n.top_margin), offset),
            None => (own(n.top_margin), own(n.left_margin)),
        };
        Self {
            top: side(top),
            bottom: side(own(n.bottom_margin)),
            left: side(left),
            right: side(own(n.right_margin)),
        }
    }

    /// Only the anchored sides keep their margin (all of them with `fill`), and a centered
    /// axis has none.
    fn constrain(&mut self, anchors: &[Anchor]) {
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
                _ => {}
            }
        }
        if anchors.contains(&Anchor::Fill) {
            return;
        }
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

/// What the layout keeps of a Text: the size of its text on one line, and its lines.
#[derive(Debug)]
pub(crate) struct TextCache {
    text: String,
    pub(crate) font: String,
    font_size: f32,
    /// [`RmlEngine`]'s fonts generation and the DPI scale when measured.
    fonts: u32,
    dpi: f32,
    /// The size of the text on one line: the size of a Text without width or height.
    whole: (f32, f32),
    pub(crate) lines: Option<TextLines>,
}

/// A Text broken into lines for a width, with what drawing them needs.
#[derive(Debug)]
pub(crate) struct TextLines {
    wrap_width: f32,
    line_height: f32,
    /// Size and scale passed to macroquad: in super mode, twice the size at half the scale,
    /// each character drawn on its own.
    pub(crate) draw_size: u16,
    pub(crate) scale: f32,
    /// From the top of the node to the baseline of the first line.
    pub(crate) baseline: f32,
    /// From a line to the next.
    pub(crate) step: f32,
    pub(crate) lines: Vec<TextLine>,
}

impl TextLines {
    pub(crate) fn super_mode(&self) -> bool {
        self.scale != 1.0
    }
}

#[derive(Debug)]
pub(crate) struct TextLine {
    pub(crate) text: String,
    /// In super mode, the advance after each character.
    pub(crate) advances: Vec<f32>,
}

/// The advance after each character of a line drawn in super mode, where each character is
/// drawn on its own at `draw_size` and half the scale: its width at the visual size. They
/// add up to the width of the line at that size. Each character is measured at `draw_size`
/// first, which rasterizes the glyph drawn (see [`crate::layout`]).
fn super_advances(text: &str, font: Option<&Font>, draw_size: u16, visual_size: f32) -> Vec<f32> {
    let mut buf = [0u8; 4];
    text.chars()
        .map(|ch| {
            let ch: &str = ch.encode_utf8(&mut buf);
            measure_text(ch, font, draw_size, 0.5);
            measure_text(ch, font, visual_size as u16, 1.0).width
        })
        .collect()
}

/// Break `text` into lines no wider than `wrap_width` (explicit line breaks, then words).
fn break_lines(
    text: &str,
    font: Option<&Font>,
    font_size: f32,
    wrap_width: f32,
    line_height: f32,
    super_mode: bool,
) -> TextLines {
    let (draw_size, scale) = if super_mode {
        ((font_size * 2.0) as u16, 0.5)
    } else {
        (font_size as u16, 1.0)
    };
    let visual_size = draw_size as f32 * scale;
    let measure = |s: &str| measure_text(s, font, visual_size as u16, 1.0);
    let baseline = measure("A").offset_y;
    let step = if line_height > 0.0 { line_height } else { visual_size * 1.2 };

    let mut texts: Vec<String> = Vec::new();
    for paragraph in text.split('\n') {
        let paragraph = paragraph.strip_suffix('\r').unwrap_or(paragraph);
        if wrap_width <= 0.0 || measure(paragraph).width <= wrap_width {
            texts.push(paragraph.to_string());
            continue;
        }
        let mut current = String::new();
        for word in paragraph.split_whitespace() {
            let candidate = if current.is_empty() {
                word.to_string()
            } else {
                format!("{} {}", current, word)
            };
            if measure(&candidate).width <= wrap_width {
                current = candidate;
            } else if !current.is_empty() {
                texts.push(std::mem::replace(&mut current, word.to_string()));
            } else {
                texts.push(word.to_string());
            }
        }
        texts.push(current);
    }

    let lines = texts
        .into_iter()
        .map(|text| {
            let advances =
                if super_mode { super_advances(&text, font, draw_size, visual_size) } else { Vec::new() };
            TextLine { text, advances }
        })
        .collect();
    TextLines { wrap_width, line_height, draw_size, scale, baseline, step, lines }
}

impl RmlEngine {
    /// Lay out the tree in a window of size `window` (logical pixels): the root gets the
    /// place its anchors give it in the window, its children their place in it, and so on
    /// (see [`crate::layout`]). The pending bindings are then evaluated, those that read a
    /// geometry among them, and the tree is laid out again while they change something, up
    /// to [`MAX_LAYOUT_PASSES`] times. Nothing is laid out again when nothing changed since
    /// the last layout.
    ///
    /// [`crate::draw::draw_root`] calls it before drawing. A Text is measured with
    /// macroquad's fonts: laying one out needs a window.
    pub fn layout(&mut self, window: (f32, f32)) {
        if self.changes != self.layout_seen || self.layout_window != Some(window) {
            self.layout_tree(window);
        }
        self.settle_layout(|engine| engine.layout_tree(window));
    }

    /// Lay out the children of `node` as if it were at `parent_pos`, then settle as
    /// [`Self::layout`] does (used by [`crate::draw::draw_childs`]).
    pub(crate) fn layout_subtree(&mut self, node: NodeId, parent_pos: (f32, f32)) {
        let layout = move |engine: &mut Self| {
            engine.pass_dpi = None;
            let (width, height) = engine.arena.get_node(node).map_or((0.0, 0.0), |n| (n.geometry.width, n.geometry.height));
            let pixels = Geometry { x: parent_pos.0, y: parent_pos.1, width, height }.on_pixels(engine.draw_dpi);
            engine.layout_children_of(node, parent_pos, pixels, true);
            engine.layout_overlay_texts(node);
        };
        layout(self);
        self.settle_layout(layout);
    }

    /// The DPI scale of the drawing, given by [`crate::draw`] before it lays out: the boxes
    /// as drawn are put on its pixels. The tree is laid out again when it changes.
    pub(crate) fn set_draw_dpi(&mut self, dpi: f32) {
        if self.draw_dpi != dpi {
            self.draw_dpi = dpi;
            self.layout_window = None;
        }
    }

    /// The first layout loop met by [`Self::layout`], if any.
    pub fn layout_loop(&self) -> Option<&str> {
        self.layout_loop.as_deref()
    }

    /// Run the pending work (bindings, watchers) and lay out again with `relayout` while it
    /// changes something.
    fn settle_layout(&mut self, relayout: impl Fn(&mut Self)) {
        let mut layouts = 1;
        loop {
            let before = self.changes;
            self.run_callbacks();
            if self.changes == before {
                self.unsettled_frames = 0;
                return;
            }
            if layouts == MAX_LAYOUT_PASSES {
                break;
            }
            relayout(self);
            layouts += 1;
        }
        // A long chain of changes settles at the next frames; a loop never does. Work still
        // pending means a binding loop, already reported by run_callbacks.
        self.unsettled_frames += 1;
        if self.unsettled_frames >= LOOP_FRAMES && self.layout_loop.is_none() && self.jobs.is_empty() {
            let report = format!(
                "layout loop: bindings still change the layout after {MAX_LAYOUT_PASSES} \
                 layouts, {LOOP_FRAMES} frames in a row"
            );
            eprintln!("rml: {report}");
            self.layout_loop = Some(report);
        }
    }

    /// One layout of the whole tree.
    fn layout_tree(&mut self, window: (f32, f32)) {
        let before = self.changes;
        self.layout_window = Some(window);
        self.pass_dpi = None;
        if let Some(root) = self.arena.get_root_node_id() {
            let text = self.is_text(root).then(|| self.text_size(root));
            let screen = Geometry { x: 0.0, y: 0.0, width: window.0, height: window.1 };
            let (geometry, draw_box) = self.node_geometry(root, screen, screen.on_pixels(self.draw_dpi), text);
            // The root's own x, y, width and height are the ones it gets in the window.
            let n = names();
            self.set_prop_interned(root, n.x, geometry.x.into());
            self.set_prop_interned(root, n.y, geometry.y.into());
            self.set_prop_interned(root, n.width, geometry.width.into());
            self.set_prop_interned(root, n.height, geometry.height.into());
            self.store_geometry(root, geometry, draw_box);
            // The children of the root are placed in the window, whatever the root's margins.
            let size = Geometry { width: geometry.width, height: geometry.height, ..Geometry::default() };
            self.layout_children_of(root, (0.0, 0.0), size.on_pixels(self.draw_dpi), true);
            self.layout_overlay_texts(root);
        }
        // Up to date if this layout changed nothing: the geometries it read (a Row's
        // children, for its size) are those it wrote.
        self.layout_seen = before;
    }

    fn is_text(&self, nid: NodeId) -> bool {
        self.arena.get_node(nid).is_some_and(|n| n.node_type == ItemTypeEnum::Text)
    }

    /// Lay out the children of `parent`, which is at `parent_pos` and drawn in `pixels` (its
    /// box as drawn, on whole device pixels), and their subtrees. The texts the first drawing
    /// pass draws are broken into lines on the way, in its order: those that are visible and
    /// below no overlay, when `drawn` says that `parent` is so.
    fn layout_children_of(&mut self, parent: NodeId, parent_pos: (f32, f32), pixels: Geometry, drawn: bool) {
        let Some(node) = self.arena.get_node(parent) else {
            return;
        };
        let kind = node.node_type;
        let (x, y) = parent_pos;
        let parent_box = Geometry { x, y, width: node.geometry.width, height: node.geometry.height };
        let count = node.children.len();
        if matches!(kind, ItemTypeEnum::Column | ItemTypeEnum::Row) {
            self.position_children(parent, kind == ItemTypeEnum::Column);
        }
        // The layout runs no user code: the tree doesn't change during it.
        for i in 0..count {
            let Some(child) = self.child(parent, i) else {
                break;
            };
            let is_text = self.is_text(child);
            let text = is_text.then(|| self.text_size(child));
            let (geometry, draw_box) = self.node_geometry(child, parent_box, pixels, text);
            self.store_geometry(child, geometry, draw_box);
            let drawn = drawn && self.first_pass_draws(child);
            if is_text && drawn {
                self.layout_text(child, geometry.width);
            }
            let child_pixels = draw_box.on_pixels(self.draw_dpi);
            self.layout_children_of(child, (geometry.x, geometry.y), child_pixels, drawn);
        }
    }

    /// Whether the first drawing pass draws `nid` when it draws its parent: visible, not an
    /// overlay (see `draw::paint_children`).
    fn first_pass_draws(&self, nid: NodeId) -> bool {
        self.arena.get_node(nid).is_some_and(|node| node.z_index_cache <= 0.0)
            && self.bool_of(nid, names().visible, true)
    }

    /// The `i`th child of `parent`.
    fn child(&self, parent: NodeId, i: usize) -> Option<NodeId> {
        self.arena.get_node(parent).and_then(|node| node.children.get_index(i).copied())
    }

    /// Break into lines the texts the second drawing pass draws among the children of
    /// `parent` and their subtrees, in its order (see `draw::paint_children`): each overlay
    /// with the part of its subtree a first pass draws, then the overlays below it.
    fn layout_overlay_texts(&mut self, parent: NodeId) {
        let n = names();
        let count = self.arena.get_node(parent).map_or(0, |node| node.children.len());
        for i in 0..count {
            let Some(child) = self.child(parent, i) else {
                break;
            };
            let Some(node) = self.arena.get_node(child) else {
                continue;
            };
            let (z, has_overlay) = (node.z_index_cache, node.has_overlay_descendant);
            if !self.bool_of(child, n.visible, true) {
                continue;
            }
            if z == 0.0 {
                if has_overlay {
                    self.layout_overlay_texts(child);
                }
                continue;
            }
            self.layout_drawn_texts(child);
            // A clip with rounded corners draws no overlay.
            let rounded_clip = self.bool_of(child, n.clip, false) && self.number_of(child, n.radius, 0.0) > 0.0;
            if !rounded_clip {
                self.layout_overlay_texts(child);
            }
        }
    }

    /// Break into lines the text of `nid`, if it is one, then those of its subtree that a
    /// first pass draws.
    fn layout_drawn_texts(&mut self, nid: NodeId) {
        let text_width = self.arena.get_node(nid).and_then(|node| {
            (node.node_type == ItemTypeEnum::Text).then_some(node.geometry.width)
        });
        if let Some(width) = text_width {
            self.layout_text(nid, width);
        }
        let count = self.arena.get_node(nid).map_or(0, |node| node.children.len());
        for i in 0..count {
            let Some(child) = self.child(nid, i) else {
                break;
            };
            if self.first_pass_draws(child) {
                self.layout_drawn_texts(child);
            }
        }
    }

    /// Call `f` with each child of `nid`; with the children of its Repeater children instead
    /// of them when `flat` (what a Row or Column places).
    fn for_each_child(&self, nid: NodeId, flat: bool, mut f: impl FnMut(NodeId)) {
        let Some(node) = self.arena.get_node(nid) else {
            return;
        };
        for &child in &node.children {
            match self.arena.get_node(child) {
                Some(c) if flat && c.node_type == ItemTypeEnum::Repeater => {
                    c.children.iter().for_each(|&grandchild| f(grandchild));
                }
                Some(_) => f(child),
                None => {}
            }
        }
    }

    /// A Row or Column places its children one after the other, `spacing` apart, each at
    /// its `width` or `height`, or at its last computed size when it has none.
    fn position_children(&mut self, parent: NodeId, column: bool) {
        let n = names();
        let spacing = self.number_of(parent, n.spacing, 10.0);
        let mut children = Vec::new();
        self.for_each_child(parent, true, |child| children.push(child));
        let mut offset = 0.0;
        for child in children {
            let (declared, computed) = match self.arena.get_node(child) {
                Some(node) if column => (self.number_of(child, n.height, 0.0), node.geometry.height),
                Some(node) => (self.number_of(child, n.width, 0.0), node.geometry.width),
                None => continue,
            };
            if let Some(node) = self.arena.get_node_mut(child) {
                node.positioned = Some(if column {
                    Positioned::Column(offset)
                } else {
                    Positioned::Row(offset)
                });
            }
            offset += if declared == 0.0 { computed } else { declared } + spacing;
        }
    }

    /// The size of the box around the children of `nid` (see [`Self::for_each_child`]), from
    /// their last geometry; `None` without children.
    fn children_extent(&self, nid: NodeId, flat: bool) -> Option<(f32, f32)> {
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        self.for_each_child(nid, flat, |child| {
            let Some(g) = self.arena.get_node(child).map(|n| n.geometry) else {
                return;
            };
            if g.x < min_x {
                min_x = g.x;
            }
            if g.y < min_y {
                min_y = g.y;
            }
            if g.x + g.width > max_x {
                max_x = g.x + g.width;
            }
            if g.y + g.height > max_y {
                max_y = g.y + g.height;
            }
        });
        (min_x < f32::MAX && min_y < f32::MAX).then_some((max_x - min_x, max_y - min_y))
    }

    /// The geometry of `nid` in its `parent` box, and its box as drawn, placed the same way
    /// in `pixels`, the parent's box as drawn; `text` is the size of its text on one line, for
    /// a Text.
    fn node_geometry(
        &self,
        nid: NodeId,
        parent: Geometry,
        pixels: Geometry,
        text: Option<(f32, f32)>,
    ) -> (Geometry, Geometry) {
        let n = names();
        let Some(node) = self.arena.get_node(nid) else {
            return (Geometry::default(), Geometry::default());
        };
        let mut g = Geometry {
            x: self.number_of(nid, n.x, 0.0),
            y: self.number_of(nid, n.y, 0.0),
            width: self.number_of(nid, n.width, 0.0),
            height: self.number_of(nid, n.height, 0.0),
        };
        // A Row, Column or Repeater is as large as its children.
        let extent = match node.node_type {
            ItemTypeEnum::Column | ItemTypeEnum::Row => self.children_extent(nid, true),
            ItemTypeEnum::Repeater => self.children_extent(nid, false),
            _ => None,
        };
        if let Some((width, height)) = extent {
            g.width = width;
            g.height = height;
        }
        // A Text without width or height takes the size of its text.
        if let Some((width, height)) = text {
            if g.width == 0.0 {
                g.width = width;
            }
            if g.height == 0.0 {
                g.height = height;
            }
        }
        let anchors: &[Anchor] = match node.positioned {
            Some(Positioned::Column(_)) => &COLUMN_ANCHORS,
            Some(Positioned::Row(_)) => &ROW_ANCHORS,
            None => &node.anchors,
        };
        let mut margins = Margins::of(self, nid, node.positioned);
        margins.constrain(anchors);
        let place = |parent: Geometry| {
            let mut g = g;
            g.anchor(anchors, (parent.width, parent.height));
            g.add_margins(&margins, anchors, (parent.x, parent.y));
            g
        };
        (place(parent), place(pixels))
    }

    /// Give `nid` its geometry and its box as drawn, and to the `computed_*` properties that
    /// changed.
    fn store_geometry(&mut self, nid: NodeId, g: Geometry, draw_box: Geometry) {
        let Some(node) = self.arena.get_node_mut(nid) else {
            return;
        };
        node.draw_box = draw_box;
        let old = std::mem::replace(&mut node.geometry, g);
        if old == g {
            return;
        }
        let n = names();
        for (name, before, after) in [
            (n.computed_x, old.x, g.x),
            (n.computed_y, old.y, g.y),
            (n.computed_width, old.width, g.width),
            (n.computed_height, old.height, g.height),
        ] {
            if before != after {
                self.set_prop_interned(nid, name, after.into());
            }
        }
    }

    /// The DPI scale, read once per layout (only when a text is measured: no window needed
    /// otherwise).
    fn layout_dpi(&mut self) -> f32 {
        *self.pass_dpi.get_or_insert_with(macroquad::miniquad::window::dpi_scale)
    }

    /// The size of the text of Text `nid` on one line, measured again only when its text,
    /// font or size change: the size the Text takes without width or height, also in its
    /// `implicit_width` and `implicit_height` (in super mode, the sum of the advances of the
    /// characters is where the next one is drawn).
    fn text_size(&mut self, nid: NodeId) -> (f32, f32) {
        let dpi = self.layout_dpi();
        let n = names();
        let text = self.str_of(nid, n.text).unwrap_or_default();
        let font = self.str_of(nid, n.font).unwrap_or_default();
        let font_size = self.number_of(nid, n.font_size, 20.0);
        let fonts = self.fonts_generation;
        if let Some(cache) = self.arena.get_node(nid).and_then(|node| node.text.as_deref()) {
            if cache.text == *text
                && cache.font == *font
                && cache.font_size == font_size
                && cache.fonts == fonts
                && cache.dpi == dpi
            {
                return cache.whole;
            }
        }
        let whole = if text.is_empty() {
            (0.0, 0.0)
        } else {
            let dims = measure_text(&*text, self.get_effective_font(&font), font_size as u16, 1.0);
            (dims.width, dims.height)
        };
        let cache = TextCache {
            text: Cow::into_owned(text),
            font: Cow::into_owned(font),
            font_size,
            fonts,
            dpi,
            whole,
            lines: None,
        };
        if let Some(node) = self.arena.get_node_mut(nid) {
            node.text = Some(Box::new(cache));
        }
        self.set_prop_interned(nid, n.implicit_width, whole.0.into());
        self.set_prop_interned(nid, n.implicit_height, whole.1.into());
        whole
    }

    /// Break the text of Text `nid` into lines for its `width`, for drawing. Called after
    /// [`Self::text_size`].
    fn layout_text(&mut self, nid: NodeId, width: f32) {
        let n = names();
        let max_width = self.number_of(nid, n.max_width, f32::MAX);
        let line_height = self.number_of(nid, n.line_height, 0.0);
        let super_mode = self.str_of(nid, n.rendering).is_none_or(|r| r == "super");
        let wrap_width = if max_width < width { max_width } else { width };
        let Some(cache) = self.arena.get_node(nid).and_then(|node| node.text.as_deref()) else {
            return;
        };
        let up_to_date = cache.lines.as_ref().is_some_and(|lines| {
            lines.wrap_width == wrap_width
                && lines.line_height == line_height
                && lines.super_mode() == super_mode
        });
        if up_to_date {
            return;
        }
        let font = self.get_effective_font(&cache.font);
        let lines = break_lines(&cache.text, font, cache.font_size, wrap_width, line_height, super_mode);
        if let Some(cache) = self.arena.get_node_mut(nid).and_then(|node| node.text.as_deref_mut()) {
            cache.lines = Some(lines);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Add Rectangle `id` under `parent`, with properties.
    fn add(engine: &mut RmlEngine, id: &str, parent: Option<&str>, props: &[(&str, AbstractValue)]) {
        let nid = engine.create_node(id.to_string(), ItemTypeEnum::Rectangle).unwrap();
        if let Some(parent) = parent {
            let pid = engine.get_node_id(parent).unwrap();
            engine.add_child(pid, nid);
        }
        for (name, value) in props {
            engine.set_property_of_node(id, name, value.clone());
        }
    }

    fn anchors(value: &str) -> AbstractValue {
        AbstractValue::String(value.to_string())
    }

    fn node<'a>(engine: &'a RmlEngine, id: &str) -> &'a crate::ArenaNode {
        engine.get_node(engine.get_node_id(id).unwrap()).unwrap()
    }

    #[test]
    fn a_child_is_drawn_in_its_parent_as_drawn() {
        let mut engine = RmlEngine::new();
        add(&mut engine, "root", None, &[]);
        // A check box at a fraction of a pixel (after a text in a centered row), its dot in
        // the center.
        add(&mut engine, "box", Some("root"), &[("x", 200.875.into()), ("y", 295.0.into()), ("width", 22.0.into()), ("height", 22.0.into())]);
        add(&mut engine, "dot", Some("box"), &[("anchors", anchors("center")), ("width", 8.8.into()), ("height", 8.8.into())]);
        // A box of a fractional width, a child filling it and one on its right side.
        add(&mut engine, "wide", Some("root"), &[("x", 10.4.into()), ("width", 20.3.into()), ("height", 10.0.into())]);
        add(&mut engine, "inside", Some("wide"), &[("anchors", anchors("fill"))]);
        add(&mut engine, "right", Some("wide"), &[("anchors", anchors("right")), ("width", 5.0.into()), ("height", 5.0.into())]);
        engine.layout((800.0, 600.0));

        let pixels = |id: &str| {
            let g = node(&engine, id).draw_box.on_pixels(1.0);
            (g.x, g.x + g.width, g.y, g.y + g.height)
        };
        assert_eq!(pixels("box"), (201.0, 223.0, 295.0, 317.0));
        // In the middle of the box: on pixels on its own, it would be 207 to 216, half a
        // pixel left and 9 pixels wide for 8 high.
        assert_eq!(pixels("dot"), (208.0, 216.0, 302.0, 310.0));
        // The geometry, which the bindings and the mouse see, is not rounded.
        assert_eq!(node(&engine, "dot").geometry, Geometry { x: 207.475, y: 301.6, width: 8.8, height: 8.8 });
        assert_eq!(pixels("wide"), (10.0, 31.0, 0.0, 10.0));
        assert_eq!(pixels("inside"), pixels("wide"));
        assert_eq!(pixels("right"), (26.0, 31.0, 0.0, 5.0));
    }
}
