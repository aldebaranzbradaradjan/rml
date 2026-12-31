//! Layout: the geometry of every node, computed before drawing.
//!
//! [`RmlEngine::layout`] walks the tree, parents before children, and gives each node its
//! absolute geometry ([`ArenaNode::geometry`](crate::ArenaNode::geometry), also in the
//! `computed_*` properties that bindings read): its `x`, `y`, `width` and `height`, placed
//! by its anchors and margins in its parent. A Row, Column or Repeater is as large as its
//! children; a Row or Column places them one after the other. A Text without width or
//! height takes the width of its text on one line, and the height of a line of its font and
//! size, whatever its characters (also in `implicit_width` and `implicit_height`), and its
//! text is broken into lines for its width; both are kept until the text, its font or its
//! width change.
//!
//! Only what changed is laid out again. A change to a property the layout reads (`x`,
//! `width`, `anchors`, `text`...) marks its node (`NEEDS_LAYOUT`), and the ancestors of a
//! marked node lead to it (`CHILD_NEEDS`): a pass goes down to the marked nodes only, and
//! places again the children of a node whose box changed. A color changes nothing here. A
//! Row, Column or Repeater takes its size from its children as they are: when one of them
//! changes, it is marked for another pass, done in the same layout, so its size follows
//! without waiting for the next frame.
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
use crate::names::{names, PropName};
use crate::{AbstractValue, ItemTypeEnum, RmlEngine};

/// Max number of layout passes of one [`RmlEngine::layout`]: what is left is done at the
/// next frame. A pass lays out only what changed; a Row, Column or Repeater whose children
/// changed takes one more pass per level. Starting the examples takes up to 11, in
/// todo_model (the size of a list gives the number of its rows, which are created, then
/// laid out...), and no frame takes more after.
pub const MAX_LAYOUT_PASSES: usize = 16;

/// A layout loop is reported when this many frames in a row still have changes after
/// [`MAX_LAYOUT_PASSES`] passes.
const LOOP_FRAMES: u32 = 3;

/// In [`ArenaNode::layout_flags`](crate::ArenaNode): the node is placed again at the next
/// pass (its `x`, `width`, `anchors`... changed).
pub(crate) const NEEDS_LAYOUT: u8 = 1;
/// The node and its whole subtree are laid out again: a new subtree, or what the drawing
/// passes draw changed (`visible`, `z_index`, a clip), or the fonts.
pub(crate) const NEEDS_SUBTREE: u8 = 2;
/// A node of the subtree has [`NEEDS_LAYOUT`] or [`NEEDS_SUBTREE`]. Every ancestor of a
/// marked node has it.
pub(crate) const CHILD_NEEDS: u8 = 4;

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
    /// Along an axis it is stretched on (`fill`, or anchored on both sides), the margins make
    /// it smaller; otherwise they move it. Returns its position in the parent.
    fn add_margins(&mut self, margins: &Margins, anchors: &[Anchor], (parent_x, parent_y): (f32, f32)) -> (f32, f32) {
        let local = (
            if Follows::of(anchors, true) == Follows::Size {
                self.width -= margins.left + margins.right;
                self.x + margins.left
            } else {
                self.x + margins.left - margins.right
            },
            if Follows::of(anchors, false) == Follows::Size {
                self.height -= margins.top + margins.bottom;
                self.y + margins.top
            } else {
                self.y + margins.top - margins.bottom
            },
        );
        self.x = parent_x + local.0;
        self.y = parent_y + local.1;
        local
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

/// Along one axis, what of a node its anchors make follow the size of its parent.
#[derive(Clone, Copy, PartialEq)]
enum Follows {
    Nothing,
    /// Its position: anchored on the far side, or centered.
    Position,
    /// Its size: `fill`, or anchored on both sides.
    Size,
}

impl Follows {
    /// Along x (`horizontal`) or y.
    fn of(anchors: &[Anchor], horizontal: bool) -> Self {
        let (start, end, center) = if horizontal {
            (Anchor::Left, Anchor::Right, Anchor::HorizontalCenter)
        } else {
            (Anchor::Top, Anchor::Bottom, Anchor::VerticalCenter)
        };
        if anchors.contains(&Anchor::Fill) || (anchors.contains(&start) && anchors.contains(&end)) {
            return Follows::Size;
        }
        // The last anchor along the axis places the node (see `Geometry::anchor`).
        match anchors.iter().rev().find(|&&a| [start, end, center, Anchor::Center].contains(&a)) {
            Some(&a) if a != start => Follows::Position,
            _ => Follows::Nothing,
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
    /// In a Column: `offset` below the top, across by its own anchors ([`placing_anchors`]),
    /// and its height when the Column stretches it.
    Column(f32, Option<f32>),
    /// In a Row: `offset` right of the left side, across by its own anchors, and its width
    /// when the Row stretches it.
    Row(f32, Option<f32>),
}

const COLUMN_ANCHORS: [Anchor; 2] = [Anchor::HorizontalCenter, Anchor::Top];
const ROW_ANCHORS: [Anchor; 2] = [Anchor::VerticalCenter, Anchor::Left];

/// The anchors that place `node`: its own, or in a Row its anchors across the Row (`top`,
/// `bottom`, `vertical_center`, both sides with `top | bottom` or `fill`), centered without
/// any, and the Row's place along it; the same across a Column (`left`, `right`,
/// `horizontal_center`). As in QML, its anchors along the axis are ignored.
fn placing_anchors(node: &crate::ArenaNode) -> Cow<'_, [Anchor]> {
    let (start, cross, default) = match node.positioned {
        None => return Cow::Borrowed(&node.anchors),
        Some(Positioned::Row(..)) => (Anchor::Left, [Anchor::Top, Anchor::Bottom, Anchor::VerticalCenter], &ROW_ANCHORS),
        Some(Positioned::Column(..)) => {
            (Anchor::Top, [Anchor::Left, Anchor::Right, Anchor::HorizontalCenter], &COLUMN_ANCHORS)
        }
    };
    let mut anchors = vec![start];
    for &anchor in node.anchors.iter() {
        match anchor {
            Anchor::Fill => anchors.extend([cross[0], cross[1]]),
            Anchor::Center => anchors.push(cross[2]),
            anchor if cross.contains(&anchor) => anchors.push(anchor),
            _ => {}
        }
    }
    if anchors.len() == 1 {
        return Cow::Borrowed(default);
    }
    Cow::Owned(anchors)
}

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
            Some(Positioned::Column(offset, _)) => (offset, own(n.left_margin)),
            Some(Positioned::Row(offset, _)) => (own(n.top_margin), offset),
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

/// What the layout keeps of a Text: the advance of each of its characters, the size of its
/// text, and its lines.
#[derive(Debug)]
pub(crate) struct TextCache {
    text: String,
    font: String,
    bold: bool,
    italic: bool,
    /// The font drawn with: the face of `font` in bold, in italic ([`RmlEngine::font_face`]).
    pub(crate) face: String,
    /// How much thicker the bold is drawn, without a bold face (pixels; 0: not).
    embolden: f32,
    font_size: f32,
    letter_spacing: f32,
    super_mode: bool,
    /// [`RmlEngine`]'s fonts generation and the DPI scale when measured.
    fonts: u32,
    dpi: f32,
    /// A line of its font and size: from its top to the baseline, and from the baseline to
    /// its bottom ([`line_metrics`]).
    line: (f32, f32),
    /// The advance after each character of the text ([`advances`]), letter spacing and the
    /// bold drawn included; that of an ellipsis.
    advances: Vec<f32>,
    /// The font of each character: its index in `face_names`, `face` first, then the fonts
    /// of last resort of the characters it lacks.
    faces: Vec<u8>,
    face_names: Vec<String>,
    ellipsis: f32,
    /// Size and scale passed to macroquad: in super mode, twice the size at half the scale.
    draw_size: u16,
    scale: f32,
    /// The width of its widest paragraph on one line and the height of a line: the size of a
    /// Text without width or height.
    whole: (f32, f32),
    pub(crate) lines: Option<TextLines>,
}

/// How the lines of a Text were broken: they are broken again when this changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Breaking {
    /// The width of the lines (0: not broken but at line breaks), and that of the Text, in
    /// which they are aligned.
    pub(crate) width: f32,
    pub(crate) box_width: f32,
    pub(crate) wrap: Wrap,
    /// At most this many lines (0: no limit).
    pub(crate) max_lines: usize,
    pub(crate) elide: Elide,
    pub(crate) align: Align,
    pub(crate) line_height: f32,
}

/// A Text broken into lines for a width, with what drawing them needs.
#[derive(Debug)]
pub(crate) struct TextLines {
    breaking: Breaking,
    /// Size and scale passed to macroquad: in super mode, twice the size at half the scale.
    pub(crate) draw_size: u16,
    pub(crate) scale: f32,
    /// From the top of the node to the baseline of the first line.
    pub(crate) baseline: f32,
    /// From a line to the next.
    pub(crate) step: f32,
    /// The bold drawn: each glyph drawn again this far to the right (0: not).
    pub(crate) embolden: f32,
    pub(crate) lines: Vec<TextLine>,
    /// The fonts of the characters (see [`TextLine::faces`]).
    pub(crate) face_names: Vec<String>,
    /// From the top of the first line to the bottom of the last.
    height: f32,
}

impl TextLines {
    pub(crate) fn super_mode(&self) -> bool {
        self.scale != 1.0
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TextLine {
    pub(crate) text: String,
    /// The advance after each character, and its font (an index in
    /// [`TextLines::face_names`]).
    pub(crate) advances: Vec<f32>,
    pub(crate) faces: Vec<u8>,
    /// Where it starts in its Text (its alignment), and how wide it is, without the spaces
    /// at its end.
    pub(crate) x: f32,
    pub(crate) width: f32,
    /// The last of its paragraph (what `justify` leaves as it is).
    ends_paragraph: bool,
}

/// The advance after a character, drawn on its own: its width at the visual
/// size. They add up to the width of the line. Each character is measured at `draw_size`
/// first (twice the visual size in super mode), which rasterizes the glyph drawn (see
/// [`crate::layout`]).
pub(crate) fn advance(ch: char, font: Option<&Font>, draw_size: u16, visual_size: f32) -> f32 {
    let mut buf = [0u8; 4];
    // A line break advances as a space (it becomes one in an elided line).
    let ch = match ch {
        '\n' => ' ',
        '\r' => return 0.0,
        ch => ch,
    };
    let ch: &str = ch.encode_utf8(&mut buf);
    if draw_size != visual_size as u16 {
        measure_text(ch, font, draw_size, 0.5);
    }
    measure_text(ch, font, visual_size as u16, 1.0).width
}

/// How much thicker a bold is drawn, for a font without a bold face, at `size`: each glyph
/// drawn again that far to the right, and that much wider.
pub(crate) fn embolden_width(size: f32) -> f32 {
    (size / 18.0).max(0.5)
}

/// The glyphs that go the highest and the lowest in a line of Latin text: capitals with an
/// accent, letters with a descender. A line of a Text goes from the top of the highest to the
/// bottom of the lowest, at its font and size, whatever its own characters: Texts in the same
/// font and size centered in the same height share their baseline, and a Text doesn't move
/// when a « g » or an « É » is typed into it. (macroquad keeps the ascent and the descent of
/// its fonts private.)
const LINE_GLYPHS: &str = "ÉÊÅgjpqy";

/// A line of `font` at `size` ([`LINE_GLYPHS`]): from its top to the baseline, and from the
/// baseline to its bottom.
pub(crate) fn line_metrics(font: Option<&Font>, size: u16) -> (f32, f32) {
    let glyphs = measure_text(LINE_GLYPHS, font, size, 1.0);
    (glyphs.offset_y, glyphs.height - glyphs.offset_y)
}

/// The `elide` property of a Text: where a text too wide for its Text loses characters, for
/// an ellipsis, on a single line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Elide {
    /// Broken into lines instead (the default).
    None,
    Left,
    Middle,
    Right,
}

impl Elide {
    fn parse(value: &str) -> Self {
        match value {
            "left" => Elide::Left,
            "middle" => Elide::Middle,
            "right" => Elide::Right,
            _ => Elide::None,
        }
    }
}

/// `text` on one line (its line breaks become spaces), cut by `elide` with an ellipsis to fit
/// in `width` when it doesn't (the ellipsis alone when nothing more fits).
fn elide_text(text: &str, elide: Elide, width: f32, measure: impl Fn(&str) -> f32) -> String {
    let line: String = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect::<Vec<_>>().join(" ");
    if measure(&line) <= width {
        return line;
    }
    let chars: Vec<char> = line.chars().collect();
    // The text with `kept` characters left.
    let cut = |kept: usize| -> String {
        let (front, back) = match elide {
            Elide::Left => (0, kept),
            Elide::Middle => (kept.div_ceil(2), kept / 2),
            _ => (kept, 0),
        };
        let front: String = chars[..front].iter().collect::<String>();
        let front = if elide == Elide::Left { front } else { front.trim_end().to_string() };
        let back: String = chars[chars.len() - back..].iter().collect();
        let back = if elide == Elide::Right { back } else { back.trim_start().to_string() };
        format!("{front}…{back}")
    };
    // The most characters that fit, by halves: a width grows with the characters kept.
    let (mut fits, mut too_many) = (0, chars.len());
    while too_many - fits > 1 {
        let kept = (fits + too_many) / 2;
        if measure(&cut(kept)) <= width {
            fits = kept;
        } else {
            too_many = kept;
        }
    }
    cut(fits)
}

/// The `wrap` property of a Text: where its lines may end, when they are broken for its
/// width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Wrap {
    /// Between words, as Unicode breaks lines (after a space, a hyphen…); a word wider than
    /// the line between two characters (the default).
    Word,
    /// Between any two characters.
    Anywhere,
    /// Only at the line breaks of the text.
    None,
}

impl Wrap {
    pub(crate) fn parse(value: &str) -> Self {
        match value {
            "anywhere" => Wrap::Anywhere,
            "none" => Wrap::None,
            _ => Wrap::Word,
        }
    }
}

/// The `align` property of a Text: where its lines are in its width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Align {
    Left,
    Center,
    Right,
    /// As wide as the Text, by wider spaces; not the last line of a paragraph.
    Justify,
}

