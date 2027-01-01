//! Interned property names. Each distinct name is stored once for the whole program, so
//! that a node's property map holds small integer keys instead of one `String` per
//! property (a node has about 30 properties, most of them with the same names).

use std::collections::HashMap;
use std::fmt;
use std::sync::{OnceLock, RwLock};

use crate::PropertyId;

/// An interned property name: cheap to copy, compare and hash.
#[derive(Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PropName(u32);

#[derive(Default)]
struct Interner {
    ids: HashMap<&'static str, PropName, foldhash::fast::RandomState>,
    names: Vec<&'static str>,
}

fn interner() -> &'static RwLock<Interner> {
    static INTERNER: OnceLock<RwLock<Interner>> = OnceLock::new();
    INTERNER.get_or_init(Default::default)
}

impl PropName {
    /// The interned name for `name`, created on first use. The names are never freed:
    /// they are the property names used by the program, a bounded set.
    pub fn intern(name: &str) -> PropName {
        if let Some(id) = Self::lookup(name) {
            return id;
        }
        let mut interner = interner().write().unwrap_or_else(|e| e.into_inner());
        if let Some(&id) = interner.ids.get(name) {
            return id; // interned by another thread in the meantime
        }
        let id = PropName(interner.names.len() as u32);
        let name: &'static str = Box::leak(name.into());
        interner.names.push(name);
        interner.ids.insert(name, id);
        id
    }

    /// The interned name for `name`, or `None` if it was never interned (then no property
    /// has this name).
    pub fn lookup(name: &str) -> Option<PropName> {
        interner().read().unwrap_or_else(|e| e.into_inner()).ids.get(name).copied()
    }

    pub fn as_str(self) -> &'static str {
        interner().read().unwrap_or_else(|e| e.into_inner()).names[self.0 as usize]
    }
}

impl fmt::Debug for PropName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl fmt::Display for PropName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The properties of a node: name → property id. A small vector sorted by name (binary
/// search), much lighter than a `HashMap<String, PropertyId>` for ~30 entries.
#[derive(Default, Clone)]
pub struct PropertyMap {
    entries: Vec<(PropName, PropertyId)>,
}

impl PropertyMap {
    pub fn new() -> Self {
        Self::default()
    }

    fn position(&self, name: PropName) -> Result<usize, usize> {
        self.entries.binary_search_by_key(&name, |&(n, _)| n)
    }

    /// Insert or replace the property called `name`; returns the previous id.
    pub fn insert(&mut self, name: &str, id: PropertyId) -> Option<PropertyId> {
        let name = PropName::intern(name);
        match self.position(name) {
            Ok(i) => Some(std::mem::replace(&mut self.entries[i].1, id)),
            Err(i) => {
                self.entries.insert(i, (name, id));
                None
            }
        }
    }

    pub fn get(&self, name: &str) -> Option<PropertyId> {
        PropName::lookup(name).and_then(|name| self.get_interned(name))
    }

    pub fn get_interned(&self, name: PropName) -> Option<PropertyId> {
        self.position(name).ok().map(|i| self.entries[i].1)
    }

    pub fn contains_key(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    pub fn remove(&mut self, name: &str) -> Option<PropertyId> {
        let name = PropName::lookup(name)?;
        let i = self.position(name).ok()?;
        Some(self.entries.remove(i).1)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// The names of the properties, in no particular order.
    pub fn names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.entries.iter().map(|&(name, _)| name.as_str())
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn values(&self) -> impl Iterator<Item = &PropertyId> {
        self.entries.iter().map(|(_, id)| id)
    }

    pub fn keys(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.entries.iter().map(|(name, _)| name.as_str())
    }

    pub fn iter(&self) -> impl Iterator<Item = (&'static str, PropertyId)> + '_ {
        self.entries.iter().map(|&(name, id)| (name.as_str(), id))
    }
}

impl fmt::Debug for PropertyMap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.entries.iter().map(|(n, id)| (n, id))).finish()
    }
}

macro_rules! known_names {
    ($($name:ident),* $(,)?) => {
        /// The names read by the engine at each frame (layout, drawing, hit-testing),
        /// interned once: reading a property by its interned name skips the name table.
        pub(crate) struct Names {
            $(pub(crate) $name: PropName,)*
        }

        /// See [`Names`].
        pub(crate) fn names() -> &'static Names {
            static NAMES: OnceLock<Names> = OnceLock::new();
            NAMES.get_or_init(|| Names { $($name: PropName::intern(stringify!($name)),)* })
        }
    };
}

known_names!(
    x, y, width, height, anchors, margins, top_margin, bottom_margin, left_margin, right_margin,
    spacing, visible, enabled, clip, radius, z_index, opacity, color, border_width, border_color,
    shadow_blur, shadow_spread, shadow_x, shadow_y, shadow_color,
    gradient_color, gradient_angle, gradient_length,
    inner_shadow_blur, inner_shadow_spread, inner_shadow_x, inner_shadow_y, inner_shadow_color,
    layer, layer_blur, backdrop_blur, layer_shadow_blur, layer_shadow_x, layer_shadow_y, layer_shadow_color, cut,
    stretch, min_width, max_width, min_height, max_height,
    text, font, font_size, bold, italic, line_height, elide, wrap, align, max_lines, truncated,
    letter_spacing, underline, strikeout, rendering, debug, debug_color, source,
    keep_aspect_ratio, computed_x, computed_y, computed_width, computed_height,
    implicit_width, implicit_height, focused, tab_stop, tab_scope, keeps_tab, is_dragging, accepted_buttons, consume_mouse_down,
    consume_mouse_up, consume_mouse_click, consume_mouse_move, consume_mouse_wheel,
    consume_mouse_enter, consume_mouse_leave, points, line_width, fill_color,
    placeholder, placeholder_color, selection_color, multiline, read_only, model_name, scroll_x, scroll_y,
    content_width, content_height, line_count, cursor_line, cursor_col, cursor_pos, selection_anchor,
    has_selection, can_undo, can_redo, follow,
);

#[cfg(test)]
mod tests {
    use super::*;
    use slotmap::SlotMap;

    #[test]
    fn interning() {
        let a = PropName::intern("names_test_width");
        assert_eq!(PropName::intern("names_test_width"), a);
        assert_eq!(PropName::lookup("names_test_width"), Some(a));
        assert_eq!(PropName::lookup("names_test_never_interned"), None);
        assert_eq!(a.as_str(), "names_test_width");
    }

    #[test]
    fn property_map() {
        let mut ids: SlotMap<PropertyId, ()> = SlotMap::with_key();
        let (x, y, z) = (ids.insert(()), ids.insert(()), ids.insert(()));
        let mut map = PropertyMap::new();
        assert_eq!(map.insert("names_test_y", y), None);
        assert_eq!(map.insert("names_test_x", x), None);
        assert_eq!(map.get("names_test_x"), Some(x));
        assert_eq!(map.get("names_test_y"), Some(y));
        assert_eq!(map.get("names_test_unknown"), None);
        assert_eq!(map.insert("names_test_x", z), Some(x));
        assert_eq!(map.get("names_test_x"), Some(z));
        assert_eq!(map.len(), 2);
        assert_eq!(map.remove("names_test_y"), Some(y));
        assert_eq!(map.keys().collect::<Vec<_>>(), vec!["names_test_x"]);
    }

    #[test]
    fn known_names_are_the_interned_names() {
        assert_eq!(names().computed_width, PropName::intern("computed_width"));
        assert_eq!(names().x.as_str(), "x");
    }
}
