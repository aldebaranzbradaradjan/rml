//! What the engine (`rml_core`) and the `rml!` macro (`rml_macros`) share: the built-in node
//! types, their default properties and the parsing of colors. Without dependencies: the
//! macro is compiled while macroquad is, instead of after it.

pub mod color;

/// A built-in node type.
#[derive(PartialEq, Eq, Clone, Copy, Debug, Hash)]
pub enum ItemTypeEnum {
    Node,
    Rectangle,
    Text,
    MouseArea,
    Texture,
    Repeater,
    Column,
    Row,
    TextInput,
    Timer,
    /// Creates its child while `active`, removes it otherwise.
    Loader,
}

impl ItemTypeEnum {
    pub const ALL: [ItemTypeEnum; 11] = [
        ItemTypeEnum::Node,
        ItemTypeEnum::Rectangle,
        ItemTypeEnum::Text,
        ItemTypeEnum::MouseArea,
        ItemTypeEnum::Texture,
        ItemTypeEnum::Repeater,
        ItemTypeEnum::Column,
        ItemTypeEnum::Row,
        ItemTypeEnum::TextInput,
        ItemTypeEnum::Timer,
        ItemTypeEnum::Loader,
    ];

    /// The type's name in RML (`Rectangle`...), which is also the `node_name` property of
    /// its nodes.
    pub fn name(self) -> &'static str {
        match self {
            ItemTypeEnum::Node => "Node",
            ItemTypeEnum::Rectangle => "Rectangle",
            ItemTypeEnum::Text => "Text",
            ItemTypeEnum::MouseArea => "MouseArea",
            ItemTypeEnum::Texture => "Texture",
            ItemTypeEnum::Repeater => "Repeater",
            ItemTypeEnum::Column => "Column",
            ItemTypeEnum::Row => "Row",
            ItemTypeEnum::TextInput => "TextInput",
            ItemTypeEnum::Timer => "Timer",
            ItemTypeEnum::Loader => "Loader",
        }
    }

    /// The built-in type named `name` in RML.
    pub fn from_name(name: &str) -> Option<ItemTypeEnum> {
        Self::ALL.into_iter().find(|t| t.name() == name)
    }

    /// The properties of the nodes of this type, with their default values: created after
    /// [`COMMON_PROPS`].
    pub fn default_props(self) -> &'static [(&'static str, DefaultValue)] {
        use DefaultValue::*;
        match self {
            ItemTypeEnum::Text => &[
                ("text", String("")),
                ("font_size", Number(16.0)),
                ("implicit_width", Number(0.0)),
                ("implicit_height", Number(0.0)),
                ("rendering", String("smooth")),
            ],
            ItemTypeEnum::TextInput => &[
                ("text", String("")),
                ("placeholder", String("")),
                ("focused", Bool(false)),
                ("font_size", Number(16.0)),
                ("cursor_pos", Number(0.0)),
                ("selection_anchor", Number(0.0)),
                ("has_selection", Bool(false)),
            ],
            ItemTypeEnum::Rectangle => &[("border_width", Number(0.0)), ("border_color", Color(WHITE))],
            ItemTypeEnum::Row | ItemTypeEnum::Column => &[("spacing", Number(0.0))],
            ItemTypeEnum::Repeater => &[("item_count", Number(0.0))],
            // Mouse buttons the MouseArea reacts to: `accepted_buttons: left | right` (or `all`).
            ItemTypeEnum::MouseArea => &[("accepted_buttons", String("left"))],
            ItemTypeEnum::Timer => &[
                ("running", Bool(true)),
                ("interval", Number(0.0)),
                ("frame_time", Number(0.0)),
            ],
            // `loaded`: its child exists (written by the Loader).
            ItemTypeEnum::Loader => &[("active", Bool(true)), ("loaded", Bool(false))],
            ItemTypeEnum::Node | ItemTypeEnum::Texture => &[],
        }
    }

    /// The properties the engine reads on the nodes of this type when they are given, with
    /// a default otherwise, besides [`OPTIONAL_PROPS`]: not created on each node.
    pub fn optional_props(self) -> &'static [&'static str] {
        match self {
            ItemTypeEnum::Text => &["font", "elide", "line_height"],
            ItemTypeEnum::Rectangle => {
                &["radius", "shadow_blur", "shadow_spread", "shadow_x", "shadow_y", "shadow_color"]
            }
            ItemTypeEnum::Texture => &["source", "keep_aspect_ratio"],
            // The model a Repeater shows, when not the one named by `model:` (ComboBox).
            ItemTypeEnum::Repeater => &["model_name"],
            ItemTypeEnum::MouseArea => &[
                "consume_mouse_down",
                "consume_mouse_up",
                "consume_mouse_click",
                "consume_mouse_move",
                "consume_mouse_wheel",
                "consume_mouse_enter",
                "consume_mouse_leave",
            ],
            _ => &[],
        }
    }

    /// Whether property `name` of the nodes of this type can be animated: a number or a
    /// color, that the engine doesn't compute.
    pub fn animates(self, name: &str) -> bool {
        let computed = name.starts_with("computed_") || name.starts_with("implicit_");
        let value = COMMON_PROPS.iter().chain(self.default_props()).find(|(n, _)| *n == name).map(|(_, v)| v);
        match value {
            Some(DefaultValue::Number(_) | DefaultValue::Color(_)) => !computed,
            Some(_) => false,
            None => self.knows(name) && (OPTIONAL_NUMBERS.contains(&name) || OPTIONAL_COLORS.contains(&name)),
        }
    }

    /// Whether the nodes of this type have property `name`, or the engine reads it on them
    /// (see [`Self::optional_props`]).
    pub fn knows(self, name: &str) -> bool {
        ["node_name", "node_id"].contains(&name)
            || COMMON_PROPS.iter().chain(self.default_props()).any(|(n, _)| *n == name)
            || OPTIONAL_PROPS.contains(&name)
            || self.optional_props().contains(&name)
    }
}