impl Align {
    fn parse(value: &str) -> Self {
        match value {
            "center" => Align::Center,
            "right" => Align::Right,
            "justify" => Align::Justify,
            _ => Align::Left,
        }
    }
}

/// The lines of `text`, whose characters advance by `advances`, broken as `breaking` says
/// (its width, `wrap`, `max_lines`, `elide`; an ellipsis advances by `ellipsis`), not yet
/// aligned; and whether text was left out. `elide` without `max_lines` keeps one line, its
/// line breaks become spaces; with it, the last line ends with an ellipsis when text is
/// left out (`left` and `middle` then as `right`).
pub(crate) fn break_text(text: &str, advances: &[f32], faces: &[u8], ellipsis: f32, breaking: &Breaking) -> (Vec<TextLine>, bool) {
    let chars: Vec<char> = text.chars().collect();
    let mut sums = Vec::with_capacity(chars.len() + 1);
    sums.push(0.0f32);
    for (i, _) in chars.iter().enumerate() {
        sums.push(sums[i] + advances.get(i).copied().unwrap_or(0.0));
    }
    // From `start` to `end`, without the spaces at the end.
    let trimmed = |start: usize, mut end: usize| {
        while end > start && chars[end - 1].is_whitespace() {
            end -= 1;
        }
        end
    };
    let width = |start: usize, end: usize| sums[trimmed(start, end)] - sums[start];
    let limit = breaking.width;
    let fits = |w: f32| limit <= 0.0 || w <= limit + 0.01;
    let face = |i: usize| faces.get(i).copied().unwrap_or(0);
    let line = |start: usize, end: usize, ends_paragraph: bool| TextLine {
        text: chars[start..end].iter().collect(),
        advances: advances[start..end].to_vec(),
        faces: (start..end).map(face).collect(),
        x: 0.0,
        width: width(start, end),
        ends_paragraph,
    };
    // From `start` to `end`, as many characters as fit with an ellipsis after them.
    let elided = |start: usize, end: usize| {
        let mut kept = start;
        while kept < end && fits(width(start, kept + 1) + ellipsis) {
            kept += 1;
        }
        let kept = trimmed(start, kept);
        let mut cut = line(start, kept, true);
        cut.text.push('…');
        cut.advances.push(ellipsis);
        cut.faces.push(0);
        cut.width += ellipsis;
        cut
    };

    // One line, cut where `elide` says: its line breaks become spaces (a line break
    // advances as a space, see [`advances`]).
    if breaking.elide != Elide::None && breaking.max_lines == 0 {
        let joined: Vec<(char, f32, u8)> = (chars.iter().enumerate())
            .filter(|(_, c)| **c != '\r')
            .map(|(i, c)| (if *c == '\n' { ' ' } else { *c }, advances[i], face(i)))
            .collect();
        let all: String = joined.iter().map(|(c, _, _)| *c).collect();
        let found = |c: char| joined.iter().find(|(j, _, _)| *j == c);
        let advance = |c: char| match c {
            '…' => ellipsis,
            c => found(c).map_or(0.0, |(_, a, _)| *a),
        };
        let measure = |s: &str| s.chars().map(advance).sum::<f32>();
        let cut = if limit > 0.0 { elide_text(&all, breaking.elide, limit, measure) } else { all.clone() };
        let truncated = cut != all;
        let advances = cut.chars().map(advance).collect();
        let faces = cut.chars().map(|c| found(c).map_or(0, |(_, _, f)| *f)).collect();
        let width = measure(cut.trim_end());
        return (vec![TextLine { text: cut, advances, faces, x: 0.0, width, ends_paragraph: true }], truncated);
    }

    let mut lines: Vec<TextLine> = Vec::new();
    let mut start_of_paragraph = 0;
    while start_of_paragraph <= chars.len() {
        let next = chars[start_of_paragraph..].iter().position(|c| *c == '\n').map(|i| start_of_paragraph + i);
        let end_of_paragraph = next.unwrap_or(chars.len());
        let mut end = end_of_paragraph;
        if end > start_of_paragraph && chars[end - 1] == '\r' {
            end -= 1;
        }
        let last_paragraph = next.is_none();
        // Where its lines may end.
        let breaks: Vec<usize> = if limit <= 0.0 || breaking.wrap == Wrap::None {
            Vec::new()
        } else if breaking.wrap == Wrap::Anywhere {
            (start_of_paragraph + 1..end).collect()
        } else {
            let paragraph: String = chars[start_of_paragraph..end].iter().collect();
            // The opportunities are byte offsets: the characters they come before.
            let offsets: Vec<usize> = paragraph.char_indices().map(|(b, _)| b).collect();
            (unicode_linebreak::linebreaks(&paragraph))
                .filter_map(|(offset, _)| offsets.binary_search(&offset).ok())
                .map(|i| start_of_paragraph + i)
                .filter(|at| *at > start_of_paragraph)
                .collect()
        };
        let mut start = start_of_paragraph;
        loop {
            let full = lines.len() + 1 == breaking.max_lines;
            // The rest fits.
            if fits(width(start, end)) {
                let more = !last_paragraph;
                if full && more {
                    if breaking.elide != Elide::None {
                        lines.push(elided(start, end));
                    } else {
                        lines.push(line(start, end, true));
                    }
                    return (lines, true);
                }
                lines.push(line(start, end, true));
                break;
            }
            // The last place to end that fits; else (one word too wide) as many characters as
            // fit, at least one; or the whole paragraph, not broken.
            let mut cut = None;
            for &at in breaks.iter().filter(|at| **at > start) {
                if fits(width(start, at)) {
                    cut = Some(at);
                } else {
                    break;
                }
            }
            let cut = match cut {
                Some(at) => at,
                None if breaking.wrap == Wrap::None || limit <= 0.0 => end,
                None => {
                    let mut at = start + 1;
                    while at < end && fits(width(start, at + 1)) {
                        at += 1;
                    }
                    at
                }
            };
            if full {
                let last = if breaking.elide != Elide::None { elided(start, end) } else { line(start, cut, false) };
                lines.push(last);
                return (lines, true);
            }
            lines.push(line(start, cut, cut == end));
            if cut == end {
                break;
            }
            start = cut;
        }
        if last_paragraph {
            break;
        }
        start_of_paragraph = end_of_paragraph + 1;
    }
    (lines, false)
}

/// Put the `lines` of a Text `box_width` wide where `align` says: their `x`; with `justify`,
/// their spaces wider (not the last line of a paragraph).
fn align_lines(lines: &mut [TextLine], align: Align, box_width: f32) {
    for line in lines {
        let free = box_width - line.width;
        match align {
            Align::Left => line.x = 0.0,
            Align::Center => line.x = free / 2.0,
            Align::Right => line.x = free,
            Align::Justify => {
                line.x = 0.0;
                if line.ends_paragraph || free <= 0.0 {
                    continue;
                }
                let chars: Vec<char> = line.text.chars().collect();
                let mut end = chars.len();
                while end > 0 && chars[end - 1].is_whitespace() {
                    end -= 1;
                }
                let spaces: Vec<usize> = (0..end).filter(|&i| chars[i] == ' ' || chars[i] == '\u{3000}').collect();
                if spaces.is_empty() {
                    continue;
                }
                let more = free / spaces.len() as f32;
                for i in spaces {
                    line.advances[i] += more;
                }
                line.width = box_width;
            }
        }
    }
}

/// A child that a Row or Column stretches: its part of the free size, and its bounds.
struct Stretched {
    stretch: f32,
    min: f32,
    max: f32,
}

/// Share `free` between `items` in proportion to their `stretch`, each kept between its
/// `min` and `max`. As in CSS flexbox: when the shares break bounds, the items that break the
/// side that weighs the most get their bound, and the others share what remains.
fn share(free: f32, items: &[Stretched]) -> Vec<f32> {
    let mut sizes: Vec<Option<f32>> = vec![None; items.len()];
    loop {
        let left = free - sizes.iter().flatten().sum::<f32>();
        let parts: f32 = items.iter().zip(&sizes).filter(|(_, s)| s.is_none()).map(|(i, _)| i.stretch).sum();
        if parts <= 0.0 {
            break;
        }
        let want = |item: &Stretched| left.max(0.0) * item.stretch / parts;
        // The sum of the corrections the bounds ask for: > 0, the minimums win.
        let correction: f32 = items
            .iter()
            .zip(&sizes)
            .filter(|(_, s)| s.is_none())
            .map(|(item, _)| want(item).clamp(item.min, item.max) - want(item))
            .sum();
        if correction == 0.0 {
            for (item, size) in items.iter().zip(&mut sizes) {
                size.get_or_insert_with(|| want(item));
            }
            break;
        }
        for (item, size) in items.iter().zip(&mut sizes) {
            let w = want(item);
            if size.is_none() && ((correction > 0.0 && w < item.min) || (correction < 0.0 && w > item.max)) {
                *size = Some(w.clamp(item.min, item.max));
            }
        }
    }
    sizes.into_iter().map(|s| s.unwrap_or(0.0)).collect()
}

/// The length along an axis of the segment around `items` (start, length), measured from
/// the first start: `(x + w) - x` may not be `w` in floats. An item without start counts by
/// its length. `None` without items.
fn span(items: &[(Option<f32>, f32)]) -> Option<f32> {
    let first = items.iter().filter_map(|&(start, _)| start).reduce(f32::min).unwrap_or(0.0);
    items.iter().map(|&(start, length)| start.map_or(0.0, |start| start - first) + length).reduce(f32::max)
}

/// How [`RmlEngine::layout_children_of`] visits the children of a node.
#[derive(Clone, Copy)]
struct Visit {
    /// The node is visible and below no overlay: the first drawing pass draws it.
    drawn: bool,
    /// Its box changed: every child is placed again.
    moved: bool,
    /// Its whole subtree is laid out ([`NEEDS_SUBTREE`]).
    force: bool,
    /// It was laid out: a Row or Column places its children again.
    laid_out: bool,
}

impl RmlEngine {
    /// Lay out the tree in a window of size `window` (logical pixels): the root gets the
    /// place its anchors give it in the window, its children their place in it, and so on
    /// (see [`crate::layout`]), for what changed since the last layout. The pending bindings
    /// are then evaluated, those that read a geometry among them, and the tree is laid out
    /// again while they change something, up to [`MAX_LAYOUT_PASSES`] passes.
    ///
    /// [`crate::draw::draw_root`] calls it before drawing. A Text is measured with
    /// macroquad's fonts: laying one out needs a window.
    pub fn layout(&mut self, window: (f32, f32)) {
        self.laid_out = 0;
        if self.layout_window != Some(window) {
            self.layout_window = Some(window);
            self.mark_root_layout(NEEDS_LAYOUT);
        }
        self.settle_layout();
        self.animations.layout_done();
    }

    /// Lay out the children of `node` as if it were at `parent_pos`, whatever changed, then
    /// run the bindings and lay out again while they change something (used by
    /// [`crate::draw::draw_childs`]).
    pub(crate) fn layout_subtree(&mut self, node: NodeId, parent_pos: (f32, f32)) {
        let layout = move |engine: &mut Self| {
            engine.laying_out = true;
            engine.pass_dpi = None;
            let (width, height) = engine.arena.get_node(node).map_or((0.0, 0.0), |n| (n.geometry.width, n.geometry.height));
            let pixels = Geometry { x: parent_pos.0, y: parent_pos.1, width, height }.on_pixels(engine.draw_dpi);
            let visit = Visit { drawn: true, moved: true, force: true, laid_out: true };
            engine.layout_children_of(node, parent_pos, pixels, visit);
            engine.layout_overlay_texts(node);
            engine.laying_out = false;
        };
        layout(self);
        for _ in 1..MAX_LAYOUT_PASSES {
            let before = self.changes;
            self.run_callbacks();
            if self.changes == before {
                break;
            }
            layout(self);
        }
        self.animations.layout_done();
        // Placed where the tree doesn't put them: a layout of the tree places them again.
        self.mark_layout(node, NEEDS_SUBTREE);
    }

    /// The DPI scale of the drawing, given by [`crate::draw`] before it lays out: the boxes
    /// as drawn are put on its pixels. The tree is laid out again when it changes.
    pub(crate) fn set_draw_dpi(&mut self, dpi: f32) {
        if self.draw_dpi != dpi {
            self.draw_dpi = dpi;
            self.mark_root_layout(NEEDS_SUBTREE);
        }
    }

    /// The first layout loop met by [`Self::layout`], if any.
    pub fn layout_loop(&self) -> Option<&str> {
        self.layout_loop.as_deref()
    }

    /// Whether a layout pass has something to do.
    fn layout_pending(&self) -> bool {
        self.arena
            .get_root_node_id()
            .and_then(|root| self.arena.get_node(root))
            .is_some_and(|root| root.layout_flags != 0)
    }

    /// Mark `nid` for the next layout pass with `flag` ([`NEEDS_LAYOUT`] or
    /// [`NEEDS_SUBTREE`]), and its ancestors with [`CHILD_NEEDS`].
    pub(crate) fn mark_layout(&mut self, nid: NodeId, flag: u8) {
        let Some(node) = self.arena.get_node_mut(nid) else {
            return;
        };
        node.layout_flags |= flag;
        let mut parent = node.parent;
        while let Some(pid) = parent {
            let Some(node) = self.arena.get_node_mut(pid) else {
                break;
            };
            if node.layout_flags & CHILD_NEEDS != 0 {
                break; // and so do its ancestors
            }
            node.layout_flags |= CHILD_NEEDS;
            parent = node.parent;
        }
    }

    /// Mark the root for the next layout pass with `flag`.
    pub(crate) fn mark_root_layout(&mut self, flag: u8) {
        if let Some(root) = self.arena.get_root_node_id() {
            self.mark_layout(root, flag);
        }
    }

    /// The children of `parent` changed: the size of a Row, Column or Repeater comes from
    /// them, and a Row or Column places them, with the children of its Repeaters.
    pub(crate) fn mark_container(&mut self, parent: NodeId) {
        let Some(node) = self.arena.get_node(parent) else {
            return;
        };
        let grandparent = node.parent;
        match node.node_type {
            ItemTypeEnum::Row | ItemTypeEnum::Column => self.mark_layout(parent, NEEDS_LAYOUT),
            ItemTypeEnum::Repeater => {
                self.mark_layout(parent, NEEDS_LAYOUT);
                let row_or_column = grandparent
                    .and_then(|gp| self.arena.get_node(gp))
                    .is_some_and(|gp| matches!(gp.node_type, ItemTypeEnum::Row | ItemTypeEnum::Column));
                if let Some(gp) = grandparent.filter(|_| row_or_column) {
                    self.mark_layout(gp, NEEDS_LAYOUT);
                }
            }
            _ => {}
        }
    }

    /// Property `name` of `nid` changed: mark what the layout has to do. Outside a layout
    /// pass: the layout's own results (`computed_*`) are its to write.
    pub(crate) fn mark_layout_input(&mut self, nid: NodeId, name: PropName) {
        let n = names();
        let flag = if [n.visible, n.z_index, n.clip, n.radius, n.layer].contains(&name) {
            NEEDS_SUBTREE
        } else if [
            n.x, n.y, n.width, n.height, n.anchors, n.margins, n.top_margin, n.bottom_margin,
            n.left_margin, n.right_margin, n.spacing, n.stretch, n.min_width, n.min_height,
            n.max_height, n.elide, n.text, n.font, n.font_size, n.max_width,
            n.line_height, n.rendering, n.computed_x, n.computed_y, n.computed_width,
            n.computed_height,
            // What a text is shaped with: its lines are measured again.
            n.bold, n.italic, n.wrap, n.align, n.max_lines, n.letter_spacing, n.underline,
            n.strikeout,
        ]
        .contains(&name)
        {
            NEEDS_LAYOUT
        } else {
            return;
        };
        self.mark_layout(nid, flag);
        // A Row or Column places its children by their sizes.
        if let Some(parent) = self.arena.get_node(nid).and_then(|node| node.parent) {
            self.mark_container(parent);
        }
    }

    /// The layout flags of `nid`, cleared.
    fn take_layout_flags(&mut self, nid: NodeId) -> u8 {
        self.arena.get_node_mut(nid).map_or(0, |node| std::mem::take(&mut node.layout_flags))
    }