/// The properties the engine reads on every node when they are given, with a default
/// otherwise (see [`ItemTypeEnum::optional_props`]).
pub const OPTIONAL_PROPS: &[&str] = &[
    "z_index",
    "opacity",
    "clip",
    "debug",
    "debug_color",
    "stretch",
    "min_width",
    "max_width",
    "min_height",
    "max_height",
    "tab_stop",
    "tab_scope",
    "keeps_tab",
];

/// The properties of [`OPTIONAL_PROPS`] and [`ItemTypeEnum::optional_props`] that are numbers.
pub const OPTIONAL_NUMBERS: &[&str] = &[
    "z_index", "opacity", "stretch", "min_width", "max_width", "min_height", "max_height", "radius", "line_height",
    "shadow_blur", "shadow_spread", "shadow_x", "shadow_y",
];

/// Those that are colors.
pub const OPTIONAL_COLORS: &[&str] = &["debug_color", "shadow_color"];

/// The words of `animate width: 200 ease_in`, with the variants of `rml_core::Easing`.
pub const EASINGS: &[(&str, &str)] =
    &[("linear", "Linear"), ("ease_in", "EaseIn"), ("ease_out", "EaseOut"), ("ease_in_out", "EaseInOut")];

/// The words a property that takes words accepts (`anchors: top | left`), when it has a
/// fixed set of them.
pub fn property_words(name: &str) -> Option<&'static [&'static str]> {
    match name {
        "anchors" => Some(&["top", "bottom", "left", "right", "horizontal_center", "vertical_center", "center", "fill"]),
        "elide" => Some(&["none", "left", "middle", "right"]),
        "accepted_buttons" => Some(&["left", "right", "middle", "all", "none"]),
        "rendering" => Some(&["super", "smooth"]),
        _ => None,
    }
}

/// The default value of a property.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DefaultValue {
    Number(f32),
    String(&'static str),
    Bool(bool),
    /// `[r, g, b, a]`, in 0–1.
    Color([f32; 4]),
}

const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

/// The properties of every node, with their default values, in their order of creation.
/// Before them, a node gets `node_name` (its type's [name](ItemTypeEnum::name)) and
/// `node_id` (its id); after them, the properties of its type
/// ([`ItemTypeEnum::default_props`]).
pub const COMMON_PROPS: &[(&str, DefaultValue)] = {
    use DefaultValue::*;
    &[
        ("x", Number(0.0)),
        ("y", Number(0.0)),
        ("width", Number(0.0)),
        ("height", Number(0.0)),
        ("computed_x", Number(0.0)),
        ("computed_y", Number(0.0)),
        ("computed_width", Number(0.0)),
        ("computed_height", Number(0.0)),
        ("color", Color(WHITE)),
        ("anchors", String("")),
        ("margins", Number(0.0)),
        ("top_margin", Number(0.0)),
        ("bottom_margin", Number(0.0)),
        ("left_margin", Number(0.0)),
        ("right_margin", Number(0.0)),
        ("visible", Bool(true)),
        ("enabled", Bool(true)),
    ]
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for t in ItemTypeEnum::ALL {
            assert_eq!(ItemTypeEnum::from_name(t.name()), Some(t));
        }
        assert_eq!(ItemTypeEnum::from_name("Button"), None);
    }

    #[test]
    fn no_property_declared_twice() {
        for t in ItemTypeEnum::ALL {
            let mut names: Vec<&str> = COMMON_PROPS.iter().chain(t.default_props()).map(|(n, _)| *n).collect();
            names.extend(["node_name", "node_id"]);
            let count = names.len();
            names.sort_unstable();
            names.dedup();
            assert_eq!(names.len(), count, "{t:?}");
        }
    }
}