    /// Lay out what changed, run the pending work (bindings, watchers), and lay out again
    /// while it changes something.
    fn settle_layout(&mut self) {
        let mut passes = 0;
        loop {
            while self.layout_pending() && passes < MAX_LAYOUT_PASSES {
                self.layout_pass();
                passes += 1;
            }
            // The TextEdits measure their lines for their boxes, now placed.
            self.update_text_edits();
            self.run_callbacks();
            if !self.layout_pending() {
                self.unsettled_frames = 0;
                return;
            }
            if passes == MAX_LAYOUT_PASSES {
                return self.unsettled_layout();
            }
        }
    }

    /// The layout didn't settle in [`MAX_LAYOUT_PASSES`] passes. A long chain of changes
    /// settles at the next frames; a loop never does.
    fn unsettled_layout(&mut self) {
        // Work still pending means a binding loop, already reported by run_callbacks.
        self.unsettled_frames += 1;
        if self.unsettled_frames >= LOOP_FRAMES && self.layout_loop.is_none() && self.jobs.is_empty() {
            let report = format!(
                "layout loop: the layout still changes after {MAX_LAYOUT_PASSES} passes, \
                 {LOOP_FRAMES} frames in a row"
            );
            eprintln!("rml: {report}");
            self.layout_loop = Some(report);
        }
    }

    /// One layout pass: the marked nodes are placed again, then what is placed in those
    /// whose box changed (see [`crate::layout`]).
    fn layout_pass(&mut self) {
        let (Some(root), Some(window)) = (self.arena.get_root_node_id(), self.layout_window) else {
            return;
        };
        let flags = self.take_layout_flags(root);
        if flags == 0 {
            return;
        }
        self.laying_out = true;
        self.pass_dpi = None;
        let force = flags & NEEDS_SUBTREE != 0;
        self.texts_changed = force;
        let own = force || flags & NEEDS_LAYOUT != 0;
        let old = self.arena.get_node(root).map(|n| n.geometry).unwrap_or_default();
        let mut geometry = old;
        if own {
            self.laid_out += 1;
            let text = self.is_text(root).then(|| self.text_size(root));
            let screen = Geometry { x: 0.0, y: 0.0, width: window.0, height: window.1 };
            let (draw_box, local);
            (geometry, draw_box, local) = self.node_geometry(root, screen, screen.on_pixels(self.draw_dpi), text);
            // The root's own x, y, width and height are the ones it gets in the window.
            let n = names();
            self.set_prop_interned(root, n.x, geometry.x.into());
            self.set_prop_interned(root, n.y, geometry.y.into());
            self.set_prop_interned(root, n.width, geometry.width.into());
            self.set_prop_interned(root, n.height, geometry.height.into());
            self.store_geometry(root, geometry, draw_box, local);
        }
        // The children of the root are placed in the window, whatever the root's margins.
        let size = Geometry { width: geometry.width, height: geometry.height, ..Geometry::default() };
        let moved = (size.width, size.height) != (old.width, old.height);
        let visit = Visit { drawn: true, moved, force, laid_out: own };
        self.layout_children_of(root, (0.0, 0.0), size.on_pixels(self.draw_dpi), visit);
        if self.texts_changed {
            self.layout_overlay_texts(root);
        }
        self.laying_out = false;
    }

    fn is_text(&self, nid: NodeId) -> bool {
        self.arena.get_node(nid).is_some_and(|n| n.node_type == ItemTypeEnum::Text)
    }

    /// Lay out the children of `parent` that need it (see [`Visit`]), and their subtrees.
    /// `parent` is at `parent_pos` and drawn in `pixels` (its box as drawn, on whole device
    /// pixels). The texts the first drawing pass draws are broken into lines on the way, in
    /// its order: those that are visible and below no overlay, when `visit.drawn` says that
    /// `parent` is so.
    fn layout_children_of(&mut self, parent: NodeId, parent_pos: (f32, f32), pixels: Geometry, visit: Visit) {
        let Some(node) = self.arena.get_node(parent) else {
            return;
        };
        let kind = node.node_type;
        let (x, y) = parent_pos;
        let parent_box = Geometry { x, y, width: node.geometry.width, height: node.geometry.height };
        let count = node.children.len();
        let positions = matches!(kind, ItemTypeEnum::Column | ItemTypeEnum::Row);
        if positions && (visit.laid_out || visit.force) {
            self.position_children(parent, kind == ItemTypeEnum::Column);
        }
        let sized_by_children = positions || kind == ItemTypeEnum::Repeater;
        // The layout runs no user code: the tree doesn't change during it.
        for i in 0..count {
            let Some(child) = self.child(parent, i) else {
                break;
            };
            let flags = self.take_layout_flags(child);
            if flags & NEEDS_SUBTREE != 0 {
                // What the drawing passes draw may have changed (a node shown, an overlay...).
                self.texts_changed = true;
            }
            let force = visit.force || flags & NEEDS_SUBTREE != 0;
            let own = force || visit.moved || flags & NEEDS_LAYOUT != 0;
            if !own && flags & CHILD_NEEDS == 0 {
                continue;
            }
            let Some((old, old_draw_box, old_local, child_kind)) =
                self.arena.get_node(child).map(|n| (n.geometry, n.draw_box, n.local, n.node_type))
            else {
                continue;
            };
            let drawn = visit.drawn && self.first_pass_draws(child);
            let (geometry, draw_box, local) = if own {
                self.laid_out += 1;
                let is_text = child_kind == ItemTypeEnum::Text;
                let text = is_text.then(|| self.text_size(child));
                let (mut geometry, mut draw_box, mut local) = self.node_geometry(child, parent_box, pixels, text);
                if let Some((width, line)) = text {
                    // Without a height given, that of its lines for its width.
                    if !self.text_height_given(child) {
                        let height = self.layout_text(child, geometry);
                        if height != line {
                            (geometry, draw_box, local) = self.node_geometry(child, parent_box, pixels, Some((width, height)));
                        }
                    } else if drawn {
                        self.layout_text(child, geometry);
                    }
                    if flags & NEEDS_LAYOUT != 0 || geometry.width != old.width {
                        self.texts_changed = true;
                    }
                }
                self.store_geometry(child, geometry, draw_box, local);
                (geometry, draw_box, local)
            } else {
                (old, old_draw_box, old_local)
            };
            let moved = (geometry, draw_box) != (old, old_draw_box);
            let resized = (geometry.width, geometry.height) != (old.width, old.height);
            if sized_by_children && (resized || local != old_local) {
                // Its size, from this child: at the next pass.
                self.mark_container(parent);
            }
            let places = own && matches!(child_kind, ItemTypeEnum::Column | ItemTypeEnum::Row);
            if moved || force || places || flags & CHILD_NEEDS != 0 {
                let pixels = draw_box.on_pixels(self.draw_dpi);
                let visit = Visit { drawn, moved, force, laid_out: own };
                self.layout_children_of(child, (geometry.x, geometry.y), pixels, visit);
            }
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
        let text_box = self.arena.get_node(nid).and_then(|node| {
            (node.node_type == ItemTypeEnum::Text).then_some(node.geometry)
        });
        if let Some(g) = text_box {
            self.layout_text(nid, g);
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
    /// its `width` or `height`, or at its last computed size when it has none. The children
    /// with a `stretch` share what the others and the spacing leave of its own size, in
    /// proportion to their `stretch`, each between its `min_width` and `max_width`
    /// (`min_height` and `max_height` in a Column; a maximum of 0 is none); their own `width`
    /// (`height`) is ignored.
    /// A child whose place or stretched size changes is marked, for the walk that follows.
    fn position_children(&mut self, parent: NodeId, column: bool) {
        let n = names();
        let spacing = self.number_of(parent, n.spacing, 10.0);
        let (size, min, max) =
            if column { (n.height, n.min_height, n.max_height) } else { (n.width, n.min_width, n.max_width) };
        let mut children = Vec::new();
        self.for_each_child(parent, true, |child| children.push(child));
        // Each child's size along the axis, `None` when stretched, and the stretched ones.
        let mut sizes: Vec<Option<f32>> = Vec::with_capacity(children.len());
        let mut stretched = Vec::new();
        for &child in &children {
            let Some(node) = self.arena.get_node(child) else {
                sizes.push(Some(0.0));
                continue;
            };
            let stretch = self.number_of(child, n.stretch, 0.0);
            if stretch > 0.0 {
                let low = self.number_of(child, min, 0.0).max(0.0);
                // A maximum of 0 is none, as for a Text's `max_width`.
                let high = match self.number_of(child, max, 0.0) {
                    high if high > 0.0 => high.max(low),
                    _ => f32::INFINITY,
                };
                stretched.push(Stretched { stretch, min: low, max: high });
                sizes.push(None);
            } else {
                let declared = self.number_of(child, size, 0.0);
                let computed = if column { node.geometry.height } else { node.geometry.width };
                sizes.push(Some(if declared == 0.0 { computed } else { declared }));
            }
        }
        let mut shares = Vec::new().into_iter();
        if !stretched.is_empty() {
            let own = self.arena.get_node(parent).map_or(0.0, |node| {
                if column { node.geometry.height } else { node.geometry.width }
            });
            let fixed: f32 = sizes.iter().flatten().sum();
            let gaps = spacing * children.len().saturating_sub(1) as f32;
            shares = share(own - fixed - gaps, &stretched).into_iter();
        }
        let mut offset = 0.0;
        for (child, size) in children.into_iter().zip(sizes) {
            let (extent, stretched_size) = match size {
                Some(size) => (size, None),
                None => {
                    let share = shares.next().unwrap_or(0.0);
                    (share, Some(share))
                }
            };
            let place = Some(if column {
                Positioned::Column(offset, stretched_size)
            } else {
                Positioned::Row(offset, stretched_size)
            });
            let repeater = match self.arena.get_node_mut(child) {
                Some(node) if node.positioned != place => {
                    node.positioned = place;
                    node.layout_flags |= NEEDS_LAYOUT;
                    // A child of a Repeater of the Row or Column: reached through it.
                    node.parent.filter(|&p| p != parent)
                }
                _ => None,
            };
            if let Some(node) = repeater.and_then(|r| self.arena.get_node_mut(r)) {
                node.layout_flags |= CHILD_NEEDS;
            }
            offset += extent + spacing;
        }
    }

    /// Whether Row or Column `nid` stretches one of its children.
    fn stretches(&self, nid: NodeId) -> bool {
        let stretch = names().stretch;
        let mut any = false;
        self.for_each_child(nid, true, |child| any |= self.number_of(child, stretch, 0.0) > 0.0);
        any
    }

    /// The size of a Row, Column or Repeater, from its children as last laid out (see
    /// [`Self::for_each_child`]), along each axis: the box around them, by their positions
    /// in it. Its size can't depend on itself: a child it places by its size (centered,
    /// anchored on the far side, as a Row or Column centers its children across its axis)
    /// counts by its size alone, and one it sizes (`fill`...) doesn't count. `None` along an
    /// axis where no child counts.
    fn children_extent(&self, nid: NodeId, flat: bool) -> (Option<f32>, Option<f32>) {
        // Along each axis, the start of each child that counts (`None`: placed by the node)
        // and its size.
        let (mut xs, mut ys) = (Vec::new(), Vec::new());
        self.for_each_child(nid, flat, |child| {
            let Some(child) = self.arena.get_node(child) else {
                return;
            };
            let anchors = placing_anchors(child);
            let (x, y) = child.local;
            let (width, height) = (child.geometry.width, child.geometry.height);
            for (axis, horizontal, start, size) in [(&mut xs, true, x, width), (&mut ys, false, y, height)] {
                match Follows::of(&anchors, horizontal) {
                    Follows::Nothing => axis.push((Some(start), size)),
                    Follows::Position => axis.push((None, size)),
                    Follows::Size => {}
                }
            }
        });
        (span(&xs), span(&ys))
    }

    /// The geometry of `nid` in its `parent` box, its box as drawn, placed the same way in
    /// `pixels`, the parent's box as drawn, and its position in `parent`; `text` is the size
    /// of its text on one line, for a Text.
    fn node_geometry(
        &self,
        nid: NodeId,
        parent: Geometry,
        pixels: Geometry,
        text: Option<(f32, f32)>,
    ) -> (Geometry, Geometry, (f32, f32)) {
        let n = names();
        let Some(node) = self.arena.get_node(nid) else {
            return (Geometry::default(), Geometry::default(), (0.0, 0.0));
        };
        let mut g = Geometry {
            x: self.number_of(nid, n.x, 0.0),
            y: self.number_of(nid, n.y, 0.0),
            width: self.number_of(nid, n.width, 0.0),
            height: self.number_of(nid, n.height, 0.0),
        };
        // A Row, Column or Repeater is as large as its children; a Row (Column) that
        // stretches a child keeps its own width (height), which they share, and one given a
        // height (width) keeps it: its children are placed across it by their anchors.
        let (mut width, mut height) = match node.node_type {
            ItemTypeEnum::Column | ItemTypeEnum::Row => self.children_extent(nid, true),
            ItemTypeEnum::Repeater => self.children_extent(nid, false),
            _ => (None, None),
        };
        match node.node_type {
            ItemTypeEnum::Row if g.width > 0.0 && self.stretches(nid) => width = None,
            ItemTypeEnum::Column if g.height > 0.0 && self.stretches(nid) => height = None,
            _ => {}
        }
        match node.node_type {
            ItemTypeEnum::Row if g.height > 0.0 => height = None,
            ItemTypeEnum::Column if g.width > 0.0 => width = None,
            _ => {}
        }
        if let Some(width) = width {
            g.width = width;
        }
        if let Some(height) = height {
            g.height = height;
        }
        // Stretched by its Row or Column.
        match node.positioned {
            Some(Positioned::Row(_, Some(size))) => g.width = size,
            Some(Positioned::Column(_, Some(size))) => g.height = size,
            _ => {}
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
        let anchors = placing_anchors(node);
        let anchors: &[Anchor] = &anchors;
        let mut margins = Margins::of(self, nid, node.positioned);
        margins.constrain(anchors);
        let place = |parent: Geometry| {
            let mut g = g;
            g.anchor(anchors, (parent.width, parent.height));
            let local = g.add_margins(&margins, anchors, (parent.x, parent.y));
            (g, local)
        };
        let ((geometry, local), (draw_box, _)) = (place(parent), place(pixels));
        (geometry, draw_box, local)
    }

    /// Give `nid` its geometry, its box as drawn and its position in its parent, and to the
    /// `computed_*` properties that changed.
    fn store_geometry(&mut self, nid: NodeId, g: Geometry, draw_box: Geometry, local: (f32, f32)) {
        let Some(node) = self.arena.get_node_mut(nid) else {
            return;
        };
        node.draw_box = draw_box;
        node.local = local;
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

    /// The width of the text of Text `nid` on one line (its widest paragraph) and the height
    /// of a line of its font and size ([`line_metrics`]), measured again only when its
    /// text, font, size or letter spacing change (the line, when its font or size change):
    /// the size the Text takes without width or height, also in its `implicit_width` and
    /// `implicit_height` until its lines are known ([`Self::layout_text`]). Each character
    /// is measured: its advance, where the next one is drawn.
    fn text_size(&mut self, nid: NodeId) -> (f32, f32) {
        let dpi = self.layout_dpi();
        let n = names();
        let text = self.str_of(nid, n.text).unwrap_or_default();
        let font = self.str_of(nid, n.font).unwrap_or_default();
        let bold = self.bool_of(nid, n.bold, false);
        let italic = self.bool_of(nid, n.italic, false);
        let letter_spacing = self.number_of(nid, n.letter_spacing, 0.0);
        let super_mode = self.str_of(nid, n.rendering).is_some_and(|r| r == "super");
        let font_size = self.number_of(nid, n.font_size, 20.0) * self.text_scale;
        let fonts = self.fonts_generation;
        let same_font = self.arena.get_node(nid).and_then(|node| node.text.as_deref()).filter(|cache| {
            cache.font == *font
                && (cache.bold, cache.italic) == (bold, italic)
                && cache.font_size == font_size
                && cache.letter_spacing == letter_spacing
                && cache.super_mode == super_mode
                && cache.fonts == fonts
                && cache.dpi == dpi
        });
        if let Some(cache) = same_font.filter(|cache| cache.text == *text) {
            return cache.whole;
        }
        let same_font = same_font.map(|cache| (cache.face.clone(), cache.embolden, cache.line, cache.ellipsis));
        let (text, font) = (Cow::into_owned(text), Cow::into_owned(font));
        let (draw_size, scale) = if super_mode { ((font_size * 2.0) as u16, 0.5) } else { (font_size as u16, 1.0) };
        let visual_size = draw_size as f32 * scale;
        let (face, embolden, line, ellipsis) = match same_font {
            Some(same) => same,
            None => {
                let (face, drawn_bold) = self.font_face(&font, bold, italic);
                let embolden = if drawn_bold { embolden_width(font_size) } else { 0.0 };
                let effective = self.get_effective_font(&face);
                let line = line_metrics(effective, font_size as u16);
                let ellipsis = advance('…', effective, draw_size, visual_size) + embolden + letter_spacing;
                (face, embolden, line, ellipsis)
            }
        };
        // The font of each character: the fonts of last resort of those `face` lacks.
        let mut face_names = vec![face.clone()];
        let faces: Vec<u8> = (text.chars())
            .map(|ch| match self.fallback_face(&face, ch) {
                None => 0,
                Some(name) => match face_names.iter().position(|n| *n == name) {
                    Some(i) => i as u8,
                    None if face_names.len() < u8::MAX as usize => {
                        face_names.push(name);
                        (face_names.len() - 1) as u8
                    }
                    None => 0,
                },
            })
            .collect();
        let extra = embolden + letter_spacing;
        let fonts_of: Vec<Option<&Font>> = face_names.iter().map(|name| self.get_effective_font(name)).collect();
        let advances: Vec<f32> = (text.chars().zip(&faces))
            .map(|(ch, f)| advance(ch, fonts_of[*f as usize], draw_size, visual_size) + extra)
            .collect();
        // The widest paragraph, without the spaces at its end.
        let mut widest = 0.0f32;
        let (mut width, mut trailing) = (0.0f32, 0.0f32);
        for (ch, advance) in text.chars().zip(&advances) {
            if ch == '\n' {
                widest = widest.max(width - trailing);
                (width, trailing) = (0.0, 0.0);
                continue;
            }
            width += advance;
            trailing = if ch.is_whitespace() { trailing + advance } else { 0.0 };
        }
        widest = widest.max(width - trailing);
        let whole = if text.is_empty() { (0.0, 0.0) } else { (widest, line.0 + line.1) };
        let cache = TextCache {
            text,
            font,
            bold,
            italic,
            face,
            embolden,
            font_size,
            letter_spacing,
            super_mode,
            fonts,
            dpi,
            line,
            advances,
            faces,
            face_names,
            ellipsis,
            draw_size,
            scale,
            whole,
            lines: None,
        };
        if let Some(node) = self.arena.get_node_mut(nid) {
            node.text = Some(Box::new(cache));
        }
        self.set_prop_interned(nid, n.implicit_width, whole.0.into());
        whole
    }

    /// Whether the height of Text `nid` is given (its `height`, its anchors top and bottom, a
    /// Column that stretches it): else it is that of its lines.
    fn text_height_given(&self, nid: NodeId) -> bool {
        if self.number_of(nid, names().height, 0.0) > 0.0 {
            return true;
        }
        let Some(node) = self.arena.get_node(nid) else {
            return false;
        };
        if matches!(node.positioned, Some(Positioned::Column(_, Some(_)))) {
            return true;
        }
        let anchors = placing_anchors(node);
        anchors.contains(&Anchor::Fill) || (anchors.contains(&Anchor::Top) && anchors.contains(&Anchor::Bottom))
    }

    /// Break the text of Text `nid` into lines for its box `g` ([`break_text`]): its width,
    /// and its height when it is given and the Text has `elide` (the lines that fit in it).
    /// Called after [`Self::text_size`]. The height of its lines, from the top of the first to
    /// the bottom of the last, also in its `implicit_height`; its `truncated` follows.
    fn layout_text(&mut self, nid: NodeId, g: Geometry) -> f32 {
        let n = names();
        let max_width = self.number_of(nid, n.max_width, f32::MAX);
        let line_height = self.number_of(nid, n.line_height, 0.0);
        let elide = self.str_of(nid, n.elide).map_or(Elide::None, |e| Elide::parse(&e));
        let wrap = self.str_of(nid, n.wrap).map_or(Wrap::Word, |w| Wrap::parse(&w));
        let align = self.str_of(nid, n.align).map_or(Align::Left, |a| Align::parse(&a));
        let mut max_lines = self.number_of(nid, n.max_lines, 0.0).max(0.0) as usize;
        let height_given = elide != Elide::None && self.text_height_given(nid);
        let Some(cache) = self.arena.get_node(nid).and_then(|node| node.text.as_deref()) else {
            return 0.0;
        };
        let step = if line_height > 0.0 { line_height } else { cache.draw_size as f32 * cache.scale * 1.2 };
        // The lines that fit in the height given, with `elide`: at least one.
        if height_given {
            let fit = ((g.height - (cache.line.0 + cache.line.1)) / step + 1.001).floor().max(1.0) as usize;
            max_lines = if max_lines == 0 { fit } else { max_lines.min(fit) };
        }
        let breaking = Breaking {
            width: if max_width < g.width { max_width } else { g.width },
            box_width: g.width,
            wrap,
            max_lines,
            elide,
            align,
            line_height,
        };
        if let Some(lines) = cache.lines.as_ref().filter(|lines| lines.breaking == breaking) {
            return lines.height;
        }
        let (mut lines, truncated) = if cache.text.is_empty() {
            (Vec::new(), false)
        } else {
            break_text(&cache.text, &cache.advances, &cache.faces, cache.ellipsis, &breaking)
        };
        align_lines(&mut lines, align, breaking.box_width);
        let height = match lines.len() {
            0 => 0.0,
            count => cache.line.0 + cache.line.1 + (count - 1) as f32 * step,
        };
        let text_lines = TextLines {
            breaking,
            draw_size: cache.draw_size,
            scale: cache.scale,
            baseline: cache.line.0,
            step,
            embolden: cache.embolden,
            lines,
            face_names: cache.face_names.clone(),
            height,
        };
        if let Some(cache) = self.arena.get_node_mut(nid).and_then(|node| node.text.as_deref_mut()) {
            cache.lines = Some(text_lines);
        }
        self.set_prop_interned(nid, n.implicit_height, height.into());
        if self.bool_of(nid, n.truncated, false) != truncated {
            self.set_prop_interned(nid, n.truncated, truncated.into());
        }
        height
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

    /// Add a node of type `kind` under `parent`, with properties.
    fn add_kind(engine: &mut RmlEngine, kind: ItemTypeEnum, id: &str, parent: &str, props: &[(&str, AbstractValue)]) {
        let nid = engine.create_node(id.to_string(), kind).unwrap();
        let pid = engine.get_node_id(parent).unwrap();
        engine.add_child(pid, nid);
        for (name, value) in props {
            engine.set_property_of_node(id, name, value.clone());
        }
    }

    const WINDOW: (f32, f32) = (800.0, 600.0);

    /// After laying out what changed, every node has the geometry that a layout of the whole
    /// tree gives it.
    fn assert_same_as_full_layout(engine: &mut RmlEngine, step: &str) {
        type Snapshot = Vec<(String, Geometry, Geometry, Option<Positioned>)>;
        let snapshot = |engine: &RmlEngine| -> Snapshot {
            let mut nodes: Snapshot =
                engine.arena.nodes().map(|n| (n.id.to_string(), n.geometry, n.draw_box, n.positioned)).collect();
            nodes.sort_by(|a, b| a.0.cmp(&b.0));
            nodes
        };
        let incremental = snapshot(engine);
        engine.mark_root_layout(NEEDS_SUBTREE);
        engine.layout(WINDOW);
        assert!(!engine.layout_pending(), "{step}: the full layout settled");
        for (incremental, full) in incremental.iter().zip(&snapshot(engine)) {
            assert_eq!(incremental, full, "{step}: (id, geometry, draw box, place in a Row or Column)");
        }
    }

    #[test]
    fn only_what_changed_is_laid_out() {
        let mut engine = RmlEngine::new();
        add(&mut engine, "root", None, &[("anchors", anchors("fill"))]);
        add(&mut engine, "a", Some("root"), &[("x", 10.0.into()), ("y", 10.0.into()), ("width", 100.0.into()), ("height", 50.0.into())]);
        add(&mut engine, "b", Some("a"), &[("anchors", anchors("fill"))]);
        add(&mut engine, "c", Some("a"), &[("x", 5.0.into()), ("y", 5.0.into()), ("width", 10.0.into()), ("height", 10.0.into())]);
        add(&mut engine, "d", Some("root"), &[("x", 200.0.into()), ("width", 20.0.into()), ("height", 20.0.into())]);
        engine.layout(WINDOW);
        assert_eq!(engine.laid_out, 5);

        // A color: no layout.
        engine.set_property_of_node("b", "color", AbstractValue::Color(macroquad::color::RED));
        engine.layout(WINDOW);
        assert_eq!(engine.laid_out, 0);

        // A node alone.
        engine.set_property_of_node("d", "x", 210.0.into());
        engine.layout(WINDOW);
        assert_eq!((engine.laid_out, node(&engine, "d").geometry.x), (1, 210.0));

        // A node and what is placed in it.
        engine.set_property_of_node("a", "width", 120.0.into());
        engine.layout(WINDOW);
        assert_eq!((engine.laid_out, node(&engine, "b").geometry.width), (3, 120.0));
        assert_same_as_full_layout(&mut engine, "end");
    }

    #[test]
    fn what_a_text_is_shaped_with_lays_it_out_again() {
        // Its lines are kept from a layout to the next: a bold text, its face and its width.
        let mut engine = RmlEngine::new();
        add(&mut engine, "root", None, &[("anchors", anchors("fill"))]);
        add_with(&mut engine, "t", "root", &[("max_lines", 0.0), ("letter_spacing", 0.0)]);
        let nid = engine.get_node_id("t").unwrap();
        for name in ["bold", "italic", "underline", "strikeout"] {
            engine.create_property(nid, name, AbstractValue::Bool(false));
        }
        engine.create_property(nid, "wrap", AbstractValue::String(String::new()));
        engine.create_property(nid, "align", AbstractValue::String(String::new()));
        engine.layout(WINDOW);
        let changes: [(&str, AbstractValue); 8] = [
            ("bold", true.into()), ("italic", true.into()), ("underline", true.into()), ("strikeout", true.into()),
            ("wrap", "word".into()), ("align", "right".into()), ("max_lines", 2.0.into()), ("letter_spacing", 1.0.into()),
        ];
        for (name, value) in changes {
            engine.set_property_of_node("t", name, value);
            engine.layout(WINDOW);
            assert!(engine.laid_out >= 1, "{name}: not laid out again");
        }
    }

    /// Add Rectangle `id` under `parent` with properties the engine doesn't create on each
    /// node (`stretch`, `min_width`...), as `rml!` does when they are written.
    fn add_with(engine: &mut RmlEngine, id: &str, parent: &str, props: &[(&str, f32)]) {
        add(engine, id, Some(parent), &[]);
        let nid = engine.get_node_id(id).unwrap();
        for &(name, value) in props {
            engine.create_property(nid, name, value.into());
        }
    }

    fn widths(engine: &RmlEngine, ids: &[&str]) -> Vec<(f32, f32)> {
        ids.iter().map(|id| (node(engine, id).geometry.x, node(engine, id).geometry.width)).collect()
    }

    #[test]
    fn a_row_shares_its_width_between_the_children_it_stretches() {
        let mut engine = RmlEngine::new();
        add(&mut engine, "root", None, &[("anchors", anchors("fill"))]);
        add_kind(&mut engine, ItemTypeEnum::Row, "row", "root", &[("width", 600.0.into()), ("spacing", 8.0.into())]);
        add_with(&mut engine, "a", "row", &[("stretch", 1.0), ("height", 36.0)]);
        add_with(&mut engine, "b", "row", &[("stretch", 2.0), ("height", 36.0)]);
        add_with(&mut engine, "c", "row", &[("stretch", 1.0), ("height", 36.0), ("width", 999.0)]);
        add_with(&mut engine, "d", "row", &[("stretch", 1.0), ("min_width", 80.0), ("height", 36.0)]);
        add_with(&mut engine, "e", "row", &[("width", 50.0), ("height", 36.0)]);
        let ids = ["a", "b", "c", "d", "e"];
        engine.layout(WINDOW);
        // 600 - 50 - 4 × 8 = 518, in 5 parts; c's own width is ignored.
        let part = 518.0 / 5.0;
        let expect = |sizes: [f32; 5]| {
            let mut x = 0.0;
            sizes.map(|w| {
                let r = (x, w);
                x += w + 8.0;
                r
            })
        };
        assert_eq!(widths(&engine, &ids), expect([part, 2.0 * part, part, part, 50.0]));
        assert_eq!(node(&engine, "row").geometry.width, 600.0);

        // Narrower: d stays at its minimum, the others share the rest.
        engine.set_property_of_node("row", "width", 300.0.into());
        engine.layout(WINDOW);
        let part = (300.0 - 50.0 - 32.0 - 80.0) / 4.0;
        assert_eq!(widths(&engine, &ids), expect([part, 2.0 * part, part, 80.0, 50.0]));

        // A maximum: b's share goes to the others.
        engine.set_property_of_node("row", "width", 600.0.into());
        engine.create_property(engine.get_node_id("b").unwrap(), "max_width", 100.0.into());
        engine.set_property_of_node("b", "max_width", 100.0.into());
        engine.layout(WINDOW);
        let part = (518.0 - 100.0) / 3.0;
        assert_eq!(widths(&engine, &ids), expect([part, 100.0, part, part, 50.0]));

        // No longer stretched: back to its own width.
        engine.set_property_of_node("c", "stretch", 0.0.into());
        engine.layout(WINDOW);
        assert_eq!(node(&engine, "c").geometry.width, 999.0);
        assert_same_as_full_layout(&mut engine, "end");
    }

    #[test]
    fn an_anchored_row_and_a_column_stretch_too() {
        let mut engine = RmlEngine::new();
        add(&mut engine, "root", None, &[("anchors", anchors("fill"))]);
        add_kind(&mut engine, ItemTypeEnum::Row, "row", "root", &[("anchors", anchors("fill")), ("spacing", 0.0.into())]);
        add_with(&mut engine, "a", "row", &[("stretch", 1.0)]);
        add_with(&mut engine, "b", "row", &[("width", 200.0)]);
        add_kind(&mut engine, ItemTypeEnum::Column, "col", "root", &[("height", 300.0.into()), ("spacing", 0.0.into())]);
        add_with(&mut engine, "top", "col", &[("height", 100.0), ("width", 10.0)]);
        add_with(&mut engine, "rest", "col", &[("stretch", 1.0), ("width", 10.0)]);
        engine.layout(WINDOW);
        assert_eq!(widths(&engine, &["a", "b"]), vec![(0.0, 600.0), (600.0, 200.0)]);
        assert_eq!(node(&engine, "rest").geometry.y, 100.0);
        assert_eq!(node(&engine, "rest").geometry.height, 200.0);

        // The window follows.
        engine.layout((1000.0, 600.0));
        assert_eq!(widths(&engine, &["a", "b"]), vec![(0.0, 800.0), (800.0, 200.0)]);
    }

    #[test]
    fn the_margins_of_a_stretched_node_make_it_smaller() {
        // Anchored on both sides, a node kept the size of its parent, moved by the
        // difference of its margins.
        let mut engine = RmlEngine::new();
        add(&mut engine, "root", None, &[("width", 100.0.into()), ("height", 50.0.into())]);
        for (id, a) in [("fill", "fill"), ("wide", "left__right"), ("tall", "top__bottom"), ("right", "right__bottom")] {
            let margins = [("left_margin", 6.0), ("right_margin", 4.0), ("top_margin", 3.0), ("bottom_margin", 2.0)];
            add_with(&mut engine, id, "root", &margins);
            for (name, value) in [("width", 20.0.into()), ("height", 10.0.into()), ("anchors", anchors(a))] {
                engine.set_property_of_node(id, name, value);
            }
        }
        engine.layout(WINDOW);
        let place = |id: &str| {
            let g = node(&engine, id).geometry;
            (g.x, g.y, g.width, g.height)
        };
        assert_eq!(place("fill"), (6.0, 3.0, 90.0, 45.0));
        assert_eq!(place("wide"), (6.0, 0.0, 90.0, 10.0));
        assert_eq!(place("tall"), (0.0, 3.0, 20.0, 45.0));
        assert_eq!(place("right"), (76.0, 38.0, 20.0, 10.0));
    }

    #[test]
    fn a_child_of_a_row_keeps_its_anchors_across_the_row() {
        let mut engine = RmlEngine::new();
        add(&mut engine, "root", None, &[("anchors", anchors("fill"))]);
        add_kind(&mut engine, ItemTypeEnum::Row, "row", "root", &[("spacing", 0.0.into())]);
        add(&mut engine, "tall", Some("row"), &[("width", 10.0.into()), ("height", 100.0.into())]);
        let child = |id: &str, a: &str| (id.to_string(), a.to_string());
        for (id, a) in [child("top", "top"), child("bottom", "bottom"), child("middle", ""), child("both", "top__bottom"),
            child("fill", "fill"), child("right", "right")]
        {
            add(&mut engine, &id, Some("row"), &[("width", 10.0.into()), ("height", 20.0.into()), ("anchors", anchors(&a))]);
        }
        engine.set_property_of_node("top", "top_margin", 5.0.into());
        engine.layout(WINDOW);
        let place = |engine: &RmlEngine, id: &str| {
            let g = node(engine, id).geometry;
            (g.x, g.y, g.height)
        };
        assert_eq!(place(&engine, "top"), (10.0, 5.0, 20.0));
        assert_eq!(place(&engine, "bottom"), (20.0, 80.0, 20.0));
        assert_eq!(place(&engine, "middle"), (30.0, 40.0, 20.0));
        assert_eq!(place(&engine, "both"), (40.0, 0.0, 100.0));
        assert_eq!(place(&engine, "fill"), (50.0, 0.0, 100.0));
        // Along the Row, the Row places it: `right` is ignored, it is centered.
        assert_eq!(place(&engine, "right"), (60.0, 40.0, 20.0));
        // A child stretched across doesn't make the Row taller.
        assert_eq!(node(&engine, "row").geometry.height, 100.0);
        engine.set_property_of_node("tall", "height", 50.0.into());
        engine.layout(WINDOW);
        assert_eq!(place(&engine, "both"), (40.0, 0.0, 50.0));
        assert_eq!(place(&engine, "bottom"), (20.0, 30.0, 20.0));
        assert_same_as_full_layout(&mut engine, "end");
    }

    #[test]
    fn a_row_keeps_the_height_given_and_a_column_the_width() {
        // They took those of their children: nothing to center them in.
        let mut engine = RmlEngine::new();
        add(&mut engine, "root", None, &[("anchors", anchors("fill"))]);
        add_kind(&mut engine, ItemTypeEnum::Row, "row", "root", &[("height", 30.0.into())]);
        add_kind(&mut engine, ItemTypeEnum::Column, "col", "root", &[("width", 50.0.into())]);
        for (id, parent, a) in [("middle", "row", "vertical_center"), ("bottom", "row", "bottom"), ("right", "col", "right")] {
            add(&mut engine, id, Some(parent), &[("width", 20.0.into()), ("height", 10.0.into()), ("anchors", anchors(a))]);
        }
        engine.layout(WINDOW);
        assert_eq!(node(&engine, "row").geometry.height, 30.0);
        assert_eq!(node(&engine, "col").geometry.width, 50.0);
        assert_eq!(node(&engine, "middle").geometry.y, 10.0);
        assert_eq!(node(&engine, "bottom").geometry.y, 20.0);
        assert_eq!(node(&engine, "right").geometry.x, 30.0);
        assert_same_as_full_layout(&mut engine, "end");
    }

    #[test]
    fn a_child_of_a_column_keeps_its_anchors_across_the_column() {
        let mut engine = RmlEngine::new();
        add(&mut engine, "root", None, &[("anchors", anchors("fill"))]);
        add_kind(&mut engine, ItemTypeEnum::Column, "col", "root", &[("width", 100.0.into()), ("spacing", 0.0.into())]);
        add(&mut engine, "left", Some("col"), &[("width", 20.0.into()), ("height", 10.0.into()), ("anchors", anchors("left"))]);
        add(&mut engine, "right", Some("col"), &[("width", 20.0.into()), ("height", 10.0.into()), ("anchors", anchors("right"))]);
        add(&mut engine, "wide", Some("col"), &[("height", 10.0.into()), ("anchors", anchors("left__right"))]);
        add(&mut engine, "middle", Some("col"), &[("width", 20.0.into()), ("height", 10.0.into())]);
        engine.layout(WINDOW);
        let place = |id: &str| {
            let g = node(&engine, id).geometry;
            (g.x, g.y, g.width)
        };
        // The Column is as wide as its children that count: here its own width is ignored.
        let width = node(&engine, "col").geometry.width;
        assert_eq!(place("left"), (0.0, 0.0, 20.0));
        assert_eq!(place("right"), (width - 20.0, 10.0, 20.0));
        assert_eq!(place("wide"), (0.0, 20.0, width));
        assert_eq!(place("middle"), ((width - 20.0) / 2.0, 30.0, 20.0));
        assert_same_as_full_layout(&mut engine, "end");
    }

    /// The lines of `text` broken for `width`, 10 per character (the ellipsis too).
    fn broken(text: &str, width: f32, wrap: Wrap, max_lines: usize, elide: Elide) -> (Vec<String>, bool) {
        let advances = vec![10.0; text.chars().count()];
        let breaking = Breaking { width, box_width: width, wrap, max_lines, elide, align: Align::Left, line_height: 0.0 };
        let (lines, truncated) = break_text(text, &advances, &[], 10.0, &breaking);
        (lines.into_iter().map(|l| l.text).collect(), truncated)
    }

    #[test]
    fn lines_end_where_unicode_lets_them() {
        let lines = |text, width| broken(text, width, Wrap::Word, 0, Elide::None).0;
        // The spaces stay at the end of their line, not counted in its width.
        assert_eq!(lines("aaa bbb ccc", 75.0), ["aaa bbb ", "ccc"]);
        assert_eq!(lines("aaa bbb ccc", 70.0), ["aaa bbb ", "ccc"]);
        assert_eq!(lines("aaa bbb ccc", 60.0), ["aaa ", "bbb ", "ccc"]);
        // After a hyphen; a word too wide, between two characters.
        assert_eq!(lines("well-known", 60.0), ["well-", "known"]);
        assert_eq!(lines("abcdefghij", 40.0), ["abcd", "efgh", "ij"]);
        // Unicode: no break before a slash, one after it.
        assert_eq!(lines("see /usr/share/fonts", 70.0), ["see /", "usr/", "share/", "fonts"]);
        // The line breaks of the text; an empty paragraph is a line.
        assert_eq!(lines("ab\n\ncd", 100.0), ["ab", "", "cd"]);
        assert_eq!(lines("ab\r\ncd", 100.0), ["ab", "cd"]);
        // Not broken without a width; `none` and `anywhere`.
        assert_eq!(lines("aaa bbb", 0.0), ["aaa bbb"]);
        assert_eq!(broken("aaa bbb", 40.0, Wrap::None, 0, Elide::None).0, ["aaa bbb"]);
        assert_eq!(broken("aaa bbb", 50.0, Wrap::Anywhere, 0, Elide::None).0, ["aaa b", "bb"]);
    }

    #[test]
    fn max_lines_keeps_the_first_lines() {
        assert_eq!(broken("aaa bbb ccc", 40.0, Wrap::Word, 2, Elide::None), (vec!["aaa ".into(), "bbb ".into()], true));
        // The last one ends with an ellipsis, with what fits of the rest.
        assert_eq!(broken("aaa bbb ccc", 40.0, Wrap::Word, 2, Elide::Right), (vec!["aaa ".into(), "bbb…".into()], true));
        assert_eq!(broken("aaa bbb ccc", 50.0, Wrap::Word, 2, Elide::Right), (vec!["aaa ".into(), "bbb…".into()], true));
        assert_eq!(broken("aaa bbbbbbbbb", 50.0, Wrap::Word, 2, Elide::Right), (vec!["aaa ".into(), "bbbb…".into()], true));
        // Another paragraph left out: the ellipsis too.
        assert_eq!(broken("aa\nbb", 100.0, Wrap::Word, 1, Elide::Right), (vec!["aa…".into()], true));
        assert_eq!(broken("aa\nbb", 100.0, Wrap::Word, 1, Elide::None), (vec!["aa".into()], true));
        // All fits: nothing left out.
        assert_eq!(broken("aaa bbb", 100.0, Wrap::Word, 2, Elide::Right), (vec!["aaa bbb".into()], false));
        // `elide` alone: one line, its line breaks spaces.
        assert_eq!(broken("ab\ncd", 100.0, Wrap::Word, 0, Elide::Right), (vec!["ab cd".into()], false));
        assert_eq!(broken("abcdefghij", 50.0, Wrap::Word, 0, Elide::Middle), (vec!["ab…ij".into()], true));
    }

    #[test]
    fn lines_are_aligned_in_their_text() {
        let advances = vec![10.0; 11];
        let breaking = |align| Breaking { width: 100.0, box_width: 100.0, wrap: Wrap::Word, max_lines: 0, elide: Elide::None, align, line_height: 0.0 };
        let place = |align, width: f32| {
            let (mut lines, _) = break_text("aaa bbb ccc", &advances, &[], 10.0, &Breaking { width, ..breaking(align) });
            align_lines(&mut lines, align, 100.0);
            lines.into_iter().map(|l| (l.x, l.width)).collect::<Vec<_>>()
        };
        assert_eq!(place(Align::Left, 80.0), [(0.0, 70.0), (0.0, 30.0)]);
        assert_eq!(place(Align::Right, 80.0), [(30.0, 70.0), (70.0, 30.0)]);
        assert_eq!(place(Align::Center, 80.0), [(15.0, 70.0), (35.0, 30.0)]);
        // Justified: as wide as the text, but the last line.
        assert_eq!(place(Align::Justify, 80.0), [(0.0, 100.0), (0.0, 30.0)]);
    }

    #[test]
    fn an_elided_text_fits_on_one_line() {
        // 10 per character.
        let measure = |s: &str| s.chars().count() as f32 * 10.0;
        let elide = |text, how, width| elide_text(text, how, width, measure);
        assert_eq!(elide("abcdefghij", Elide::Right, 100.0), "abcdefghij");
        assert_eq!(elide("abcdefghij", Elide::Right, 50.0), "abcd…");
        assert_eq!(elide("abcdefghij", Elide::Left, 50.0), "…ghij");
        assert_eq!(elide("abcdefghij", Elide::Middle, 50.0), "ab…ij");
        assert_eq!(elide("abcdefghij", Elide::Middle, 69.0), "abc…ij");
        // A space before the ellipsis goes; line breaks become spaces.
        assert_eq!(elide("abc defghij", Elide::Right, 50.0), "abc…");
        assert_eq!(elide("ab\ncd", Elide::Right, 50.0), "ab cd");
        // Nothing fits: the ellipsis.
        assert_eq!(elide("abcdefghij", Elide::Right, 5.0), "…");
        assert_eq!(Elide::parse("right"), Elide::Right);
        assert_eq!(Elide::parse("none"), Elide::None);
    }

    #[test]
    fn sharing_keeps_each_part_in_its_bounds() {
        let item = |stretch, min, max| Stretched { stretch, min, max };
        assert_eq!(share(100.0, &[item(1.0, 0.0, f32::INFINITY), item(3.0, 0.0, f32::INFINITY)]), [25.0, 75.0]);
        assert_eq!(share(100.0, &[item(1.0, 60.0, f32::INFINITY), item(1.0, 0.0, f32::INFINITY)]), [60.0, 40.0]);
        assert_eq!(share(100.0, &[item(1.0, 0.0, 10.0), item(1.0, 0.0, f32::INFINITY)]), [10.0, 90.0]);
        // Not enough room: the minimums, even past the end.
        assert_eq!(share(50.0, &[item(1.0, 40.0, f32::INFINITY), item(1.0, 40.0, f32::INFINITY)]), [40.0, 40.0]);
        assert_eq!(share(-20.0, &[item(1.0, 0.0, f32::INFINITY)]), [0.0]);
    }

    #[test]
    fn a_column_follows_its_children_in_the_same_layout() {
        let mut engine = RmlEngine::new();
        add(&mut engine, "root", None, &[("anchors", anchors("fill"))]);
        add_kind(&mut engine, ItemTypeEnum::Column, "outer", "root", &[]);
        add_kind(&mut engine, ItemTypeEnum::Column, "inner", "outer", &[("spacing", 5.0.into())]);
        add(&mut engine, "r1", Some("inner"), &[("width", 10.0.into()), ("height", 10.0.into())]);
        add(&mut engine, "r2", Some("inner"), &[("width", 20.0.into()), ("height", 20.0.into())]);
        add(&mut engine, "tail", Some("outer"), &[("width", 5.0.into()), ("height", 5.0.into())]);
        engine.layout(WINDOW);
        assert_eq!(node(&engine, "outer").geometry.height, 35.0 + 5.0);

        // The size of each Column, and the places that follow from it, in this layout: it
        // used to take one frame per level (4 here).
        engine.set_property_of_node("r1", "height", 30.0.into());
        engine.layout(WINDOW);
        assert_eq!(node(&engine, "r2").geometry.y, 35.0);
        assert_eq!(node(&engine, "inner").geometry.height, 55.0);
        assert_eq!(node(&engine, "tail").geometry.y, 55.0);
        assert_eq!(node(&engine, "outer").geometry.height, 60.0);
        assert_eq!(engine.get_number_property_of_node("outer", "computed_height", 0.0), 60.0);

        // A child added, then removed.
        add(&mut engine, "r3", Some("inner"), &[("width", 40.0.into()), ("height", 1.0.into())]);
        engine.layout(WINDOW);
        assert_eq!(node(&engine, "outer").geometry.width, 40.0);
        engine.remove_node(engine.get_node_id("r3").unwrap());
        engine.layout(WINDOW);
        assert_eq!(node(&engine, "outer").geometry.width, 20.0);
        assert_same_as_full_layout(&mut engine, "end");
    }

    /// A small deterministic random sequence.
    struct Random(u64);

    impl Random {
        fn below(&mut self, n: usize) -> usize {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((self.0 >> 33) % n as u64) as usize
        }
    }

    #[test]
    fn laying_out_what_changed_gives_the_whole_layout() {
        for seed in 0..SEEDS {
            random_changes(seed);
        }
    }

    const SEEDS: u64 = 8;

    /// Random changes to a tree with Rows, Columns and Repeaters, each followed by a layout:
    /// the same geometry as a layout of the whole tree.
    fn random_changes(seed: u64) {
        use ItemTypeEnum::{Column, Rectangle, Repeater, Row};
        let mut engine = RmlEngine::new();
        add(&mut engine, "root", None, &[("anchors", anchors("fill"))]);
        let tree: &[(ItemTypeEnum, &str, &str)] = &[
            (Column, "col", "root"),
            (Rectangle, "c0", "col"),
            (Rectangle, "c1", "col"),
            (Repeater, "rep", "col"),
            (Rectangle, "i0", "rep"),
            (Rectangle, "i1", "rep"),
            (Row, "crow", "col"),
            (Rectangle, "cr0", "crow"),
            (Rectangle, "cr1", "crow"),
            (Row, "row", "root"),
            (Rectangle, "s0", "row"),
            (Repeater, "rrep", "row"),
            (Rectangle, "j0", "rrep"),
            (Rectangle, "j1", "rrep"),
            (Rectangle, "s1", "row"),
            (Rectangle, "box", "root"),
            (Rectangle, "fill", "box"),
            (Rectangle, "center", "box"),
            (Column, "inner", "box"),
            (Rectangle, "t0", "inner"),
            (Rectangle, "t1", "t0"),
            (Repeater, "free", "root"),
            (Rectangle, "f0", "free"),
            (Rectangle, "f1", "free"),
        ];
        for &(kind, id, parent) in tree {
            add_kind(&mut engine, kind, id, parent, &[("width", 10.0.into()), ("height", 10.0.into())]);
            let nid = engine.get_node_id(id).unwrap();
            for name in ["stretch", "min_width", "max_width", "min_height", "max_height"] {
                engine.create_property(nid, name, 0.0.into());
            }
        }
        let ids: Vec<&str> = tree.iter().map(|&(_, id, _)| id).collect();
        let props = [
            "x", "y", "width", "height", "margins", "left_margin", "top_margin", "right_margin", "spacing",
            "anchors", "visible", "z_index", "stretch", "stretch", "min_width", "max_width", "min_height",
            "max_height",
        ];
        let anchor_values = ["", "fill", "center", "right", "bottom__right", "left__right", "top__bottom", "top", "vertical_center", "horizontal_center"];
        engine.layout(WINDOW);
        assert_same_as_full_layout(&mut engine, "start");

        let mut random = Random(seed);
        let mut added = 0;
        for step in 0..300 {
            // Up to three changes, then a layout.
            for _ in 0..=random.below(3) {
                let id = ids[random.below(ids.len())];
                match random.below(12) {
                    10 => {
                        added += 1;
                        let new_id = format!("n{added}");
                        let width = (random.below(30) as f32).into();
                        add_kind(&mut engine, Rectangle, &new_id, id, &[("width", width), ("height", 7.0.into())]);
                    }
                    11 if added > 0 => {
                        let removed = format!("n{}", 1 + random.below(added));
                        if let Some(nid) = engine.get_node_id(&removed) {
                            engine.remove_node(nid);
                        }
                    }
                    _ => {
                        let prop = props[random.below(props.len())];
                        let value: AbstractValue = match prop {
                            "anchors" => anchors(anchor_values[random.below(anchor_values.len())]),
                            "visible" => AbstractValue::Bool(random.below(4) != 0),
                            "z_index" => (random.below(3) as f32).into(),
                            "stretch" => (random.below(3) as f32).into(),
                            _ => (random.below(60) as f32 * 0.7).into(),
                        };
                        engine.set_property_of_node(id, prop, value);
                    }
                }
            }
            engine.layout(WINDOW);
            let step = format!("seed {seed}, step {step}");
            assert!(!engine.layout_pending(), "{step}: settled");
            assert_same_as_full_layout(&mut engine, &step);
        }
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
