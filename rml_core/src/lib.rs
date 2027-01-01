mod animation;
pub mod arena;
mod binding;
mod code;
pub mod chart;
pub mod look;
pub mod color;
pub mod draw;
mod edit;
pub mod drive;
pub mod events;
mod focus;
pub mod i18n;
pub mod layout;
pub mod model;
pub mod names;
mod paint_list;
mod polyline;
mod proxy;
pub mod properties;
#[cfg(feature = "system")]
pub mod system;
pub mod text_edit;
pub mod thread;
mod timing;
pub use timing::BindingStats;
pub mod window;

use arena::ArenaNodeId;
pub use animation::Easing;
pub use arena::{ArenaNode, ArenaTree, ItemTypeEnum, NodeId, PropertyName};
pub use binding::BindingId;
use binding::{Bindings, Job};
pub use color::{color_to_hex, parse_color, rgb, rgba, ColorChannel};
pub use events::{EventManager, EventType, SystemEvent};
pub use layout::Geometry;
pub use macroquad::miniquad::KeyMods;
pub use model::{GridColumns, LabelModel, ModelChange, RmlTableModel};

/// Built with the feature `system` (by default): the icons and the fonts of the system.
pub const SYSTEM: bool = cfg!(feature = "system");
use model::{FixedCountModel, ModelView, StoredModel, VirtualView};
use names::names;
pub use names::{PropName, PropertyMap};
pub use properties::{AbstractValue, IntoNumber, IntoText, Property};
pub use proxy::{IntoSortKey, RmlFilterFn, RmlProxy, RmlSortFn, SortKey};
pub use thread::{ModelGuard, SharedGuard, SharedModel, SharedProp, ThreadJob, ThreadResult};

use macroquad::color::Color;
use slotmap::{SecondaryMap, SlotMap};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

pub type CallbackId = usize;

/// Max number of passes of `RmlEngine::run_callbacks` (binding loop guard).
pub const MAX_CALLBACK_PASSES: usize = 100;
slotmap::new_key_type! {
    /// Id of a property. It stays valid until the property is removed and is never reused
    /// afterwards: a stale id resolves to nothing.
    pub struct PropertyId;
}
//pub type Closure = Box<dyn Fn(&mut RmlEngine) + Send + Sync>;
type Callback = code::Code<()>;

#[macro_export]
macro_rules! get_mouse_wheel_delta_x {
    ($engine:expr) => {{
        if let Some(SystemEvent::MouseWheel { delta_x, .. }) = &$engine.current_event {
            *delta_x
        } else {
            0.0
        }
    }};
}

#[macro_export]
macro_rules! get_mouse_wheel_delta_y {
    ($engine:expr) => {{
        if let Some(SystemEvent::MouseWheel { delta_y, .. }) = &$engine.current_event {
            *delta_y
        } else {
            0.0
        }
    }};
}

#[macro_export]
macro_rules! get_mouse_event_pos {
    ($engine:expr) => {{
        match &$engine.current_event {
            Some(SystemEvent::MouseDown { x, y, .. })
            | Some(SystemEvent::MouseUp { x, y, .. })
            | Some(SystemEvent::Click { x, y, .. }) => (*x, *y),
            _ => $engine.get_mouse_position(),
        }
    }};
}

#[macro_export]
macro_rules! get_key_event {
    ($engine:expr) => {{
        match &$engine.current_event {
            Some(SystemEvent::KeyDown { key, .. })
            | Some(SystemEvent::KeyUp { key, .. })
            | Some(SystemEvent::KeyPressed { key, .. }) => Some(*key),
            _ => None,
        }
    }};
}

// #[macro_export]

#[macro_export]
macro_rules! get_value {
    ($engine:expr, $node:ident, $prop:ident) => {{
        // Get the raw AbstractValue - let the context determine how to use it
        if let Some(prop_id) = $engine.get_property_id_of_node(stringify!($node), stringify!($prop))
        {
            if let Some(property) = $engine.get_property(prop_id) {
                property.value.clone()
            } else {
                AbstractValue::Null
            }
        } else {
            AbstractValue::Null
        }
    }};
}

/// The suffix of the items of the Repeaters down to depth `depth` (1: the outermost), from
/// the suffix of an item further in: `item_suffix("0_2_5", 2)` is `"0_2"`. Item keys are
/// numbers, joined by `_`. Used by the generated code of nested Repeaters.
#[doc(hidden)]
pub fn item_suffix(chain: &str, depth: usize) -> &str {
    match chain.match_indices('_').nth(depth.saturating_sub(1)) {
        Some((at, _)) => &chain[..at],
        None => chain,
    }
}

/// The suffix of item `index` of a Repeater whose items are in the item `prefix` of
/// another ("" outside any). Used by the generated code.
#[doc(hidden)]
pub fn item_chain(prefix: &str, index: u32) -> String {
    if prefix.is_empty() {
        index.to_string()
    } else {
        format!("{prefix}_{index}")
    }
}

/// The rows of height `item_height` above `offset`, in a virtual view: none for a height
/// not known yet (0) or a negative offset.
fn rows_before(offset: f32, item_height: f32) -> usize {
    if item_height > 0.0 && offset > 0.0 {
        (offset / item_height) as usize
    } else {
        0
    }
}

pub fn emit(engine: &mut RmlEngine, node: &str, signal: &str) {
    // Emit a signal by setting the signal property to trigger callbacks
    // We use a toggle mechanism to ensure the signal always triggers
    let current_value = engine.get_bool_property_of_node(node, signal, false);
    engine.set_property_of_node(node, signal, AbstractValue::Bool(!current_value));
}

/// The preset of Palette that looks like the desktop: "kde_breeze", "gnome3", "windows10",
/// "macos", or "" (see [`look::preset`]).
pub fn system_preset() -> String {
    look::preset(look::system_look().platform).to_string()
}

/// The local date and time. A test driver gives the date ([`drive::DATE_VAR`]), not the time.
pub fn local_now() -> chrono::NaiveDateTime {
    let now = chrono::Local::now().naive_local();
    let given = std::env::var(drive::DATE_VAR).ok().and_then(|date| date.parse::<chrono::NaiveDate>().ok());
    given.map_or(now, |date| date.and_time(now.time()))
}

/// The local date of the day: (year, month 1 to 12, day 1 to 31), as numbers of RML. A test
/// driver gives its own ([`drive::DATE_VAR`]).
pub fn today() -> (f32, f32, f32) {
    use chrono::Datelike;
    let date = local_now().date();
    (date.year() as f32, date.month() as f32, date.day() as f32)
}

pub fn lighter_color(color: Color, amount: f32) -> Color {
    let mut color = color;
    color.r += amount;
    color.g += amount;
    color.b += amount;
    color
}

pub fn darker_color(color: Color, amount: f32) -> Color {
    let mut color = color;
    color.r -= amount;
    color.g -= amount;
    color.b -= amount;
    color
}

pub fn invert_color(color: Color, amount: f32) -> Color {
    let mut color = color;
    color.r = 1.0 - color.r * amount;
    color.g = 1.0 - color.g * amount;
    color.b = 1.0 - color.b * amount;
    color
}

/// What the bindings that measured a text wait for, as a node id no node has.
const FONTS: &str = "\0fonts";
/// The icons ([`RmlEngine::icon`]) change with the icon theme.
const ICONS: &str = "\0icons";

/// Legacy color string parser, kept for compatibility: accepts the former `Display` format
/// of colors, `rgba(r, g, b, a)` with every component in 0.0–1.0, then any form accepted by
/// [`parse_color`]. Returns transparent black for an invalid string (never panics).
pub fn decompose_color_string(color_string: &str) -> Color {
    let legacy = color_string
        .trim()
        .strip_prefix("rgba(")
        .and_then(|s| s.strip_suffix(')'))
        .and_then(|s| {
            let parts: Vec<f32> = s.split(',').filter_map(|p| p.trim().parse().ok()).collect();
            (parts.len() == 4 && parts.iter().all(|v| (0.0..=1.0).contains(v)))
                .then(|| Color::new(parts[0], parts[1], parts[2], parts[3]))
        });
    legacy
        .or_else(|| parse_color(color_string))
        .unwrap_or(Color::new(0.0, 0.0, 0.0, 0.0))
}

pub struct RmlEngine {
    arena: ArenaTree,
    properties: SlotMap<PropertyId, Property>,

    callbacks: HashMap<CallbackId, Callback>,
    /// Callbacks watching each property (`on_<prop>_changed`, signal handlers).
    watchers: SecondaryMap<PropertyId, Vec<CallbackId>>,
    /// Callbacks attached to each node (handlers, watchers, timer ticks), freed with it.
    node_callbacks: SecondaryMap<NodeId, Vec<CallbackId>>,
    /// Number of nodes each attached callback is attached to.
    callback_attachments: HashMap<CallbackId, u32>,
    /// Property bindings, with what they read.
    binds: Bindings,
    /// The animated properties.
    animations: animation::Animations,
    /// Work queued by changes: watchers to call, bindings to evaluate again.
    jobs: Vec<Job>,
    // Callback ids are never reused (a removed id may still be referenced by a handler).
    next_callback_id: CallbackId,
    /// Report of the first binding loop met.
    binding_loop: Option<String>,

    tick_callbacks: Vec<(NodeId, CallbackId)>,
    timer_last_fired: HashMap<NodeId, f64>,

    // ── Threads (see `thread`) ─────────────────────────────────────────────────
    hub: Arc<thread::Hub>,
    /// The shared values of the `mutex` properties.
    shared: SecondaryMap<PropertyId, thread::SharedProp>,
    /// Writes of the thread of the interface to `mutex` properties a thread held: retried
    /// at each frame, after the writes of the threads.
    pending_shared: Vec<(PropertyId, AbstractValue)>,
    /// `mutex` properties to bring in line with their shared value, held by a thread when
    /// last tried: retried at the next frame.
    retry_sync: Vec<PropertyId>,
    /// Copying a shared value into the engine: the write doesn't go back to it.
    from_shared: bool,
    threads: HashMap<NodeId, thread::ThreadState>,
    /// The shared models, by name (see [`RmlEngine::attach_shared_model`]).
    shared_models: HashMap<String, thread::SharedModel>,
    /// The proxy models, by name (see [`RmlEngine::attach_proxy_model`]).
    proxies: HashMap<String, proxy::Proxy>,

    event_manager: EventManager,
    pub current_event: Option<SystemEvent>,
    pub current_event_consumed: bool,

    fonts: HashMap<String, macroquad::prelude::Font>,
    default_font: Option<String>,
    /// The family of the fonts loaded from the system, by their names: where their bold and
    /// italic faces are looked for.
    font_families: HashMap<String, String>,
    /// The faces looked for and not found ("name:bold"…).
    faces_missing: std::collections::HashSet<String>,
    /// The characters of the fonts read from their bytes, by their names: a character a font
    /// lacks is drawn with a font of last resort.
    #[cfg(feature = "system")]
    font_chars: HashMap<String, std::sync::Arc<system::CharSet>>,
    /// The fonts of last resort given by the application, then the one found on the system
    /// for each character (None: none has it).
    fallback_fonts: Vec<String>,
    fallback_by_char: HashMap<char, Option<String>>,
    textures: HashMap<String, macroquad::prelude::Texture2D>,
    translations: i18n::Translations,

    models: HashMap<String, StoredModel>,
    virtual_views: HashMap<String, VirtualView>,
    /// The nodes inside a Loader, by id, with the Loader's id.
    loader_of: HashMap<&'static str, &'static str>,
    /// The Loaders whose page was used while not loaded, reported once until they load it.
    not_loaded_reported: HashSet<&'static str>,

    clip_render_targets: HashMap<String, (macroquad::prelude::RenderTarget, u32, u32)>,
    /// Scissor rectangles (window pixels) of the clipped ancestors being drawn; the top is
    /// the intersection of all of them.
    clip_stack: Vec<(i32, i32, i32, i32)>,

    pub clipboard: String,
    // key_repeat_state: (first_press_time, last_fire_time)
    key_repeat_state: HashMap<u32, (f64, f64)>,
    // The keys of the events being dispatched (pressed in this frame; down, i.e. held or
    // pressed in this frame), and the time of the frame: the keyboard state the handlers
    // see, also without a window (tests).
    frame_keys_pressed: Vec<macroquad::prelude::KeyCode>,
    frame_keys_down: Vec<macroquad::prelude::KeyCode>,
    now: f64,

    // ── Events ─────────────────────────────────────────────────────────────────
    /// The nodes under the mouse (see `nodes_at`), for the mouse position (bit-cast, for an
    /// exact comparison) and the `changes` they were found at.
    hovered_cache: Vec<NodeId>,
    hovered_cache_key: Option<((u32, u32), u64)>,
    /// The MouseAreas and the TextEdits, in creation order: the click and the focus look at
    /// them without going through the whole tree.
    mouse_areas: Vec<NodeId>,
    text_edits: Vec<NodeId>,
    /// What the engine keeps of each TextEdit (see `edit`), created at its first use.
    edits: HashMap<NodeId, edit::EditState>,
    /// A TextEdit writes its `text`: not a text set by the application.
    writing_edit_text: bool,
    /// Ctrl+Enter submitted a TextEdit of several lines in this frame: the line break that
    /// comes with it is not typed. A Submit sent to its handlers, not typed.
    edit_skip_return: bool,
    edit_submitting: bool,
    /// The wheel scrolled a TextEdit: the nodes under it don't get it.
    edit_wheel_used: bool,
    /// The drawing order, also used to find the nodes under the mouse.
    pub(crate) paint: paint_list::PaintList,

    // ── Layout (see `layout`) ──────────────────────────────────────────────────
    /// Counts what can change the drawing: property values, nodes and properties added or
    /// removed, fonts. (What the layout has to do is in the nodes' `layout_flags`.)
    changes: u64,
    /// A layout pass is running: what it changes (`computed_*`, the root's size...) doesn't
    /// call for another one.
    laying_out: bool,
    /// The current layout pass changed a text or what is drawn: the texts of the overlays
    /// are broken into lines again.
    texts_changed: bool,
    /// The number of nodes placed by the last [`RmlEngine::layout`].
    pub(crate) laid_out: usize,
    /// The window size of the last layout.
    layout_window: Option<(f32, f32)>,
    /// The DPI scale during a layout (read when a text is measured).
    pass_dpi: Option<f32>,
    /// The DPI scale of the drawing, 1 until the first one: the boxes as drawn are on whole
    /// device pixels (see `layout`).
    draw_dpi: f32,
    /// Bumped when the fonts change: the texts are measured again.
    fonts_generation: u32,
    /// The scale of the texts: their `font_size` times it ([`RmlEngine::set_text_scale`]).
    text_scale: f32,
    /// macroquad runs (a window): the texts can be measured. Set by the first
    /// `process_events`; until then (in the tests, while the engine is built) `text_width`
    /// gives 0.
    has_window: bool,
    /// Frames in a row whose layout didn't settle (see `layout::LOOP_FRAMES`).
    unsettled_frames: u32,
    /// What a test driver asked to see of each frame (see [`drive`]).
    drive: Option<Box<drive::DriveState>>,
    /// Report of the first layout loop met.
    layout_loop: Option<String>,

    // ── Time spent per step (μs, reset by take_timing()), measured with the `timing`
    //    feature only: 0 without it ─────────────────────────────────────────────
    pub t_ev_input: u64,     // update_from_macroquad + cache rebuild
    pub t_ev_enter: u64,     // mouse enter/leave loop
    pub t_ev_events: u64,    // event dispatch loop
    pub t_ev_callbacks: u64, // run_callbacks + timers
    pub t_draw_pass1: u64,
    pub t_draw_pass2: u64,
    pub t_layout: u64, // layout, with the bindings it triggers
    /// What the bindings cost (see [`Self::take_binding_stats`]).
    pub(crate) binding_stats: timing::BindingStats,
    #[cfg(feature = "timing")]
    pub(crate) frame_report: Option<Box<timing::FrameReport>>,
}

impl Default for RmlEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl RmlEngine {
    pub fn new() -> Self {
        let drive = drive::DriveState::from_env();
        Self {
            arena: ArenaTree::new(),
            properties: SlotMap::with_key(),
            callbacks: HashMap::new(),
            watchers: SecondaryMap::new(),
            node_callbacks: SecondaryMap::new(),
            callback_attachments: HashMap::new(),
            binds: Bindings::default(),
            // Captures are taken of what is settled.
            animations: animation::Animations::new(drive.is_none()),
            jobs: Vec::new(),
            next_callback_id: 0,
            binding_loop: None,
            tick_callbacks: Vec::new(),
            timer_last_fired: HashMap::new(),
            hub: Arc::new(thread::Hub::default()),
            shared: SecondaryMap::new(),
            pending_shared: Vec::new(),
            retry_sync: Vec::new(),
            from_shared: false,
            threads: HashMap::new(),
            shared_models: HashMap::new(),
            proxies: HashMap::new(),
            event_manager: EventManager::new(),
            current_event: None,
            current_event_consumed: false,
            fonts: HashMap::new(),
            default_font: None,
            font_families: HashMap::new(),
            faces_missing: Default::default(),
            #[cfg(feature = "system")]
            font_chars: HashMap::new(),
            fallback_fonts: Vec::new(),
            fallback_by_char: HashMap::new(),
            textures: HashMap::new(),
            translations: Default::default(),
            models: HashMap::new(),
            virtual_views: HashMap::new(),
            loader_of: HashMap::new(),
            not_loaded_reported: HashSet::new(),
            clip_render_targets: HashMap::new(),
            clip_stack: Vec::new(),
            clipboard: String::new(),
            key_repeat_state: HashMap::new(),
            frame_keys_pressed: Vec::new(),
            frame_keys_down: Vec::new(),
            now: 0.0,
            hovered_cache: Vec::new(),
            hovered_cache_key: None,
            mouse_areas: Vec::new(),
            text_edits: Vec::new(),
            edits: HashMap::new(),
            writing_edit_text: false,
            edit_skip_return: false,
            edit_submitting: false,
            edit_wheel_used: false,
            paint: Default::default(),
            changes: 0,
            laying_out: false,
            texts_changed: false,
            laid_out: 0,
            layout_window: None,
            pass_dpi: None,
            draw_dpi: 1.0,
            fonts_generation: 0,
            text_scale: 1.0,
            has_window: false,
            unsettled_frames: 0,
            drive,
            layout_loop: None,
            t_ev_input: 0,
            t_ev_enter: 0,
            t_ev_events: 0,
            t_ev_callbacks: 0,
            t_draw_pass1: 0,
            t_draw_pass2: 0,
            t_layout: 0,
            binding_stats: Default::default(),
            #[cfg(feature = "timing")]
            frame_report: timing::FrameReport::from_env(),
        }
    }

    /// Take and reset all timing accumulators. Returns (input, enter, events, callbacks, pass1, pass2) in μs;
    /// the layout time (`t_layout`) is reset too. Measured with the `timing` feature only:
    /// all 0 without it.
    /// Take and reset what the bindings cost: evaluations, waves, time (the time with the
    /// `timing` feature only).
    pub fn take_binding_stats(&mut self) -> timing::BindingStats {
        std::mem::take(&mut self.binding_stats)
    }

    /// The report line of the last frames, when `RML_FRAME_STATS` is set (`timing` feature):
    /// called by `draw_root`.
    #[cfg(feature = "timing")]
    pub(crate) fn report_frames(&mut self) {
        let stats = &self.binding_stats;
        let Some(report) = self.frame_report.as_mut() else {
            return;
        };
        let Some(frame_ms) = report.frame(stats) else {
            return;
        };
        let (worst_ns, worst_evaluations) = std::mem::take(&mut report.worst);
        let n = f64::from(timing::FrameReport::FRAMES);
        let (input, enter, events, callbacks, pass1, pass2) = (
            self.t_ev_input, self.t_ev_enter, self.t_ev_events, self.t_ev_callbacks, self.t_draw_pass1, self.t_draw_pass2,
        );
        let layout = self.t_layout;
        self.take_timing();
        let b = self.take_binding_stats();
        let ms = |us: u64| us as f64 / n / 1000.0;
        let ns_ms = |ns: u64| ns as f64 / 1e6;
        eprintln!(
            "rml frame stats: frame {frame_ms:.2}ms | events {:.3} callbacks {:.3} layout {:.3} paint {:.3} (ms/frame) | \
             bindings {} in {:.3}ms ({} created in {:.3}ms), worst frame {} in {:.3}ms | \
             waves {} largest {} sizes 1:{} 2-15:{} 16-127:{} 128-1023:{} 1024+:{} | slowest {}",
            ms(input + enter + events),
            ms(callbacks),
            ms(layout),
            ms(pass1 + pass2),
            b.evaluations,
            ns_ms(b.time_ns),
            b.created,
            ns_ms(b.created_ns),
            worst_evaluations,
            ns_ms(worst_ns),
            b.waves,
            b.largest_wave,
            b.wave_sizes[0], b.wave_sizes[1], b.wave_sizes[2], b.wave_sizes[3], b.wave_sizes[4],
            b.slowest.as_ref().map_or("-".to_string(), |(what, ns)| format!("{what} {:.3}ms", ns_ms(*ns))),
        );
    }

    pub fn take_timing(&mut self) -> (u64, u64, u64, u64, u64, u64) {
        let r = (
            self.t_ev_input,
            self.t_ev_enter,
            self.t_ev_events,
            self.t_ev_callbacks,
            self.t_draw_pass1,
            self.t_draw_pass2,
        );
        self.t_ev_input = 0;
        self.t_ev_enter = 0;
        self.t_ev_events = 0;
        self.t_ev_callbacks = 0;
        self.t_draw_pass1 = 0;
        self.t_draw_pass2 = 0;
        self.t_layout = 0;
        r
    }

    /// The modifiers (shift, ctrl, alt, logo) of the key event being handled: those held
    /// when its key went down, even when released within the same frame (a quick Ctrl+A).
    /// None outside a key handler.
    pub fn key_modifiers(&self) -> KeyMods {
        match &self.current_event {
            Some(SystemEvent::KeyDown { mods, .. })
            | Some(SystemEvent::KeyUp { mods, .. })
            | Some(SystemEvent::KeyPressed { mods, .. }) => *mods,
            _ => KeyMods::default(),
        }
    }

    /// The time (s) of the current frame, read from macroquad by `process_events` (0 when
    /// the events are dispatched without a window).
    pub fn now(&self) -> f64 {
        self.now
    }

    /// Whether `key` was pressed in this frame (its KeyPressed event is being dispatched).
    pub fn is_key_pressed(&self, key: macroquad::prelude::KeyCode) -> bool {
        self.frame_keys_pressed.contains(&key)
    }

    /// Returns true on first press and then repeatedly after repeat_delay, every
    /// repeat_rate seconds. The state of the key is the one of the events dispatched in this
    /// frame (see [`Self::is_key_pressed`]); `now` is the time, e.g. [`Self::now`]. No repeat
    /// in an app driven by a test (see [`drive`]).
    pub fn is_key_active(&mut self, key: macroquad::prelude::KeyCode, now: f64) -> bool {
        const REPEAT_DELAY: f64 = 0.4;
        const REPEAT_RATE: f64 = 0.04;
        let key_id = key as u32;
        if self.is_key_pressed(key) {
            self.key_repeat_state.insert(key_id, (now, now));
            return true;
        }
        // Not for a test driver: how long it holds a key depends on the load of the machine.
        if self.drive.is_some() {
            return false;
        }
        if self.frame_keys_down.contains(&key) {
            if let Some((first, last)) = self.key_repeat_state.get_mut(&key_id) {
                if now - *first >= REPEAT_DELAY && now - *last >= REPEAT_RATE {
                    *last = now;
                    return true;
                }
            }
        } else {
            self.key_repeat_state.remove(&key_id);
        }
        false
    }

    pub fn get_or_create_clip_render_target(
        &mut self,
        node_id: &str,
        w: u32,
        h: u32,
    ) -> macroquad::prelude::RenderTarget {
        let entry = self
            .clip_render_targets
            .entry(node_id.to_string())
            .or_insert_with(|| (macroquad::prelude::render_target(w, h), w, h));
        if entry.1 != w || entry.2 != h {
            *entry = (macroquad::prelude::render_target(w, h), w, h);
        }
        entry.0.clone()
    }

    pub fn register_tick_callback(&mut self, node_id: NodeId, callback_id: CallbackId) {
        self.tick_callbacks.push((node_id, callback_id));
        self.attach_callback(node_id, callback_id);
    }

    /// Whether the node and all its ancestors are enabled.
    pub fn is_node_enabled(&self, node_id: NodeId) -> bool {
        let enabled = names().enabled;
        let mut current = node_id;
        loop {
            if !self.bool_of(current, enabled, true) {
                return false;
            }
            match self.get_node(current).and_then(|n| n.parent) {
                Some(parent) => current = parent,
                None => return true,
            }
        }
    }

    pub fn get_arena(&self) -> &ArenaTree {
        &self.arena
    }

    pub fn get_arena_mut(&mut self) -> &mut ArenaTree {
        &mut self.arena
    }

    // arena tree methods
    pub fn add_node(
        &mut self,
        id: String,
        node_type: ItemTypeEnum,
        properties: PropertyMap,
    ) -> Option<NodeId> {
        // Bindings may be waiting for a node with this id.
        let name = self.binds.waits_for_names().then(|| id.clone());
        let result = self.arena.add_node(node_type, id, properties);
        if let Some(node) = result {
            self.changes += 1;
            match node_type {
                ItemTypeEnum::MouseArea => self.mouse_areas.push(node),
                ItemTypeEnum::TextEdit => self.text_edits.push(node),
                _ => {}
            }
            if let Some(name) = name {
                self.binds.notify_name(&name, &mut self.jobs);
            }
        }
        result
    }

    /// Add a node of a built-in type with its properties, at their default values:
    /// `node_name` (the type's name), `node_id` (`id`), then those of every node
    /// ([`rml_types::COMMON_PROPS`]) and those of its type
    /// ([`ItemTypeEnum::default_props`]). The `rml!` macro creates its nodes this way.
    pub fn create_node(&mut self, id: impl AsRef<str>, node_type: ItemTypeEnum) -> Option<NodeId> {
        self.create_node_str(id.as_ref(), node_type)
    }

    fn create_node_str(&mut self, id: &str, node_type: ItemTypeEnum) -> Option<NodeId> {
        let id = id.to_string();
        let node = self.add_node(id.clone(), node_type, PropertyMap::default())?;
        self.create_property(
            node,
            "node_name",
            AbstractValue::String(node_type.name().to_string()),
        );
        self.create_property(node, "node_id", AbstractValue::String(id));
        for &(name, value) in rml_types::COMMON_PROPS
            .iter()
            .chain(node_type.default_props())
        {
            self.create_property(node, name, value.into());
        }
        Some(node)
    }

    pub fn add_child(&mut self, parent_id: NodeId, child_id: NodeId) {
        self.arena.add_child(parent_id, child_id);
        self.changes += 1;
        self.mark_layout(child_id, layout::NEEDS_SUBTREE);
        self.mark_container(parent_id);
        self.binds.notify_node(parent_id, &mut self.jobs);
    }

    pub fn get_root_node_id(&self) -> Option<NodeId> {
        self.arena.get_root_node_id()
    }
    pub fn get_root_node(&self) -> Option<&ArenaNode> {
        match self.arena.get_root_node_id() {
            Some(node_id) => self.arena.get_node(node_id),
            None => None,
        }
    }

    pub fn get_root_node_str_id(&self) -> Option<String> {
        self.get_root_node().map(|node| node.id.clone())
    }

    pub fn get_node_by_id(&self, id: &str) -> Option<&ArenaNode> {
        let node_id = self.lookup(id)?;
        self.binds.track_node(node_id);
        self.arena.get_node(node_id)
    }

    pub fn get_node_mut_by_id(&mut self, id: &str) -> Option<&mut ArenaNode> {
        self.arena.get_node_mut_by_id(id)
    }

    pub fn get_node(&self, node_id: NodeId) -> Option<&ArenaNode> {
        self.arena.get_node(node_id)
    }

    pub fn get_node_mut(&mut self, node_id: NodeId) -> Option<&mut ArenaNode> {
        self.arena.get_node_mut(node_id)
    }

    // Reading the children of a node inside a binding makes them a dependency.

    pub fn get_children_count_by_id(&self, node_id_str: &str) -> usize {
        match self.lookup(node_id_str) {
            Some(node_id) => {
                self.binds.track_node(node_id);
                self.arena
                    .get_node(node_id)
                    .map_or(0, |node| node.children.len())
            }
            None => 0,
        }
    }

    pub fn get_children(&self, node_id: NodeId) -> Vec<&ArenaNode> {
        self.binds.track_node(node_id);
        self.arena.get_children(node_id)
    }

    pub fn get_children_by_id(&self, node_id_str: &str) -> Option<Vec<&ArenaNode>> {
        let node_id = self.lookup(node_id_str)?;
        Some(self.get_children(node_id))
    }

    pub fn get_childrens_ids(&self, node_id_str: &str) -> Vec<NodeId> {
        self.get_childrens_id(node_id_str).unwrap_or_default()
    }

    pub fn get_children_str_ids(&self, node_id: NodeId) -> Vec<ArenaNodeId> {
        self.binds.track_node(node_id);
        self.arena.get_childrens_ids_str(node_id)
    }

    pub fn get_children_str_ids_by_id(&self, node_id_str: &str) -> Option<Vec<ArenaNodeId>> {
        self.lookup(node_id_str)
            .map(|node_id| self.get_children_str_ids(node_id))
    }

    pub fn get_nth_child_str_id(&self, node_id_str: &str, n: usize) -> String {
        if let Some(ids) = self.get_children_str_ids_by_id(node_id_str) {
            ids.into_iter().nth(n).unwrap_or_default()
        } else {
            String::new()
        }
    }

    /// Returns children, expanding Repeater children in-place.
    /// A Repeater node is replaced by its own children in the returned list.
    pub fn get_flat_children_str_ids_by_id(&self, node_id_str: &str) -> Vec<ArenaNodeId> {
        let Some(children) = self.get_children_str_ids_by_id(node_id_str) else {
            return Vec::new();
        };
        let mut result = Vec::new();
        for child_id in children {
            if self.get_node_type(&child_id) == Some(ItemTypeEnum::Repeater) {
                if let Some(repeater_children) = self.get_children_str_ids_by_id(&child_id) {
                    result.extend(repeater_children);
                }
            } else {
                result.push(child_id);
            }
        }
        result
    }

    pub fn get_flat_children_count_by_id(&self, node_id_str: &str) -> usize {
        self.get_flat_children_str_ids_by_id(node_id_str).len()
    }

    pub fn get_nth_flat_child_str_id(&self, node_id_str: &str, n: usize) -> String {
        self.get_flat_children_str_ids_by_id(node_id_str)
            .into_iter()
            .nth(n)
            .unwrap_or_default()
    }

    pub fn get_childrens_id(&self, node_id_str: &str) -> Option<Vec<NodeId>> {
        let node_id = self.lookup(node_id_str)?;
        self.binds.track_node(node_id);
        Some(self.arena.get_childrens_ids(node_id))
    }

    pub fn get_parent_by_id(&self, node_id_str: &str) -> Option<&ArenaNode> {
        if let Some(parent_id) = self.get_parent_id(node_id_str) {
            self.arena.get_node(parent_id)
        } else {
            None
        }
    }

    pub fn get_parent_id(&self, node_id_str: &str) -> Option<NodeId> {
        let node_id = self.lookup(node_id_str)?;
        self.arena.get_node(node_id).and_then(|node| node.parent)
    }

    /// Remove a node and its subtree, with everything they own. Node ids are stable (the
    /// other nodes keep theirs) and never reused, so the references to the removed nodes are
    /// simply dropped: a stale id held elsewhere resolves to nothing.
    pub fn remove_node(&mut self, node_id: NodeId) {
        let mut removed = Vec::new();
        self.collect_subtree_node_ids(node_id, &mut removed);

        // What the removed nodes own, collected before the arena forgets them.
        let mut owned_props: Vec<PropertyId> = Vec::new();
        let mut owned_str_ids: Vec<String> = Vec::new();
        for &nid in &removed {
            if let Some(node) = self.arena.get_node(nid) {
                owned_props.extend(node.properties.values().copied());
                owned_str_ids.push(node.id.clone());
            }
        }

        // Bindings that read the parent's children, a removed node or one of its properties
        // are evaluated again.
        if let Some(parent) = self.arena.get_node(node_id).and_then(|node| node.parent) {
            self.binds.notify_node(parent, &mut self.jobs);
        }
        for &nid in &removed {
            self.binds.notify_node(nid, &mut self.jobs);
        }
        for &pid in &owned_props {
            self.binds.notify_prop(pid, &mut self.jobs);
        }

        let parent = self.arena.get_node(node_id).and_then(|node| node.parent);
        self.arena.remove_node(node_id);
        self.changes += 1;
        if let Some(parent) = parent {
            self.mark_container(parent);
        }

        // Free their properties with their bindings and watchers, their callbacks and their
        // render targets.
        for &nid in &removed {
            if let Some(state) = self.threads.remove(&nid) {
                state.cancel(&self.hub);
            }
        }
        for pid in owned_props {
            self.shared.remove(pid);
            self.properties.remove(pid);
            self.watchers.remove(pid);
            self.binds.forget_prop(pid);
            self.animations.forget_prop(pid);
        }
        for &nid in &removed {
            self.binds.forget_node(nid);
            self.detach_callbacks(nid);
        }
        for sid in &owned_str_ids {
            if let Some(view) = self.virtual_views.remove(sid) {
                self.models.remove(&view.pool_model);
            }
        }
        // The textures of a node: its id, or its id, a null character and what it is for.
        if !self.clip_render_targets.is_empty() {
            let gone: std::collections::HashSet<&str> = owned_str_ids.iter().map(String::as_str).collect();
            self.clip_render_targets.retain(|key, _| !gone.contains(key.split('\0').next().unwrap_or(key)));
        }
        // The models keep their rows, not the views of the removed Repeaters.
        let arena = &self.arena;
        self.models.retain(|_, model| {
            let views = model.views.len();
            model.views.retain(|view| view.repeater.is_none_or(|r| arena.contains(r)));
            model.views.len() == views || !model.views.is_empty() || model.kind.is_some()
        });

        // Drop the references to the removed nodes.
        let arena = &self.arena;
        let events = &mut self.event_manager;
        for &nid in &removed {
            events.remove_handlers(nid);
        }
        if events
            .get_focused_node()
            .is_some_and(|f| !arena.contains(f))
        {
            events.set_focused_node(None);
        }
        events.hovered_nodes.retain(|&n| arena.contains(n));
        events.pressed_nodes.retain(|&(_, n)| arena.contains(n));
        self.tick_callbacks.retain(|&(n, _)| arena.contains(n));
        self.timer_last_fired.retain(|&n, _| arena.contains(n));
        self.mouse_areas.retain(|&n| arena.contains(n));
        self.text_edits.retain(|&n| arena.contains(n));
        let gone: Vec<NodeId> = self.edits.keys().copied().filter(|&n| !self.arena.contains(n)).collect();
        for nid in gone {
            if let Some(st) = self.edits.remove(&nid) {
                st.forget_model(&mut self.models);
            }
        }
    }

    fn collect_subtree_node_ids(&self, node_id: NodeId, ids: &mut Vec<NodeId>) {
        ids.push(node_id);
        if let Some(node) = self.arena.get_node(node_id) {
            let children: Vec<NodeId> = node.children.iter().copied().collect();
            for child_id in children {
                self.collect_subtree_node_ids(child_id, ids);
            }
        }
    }
    pub fn get_node_id(&self, id: &str) -> Option<NodeId> {
        self.lookup(id)
    }

    // ── Threads: `mutex` properties and ThreadRunners (see `thread`) ────────────

    /// Make property `prop` of `nid` a `mutex` property: threads can read and write it.
    pub fn make_shared(&mut self, nid: NodeId, prop: &str) {
        let Some(pid) = self.property_id(nid, prop) else { return };
        let value = self.properties.get(pid).map(|p| p.value.clone()).unwrap_or(AbstractValue::Null);
        let shared = thread::SharedProp::new(nid, pid, prop, value, self.hub.clone());
        self.shared.insert(pid, shared);
    }

    /// The shared value of the `mutex` property `prop` of node `node`, for a thread. A
    /// missing one (node not created) gives a value of its own, that nothing reads.
    pub fn shared_prop(&self, node: &str, prop: &str) -> thread::SharedProp {
        let found = self
            .lookup(node)
            .and_then(|nid| self.property_id(nid, prop))
            .and_then(|pid| self.shared.get(pid))
            .cloned();
        found.unwrap_or_else(|| {
            thread::SharedProp::new(NodeId::default(), PropertyId::default(), prop, AbstractValue::Null, self.hub.clone())
        })
    }

    /// Register the handlers of ThreadRunner `node`: run when its `run` ends, on success or
    /// failure (its `error` property then says why).
    pub fn thread_handlers(&mut self, node: &str, on_done: Option<CallbackId>, on_error: Option<CallbackId>) {
        let Some(nid) = self.lookup(node) else { return };
        for cb in on_done.iter().chain(on_error.iter()) {
            self.attach_callback(nid, *cb);
        }
        let state = self.threads.entry(nid).or_insert_with(|| thread::ThreadState {
            generation: 0,
            cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            on_done: None,
            on_error: None,
        });
        state.on_done = on_done;
        state.on_error = on_error;
    }

    /// `start()` of ThreadRunner `node`: the run before, if any, is cancelled (its end will
    /// be ignored); `running` becomes `true`. Returns the job of the new run, to give to
    /// [`Self::thread_spawn`].
    pub fn thread_start(&mut self, node: &str) -> Option<(NodeId, u64, thread::ThreadJob)> {
        let nid = self.lookup(node)?;
        let state = self.threads.entry(nid).or_insert_with(|| thread::ThreadState {
            generation: 0,
            cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            on_done: None,
            on_error: None,
        });
        state.cancel(&self.hub);
        state.generation += 1;
        state.cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (generation, cancel) = (state.generation, state.cancel.clone());
        self.set_prop_nid(nid, "error", AbstractValue::String(String::new()));
        self.set_prop_nid(nid, "running", AbstractValue::Bool(true));
        Some((nid, generation, thread::ThreadJob::new(self.hub.clone(), cancel)))
    }

    /// Run `work` in a thread of its own, for the run [`Self::thread_start`] began. Its end
    /// is posted: `running` goes back to `false` at the next frame, then `on_done` or
    /// `on_error` runs (also after a panic).
    pub fn thread_spawn<F>(&mut self, started: (NodeId, u64, thread::ThreadJob), work: F)
    where
        F: FnOnce(&thread::ThreadJob) -> thread::ThreadResult + Send + 'static,
    {
        let (node, generation, job) = started;
        let hub = self.hub.clone();
        let name = self.arena.get_node(node).map(|n| format!("rml:{}", n.id)).unwrap_or_default();
        let spawned = std::thread::Builder::new().name(name).spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&job)));
            let error = match result {
                Ok(Ok(())) => None,
                Ok(Err(e)) => Some(e.to_string()),
                Err(payload) => Some(thread::panic_message(payload.as_ref())),
            };
            hub.post(thread::Post::Done { node, generation, error });
        });
        if let Err(e) = spawned {
            self.hub.post(thread::Post::Done { node, generation, error: Some(format!("thread not started: {e}")) });
        }
    }

    /// `cancel()` of ThreadRunner `node`: its `run` sees `cancelled()` (and `wait()` returns
    /// `false`). `running` stays `true` until `run` returns.
    pub fn thread_cancel(&mut self, node: &str) {
        if let Some(state) = self.lookup(node).and_then(|nid| self.threads.get(&nid)) {
            state.cancel(&self.hub);
        }
    }

    /// Handle what the threads posted, in order: copy each value they wrote to `mutex`
    /// properties into the engine, emit their signals, end their runs; then retry the writes
    /// of the interface to `mutex` properties a thread held, and bring the properties written
    /// in line with their shared value. Called by `process_events`.
    pub fn poll_threads(&mut self) {
        // The properties written, to bring in line with their shared value at the end.
        let mut touched = std::mem::take(&mut self.retry_sync);
        let mut posts = self.hub.take_posts().into_iter().peekable();
        while let Some(post) = posts.next() {
            match post {
                thread::Post::ModelChanged(name) => self.model_posted(&name, ModelChange::Reset, posts.peek()),
                thread::Post::ModelRows(name, change) => self.model_posted(&name, change, posts.peek()),
                thread::Post::Changed(pid, value) => {
                    let Some(shared) = self.shared.get(pid).cloned() else { continue };
                    // Every value written, in order: the watchers and the bindings see each
                    // one, before the next post.
                    self.write_from_shared(&shared, value);
                    if !touched.contains(&pid) {
                        touched.push(pid);
                    }
                    self.run_callbacks();
                }
                thread::Post::Signal(node, signal) => {
                    // Its handlers see the properties as the thread left them when it emitted it.
                    if self.lookup(&node).is_some() {
                        emit(self, &node, &signal);
                        self.run_callbacks();
                    }
                }
                thread::Post::Done { node, generation, error } => {
                    let Some(state) = self.threads.get(&node) else { continue };
                    if state.generation != generation {
                        continue;
                    }
                    let callback = if error.is_some() { state.on_error } else { state.on_done };
                    if let Some(error) = &error {
                        self.set_prop_nid(node, "error", AbstractValue::String(error.clone()));
                    }
                    self.set_prop_nid(node, "running", AbstractValue::Bool(false));
                    if let Some(cb) = callback {
                        self.jobs.push(Job::Callback(cb));
                    } else if let Some(error) = error {
                        let id = self.arena.get_node(node).map(|n| n.id.clone()).unwrap_or_default();
                        eprintln!("rml: the run of ThreadRunner `{id}` failed: {error}");
                    }
                }
            }
        }
        let pending = std::mem::take(&mut self.pending_shared);
        for (pid, value) in pending {
            let Some(shared) = self.shared.get(pid).cloned() else { continue };
            if shared.try_set_from_ui(value.clone()) {
                // A write of a thread copied above may have hidden it.
                self.write_from_shared(&shared, value);
            } else {
                self.pending_shared.push((pid, value));
            }
        }
        // A write of the interface between two writes of a thread made the shared value
        // newer than the last one replayed: the engine ends with the shared value.
        for pid in touched {
            if self.pending_shared.iter().any(|(p, _)| *p == pid) {
                continue;
            }
            let Some(shared) = self.shared.get(pid).cloned() else { continue };
            match shared.try_get() {
                Some(value) => self.write_from_shared(&shared, value),
                None => self.retry_sync.push(pid),
            }
        }
    }

    /// The shared model `name`, for a thread or the interface: created empty if it isn't
    /// attached yet (attached later, it gets the data).
    pub fn shared_model(&mut self, name: &str) -> thread::SharedModel {
        let attached = matches!(self.models.get(name), Some(StoredModel { kind: Some(_), .. }));
        if attached && !self.shared_models.contains_key(name) {
            eprintln!(
                "rml: model `{name}` is used as a shared model, but it was attached with `attach_table_model`: \
                 attach it with `attach_shared_model` to share it with threads"
            );
        }
        let hub = self.hub.clone();
        self.shared_models.entry(name.to_string()).or_insert_with(|| thread::SharedModel::new(name, hub)).clone()
    }

    /// Attach `model` as model `name`, shared: threads read and write it too (`$.name.add(…)`
    /// in a `run`), with one copy of the data behind a lock. The interface takes the lock for
    /// each read and write, and waits for it while a thread holds it.
    pub fn attach_shared_model<M: RmlTableModel + Send>(&mut self, name: &str, model: M) {
        let shared = self.shared_model(name);
        shared.put(Box::new(model));
        self.attach_table_model(name, Box::new(thread::SharedModelAdapter(shared)));
    }

    /// Make the views of model `name` show its data again, without moving them: as many
    /// items as rows (added or removed at the end), every item notified. After a change of a
    /// shared model by a thread.
    /// A thread changed shared model `name` (`change`): noted; its views follow, once for
    /// several changes in a row (`next`, the post after it).
    fn model_posted(&mut self, name: &str, change: ModelChange, next: Option<&thread::Post>) {
        if let Some(entry) = self.models.get_mut(name) {
            entry.record(change);
        }
        let same = matches!(next, Some(thread::Post::ModelChanged(n) | thread::Post::ModelRows(n, _)) if n == name);
        if !same {
            self.model_resync(name);
            self.proxies_follow(name);
            self.run_callbacks();
        }
    }

    fn model_resync(&mut self, name: &str) {
        let Some(entry) = self.models.get(name) else { return };
        if entry.kind.is_none() {
            return;
        }
        self.model_views_follow(name);
    }

    /// Bring the Repeaters of model `name` in line with its rows (as many nodes as items,
    /// their data pushed again) and its virtual views, where they are.
    fn model_views_follow(&mut self, name: &str) {
        let rows = self.model_item_count(name);
        let views = self.models[name].views.clone();
        while self.models[name].keys.len() > rows {
            let key = self.models.get_mut(name).unwrap().keys.pop().unwrap_or_default();
            for view in &views {
                (view.delete_fn)(self, &view.prefix, key);
            }
        }
        while self.models[name].keys.len() < rows {
            let entry = self.models.get_mut(name).unwrap();
            let key = entry.next_key;
            entry.next_key += 1;
            entry.keys.push(key);
            for view in &views {
                (view.create_fn)(self, &view.prefix, key);
            }
        }
        // No view of its own (a TextEdit's, a ListView's): nothing to push to each row.
        if !views.is_empty() {
            self.model_reset(name);
        }
        self.refresh_views_of(name, false);
    }

    /// Copy the value of a `mutex` property into the engine, without writing it back.
    fn write_from_shared(&mut self, shared: &thread::SharedProp, value: AbstractValue) {
        self.from_shared = true;
        self.set_prop_nid(shared.node(), shared.name(), value);
        self.from_shared = false;
    }

    /// The node with string id `name`. Inside a binding, a miss is recorded: the binding is
    /// evaluated again when a node with this id is created.
    fn lookup(&self, name: &str) -> Option<NodeId> {
        let found = self.arena.id_to_node_id.get(name).copied();
        if found.is_none() {
            self.binds.track_name(name);
        }
        found
    }

    /// Id of property `name` of `node`. Inside a binding, a missing property is recorded:
    /// the binding is evaluated again when the node's properties change.
    fn property_id(&self, node: NodeId, name: &str) -> Option<PropertyId> {
        let found = self.arena.get_node(node)?.get_property(name);
        if found.is_none() {
            self.binds.track_node(node);
        }
        found
    }

    /// Attach a callback to a node: it is freed when the node (and every other node it is
    /// attached to) is removed.
    fn attach_callback(&mut self, node: NodeId, callback_id: CallbackId) {
        if let Some(entry) = self.node_callbacks.entry(node) {
            entry.or_default().push(callback_id);
            *self.callback_attachments.entry(callback_id).or_default() += 1;
        }
    }

    fn detach_callbacks(&mut self, node: NodeId) {
        for callback_id in self.node_callbacks.remove(node).unwrap_or_default() {
            if let Some(count) = self.callback_attachments.get_mut(&callback_id) {
                *count -= 1;
                if *count == 0 {
                    self.callback_attachments.remove(&callback_id);
                    self.callbacks.remove(&callback_id);
                }
            }
        }
    }

    /// Number of registered callbacks.
    pub fn callback_count(&self) -> usize {
        self.callbacks.len()
    }

    // ── Model wiring (called by macro-generated code) ─────────────────────────

    /// Wire a Repeater view to a named model. `roles` are the `model.X` fields
    /// declared in the Repeater; they are used by `model_notify_*` to push data.
    /// Register a Repeater view for a model (called by the macro). A model attached before
    /// (the Repeater is in a Loader) is shown at once. `prefix`: the suffix of the items
    /// around the Repeater, "" outside any (see [`model::ModelView`]).
    #[allow(clippy::too_many_arguments)]
    pub fn model_attach(
        &mut self,
        model_name: &str,
        repeater: &str,
        template_id: &str,
        prefix: &str,
        create_fn: model::RepeaterItemFn,
        delete_fn: fn(&mut RmlEngine, &str, u32),
        roles: &[&str],
    ) {
        let repeater = self.arena.id_to_node_id.get(repeater).copied();
        let m = self
            .models
            .entry(model_name.to_string())
            .or_insert_with(StoredModel::new_pending);
        m.views.push(ModelView {
            repeater,
            template_id: template_id.to_string(),
            prefix: prefix.to_string(),
            create_fn,
            delete_fn,
            roles: roles.iter().map(|s| s.to_string()).collect(),
        });
        if m.kind.is_some() {
            for key in m.keys.clone() {
                create_fn(self, prefix, key);
                self.model_notify(model_name, key);
            }
        }
    }

    // ── Loader (called by macro-generated code) ───────────────────────────────

    /// The nodes inside Loader `loader`: using them while it isn't loaded is reported.
    pub fn register_loader(&mut self, loader: &'static str, nodes: &[&'static str]) {
        self.loader_of.extend(nodes.iter().map(|&node| (node, loader)));
    }

    /// The page of `loader` was just created (`loaded`), or removed.
    pub fn set_loaded(&mut self, loader: &str, loaded: bool) {
        self.not_loaded_reported.remove(loader);
        self.set_property_of_node(loader, "loaded", AbstractValue::Bool(loaded));
    }

    /// In debug, report that `$.{node}.{member}` was written or called (by a handler or a
    /// function: a binding may well read a page before it is loaded) while the Loader around
    /// `node` isn't loaded: nothing else would show that it did nothing.
    pub fn warn_not_loaded(&mut self, node: &str, member: &str) {
        if !cfg!(debug_assertions) || self.binds.evaluating() {
            return;
        }
        let Some(&loader) = self.loader_of.get(node) else {
            return;
        };
        if !self.arena.id_to_node_id.contains_key(node) && self.not_loaded_reported.insert(loader) {
            eprintln!("rml: `$.{node}.{member}` used while the Loader `{loader}` is not loaded (test `$.{loader}.loaded`, or use `on_loaded`)");
        }
    }

    /// Whether [`Self::warn_not_loaded`] reported `loader` since it was last loaded.
    pub fn not_loaded_reported(&self, loader: &str) -> bool {
        self.not_loaded_reported.contains(loader)
    }

    // ── RmlTableModel ─────────────────────────────────────────────────────────

    /// Attach a table (or list) model. Creates all UI nodes immediately.
    /// If a model was already attached under this name, its nodes are deleted first.
    /// Call after `rml!` so the Repeater view is wired.
    pub fn attach_table_model(&mut self, name: &str, model: Box<dyn RmlTableModel>) {
        // A proxy replaced by a model of its own.
        self.proxies.remove(name);
        self.attach_model(name, model);
    }

    /// [`Self::attach_table_model`], a proxy kept: the model in the cell its proxies read.
    pub(crate) fn attach_model(&mut self, name: &str, model: Box<dyn RmlTableModel>) {
        let model = self.source_model(name, model);
        // Delete any existing nodes from a prior attach.
        let old_keys: Vec<u32> = self
            .models
            .get(name)
            .map(|e| e.keys.clone())
            .unwrap_or_default();
        if !old_keys.is_empty() {
            let views = self.models[name].views.clone();
            // Last row first: removing a node shifts the siblings that follow it.
            for key in old_keys.iter().rev() {
                for view in &views {
                    (view.delete_fn)(self, &view.prefix, *key);
                }
            }
        }
        let entry = self
            .models
            .entry(name.to_string())
            .or_insert_with(StoredModel::new_pending);
        entry.kind = Some(model);
        entry.keys.clear();
        entry.next_key = 0;
        entry.record(ModelChange::Reset);

        let total = match &self.models[name].kind {
            Some(m) => m.row_count() * m.col_count(),
            None => 0,
        };
        // Fast path: no views means no UI nodes to create and model_notify is a no-op.
        // Bulk-populate keys in one shot instead of looping with per-key HashMap lookups.
        if self.models[name].views.is_empty() {
            let entry = self.models.get_mut(name).unwrap();
            entry.keys.reserve(total);
            entry.keys.extend(0..total as u32);
            entry.next_key = total as u32;
        } else {
            for key in 0..total as u32 {
                let views = self.models[name].views.clone();
                self.models.get_mut(name).unwrap().keys.push(key);
                self.models.get_mut(name).unwrap().next_key = key + 1;
                for view in &views {
                    (view.create_fn)(self, &view.prefix, key);
                }
                self.model_notify(name, key);
            }
        }

        // The views whose actual model was just (re)attached show it from its start.
        self.refresh_views_of(name, true);
        self.proxies_follow(name);
    }

    /// Wake the bindings that measured model `name` (see [`Self::model_text_width`]).
    fn model_changed(&mut self, name: &str) {
        self.binds.notify_name(name, &mut self.jobs);
    }

    /// Show again the virtual views (ListView, TableView) of model `name`: from its start if
    /// `to_start`, where they are otherwise.
    fn refresh_views_of(&mut self, name: &str, to_start: bool) {
        self.model_changed(name);
        let views: Vec<(String, bool)> = (self.virtual_views.iter())
            .filter(|(_, vv)| vv.actual_model == name)
            .map(|(view, vv)| (view.clone(), vv.pool_cols > 0))
            .collect();
        for (view, grid) in views {
            match (grid, to_start) {
                (true, true) => {
                    self.set_property_of_node(&view, "scroll_x", AbstractValue::Number(0.0));
                    self.set_property_of_node(&view, "scroll_y", AbstractValue::Number(0.0));
                    self.virtual_grid_scroll(&view, 0.0, 0.0);
                }
                (true, false) => self.virtual_grid_refresh(&view),
                (false, true) => self.virtual_list_scroll(&view, 0.0),
                (false, false) => self.virtual_list_refresh(&view),
            }
        }
    }

    /// Append a new row to a 1-D model (col_count must be 1).
    /// Calls `model.insert_row`, creates the new UI node and notifies it. A row the model
    /// refuses (`insert_row` returns false) changes nothing.
    pub fn model_insert_row(&mut self, name: &str, roles: &[(&str, AbstractValue)]) {
        // A row added to a proxy goes to its source (shown if accepted).
        if let Some((source, _)) = self.proxy_target(name, 0) {
            return self.model_insert_row(&source, roles);
        }
        {
            let Some(StoredModel { kind: Some(m), .. }) = self.models.get_mut(name) else {
                return;
            };
            let at = m.row_count();
            if !m.insert_row(at, roles) {
                return;
            }
        }
        let (new_key, views) = {
            let Some(entry) = self.models.get_mut(name) else {
                return;
            };
            let at = entry.kind.as_ref().map_or(0, |m| m.row_count()).saturating_sub(1);
            entry.record(ModelChange::Inserted { at, count: 1 });
            let key = entry.next_key;
            entry.next_key += 1;
            entry.keys.push(key);
            (key, entry.views.clone())
        };
        for view in &views {
            (view.create_fn)(self, &view.prefix, new_key);
        }
        self.model_notify(name, new_key);

        // Refresh virtual lists tracking this model
        self.refresh_views_of(name, false);
        self.proxies_follow(name);
    }

    /// Remove the row at `row` (position in the keys array) from a 1-D model.
    /// Calls `model.remove_row`, deletes the UI node, and re-notifies shifted rows.
    /// A row outside the model, or one the model refuses to remove (`remove_row` returns
    /// false), is left alone.
    pub fn model_remove_row(&mut self, name: &str, row: usize) {
        if let Some((source, source_row)) = self.proxy_target(name, row) {
            return self.model_remove_row(&source, source_row.unwrap_or(usize::MAX));
        }
        {
            let Some(StoredModel { kind: Some(m), .. }) = self.models.get_mut(name) else {
                return;
            };
            if row >= m.row_count() || !m.remove_row(row) {
                return;
            }
        }
        if let Some(entry) = self.models.get_mut(name) {
            entry.record(ModelChange::Removed { at: row, count: 1 });
        }
        let (removed_key, views) = {
            let Some(entry) = self.models.get_mut(name) else {
                return;
            };
            if row >= entry.keys.len() {
                return;
            }
            let key = entry.keys.remove(row);
            (key, entry.views.clone())
        };
        for view in &views {
            (view.delete_fn)(self, &view.prefix, removed_key);
        }
        // The rows after it moved up: their items keep their data, not their number.
        self.model_renumber(name, row);

        // Refresh virtual lists tracking this model
        self.refresh_views_of(name, false);
        self.proxies_follow(name);
    }

    /// Delete all UI nodes and recreate them from the model's current state.
    /// Use after structural changes to 2-D models, or for bulk 1-D rebuilds.
    pub fn model_reset_table(&mut self, name: &str) {
        if self.is_proxy_model(name) {
            return self.proxy_invalidate(name);
        }
        let (views, old_keys) = {
            let Some(entry) = self.models.get(name) else {
                return;
            };
            (entry.views.clone(), entry.keys.clone())
        };
        // Last row first: removing a node shifts the siblings that follow it.
        for key in old_keys.iter().rev() {
            for view in &views {
                (view.delete_fn)(self, &view.prefix, *key);
            }
        }
        {
            let Some(entry) = self.models.get_mut(name) else {
                return;
            };
            entry.keys.clear();
            entry.next_key = 0;
            entry.record(ModelChange::Reset);
        }
        let total = match self.models.get(name) {
            Some(StoredModel { kind: Some(m), .. }) => m.row_count() * m.col_count(),
            _ => 0,
        };
        for key in 0..total as u32 {
            let views = self.models[name].views.clone();
            self.models.get_mut(name).unwrap().keys.push(key);
            self.models.get_mut(name).unwrap().next_key = key + 1;
            for view in &views {
                (view.create_fn)(self, &view.prefix, key);
            }
            self.model_notify(name, key);
        }
        self.model_changed(name);
        self.proxies_follow(name);
    }

    // ── Notifications ─────────────────────────────────────────────────────────

    /// Push updated data for one item from the model to its UI nodes.
    pub fn model_notify(&mut self, name: &str, key: u32) {
        self.model_changed(name);
        let Some(m) = self.models.get(name) else {
            return;
        };
        // Fix 1: nothing to push when no view is registered (e.g. virtual-list actual models).
        if m.views.is_empty() {
            return;
        }
        // Fix 2: keys are assigned sequentially so key == index (O(1) fast path).
        let pos = if m.keys.get(key as usize).copied() == Some(key) {
            key as usize
        } else {
            match m.keys.iter().position(|&k| k == key) {
                Some(p) => p,
                None => return,
            }
        };
        let Some(mdl) = &m.kind else {
            return;
        };
        let cols = mdl.col_count().max(1);
        let (row, col) = (pos / cols, pos % cols);

        let updates: Vec<(String, String, AbstractValue)> = m
            .views
            .iter()
            .flat_map(|v| {
                let node_id = format!("{}_{}", v.template_id, key);
                let values: Vec<_> = v
                    .roles
                    .iter()
                    .map(|role| {
                        let value = m.kind.as_ref().unwrap().data(row, col, role);
                        (node_id.clone(), role.clone(), value)
                    })
                    .collect();
                let builtins = vec![
                    (
                        node_id.clone(),
                        "row".to_string(),
                        AbstractValue::Number(row as f32),
                    ),
                    (
                        node_id.clone(),
                        "col".to_string(),
                        AbstractValue::Number(col as f32),
                    ),
                ];
                values.into_iter().chain(builtins)
            })
            .collect();

        for (node_id, role, value) in updates {
            self.set_property_of_node(&node_id, &role, value);
        }
    }

    /// Push updated data for a range of keys.
    pub fn model_notify_range(&mut self, name: &str, range: std::ops::Range<u32>) {
        let keys: Vec<u32> = range.collect();
        for key in keys {
            self.model_notify(name, key);
        }
    }

    /// Push updated data for one cell (`row`, `col`) of a 2-D model. A cell outside the
    /// model is left alone.
    pub fn model_notify_cell(&mut self, name: &str, row: usize, col: usize) {
        // The row of a proxy is that of its source: the proxy follows it (tests it again).
        if let Some((source, source_row)) = self.proxy_target(name, row) {
            return self.model_notify_cell(&source, source_row.unwrap_or(usize::MAX), col);
        }
        let cols = match self.models.get(name) {
            Some(StoredModel { kind: Some(m), .. })
                if row < m.row_count() && col < m.col_count() =>
            {
                m.col_count()
            }
            _ => return,
        };
        // key = sequential position in the grid (position in keys array == key for fixed grids)
        let key_pos = row * cols + col;
        // (No key for the cells of a row inserted in a model of several columns: only the
        // virtual views show them.)
        if let Some(key) = self.models.get(name).and_then(|m| m.keys.get(key_pos).copied()) {
            self.model_notify(name, key);
        }

        if let Some(entry) = self.models.get_mut(name) {
            entry.record(ModelChange::Changed { at: row, count: 1 });
        }
        // Refresh the virtual views of this model
        self.refresh_views_of(name, false);
        self.proxies_follow(name);
    }

    /// Call `set_data` on the model for one cell. Does NOT notify the UI. A cell outside the
    /// model is left alone: false.
    pub fn model_set_cell(
        &mut self,
        name: &str,
        row: usize,
        col: usize,
        role: &str,
        value: AbstractValue,
    ) -> bool {
        match self.models.get_mut(name) {
            Some(StoredModel { kind: Some(m), .. })
                if row < m.row_count() && col < m.col_count() =>
            {
                m.set_data(row, col, role, value)
            }
            _ => false,
        }
    }

    /// Read one cell value directly from the model (bypasses UI nodes): `Null` for a cell
    /// outside the model.
    pub fn model_get_cell(&self, name: &str, row: usize, col: usize, role: &str) -> AbstractValue {
        match self.models.get(name) {
            Some(StoredModel { kind: Some(m), .. })
                if row < m.row_count() && col < m.col_count() =>
            {
                m.data(row, col, role)
            }
            _ => AbstractValue::Null,
        }
    }

    /// Insert a row before row `at` (at the end past it) in a 1-D model, through
    /// [`RmlTableModel::insert_row`]: false when the model refuses it. Its views follow.
    pub fn model_insert_row_at(&mut self, name: &str, at: usize, roles: &[(&str, AbstractValue)]) -> bool {
        if let Some((source, source_row)) = self.proxy_target(name, at) {
            // Before the row of the source that row `at` shows, at its end past the proxy.
            let at = source_row.unwrap_or(usize::MAX);
            return self.model_insert_row_at(&source, at, roles);
        }
        let rows = self.model_row_count(name);
        if at >= rows {
            self.model_insert_row(name, roles);
            return self.model_row_count(name) > rows;
        }
        let done = match self.models.get_mut(name) {
            Some(StoredModel { kind: Some(m), .. }) => m.insert_row(at, roles),
            _ => false,
        };
        if done {
            self.model_rows_inserted(name, at, 1);
        }
        done
    }

    /// The application inserted `count` rows before row `at` in model `name` itself: its
    /// views follow (see [`Self::model_changes_since`]).
    pub fn model_rows_inserted(&mut self, name: &str, at: usize, count: usize) {
        self.model_rows(name, ModelChange::Inserted { at, count });
    }

    /// The application removed `count` rows from row `at` in model `name` itself.
    pub fn model_rows_removed(&mut self, name: &str, at: usize, count: usize) {
        self.model_rows(name, ModelChange::Removed { at, count });
    }

    /// The application changed `count` rows from row `at` in model `name` itself.
    pub fn model_rows_changed(&mut self, name: &str, at: usize, count: usize) {
        self.model_rows(name, ModelChange::Changed { at, count });
    }

    fn model_rows(&mut self, name: &str, change: ModelChange) {
        if self.is_proxy_model(name) {
            // The rows of a proxy are those of its source: changed there, others tested
            // again.
            return match change {
                ModelChange::Changed { at, count } => {
                    let rows: Vec<usize> = (at..at + count).filter_map(|row| self.proxy_source_row(name, row)).collect();
                    let source = self.proxy_target(name, 0).map(|t| t.0).unwrap_or_default();
                    for row in rows {
                        self.model_rows(&source, ModelChange::Changed { at: row, count: 1 });
                    }
                }
                _ => self.proxy_invalidate(name),
            };
        }
        self.model_rows_inner(name, change);
    }

    /// The views of model `name` follow a change of its rows, then its proxies.
    pub(crate) fn model_rows_inner(&mut self, name: &str, change: ModelChange) {
        let Some(entry) = self.models.get_mut(name) else {
            return;
        };
        entry.record(change);
        if entry.kind.is_some() {
            self.model_views_follow_change(name, change);
        }
        self.proxies_follow(name);
    }

    /// The Repeaters of model `name` follow one change of its rows, reading again only the
    /// rows it touches: those changed; for rows inserted, those from the first one on (the
    /// items are in the order of the rows: the new ones are added at the end, and the items
    /// from the insertion on show the rows that moved down); for rows removed, their items
    /// go and those after them are renumbered. Anything else: all of them
    /// ([`Self::model_views_follow`]).
    fn model_views_follow_change(&mut self, name: &str, change: ModelChange) {
        let rows = self.model_item_count(name);
        let cols = self.model_col_count(name).max(1);
        let Some(entry) = self.models.get(name) else { return };
        let (len, views) = (entry.keys.len(), entry.views.clone());
        if views.is_empty() {
            return self.model_views_follow(name);
        }
        match change {
            ModelChange::Changed { at, count } if len == rows => {
                let keys = entry.keys[(at * cols).min(len)..((at + count) * cols).min(len)].to_vec();
                for key in keys {
                    self.model_notify(name, key);
                }
            }
            ModelChange::Removed { at, count } if len.saturating_sub(count * cols) == rows && at * cols <= rows => {
                let range = at * cols..(at + count) * cols;
                let removed: Vec<u32> = self.models.get_mut(name).map(|m| m.keys.drain(range).collect()).unwrap_or_default();
                for key in removed.into_iter().rev() {
                    for view in &views {
                        (view.delete_fn)(self, &view.prefix, key);
                    }
                }
                self.model_renumber(name, at * cols);
            }
            ModelChange::Inserted { at, count } if len + count * cols == rows && at * cols <= len => {
                for _ in 0..count * cols {
                    let Some(entry) = self.models.get_mut(name) else { return };
                    let key = entry.next_key;
                    entry.next_key += 1;
                    entry.keys.push(key);
                    for view in &views {
                        (view.create_fn)(self, &view.prefix, key);
                    }
                }
                let keys = self.models[name].keys[at * cols..].to_vec();
                for key in keys {
                    self.model_notify(name, key);
                }
            }
            _ => return self.model_views_follow(name),
        }
        self.refresh_views_of(name, false);
    }

    /// Give the items of model `name` from position `from` on their `row` and `col` again:
    /// they moved, their data did not change.
    fn model_renumber(&mut self, name: &str, from: usize) {
        let Some(m) = self.models.get(name) else { return };
        let cols = m.kind.as_ref().map_or(1, |k| k.col_count()).max(1);
        let templates: Vec<String> = m.views.iter().map(|v| v.template_id.clone()).collect();
        let keys: Vec<u32> = m.keys.get(from..).unwrap_or_default().to_vec();
        for (i, key) in keys.into_iter().enumerate() {
            let pos = from + i;
            for template in &templates {
                let node = format!("{template}_{key}");
                self.set_property_of_node(&node, "row", AbstractValue::Number((pos / cols) as f32));
                self.set_property_of_node(&node, "col", AbstractValue::Number((pos % cols) as f32));
            }
        }
    }

    /// The number of the last change of model `name` (0 before any).
    pub fn model_generation(&self, name: &str) -> u64 {
        self.models.get(name).map_or(0, |m| m.generation)
    }

    /// The changes of model `name` after number `since` ([`Self::model_generation`]), for a
    /// view that keeps something of each row; None when they are no longer all known: the
    /// whole model is to be read again.
    pub fn model_changes_since(&self, name: &str, since: u64) -> Option<Vec<ModelChange>> {
        self.models.get(name)?.changes_since(since)
    }

    pub fn model_row_count(&self, name: &str) -> usize {
        match self.models.get(name) {
            Some(StoredModel { kind: Some(m), .. }) => m.row_count(),
            _ => 0,
        }
    }

    pub fn model_col_count(&self, name: &str) -> usize {
        match self.models.get(name) {
            Some(StoredModel { kind: Some(m), .. }) => m.col_count(),
            _ => 0,
        }
    }

    /// The header of a model ([`RmlTableModel::header_data`]): `Null` without the model.
    pub fn model_header(&self, name: &str, section: usize, horizontal: bool, role: &str) -> AbstractValue {
        match self.models.get(name) {
            Some(StoredModel { kind: Some(m), .. }) => m.header_data(section, horizontal, role),
            _ => AbstractValue::Null,
        }
    }

    /// Make the binding being evaluated follow model `name`, as if it read it with
    /// [`Self::model_text_width`]: evaluated again when its rows are added, removed or
    /// notified, or another model is attached with this name.
    pub fn model_track(&self, name: &str) {
        self.binds.track_name(name);
    }

    /// The width of the widest text of role `role` in column `col` of a model, all its rows
    /// measured, shown or not (see [`Self::text_width`]). A binding that reads it follows the
    /// model: rows added, removed or notified, another model attached.
    pub fn model_text_width(&self, name: &str, col: usize, role: &str, font: &str, font_size: f32) -> f32 {
        // The name of the model stands for its content: a node with this id only wakes the
        // binding for nothing.
        self.binds.track_name(name);
        (0..self.model_row_count(name))
            .map(|row| self.text_width(&self.model_get_cell(name, row, col, role).to_string(), font, font_size))
            .fold(0.0, f32::max)
    }

    pub fn model_item_count(&self, name: &str) -> usize {
        match self.models.get(name) {
            Some(StoredModel { kind: Some(m), .. }) => m.row_count() * m.col_count(),
            _ => 0,
        }
    }

    pub fn virtual_pool_size(&self, view_name: &str) -> usize {
        self.virtual_views
            .get(view_name)
            .map(|vv| vv.pool_size)
            .unwrap_or(0)
    }

    /// Re-push all current items. Structural count must not have changed.
    pub fn model_reset(&mut self, name: &str) {
        let keys: Vec<u32> = self
            .models
            .get(name)
            .map(|m| m.keys.clone())
            .unwrap_or_default();
        for key in keys {
            self.model_notify(name, key);
        }
    }

    // ── Virtual list (ListView) ───────────────────────────────────────────────

    /// Register a virtual list view: links `actual_model` data → `pool_model` slots.
    /// `template_root` and `roles` are derived from the pool model's already-registered view
    /// (set by `model_attach` when the pool Repeater was created).
    pub fn register_virtual_list(
        &mut self,
        view_name: &str,
        actual_model: &str,
        pool_model: &str,
        pool_size: usize,
        item_height: f32,
    ) {
        let (roles, template_root) = self
            .models
            .get(pool_model)
            .and_then(|m| m.views.first())
            .map(|v| (v.roles.clone(), v.template_id.clone()))
            .unwrap_or_else(|| (vec![], String::new()));
        //eprintln!("[LV] register_virtual_list: view={view_name} actual={actual_model} pool={pool_model} pool_size={pool_size} template_root={template_root:?} roles={roles:?}");
        self.virtual_views.insert(
            view_name.to_string(),
            VirtualView {
                actual_model: actual_model.to_string(),
                pool_model: pool_model.to_string(),
                template_root,
                pool_size,
                item_height,
                roles,
                first_row: 0,
                item_width: 0.0,
                pool_cols: 0,
                last_x: 0.0,
                last_y: 0.0,
            },
        );
        // Its model may be attached already (a list in a Loader).
        self.virtual_list_refresh(view_name);
    }

    /// Create the fixed pool model backing a virtual ListView.
    /// Called by macro-generated init code after `register_virtual_list`.
    pub fn create_virtual_pool(&mut self, pool_name: &str, pool_size: usize) {
        self.attach_table_model(pool_name, Box::new(FixedCountModel(pool_size)));
    }

    /// Give `count` items to the views of model `model` (a Repeater with `item_count` and no
    /// model of its own): the items past `count` are deleted, the missing ones created, those
    /// kept stay as they are.
    pub fn repeater_set_count(&mut self, model: &str, count: usize) {
        let entry = self.models.entry(model.to_string()).or_insert_with(StoredModel::new_pending);
        entry.kind = Some(Box::new(FixedCountModel(count)));
        let views = entry.views.clone();
        // The last ones first: removing a node shifts the siblings after it.
        while let Some(&key) = self.models[model].keys.last().filter(|_| self.models[model].keys.len() > count) {
            let entry = self.models.get_mut(model).unwrap();
            entry.keys.pop();
            entry.next_key = entry.keys.len() as u32;
            for view in &views {
                (view.delete_fn)(self, &view.prefix, key);
            }
        }
        while self.models[model].keys.len() < count {
            let entry = self.models.get_mut(model).unwrap();
            let key = entry.keys.len() as u32;
            entry.keys.push(key);
            entry.next_key = key + 1;
            for view in &views {
                (view.create_fn)(self, &view.prefix, key);
            }
            self.model_notify(model, key);
        }
        self.model_changed(model);
    }

    /// Make the items of Repeater `repeater` follow its `item_count`, through its model
    /// `model` (see [`Self::repeater_set_count`]). Called by the macro.
    pub fn repeater_follow_count(&mut self, repeater: &str, model: &str) {
        let count = |engine: &RmlEngine, repeater: &str| {
            let count = engine.get_number_property_of_node(repeater, "item_count", 0.0);
            if count.is_finite() { count.max(0.0) as usize } else { 0 }
        };
        self.repeater_set_count(model, count(self, repeater));
        let (r, m) = (repeater.to_string(), model.to_string());
        let callback = self.add_callback(move |engine| {
            let n = count(engine, &r);
            engine.repeater_set_count(&m, n);
        });
        self.bind_node_property_to_callback(repeater, "item_count", callback);
    }

    /// Push updated positions and model data to all visible pool slots.
    /// Called on every scroll event from the ListView's MouseArea callback.
    pub fn virtual_list_scroll(&mut self, view_name: &str, offset: f32) {
        // Clone what we need to avoid borrow conflicts
        let vv = match self.virtual_views.get(view_name) {
            Some(v) => VirtualView {
                actual_model: v.actual_model.clone(),
                pool_model: v.pool_model.clone(),
                template_root: v.template_root.clone(),
                pool_size: v.pool_size,
                item_height: v.item_height,
                roles: v.roles.clone(),
                first_row: rows_before(offset, v.item_height),
                item_width: v.item_width,
                pool_cols: v.pool_cols,
                last_x: v.last_x,
                last_y: offset,
            },
            None => return,
        };
        self.virtual_views.get_mut(view_name).unwrap().first_row = vv.first_row;

        let total_rows = self
            .models
            .get(&vv.actual_model)
            .and_then(|m| m.kind.as_ref())
            .map(|k| k.row_count())
            .unwrap_or(0);

        //eprintln!("[LV] virtual_list_scroll: view={view_name} offset={offset} total_rows={total_rows} template_root={} roles={:?} pool_size={}", vv.template_root, vv.roles, vv.pool_size);
        // Update total rows counter on the view node (for scrollbar binding)
        self.set_property_of_node(
            view_name,
            "_total_rows",
            AbstractValue::Number(total_rows as f32),
        );

        // Pre-collect all data to avoid simultaneous mutable/immutable borrows
        // frac_offset keeps y values small (< pool_size * item_height) regardless of scroll depth,
        // avoiding the f32 precision loss that occurs when computing eff_row * item_height - offset
        // with large row indices (e.g. 1M rows × 36px = 36M px exceeds f32's ~7 significant digits).
        let frac_offset = if vv.item_height > 0.0 { offset % vv.item_height } else { 0.0 };
        let slot_updates: Vec<(usize, bool, f32, Vec<AbstractValue>)> = (0..vv.pool_size)
            .map(|slot| {
                let eff_row = vv.first_row.saturating_add(slot);
                let visible = eff_row < total_rows;
                let y = slot as f32 * vv.item_height - frac_offset;
                let role_values = if visible {
                    vv.roles
                        .iter()
                        .map(|role| {
                            self.models
                                .get(&vv.actual_model)
                                .and_then(|m| m.kind.as_ref())
                                .map(|k| k.data(eff_row, 0, role))
                                .unwrap_or(AbstractValue::Null)
                        })
                        .collect()
                } else {
                    vv.roles.iter().map(|_| AbstractValue::Null).collect()
                };
                (eff_row, visible, y, role_values)
            })
            .collect();

        for (slot, (eff_row, visible, y, role_values)) in slot_updates.into_iter().enumerate() {
            let node_id = format!("{}_{}", vv.template_root, slot);
            self.set_property_of_node(&node_id, "y", AbstractValue::Number(y));
            self.set_property_of_node(&node_id, "visible", AbstractValue::Bool(visible));
            self.set_property_of_node(&node_id, "row", AbstractValue::Number(eff_row as f32));
            self.set_property_of_node(&node_id, "index", AbstractValue::Number(slot as f32));
            if visible {
                for (role, value) in vv.roles.iter().zip(role_values) {
                    self.set_property_of_node(&node_id, role, value);
                }
            }
        }
    }

    /// Re-push all visible pool slots (call after model data changes in-place).
    pub fn virtual_list_refresh(&mut self, view_name: &str) {
        let offset = self.get_number_property_of_node(view_name, "content_y", 0.0);
        self.virtual_list_scroll(view_name, offset);
    }

    // ── Virtual grid (2-D) ────────────────────────────────────────────────────

    /// Register a 2-D virtual grid backed by `actual_model` and rendered via
    /// a pool of `pool_rows × pool_cols` slots from `pool_model`.
    /// Must be called in `on_ready` after `create_virtual_pool`.
    #[allow(clippy::too_many_arguments)]
    pub fn register_virtual_grid(
        &mut self,
        view_name: &str,
        actual_model: &str,
        pool_model: &str,
        pool_rows: usize,
        pool_cols: usize,
        item_width: f32,
        item_height: f32,
    ) {
        let (roles, template_root) = self
            .models
            .get(pool_model)
            .and_then(|m| m.views.first())
            .map(|v| (v.roles.clone(), v.template_id.clone()))
            .unwrap_or_else(|| (vec![], String::new()));
        self.virtual_views.insert(
            view_name.to_string(),
            VirtualView {
                actual_model: actual_model.to_string(),
                pool_model: pool_model.to_string(),
                template_root,
                pool_size: pool_rows * pool_cols,
                item_height,
                roles,
                first_row: 0,
                item_width,
                pool_cols,
                last_x: 0.0,
                last_y: 0.0,
            },
        );
    }

    /// Push updated positions and model data to all pool slots.
    /// Call on every scroll event and after in-place data changes.
    pub fn virtual_grid_scroll(&mut self, view_name: &str, x_offset: f32, y_offset: f32) {
        let vv = match self.virtual_views.get(view_name) {
            Some(v) => VirtualView {
                actual_model: v.actual_model.clone(),
                pool_model: v.pool_model.clone(),
                template_root: v.template_root.clone(),
                pool_size: v.pool_size,
                item_height: v.item_height,
                roles: v.roles.clone(),
                first_row: rows_before(y_offset, v.item_height),
                item_width: v.item_width,
                pool_cols: v.pool_cols,
                last_x: x_offset,
                last_y: y_offset,
            },
            None => return,
        };
        {
            let v = self.virtual_views.get_mut(view_name).unwrap();
            v.first_row = vv.first_row;
            v.last_x = x_offset;
            v.last_y = y_offset;
        }

        let Some(pool_rows) = vv.pool_size.checked_div(vv.pool_cols) else {
            return;
        };
        let columns = self.virtual_grid_columns(view_name);
        let first_col = columns.at(x_offset);
        let y_frac = if vv.item_height > 0.0 { y_offset % vv.item_height } else { 0.0 };
        // Where the first column shown starts, left of the view.
        let first_x = columns.x(first_col) - x_offset;

        let (total_rows, total_cols) = {
            let m = self
                .models
                .get(&vv.actual_model)
                .and_then(|m| m.kind.as_ref());
            (
                m.map(|k| k.row_count()).unwrap_or(0),
                m.map(|k| k.col_count()).unwrap_or(0),
            )
        };

        self.set_property_of_node(
            view_name,
            "_total_rows",
            AbstractValue::Number(total_rows as f32),
        );
        self.set_property_of_node(
            view_name,
            "_total_cols",
            AbstractValue::Number(total_cols as f32),
        );
        self.set_property_of_node(
            view_name,
            "_content_width",
            AbstractValue::Number(columns.x(total_cols)),
        );

        // Pre-collect to avoid borrow conflicts
        // (slot, row, col, x, y, visible, role values)
        type SlotUpdate = (usize, usize, usize, f32, f32, bool, Vec<AbstractValue>);
        // The place of each column in the view.
        let mut x = first_x;
        let column_x: Vec<f32> = (first_col..first_col + vv.pool_cols)
            .map(|col| {
                let start = x;
                x += columns.width(col);
                start
            })
            .collect();
        let slot_updates: Vec<SlotUpdate> = {
            let m = self
                .models
                .get(&vv.actual_model)
                .and_then(|m| m.kind.as_ref());
            let mut updates = Vec::with_capacity(vv.pool_size);
            for row_slot in 0..pool_rows {
                for (col_slot, &x) in column_x.iter().enumerate() {
                    let data_row = vv.first_row.saturating_add(row_slot);
                    let data_col = first_col + col_slot;
                    let visible = data_row < total_rows && data_col < total_cols;
                    let y = row_slot as f32 * vv.item_height - y_frac;
                    let flat_slot = row_slot * vv.pool_cols + col_slot;
                    let role_values: Vec<AbstractValue> = if visible {
                        vv.roles
                            .iter()
                            .map(|role| {
                                m.map(|k| k.data(data_row, data_col, role))
                                    .unwrap_or(AbstractValue::Null)
                            })
                            .collect()
                    } else {
                        vv.roles.iter().map(|_| AbstractValue::Null).collect()
                    };
                    updates.push((flat_slot, data_row, data_col, x, y, visible, role_values));
                }
            }
            updates
        };

        for (flat_slot, data_row, data_col, x, y, visible, role_values) in slot_updates {
            let node_id = format!("{}_{}", vv.template_root, flat_slot);
            self.set_property_of_node(&node_id, "x", AbstractValue::Number(x));
            self.set_property_of_node(&node_id, "y", AbstractValue::Number(y));
            self.set_property_of_node(&node_id, "row", AbstractValue::Number(data_row as f32));
            self.set_property_of_node(&node_id, "col", AbstractValue::Number(data_col as f32));
            // For a delegate that declares it (`number col_width: …`).
            self.set_property_of_node(&node_id, "col_width", AbstractValue::Number(columns.width(data_col)));
            self.set_property_of_node(&node_id, "visible", AbstractValue::Bool(visible));
            if visible {
                for (role, value) in vv.roles.iter().zip(role_values) {
                    self.set_property_of_node(&node_id, role, value);
                }
            }
        }
    }

    /// The columns of a virtual grid: its `column_widths` (see [`GridColumns`]), the others
    /// as wide as its `item_width`.
    pub fn virtual_grid_columns(&self, view_name: &str) -> GridColumns {
        let registered = self.virtual_views.get(view_name).map_or(100.0, |v| v.item_width);
        let common = self.get_number_property_of_node(view_name, "item_width", registered);
        let widths = self.get_string_property_of_node(view_name, "column_widths", String::new());
        GridColumns::new(&widths, common)
    }

    /// Re-push all visible grid slots using the last stored scroll position.
    pub fn virtual_grid_refresh(&mut self, view_name: &str) {
        let (x, y) = match self.virtual_views.get(view_name) {
            Some(v) => (v.last_x, v.last_y),
            None => return,
        };
        self.virtual_grid_scroll(view_name, x, y);
    }

    /// Grow or shrink a 2-D virtual grid pool to `new_rows × new_cols` slots and refresh.
    pub fn resize_virtual_grid(&mut self, view_name: &str, new_rows: usize, new_cols: usize) {
        let new_size = new_rows * new_cols;
        let (old_size, old_cols, pool_model) = match self.virtual_views.get(view_name) {
            Some(v) => (v.pool_size, v.pool_cols, v.pool_model.clone()),
            None => return,
        };
        if new_size == old_size && old_cols == new_cols {
            return;
        }

        if new_size > old_size {
            for slot in old_size..new_size {
                let key = slot as u32;
                let views = self
                    .models
                    .get(&pool_model)
                    .map(|m| m.views.clone())
                    .unwrap_or_default();
                if let Some(entry) = self.models.get_mut(&pool_model) {
                    entry.keys.push(key);
                    entry.next_key = (key + 1).max(entry.next_key);
                }
                for view in &views {
                    (view.create_fn)(self, &view.prefix, key);
                }
            }
        } else if new_size < old_size {
            for slot in (new_size..old_size).rev() {
                let key_opt = self
                    .models
                    .get(&pool_model)
                    .and_then(|m| m.keys.get(slot).copied());
                if let Some(key) = key_opt {
                    let views = self
                        .models
                        .get(&pool_model)
                        .map(|m| m.views.clone())
                        .unwrap_or_default();
                    for view in &views {
                        (view.delete_fn)(self, &view.prefix, key);
                    }
                    if let Some(entry) = self.models.get_mut(&pool_model) {
                        entry.keys.remove(slot);
                    }
                }
            }
        }

        if let Some(v) = self.virtual_views.get_mut(view_name) {
            v.pool_size = new_size;
            v.pool_cols = new_cols;
        }
        self.virtual_grid_refresh(view_name);
    }

    /// Grow or shrink the pool to `new_size` slots, then refresh.
    /// No-op when `new_size == current pool_size`.
    pub fn resize_virtual_pool(&mut self, view_name: &str, new_size: usize) {
        let (old_size, pool_model) = match self.virtual_views.get(view_name) {
            Some(v) => (v.pool_size, v.pool_model.clone()),
            None => return,
        };
        if new_size == old_size {
            return;
        }

        if new_size > old_size {
            // Keys always equal slot indices so node names stay {template_root}_{slot}.
            // After a shrink+regrow next_key would be ahead, so we set keys explicitly.
            for slot in old_size..new_size {
                let key = slot as u32;
                let views = self
                    .models
                    .get(&pool_model)
                    .map(|m| m.views.clone())
                    .unwrap_or_default();
                if let Some(entry) = self.models.get_mut(&pool_model) {
                    entry.keys.push(key);
                    entry.next_key = (key + 1).max(entry.next_key);
                }
                for view in &views {
                    (view.create_fn)(self, &view.prefix, key);
                }
            }
        } else {
            // Remove slots from the end: (new_size..old_size).rev()
            for slot in (new_size..old_size).rev() {
                let key_opt = self
                    .models
                    .get(&pool_model)
                    .and_then(|m| m.keys.get(slot).copied());
                if let Some(key) = key_opt {
                    let views = self
                        .models
                        .get(&pool_model)
                        .map(|m| m.views.clone())
                        .unwrap_or_default();
                    for view in &views {
                        (view.delete_fn)(self, &view.prefix, key);
                    }
                    if let Some(entry) = self.models.get_mut(&pool_model) {
                        entry.keys.remove(slot);
                    }
                }
            }
        }

        self.virtual_views.get_mut(view_name).unwrap().pool_size = new_size;
        self.set_property_of_node(
            view_name,
            "pool_size",
            AbstractValue::Number(new_size as f32),
        );
        self.virtual_list_refresh(view_name);
    }

    /// Keep `z_index_cache` and the ancestors' `has_overlay_descendant` flags in sync with a
    /// node's `z_index`.
    fn sync_z_index(&mut self, nid: NodeId, z: f32) {
        match self.arena.get_node_mut(nid) {
            Some(node) if node.z_index_cache != z => node.z_index_cache = z,
            _ => return,
        }
        if z > 0.0 {
            self.arena.mark_overlay_ancestors(nid);
        }
    }

    pub fn add_property_to_node(
        &mut self,
        node_id: NodeId,
        name: impl AsRef<str>,
        property_id: PropertyId,
    ) {
        let name = name.as_ref();
        if let Some(node) = self.arena.get_node_mut(node_id) {
            let replaced = node.add_property(name, property_id);
            self.changes += 1;
            // Bindings that missed this property, or read the one it replaces, see a change.
            self.binds.notify_node(node_id, &mut self.jobs);
            if let Some(replaced) = replaced.filter(|&old| old != property_id) {
                self.binds.notify_prop(replaced, &mut self.jobs);
            }
            if let Some(name) = PropName::lookup(name) {
                self.sync_derived(node_id, name, property_id);
            }
        }
    }

    pub fn create_property(
        &mut self,
        node_id: NodeId,
        name: impl AsRef<str>,
        value: AbstractValue,
    ) {
        let prop = self.add_property(Property::new(value));
        self.add_property_to_node(node_id, name, prop);
    }

    pub fn get_property_of_node<T>(
        &self,
        node_name: &str,
        property_name: &str,
        default_value: T,
        convert: impl Fn(&AbstractValue) -> Option<T>,
    ) -> T {
        self.lookup(node_name)
            .and_then(|node_id| self.property_id(node_id, property_name))
            .and_then(|prop_id| self.get_property(prop_id))
            .and_then(|property| convert(&property.value))
            .unwrap_or(default_value)
    }

    #[inline(never)]
    pub fn get_property_id_of_node(
        &self,
        node_name: &str,
        property_name: &str,
    ) -> Option<PropertyId> {
        self.lookup(node_name)
            .and_then(|node_id| self.property_id(node_id, property_name))
    }

    // ── NodeId-based accessors (bypass id_to_node_id string lookup) ──────────
    // Used in the draw hot path where the numeric NodeId is already known.

    #[inline]
    fn get_prop_nid<T: Clone>(
        &self,
        nid: NodeId,
        property_name: &str,
        default_value: T,
        convert: impl Fn(&AbstractValue) -> Option<T>,
    ) -> T {
        self.property_id(nid, property_name)
            .and_then(|prop_id| self.get_property(prop_id))
            .and_then(|property| convert(&property.value))
            .unwrap_or(default_value)
    }

    #[inline]
    pub fn get_number_prop_nid(&self, nid: NodeId, prop: &str, default: f32) -> f32 {
        self.get_prop_nid(nid, prop, default, |v| v.to_number())
    }
    #[inline]
    pub fn get_string_prop_nid(&self, nid: NodeId, prop: &str, default: String) -> String {
        self.get_prop_nid(nid, prop, default, |v| {
            if matches!(v, AbstractValue::Null) {
                None
            } else {
                Some(v.to_string())
            }
        })
    }
    #[inline]
    pub fn get_bool_prop_nid(&self, nid: NodeId, prop: &str, default: bool) -> bool {
        self.get_prop_nid(nid, prop, default, |v| v.to_bool())
    }
    #[inline]
    pub fn get_color_prop_nid(&self, nid: NodeId, prop: &str, default: Color) -> Color {
        self.get_prop_nid(nid, prop, default, |v| v.to_color())
    }

    /// Set a property of a node. Returns `false` (and notifies nothing) when the node or the
    /// property doesn't exist, or when the value doesn't change.
    pub fn set_prop_nid(&mut self, nid: NodeId, prop: &str, value: AbstractValue) -> bool {
        // A name never interned is the name of no property.
        PropName::lookup(prop).is_some_and(|name| self.set_prop_interned(nid, name, value))
    }

    /// [`Self::set_prop_nid`] with an interned name.
    pub(crate) fn set_prop_interned(
        &mut self,
        nid: NodeId,
        name: PropName,
        value: AbstractValue,
    ) -> bool {
        let Some(property_id) = self
            .arena
            .get_node(nid)
            .and_then(|node| node.properties.get_interned(name))
        else {
            return false;
        };
        let Some(property) = self.properties.get(property_id) else {
            return false;
        };
        if !self.laying_out {
            if let Some(changed) = self.animations.go(property_id, &property.value, &value, self.now) {
                return changed;
            }
        }
        self.write_property(nid, name, property_id, value)
    }

    /// Set property `name` of `nid` (`property_id`) to `value` now, animated or not. Returns
    /// whether it changed.
    fn write_property(&mut self, nid: NodeId, name: PropName, property_id: PropertyId, value: AbstractValue) -> bool {
        let Some(property) = self.properties.get_mut(property_id) else {
            return false;
        };
        if property.value == value {
            return false;
        }
        if !self.from_shared {
            if let Some(shared) = self.shared.get(property_id) {
                if !shared.try_set_from_ui(value.clone()) {
                    self.pending_shared.retain(|(p, _)| *p != property_id);
                    self.pending_shared.push((property_id, value.clone()));
                }
            }
        }
        property.value = value;
        self.changes += 1;
        // Watchers first, then the bindings that read it (the order callbacks had when the
        // bindings were callbacks too: watchers are registered before bindings).
        if let Some(callback_ids) = self.watchers.get(property_id) {
            self.jobs
                .extend(callback_ids.iter().map(|&id| Job::Callback(id)));
        }
        self.binds.notify_prop(property_id, &mut self.jobs);
        self.sync_derived(nid, name, property_id);
        true
    }

    /// Keep what the engine derives from property `name` of node `nid` (`property_id`) in
    /// sync with its value: the z-index cache and overlay flags, the parsed anchors, the
    /// geometry (`computed_*`). Geometry, visibility and enabled state change what is under
    /// the mouse.
    fn sync_derived(&mut self, nid: NodeId, name: PropName, property_id: PropertyId) {
        let n = names();
        if name == n.text && !self.writing_edit_text {
            if let Some(st) = self.edits.get_mut(&nid) {
                st.text_set = true;
            }
        }
        if !self.laying_out {
            self.mark_layout_input(nid, name);
        }
        let Some(value) = self.properties.get(property_id).map(|p| &p.value) else {
            return;
        };
        if name == n.z_index {
            let z = value.to_number().unwrap_or(0.0);
            self.sync_z_index(nid, z);
        } else if name == n.anchors {
            let anchors = layout::anchors_of(value);
            if let Some(node) = self.arena.get_node_mut(nid) {
                node.anchors = anchors;
            }
        } else if [
            n.computed_x,
            n.computed_y,
            n.computed_width,
            n.computed_height,
        ]
        .contains(&name)
        {
            let v = value.to_number().unwrap_or(0.0);
            if let Some(node) = self.arena.get_node_mut(nid) {
                let g = &mut node.geometry;
                let field = if name == n.computed_x {
                    &mut g.x
                } else if name == n.computed_y {
                    &mut g.y
                } else if name == n.computed_width {
                    &mut g.width
                } else {
                    &mut g.height
                };
                *field = v;
            }
        }
    }

    // ── Interned-name readers (layout, drawing, hit-testing) ─────────────────
    // Not recorded as binding dependencies: they are not meant for binding code.

    #[inline]
    pub(crate) fn value_of(&self, nid: NodeId, name: PropName) -> Option<&AbstractValue> {
        let id = self.arena.get_node(nid)?.properties.get_interned(name)?;
        self.properties.get(id).map(|p| &p.value)
    }

    #[inline]
    pub(crate) fn number_of(&self, nid: NodeId, name: PropName, default: f32) -> f32 {
        self.value_of(nid, name)
            .and_then(AbstractValue::to_number)
            .unwrap_or(default)
    }

    #[inline]
    pub(crate) fn bool_of(&self, nid: NodeId, name: PropName, default: bool) -> bool {
        self.value_of(nid, name)
            .and_then(AbstractValue::to_bool)
            .unwrap_or(default)
    }

    #[inline]
    pub(crate) fn color_of(&self, nid: NodeId, name: PropName, default: Color) -> Color {
        self.value_of(nid, name)
            .and_then(AbstractValue::to_color)
            .unwrap_or(default)
    }

    /// The value as text (`text: 5` shows "5"); `None` when absent or null.
    pub(crate) fn str_of(&self, nid: NodeId, name: PropName) -> Option<std::borrow::Cow<'_, str>> {
        match self.value_of(nid, name)? {
            AbstractValue::String(s) => Some(std::borrow::Cow::Borrowed(s)),
            AbstractValue::Null => None,
            other => Some(std::borrow::Cow::Owned(other.to_string())),
        }
    }

    // `inline(never)`, on these and the setter: `rml!` writes a call for each `$.node.prop`,
    // thousands in an application, which would each hold a copy of the code.
    #[inline(never)]
    pub fn get_number_property_of_node(
        &self,
        node_name: &str,
        property_name: &str,
        default_value: f32,
    ) -> f32 {
        self.get_property_of_node(node_name, property_name, default_value, |v| v.to_number())
    }

    #[inline(never)]
    pub fn get_string_property_of_node(
        &self,
        node_name: &str,
        property_name: &str,
        default_value: String,
    ) -> String {
        self.get_property_of_node(node_name, property_name, default_value, |v| {
            if matches!(v, AbstractValue::Null) {
                None
            } else {
                Some(v.to_string())
            }
        })
    }

    #[inline(never)]
    pub fn get_bool_property_of_node(
        &self,
        node_name: &str,
        property_name: &str,
        default_value: bool,
    ) -> bool {
        self.get_property_of_node(node_name, property_name, default_value, |v| v.to_bool())
    }

    #[inline(never)]
    pub fn get_color_property_of_node(
        &self,
        node_name: &str,
        property_name: &str,
        default_value: Color,
    ) -> Color {
        self.get_property_of_node(node_name, property_name, default_value, |v| v.to_color())
    }

    // Palette shortcuts — read from the "palette" node with an explicit fallback.
    // Safe to call whether or not Palette { id: palette } is declared.
    #[inline(never)]
    pub fn palette_color(&self, name: &str, fallback: Color) -> Color {
        self.get_color_property_of_node("palette", name, fallback)
    }

    /// Puts the look of the desktop in the palette: its colors (its scheme on KDE, its accent,
    /// the colors of a dark mode), the size of its text, and its font as the default font
    /// ([`Self::load_system_ui_font`]). What isn't found is left as it is (see
    /// [`look::palette_colors`]). Returns whether something was found.
    pub fn apply_system_look(&mut self) -> bool {
        self.apply_look(look::system_look())
    }

    /// Puts a theme of the system in the palette, as [`Self::apply_system_look`]: "system" its
    /// look, "system:light" and "system:dark" its look light or dark (its accent and its font
    /// kept, the colors of its scheme left out), "system:kde:<id>" a color scheme of KDE
    /// installed ([`look::kde_color_schemes`]). False for another code, or a scheme not found.
    /// Palette's preset of the desktop goes first (`Palette.preset(code)` does both).
    pub fn apply_system_theme(&mut self, code: &str) -> bool {
        let base = look::system_look();
        let look = match code {
            "system" => base.clone(),
            "system:light" | "system:dark" => {
                look::Look { scheme: None, title_bar: None, dark: Some(code == "system:dark"), ..base.clone() }
            }
            _ => match code.strip_prefix("system:kde:").and_then(|id| look::with_kde_scheme(base, id)) {
                Some(look) => look,
                None => return false,
            },
        };
        self.apply_look(&look);
        true
    }

    /// The themes of the system besides its look ([`Self::apply_system_theme`]): their code
    /// and their name, the color schemes of KDE on KDE and LXQt (light and dark are always
    /// there, and not listed).
    pub fn system_themes(&self) -> Vec<(String, String)> {
        match look::system_look().platform {
            look::Platform::Kde | look::Platform::Lxqt => look::kde_color_schemes()
                .into_iter()
                .map(|(id, name)| (format!("system:kde:{id}"), name))
                .collect(),
            _ => Vec::new(),
        }
    }

    fn apply_look(&mut self, look: &look::Look) -> bool {
        let colors = look::palette_colors(look);
        for (name, color) in &colors {
            self.set_property_of_node("palette", name, AbstractValue::Color(*color));
        }
        if let Some(buttons) = &look.buttons {
            self.set_property_of_node("palette", "window_buttons", AbstractValue::String(buttons.clone()));
        }
        if let Some(bar) = &look.title_bar {
            for (name, c) in [
                ("title_bar", bar.active),
                ("title_bar_text", bar.active_text),
                ("title_bar_inactive", bar.inactive),
                ("title_bar_inactive_text", bar.inactive_text),
            ] {
                self.set_property_of_node("palette", name, AbstractValue::Color(look::color(c)));
            }
            self.set_property_of_node("palette", "window_close_circle", AbstractValue::Bool(bar.close_circle));
        }
        if let Some(font) = &look.title_font {
            self.set_property_of_node("palette", "window_title_size", AbstractValue::Number(font.pixels().round()));
            self.set_property_of_node("palette", "window_title_bold", AbstractValue::Bool(font.bold));
        }
        if let Some(align) = &look.title_align {
            self.set_property_of_node("palette", "window_title_align", AbstractValue::String(align.clone()));
        }
        let font = look.font.as_ref().map(|f| f.pixels().round());
        if let Some(size) = font {
            self.set_property_of_node("palette", "font_size_md", AbstractValue::Number(size));
            self.set_property_of_node("palette", "font_size_sm", AbstractValue::Number(size - 2.0));
        }
        let loaded = self.fonts.contains_key("system") || self.load_system_ui_font("system");
        if loaded {
            self.set_default_font("system");
        }
        !colors.is_empty() || font.is_some() || loaded
    }

    /// Loads the font of the desktop (see the crate `system_look`), named `name`: false when
    /// it isn't found or can't be read (a collection, .ttc, isn't).
    pub fn load_system_ui_font(&mut self, name: &str) -> bool {
        let file = look::system_look().font.as_ref().and_then(|f| f.file.as_ref());
        let bytes = file
            .filter(|f| !f.extension().is_some_and(|e| e.eq_ignore_ascii_case("ttc")))
            .and_then(|f| std::fs::read(f).ok());
        match bytes.and_then(|b| Some((macroquad::text::load_ttf_font_from_bytes(&b).ok()?, b))) {
            Some((font, bytes)) => {
                self.add_font(name.to_string(), font);
                self.remember_chars(name, &bytes);
                if let Some(family) = look::system_look().font.as_ref() {
                    self.font_families.insert(name.to_string(), family.family.clone());
                }
                true
            }
            None => false,
        }
    }

    #[inline(never)]
    pub fn palette_number(&self, name: &str, fallback: f32) -> f32 {
        self.get_number_property_of_node("palette", name, fallback)
    }

    #[inline(never)]
    pub fn palette_bool(&self, name: &str, fallback: bool) -> bool {
        self.get_bool_property_of_node("palette", name, fallback)
    }

    #[inline(never)]
    pub fn palette_string(&self, name: &str, fallback: String) -> String {
        self.get_string_property_of_node("palette", name, fallback)
    }

    /// Set a property of the node with string id `node_name` (see [`Self::set_prop_nid`]).
    #[inline(never)]
    pub fn set_property_of_node(
        &mut self,
        node_name: &str,
        property_name: &str,
        value: AbstractValue,
    ) -> bool {
        match self.arena.id_to_node_id.get(node_name) {
            Some(&nid) => self.set_prop_nid(nid, property_name, value),
            None => {
                self.warn_not_loaded(node_name, property_name);
                false
            }
        }
    }

    /// Give `node` a string property: what `rml!` writes for the `id` of a node.
    #[doc(hidden)]
    #[inline(never)]
    pub fn add_string_prop(&mut self, node: NodeId, name: &str, value: &str) {
        let id = self.add_property(Property::new(AbstractValue::String(value.to_string())));
        self.add_property_to_node(node, name, id);
    }

    /// Give `node` the properties of `props`, with these values: what `rml!` writes for the
    /// constant properties of a node, a table in the binary rather than code for each.
    #[doc(hidden)]
    #[inline(never)]
    pub fn add_literal_props(&mut self, node: NodeId, props: &[(&str, PropLiteral)]) {
        for &(name, value) in props {
            let value = match value {
                PropLiteral::Null => AbstractValue::Null,
                PropLiteral::Number(n) => AbstractValue::Number(n),
                PropLiteral::Bool(b) => AbstractValue::Bool(b),
                PropLiteral::Str(s) => AbstractValue::String(s.to_string()),
                PropLiteral::Color([r, g, b, a]) => AbstractValue::Color(Color::new(r, g, b, a)),
            };
            let id = self.add_property(Property::new(value));
            self.add_property_to_node(node, name, id);
        }
    }

    pub fn add_property(&mut self, property: Property) -> PropertyId {
        self.properties.insert(property)
    }

    /// Property `id`. Inside a binding, reading it makes it a dependency.
    pub fn get_property(&self, id: PropertyId) -> Option<&Property> {
        let property = self.properties.get(id);
        if property.is_some() {
            self.binds.track_prop(id);
        }
        property
    }

    /// Property `id`, to change its value without notifying anything: neither the bindings
    /// that read it nor the layout see the change ([`Self::set_prop_nid`] notifies them).
    pub fn get_property_mut(&mut self, id: PropertyId) -> Option<&mut Property> {
        self.properties.get_mut(id)
    }

    /// Remove a property with its binding and its watchers. The bindings that read it are
    /// evaluated again.
    pub fn remove_property(&mut self, id: PropertyId) {
        self.changes += 1;
        // Its node is unknown here: the whole tree is laid out again.
        self.mark_root_layout(layout::NEEDS_SUBTREE);
        self.binds.notify_prop(id, &mut self.jobs);
        self.properties.remove(id);
        self.watchers.remove(id);
        self.binds.forget_prop(id);
        self.animations.forget_prop(id);
    }

    /// The properties declared on node `id` in RML (`string theme: "dracula"`), not those
    /// the engine gives the nodes of its type: sorted by name. Empty for an unknown node.
    pub fn declared_properties(&self, id: &str) -> Vec<String> {
        let Some(node) = self.get_node_id(id).and_then(|nid| self.arena.get_node(nid)) else {
            return Vec::new();
        };
        let mut names: Vec<String> = (node.properties.names())
            .filter(|name| *name != "id" && !node.node_type.knows(name))
            .map(str::to_string)
            .collect();
        names.sort();
        names
    }

    pub fn get_property_by_name(&self, node_id: NodeId, name: &str) -> Option<&Property> {
        self.property_id(node_id, name)
            .and_then(|id| self.get_property(id))
    }

    pub fn get_property_by_name_mut(
        &mut self,
        node_id: NodeId,
        name: &str,
    ) -> Option<&mut Property> {
        if let Some(node) = self.arena.get_node(node_id) {
            if let Some(property_id) = node.get_property(name) {
                return self.get_property_mut(property_id);
            }
        }
        None
    }

    pub fn add_callback<F>(&mut self, callback: F) -> CallbackId
    where
        F: Fn(&mut RmlEngine) + Send + Sync + 'static,
    {
        // Generic only to store it: see `bind_property`.
        match Callback::new(callback) {
            Callback::Plain(f) => self.add_callback_plain(f),
            code => self.add_callback_code(code),
        }
    }

    /// Most of the callbacks: see `bind_property_plain`.
    #[inline(never)]
    fn add_callback_plain(&mut self, f: fn(&mut RmlEngine)) -> CallbackId {
        self.add_callback_code(Callback::Plain(f))
    }

    fn add_callback_code(&mut self, callback: Callback) -> CallbackId {
        let id = self.next_callback_id;
        self.next_callback_id += 1;
        self.callbacks.insert(id, callback);
        id
    }

    /// Call `callback_id` each time property `prop_id` changes (a watcher).
    pub fn bind_property_to_callback(&mut self, prop_id: PropertyId, callback_id: CallbackId) {
        // `entry` is `None` for a removed property: nothing to watch.
        if let Some(entry) = self.watchers.entry(prop_id) {
            entry.or_default().push(callback_id);
        }
    }

    /// Call `callback_id` each time property `property_name` of node `node_name` changes.
    /// The callback belongs to that node: it is freed with it.
    pub fn bind_node_property_to_callback(
        &mut self,
        node_name: &str,
        property_name: &str,
        callback_id: CallbackId,
    ) {
        let Some(&node_id) = self.arena.id_to_node_id.get(node_name) else {
            return;
        };
        if let Some(prop_id) = self
            .arena
            .get_node(node_id)
            .and_then(|n| n.get_property(property_name))
        {
            self.bind_property_to_callback(prop_id, callback_id);
            self.attach_callback(node_id, callback_id);
        }
    }

    /// Do the work queued by property changes until none is left: evaluate the bindings
    /// again, call the `on_<prop>_changed` watchers and signal handlers. A chain of bindings
    /// settles within a single call instead of advancing one level per frame.
    ///
    /// A binding is evaluated its sources first, once however many of its dependencies
    /// changed (see the `binding` module). The watchers and signal handlers run once the
    /// bindings have settled, in the order they were queued; a watcher queued N times runs N
    /// times (each signal emission is delivered). A binding loop is cut after
    /// `MAX_CALLBACK_PASSES` passes: what is still pending is kept for the next call, i.e.
    /// the next frame, and the loop is reported once on stderr with its path when bindings
    /// alone make it (see [`Self::binding_loop`]).
    pub fn run_callbacks(&mut self) {
        // The jobs of the last passes, to name the bindings of a loop: they take turns, so
        // the pending ones alone may be only part of it.
        const TRACED_PASSES: usize = 10;
        let mut traced: Vec<Job> = Vec::new();
        // The handlers queued, in their order, waiting for the bindings to settle.
        let mut handlers: Vec<Job> = Vec::new();
        for pass in 0..MAX_CALLBACK_PASSES {
            let mut jobs = std::mem::take(&mut self.jobs);
            handlers.extend(jobs.iter().filter(|job| matches!(job, Job::Callback(_))));
            jobs.retain(|job| matches!(job, Job::Binding(_)));
            if jobs.is_empty() {
                if handlers.is_empty() {
                    break;
                }
                // The bindings have settled: the handlers, in one pass. What they change is
                // settled in the next passes, before the handlers it queues.
                jobs = std::mem::take(&mut handlers);
            }
            if pass + TRACED_PASSES >= MAX_CALLBACK_PASSES && self.binding_loop.is_none() {
                traced.extend_from_slice(&jobs);
            }
            let wave = jobs.iter().filter(|job| matches!(job, Job::Binding(_))).count();
            self.binding_stats.wave(wave as u64);
            for job in jobs {
                match job {
                    Job::Callback(id) => {
                        if let Some(callback) = self.callbacks.get(&id).cloned() {
                            callback.call(self);
                        }
                    }
                    // Its sources first; skipped when brought up to date already, by a
                    // binding that read it.
                    Job::Binding(id) => self.update_binding(id),
                }
            }
        }
        if self.jobs.is_empty() && handlers.is_empty() {
            self.binds.clear_checks();
            return;
        }
        // Kept for the next frame, the handlers after the bindings.
        self.jobs.append(&mut handlers);
        if self.binding_loop.is_none() {
            traced.extend_from_slice(&self.jobs);
            let names = self.binding_names(&traced);
            let report = if let Some(cycle) = self.binding_cycle(&traced) {
                format!(
                    "binding loop: {cycle} still changing after {MAX_CALLBACK_PASSES} passes, \
                     deferred to the next frame"
                )
            } else if names.is_empty() {
                format!(
                    "binding loop: {} callbacks still pending after {} passes, deferred to the next frame",
                    self.jobs.len(),
                    MAX_CALLBACK_PASSES
                )
            } else {
                const SHOWN: usize = 8;
                let mut list = names
                    .iter()
                    .take(SHOWN)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ");
                if names.len() > SHOWN {
                    list.push_str(&format!(" and {} more", names.len() - SHOWN));
                }
                format!(
                    "binding loop: {list} still changing after {MAX_CALLBACK_PASSES} passes, \
                     deferred to the next frame"
                )
            };
            eprintln!("rml: {report}");
            self.binding_loop = Some(report);
        }
    }

    /// The first binding loop met by [`Self::run_callbacks`], if any: which properties kept
    /// changing.
    pub fn binding_loop(&self) -> Option<&str> {
        self.binding_loop.as_deref()
    }

    pub fn get_node_type(&self, node_id: &str) -> Option<ItemTypeEnum> {
        self.arena
            .get_node_by_id(node_id)
            .map(|node| node.node_type)
    }

    // Event system methods
    pub fn add_event_handler(
        &mut self,
        event_type: EventType,
        node_id_str: &str,
        callback_id: CallbackId,
    ) {
        if let Some(node_id) = self.get_node_id(node_id_str) {
            self.event_manager
                .add_event_handler(event_type, node_id, callback_id);
            self.attach_callback(node_id, callback_id);
        }
    }

    pub fn get_event_manager(&self) -> &EventManager {
        &self.event_manager
    }

    pub fn get_event_manager_mut(&mut self) -> &mut EventManager {
        &mut self.event_manager
    }

    /// Fire a Click event on `node_id_str`. Useful in tests to trigger `on_click` callbacks.
    pub fn fire_click_on_node(&mut self, node_id_str: &str) {
        if let Some(node_id) = self.get_node_id(node_id_str) {
            self.handle_system_event(&SystemEvent::Click {
                node_id,
                x: 0.0,
                y: 0.0,
                button: macroquad::prelude::MouseButton::Left,
            });
        }
    }

    /// Fire a Submit event on `node_id_str`. Useful in tests to trigger `on_submit` callbacks.
    pub fn fire_submit_on_node(&mut self, node_id_str: &str) {
        if let Some(node_id) = self.get_node_id(node_id_str) {
            self.handle_system_event(&SystemEvent::Submit { node_id });
        }
    }

    /// Set `focused` false on the focused TextEdits that `which` selects.
    fn unfocus_text_edits(&mut self, which: impl Fn(NodeId) -> bool) {
        let focused = names().focused;
        let inputs: Vec<NodeId> = (self.text_edits.iter().copied())
            .filter(|&input| which(input) && self.bool_of(input, focused, false))
            .collect();
        for input in inputs {
            self.set_prop_interned(input, focused, AbstractValue::Bool(false));
        }
    }

    /// Deliver input events to the nodes: hit-testing of the MouseAreas under the mouse
    /// (`set_mouse_position` / the mouse position read by `process_events`), MouseEnter /
    /// MouseLeave, button grabs, consumption, keyboard events to the focused node.
    /// Called by `process_events`; public so that tests and tools can inject events
    /// without a window.
    pub fn dispatch_events(&mut self, events: &[SystemEvent]) {
        let input = timing::Stopwatch::start();

        // The nodes under the mouse, found again when the mouse moved or something changed.
        let (mx, my) = self.event_manager.get_mouse_position();
        let key = ((mx.to_bits(), my.to_bits()), self.changes);
        if self.hovered_cache_key != Some(key) {
            self.hovered_cache = self.nodes_at(mx, my);
            self.hovered_cache_key = Some(key);
        }
        let hovered_nodes = self.hovered_cache.clone();
        let n = names();

        // The keyboard state the key handlers see (is_key_pressed, is_key_active).
        self.frame_keys_pressed.clear();
        self.frame_keys_down.clear();
        for event in events {
            match event {
                SystemEvent::KeyPressed { key, .. } => self.frame_keys_pressed.push(*key),
                SystemEvent::KeyDown { key, .. } => self.frame_keys_down.push(*key),
                _ => {}
            }
        }

        let focused_node = self.event_manager.get_focused_node();
        let mut current_hovered_nodes = Vec::new();
        self.current_event_consumed = false;
        input.add_to(&mut self.t_ev_input);
        let enter = timing::Stopwatch::start();

        // we will refine events before handling them
        // Some events can be consumed, some affects hovered only, mousearea only or focused only, and some are globals

        // Handle mouse events
        // check for enter event
        for node in hovered_nodes.clone() {
            current_hovered_nodes.push(node);
            if !self.event_manager.is_node_hovered(node) {
                // If the node is not hovered, we trigger MouseEnter
                self.handle_system_event(&SystemEvent::MouseEnter { node_id: node });
            }
            if let Some(consume) = self.value_of(node, n.consume_mouse_enter) {
                self.current_event_consumed = consume.to_bool().unwrap_or(false);
                if self.current_event_consumed {
                    break;
                }
            }
        }

        enter.add_to(&mut self.t_ev_enter);
        let dispatch = timing::Stopwatch::start();
        for event in events {
            match event {
                // global events
                SystemEvent::WindowResize { .. }
                | SystemEvent::WindowFocus { .. }
                | SystemEvent::WindowLostFocus { .. } => {
                    self.handle_system_event(event);
                }

                // key events
                SystemEvent::KeyUp {
                    node_id: _,
                    key,
                    mods,
                } => {
                    if let Some(node_id) = focused_node {
                        self.handle_system_event(&SystemEvent::KeyUp {
                            node_id,
                            key: *key,
                            mods: *mods,
                        });
                    }
                }
                SystemEvent::KeyDown {
                    node_id: _,
                    key,
                    mods,
                } => {
                    if let Some(node_id) = focused_node {
                        self.handle_system_event(&SystemEvent::KeyDown {
                            node_id,
                            key: *key,
                            mods: *mods,
                        });
                    }
                }
                SystemEvent::KeyPressed {
                    node_id: _,
                    key,
                    mods,
                } => {
                    self.check_focus();
                    if *key == macroquad::prelude::KeyCode::Tab && self.tab_pressed(*mods) {
                        continue;
                    }
                    // The node focused before the events, unless it has just lost the focus.
                    let focused_node = focused_node.filter(|_| self.event_manager.get_focused_node().is_some());
                    if let Some(node_id) = focused_node {
                        self.handle_system_event(&SystemEvent::KeyPressed {
                            node_id,
                            key: *key,
                            mods: *mods,
                        });
                    }
                }

                // Text typed: the TextEdit focused when it comes (a click of the same
                // frame may have moved the focus).
                SystemEvent::CharInput { node_id: _, ch } => {
                    if let Some(node_id) = self.focused_text_edit() {
                        self.handle_system_event(&SystemEvent::CharInput { node_id, ch: *ch });
                    }
                }
                SystemEvent::Submit { node_id: _ } => {
                    if let Some(node_id) = self.focused_text_edit() {
                        self.handle_system_event(&SystemEvent::Submit { node_id });
                    }
                }

                // mouse events
                SystemEvent::Click {
                    node_id: _,
                    x,
                    y,
                    button,
                } => {
                    // Unfocus the TextEdits before the click handlers. When a MouseArea is
                    // still dragging (`is_dragging`: the mouse was released outside of it), the
                    // focused TextEdit keeps the focus, and its selection.
                    // set_focused_node() unfocuses it if another one takes the focus.
                    let any_dragging = self
                        .mouse_areas
                        .iter()
                        .any(|&area| self.bool_of(area, n.is_dragging, false));
                    // A TextEdit pressed keeps the focus too (its selection may end outside).
                    let edit_held = self.edit_pressed();
                    self.unfocus_text_edits(|input| {
                        !(any_dragging && Some(input) == focused_node) && Some(input) != edit_held
                    });
                    if !any_dragging && edit_held.is_none() {
                        self.focus_node(None);
                    }

                    // The click goes to the hovered nodes that were pressed with this button:
                    // pressing on A then releasing on B clicks neither.
                    let pressed = self.take_pressed_nodes(*button);

                    // If any MouseArea was dragging, this is a drag-release, not a real click.
                    // Don't fire on_click on other nodes to prevent accidental button activations.
                    if !any_dragging {
                        for node in &hovered_nodes {
                            if !pressed.contains(node) {
                                continue;
                            }
                            self.handle_system_event(&SystemEvent::Click {
                                node_id: *node,
                                x: *x,
                                y: *y,
                                button: *button,
                            });
                            if self.consumes(*node, n.consume_mouse_click) {
                                break;
                            }
                        }
                    }

                    // After the click handlers: no MouseArea is dragging any more, so that the
                    // focus kept above is not kept at the next click.
                    let dragging: Vec<NodeId> = (self.mouse_areas.iter().copied())
                        .filter(|&area| self.bool_of(area, n.is_dragging, false))
                        .collect();
                    for area in dragging {
                        self.set_prop_interned(area, n.is_dragging, AbstractValue::Bool(false));
                    }
                    self.edit_presses_done();
                }
                SystemEvent::MouseDown {
                    node_id: _,
                    x,
                    y,
                    button,
                } => {
                    for node in &hovered_nodes {
                        // Buttons the node doesn't accept go through it (not consumed).
                        if !self.accepts_button(*node, *button) {
                            continue;
                        }
                        self.handle_system_event(&SystemEvent::MouseDown {
                            node_id: *node,
                            x: *x,
                            y: *y,
                            button: *button,
                        });
                        self.event_manager.pressed_nodes.push((*button, *node));
                        if self.consumes(*node, n.consume_mouse_down) {
                            break;
                        }
                    }
                }
                SystemEvent::MouseUp {
                    node_id: _,
                    x,
                    y,
                    button,
                } => {
                    let mut delivered: Vec<NodeId> = Vec::new();
                    for node in &hovered_nodes {
                        if !self.accepts_button(*node, *button) {
                            continue;
                        }
                        self.handle_system_event(&SystemEvent::MouseUp {
                            node_id: *node,
                            x: *x,
                            y: *y,
                            button: *button,
                        });
                        delivered.push(*node);
                        if self.consumes(*node, n.consume_mouse_up) {
                            break;
                        }
                    }
                    // Nodes pressed with this button also get the release when the mouse
                    // left them meanwhile (end of a drag outside the node).
                    let grabbers: Vec<NodeId> = self
                        .event_manager
                        .pressed_nodes
                        .iter()
                        .filter(|(b, n)| b == button && !delivered.contains(n))
                        .map(|(_, n)| *n)
                        .collect();
                    for node in grabbers {
                        self.handle_system_event(&SystemEvent::MouseUp {
                            node_id: node,
                            x: *x,
                            y: *y,
                            button: *button,
                        });
                    }
                }
                SystemEvent::MouseMove {
                    node_id: _,
                    x,
                    y,
                    delta_x,
                    delta_y,
                } => {
                    // Nodes holding a pressed button first (they follow a drag outside of
                    // themselves), then the hovered nodes.
                    let mut targets: Vec<NodeId> = Vec::new();
                    for (_, n) in &self.event_manager.pressed_nodes {
                        if !targets.contains(n) {
                            targets.push(*n);
                        }
                    }
                    for n in &hovered_nodes {
                        if !targets.contains(n) {
                            targets.push(*n);
                        }
                    }
                    for node in targets {
                        self.handle_system_event(&SystemEvent::MouseMove {
                            node_id: node,
                            x: *x,
                            y: *y,
                            delta_x: *delta_x,
                            delta_y: *delta_y,
                        });
                        if self.consumes(node, n.consume_mouse_move) {
                            break;
                        }
                    }
                }
                SystemEvent::MouseWheel {
                    node_id: _,
                    delta_x,
                    delta_y,
                } => {
                    // Only the nodes under the mouse: scrolling one list must not scroll
                    // every other list.
                    for node in &hovered_nodes {
                        self.handle_system_event(&SystemEvent::MouseWheel {
                            node_id: *node,
                            delta_x: *delta_x,
                            delta_y: *delta_y,
                        });
                        // A TextEdit that scrolled keeps the wheel.
                        if self.take_edit_wheel() || self.consumes(*node, n.consume_mouse_wheel) {
                            break;
                        }
                    }
                }
                _ => {}
            }
        }

        self.edit_skip_return = false;
        dispatch.add_to(&mut self.t_ev_events);

        // Check for nodes that are no longer hovered
        let previously_hovered_nodes = self.event_manager.hovered_nodes.clone();
        self.current_event_consumed = false;

        for &node_id in &previously_hovered_nodes {
            if !current_hovered_nodes.contains(&node_id) {
                // If the node was previously hovered but is no longer, trigger MouseLeave
                self.handle_system_event(&SystemEvent::MouseLeave { node_id });
            }
            if let Some(consume) = self.value_of(node_id, n.consume_mouse_leave) {
                self.current_event_consumed = consume.to_bool().unwrap_or(false);
                if self.current_event_consumed {
                    break;
                }
            }
        }

        // Update hovered nodes
        self.event_manager.hovered_nodes = current_hovered_nodes;
    }

    /// Set the mouse position used by `dispatch_events` (normally read from macroquad by
    /// `process_events`).
    pub fn set_mouse_position(&mut self, x: f32, y: f32) {
        self.event_manager.set_mouse_position(x, y);
    }

    pub fn process_events(&mut self) -> Vec<SystemEvent> {
        let input = timing::Stopwatch::start();
        self.now = macroquad::prelude::get_time();
        if !self.has_window {
            // The widths given before are measured now.
            self.has_window = true;
            self.fonts_changed();
        }

        // Update from macroquad input
        let events = self.event_manager.update_from_macroquad();
        input.add_to(&mut self.t_ev_input);

        // Mouse, keyboard and window events → node handlers.
        self.dispatch_events(&events);

        let callbacks = timing::Stopwatch::start();

        // What the threads wrote, emitted and finished.
        self.poll_threads();

        // Run any property change callbacks that might have been triggered by a property set
        self.run_callbacks();

        self.advance_animations(self.now);

        // Process Timer tick callbacks
        let dt = macroquad::prelude::get_frame_time();
        let now = macroquad::prelude::get_time();
        // Index loop re-reading the list: a tick callback may remove nodes (which drops and
        // shifts entries) or create Timers, so a snapshot of the list could hold stale ids.
        let mut tick_idx = 0;
        while tick_idx < self.tick_callbacks.len() {
            let (node_id, cb_id) = self.tick_callbacks[tick_idx];
            tick_idx += 1;
            let running = self
                .get_property_by_name(node_id, "running")
                .map(|p| p.value.to_bool().unwrap_or(true))
                .unwrap_or(true);
            if !running {
                continue;
            }

            let interval = self
                .get_property_by_name(node_id, "interval")
                .map(|p| p.value.to_number().unwrap_or(0.0))
                .unwrap_or(0.0);

            let should_fire = if interval <= 0.0 {
                true
            } else {
                let last = self.timer_last_fired.get(&node_id).copied().unwrap_or(0.0);
                now - last >= interval as f64
            };

            if should_fire {
                if interval > 0.0 {
                    self.timer_last_fired.insert(node_id, now);
                }
                if let Some(prop) = self.get_property_by_name_mut(node_id, "frame_time") {
                    prop.set(AbstractValue::Number(dt));
                }
                if let Some(cb) = self.callbacks.get(&cb_id).cloned() {
                    cb.call(self);
                }
                self.run_callbacks();
            }
        }

        callbacks.add_to(&mut self.t_ev_callbacks);
        events
    }

    /// The focused node when it is an enabled TextEdit: the one that gets the text typed
    /// (CharInput, Submit). The text typed while no TextEdit has the focus is dropped.
    fn focused_text_edit(&self) -> Option<NodeId> {
        self.event_manager.get_focused_node().filter(|&id| {
            self.get_node(id)
                .is_some_and(|n| n.node_type == ItemTypeEnum::TextEdit)
                && self.is_node_enabled(id)
        })
    }

    /// Mouse buttons a node reacts to (`accepted_buttons: left | right`, `all`; default
    /// `left`): MouseDown / MouseUp / Click of other buttons are neither delivered to it nor
    /// consumed by it.
    fn accepts_button(&self, nid: NodeId, button: macroquad::prelude::MouseButton) -> bool {
        use macroquad::prelude::MouseButton;
        let name = match button {
            MouseButton::Left => "left",
            MouseButton::Right => "right",
            MouseButton::Middle => "middle",
            _ => return false,
        };
        let spec = self.str_of(nid, names().accepted_buttons);
        (spec.as_deref().unwrap_or("left"))
            .split(|c: char| c == '_' || c == '|' || c == ',' || c.is_whitespace())
            .any(|t| t == name || t == "all")
    }

    /// Whether `node` stops the event, so that the nodes below don't get it: its `consume_*`
    /// flag, or [`Self::consumed_by_default`] when it has none. Recorded in
    /// `current_event_consumed`.
    fn consumes(&mut self, node: NodeId, flag: PropName) -> bool {
        self.current_event_consumed = match self.value_of(node, flag) {
            Some(consume) => consume.to_bool().unwrap_or(false),
            None => self.consumed_by_default(node, flag),
        };
        self.current_event_consumed
    }

    /// As in QML, the MouseArea on top takes the presses, releases and clicks of the buttons
    /// it accepts: the nodes below don't get them. It lets them through with
    /// `consume_mouse_down: false` (the release and the click too, unless `consume_mouse_up`
    /// or `consume_mouse_click` say otherwise). An area for the wheel or the hovering only
    /// declares `accepted_buttons: none`. Other events, and other nodes (TextEdit), go
    /// through.
    fn consumed_by_default(&self, node: NodeId, flag: PropName) -> bool {
        let n = names();
        let is_mouse_area = self
            .get_node(node)
            .is_some_and(|node| node.node_type == ItemTypeEnum::MouseArea);
        if flag == n.consume_mouse_down {
            is_mouse_area
        } else if flag == n.consume_mouse_up || flag == n.consume_mouse_click {
            match self.value_of(node, n.consume_mouse_down) {
                Some(down) => down.to_bool().unwrap_or(false),
                None => is_mouse_area,
            }
        } else {
            false
        }
    }

    /// Remove and return the nodes pressed with `button`.
    fn take_pressed_nodes(&mut self, button: macroquad::prelude::MouseButton) -> Vec<NodeId> {
        let mut taken = Vec::new();
        self.event_manager.pressed_nodes.retain(|(b, n)| {
            if *b == button {
                taken.push(*n);
                false
            } else {
                true
            }
        });
        taken
    }

    fn handle_system_event(&mut self, event: &SystemEvent) {
        let event_type = event.event_type();
        let mut callbacks_with_event = Vec::new();

        match event {
            // node related events
            SystemEvent::MouseWheel { node_id, .. }
            | SystemEvent::MouseMove { node_id, .. }
            | SystemEvent::MouseDown { node_id, .. }
            | SystemEvent::MouseUp { node_id, .. }
            | SystemEvent::Click { node_id, .. }
            | SystemEvent::MouseEnter { node_id }
            | SystemEvent::MouseLeave { node_id }
            | SystemEvent::KeyDown { node_id, .. }
            | SystemEvent::KeyUp { node_id, .. }
            | SystemEvent::KeyPressed { node_id, .. }
            | SystemEvent::Submit { node_id }
            | SystemEvent::CharInput { node_id, .. } => {
                // A TextEdit edits its text first.
                if !self.edit_event(*node_id, event) {
                    return;
                }
                let handlers = self
                    .event_manager
                    .get_handlers_for_node(*node_id, &event_type);
                for handler in handlers {
                    callbacks_with_event.push((handler.callback_id, event.clone()));
                }
            }
            // globals events
            SystemEvent::WindowResize { .. }
            | SystemEvent::WindowFocus { .. }
            | SystemEvent::WindowLostFocus { .. } => {
                let handlers = self.event_manager.get_handlers_for_event(&event_type);
                for handler in handlers {
                    callbacks_with_event.push((handler.callback_id, event.clone()));
                }
            }
        }

        // Execute callbacks immediately with their specific event (at the difference of other events that are processed in process_events)
        for (callback_id, event) in callbacks_with_event {
            if let Some(callback) = self.callbacks.get(&callback_id).cloned() {
                // Set the specific event for this callback
                self.current_event = Some(event);
                callback.call(self);
                // Clear immediately after callback execution
                self.current_event = None;
            }
        }
    }

    pub fn get_mouse_position(&self) -> (f32, f32) {
        self.event_manager.get_mouse_position()
    }

    /// The font `name`, for the `font` of the texts. Its bold and italic faces are those
    /// given by [`Self::add_font_face`], else those of its family on the system
    /// ([`Self::set_font_family`]), else a bold drawn thicker and no italic.
    pub fn add_font(&mut self, name: String, font: macroquad::text::Font) {
        // Another font: not the faces of the one before.
        let faces = format!("{name}:");
        self.fonts.retain(|key, _| !key.starts_with(&faces));
        self.faces_missing.retain(|key| !key.starts_with(&faces));
        self.font_families.remove(&name);
        #[cfg(feature = "system")]
        self.font_chars.retain(|key, _| *key != name && !key.starts_with(&faces));
        self.fonts.insert(name, font);
        self.fonts_changed();
    }

    /// The font `name` from the bytes of its file (TrueType, OpenType), as [`Self::add_font`];
    /// with the feature `system`, the characters it lacks are drawn with a font of last
    /// resort. False when the bytes are not a font.
    pub fn add_font_bytes(&mut self, name: &str, bytes: &[u8]) -> bool {
        let Ok(font) = macroquad::text::load_ttf_font_from_bytes(bytes) else {
            return false;
        };
        self.add_font(name.to_string(), font);
        self.remember_chars(name, bytes);
        true
    }

    /// The fonts (loaded, by their names) that draw what the font of a text lacks, before
    /// those found on the system (feature `system`).
    pub fn set_fallback_fonts(&mut self, names: &[&str]) {
        self.fallback_fonts = names.iter().map(|n| n.to_string()).collect();
        self.fallback_by_char.clear();
        self.fonts_changed();
    }

    /// Keep the characters of the font `name`, from its `bytes` (feature `system`).
    fn remember_chars(&mut self, name: &str, bytes: &[u8]) {
        #[cfg(feature = "system")]
        if let Some(chars) = system::CharSet::of(bytes) {
            self.font_chars.insert(name.to_string(), std::sync::Arc::new(chars));
        }
        let _ = (name, bytes);
    }

    /// The font that draws `ch` for a text of the font `face` ("": the default one), when
    /// `face` lacks it: one of the application's fonts of last resort that has it, else one
    /// of the system (loaded the first time). None: `face` has it, or its characters are not
    /// known (a font given without its bytes), or none has it (feature `system`).
    pub(crate) fn fallback_face(&mut self, face: &str, ch: char) -> Option<String> {
        #[cfg(feature = "system")]
        {
            if ch.is_whitespace() || ch.is_control() {
                return None;
            }
            let face = if face.is_empty() { self.default_font.as_deref().unwrap_or_default() } else { face };
            if self.font_chars.get(face).is_none_or(|chars| chars.contains(ch)) {
                return None;
            }
            if let Some(found) = self.fallback_by_char.get(&ch) {
                return found.clone();
            }
            let given = self.fallback_fonts.iter().find(|name| self.font_chars.get(*name).is_some_and(|c| c.contains(ch))).cloned();
            let found = given.or_else(|| {
                let file = system::fallback_file(ch)?;
                let key = format!("fallback:{}", file.display());
                if !self.fonts.contains_key(&key) {
                    let bytes = std::fs::read(&file).ok()?;
                    let font = macroquad::text::load_ttf_font_from_bytes(&bytes).ok()?;
                    // Not `fonts_changed`: only the texts that lack it are measured with it.
                    self.fonts.insert(key.clone(), font);
                    self.remember_chars(&key, &bytes);
                }
                Some(key)
            });
            self.fallback_by_char.insert(ch, found.clone());
            found
        }
        #[cfg(not(feature = "system"))]
        {
            let _ = (face, ch);
            None
        }
    }

    /// The `bold` and/or `italic` face of the font `name` (see [`Self::add_font`]).
    pub fn add_font_face(&mut self, name: &str, bold: bool, italic: bool, font: macroquad::text::Font) {
        self.fonts.insert(face_key(name, bold, italic), font);
        self.fonts_changed();
    }

    /// The font `name` is of `family` (a family of the system, `sans-serif`…): its bold and
    /// italic faces are looked for there when a text wants them (feature `system`).
    pub fn set_font_family(&mut self, name: &str, family: &str) {
        self.font_families.insert(name.to_string(), family.to_string());
        let faces = format!("{name}:");
        self.faces_missing.retain(|key| !key.starts_with(&faces));
        self.fonts_changed();
    }

    /// The font a text of `font` ("": the default one) draws with in `bold`, in `italic`: the
    /// name of its face, loaded from the system the first time; and whether the bold is to be
    /// drawn, the font having no bold face (its regular one then).
    pub(crate) fn font_face(&mut self, font: &str, bold: bool, italic: bool) -> (String, bool) {
        if !bold && !italic {
            return (font.to_string(), false);
        }
        let base = if font.is_empty() { self.default_font.clone().unwrap_or_default() } else { font.to_string() };
        // Bold and italic, else italic drawn bold.
        let wanted = if bold && italic { vec![(true, true), (false, true)] } else { vec![(bold, italic)] };
        for (b, i) in wanted {
            let key = face_key(&base, b, i);
            if self.fonts.contains_key(&key) || self.load_face(&base, &key, b, i) {
                return (key, bold && !b);
            }
        }
        (font.to_string(), bold)
    }

    /// Load the face `key` of the font `base` from its family on the system, once.
    fn load_face(&mut self, base: &str, key: &str, bold: bool, italic: bool) -> bool {
        if self.faces_missing.contains(key) {
            return false;
        }
        #[cfg(feature = "system")]
        if let Some(family) = self.font_families.get(base) {
            // The file of the regular face again: a variable font, of which macroquad draws
            // only the default instance (the regular one): not a face.
            let regular = system::font_file(family);
            let bytes = system::font_file_styled(family, bold, italic)
                .filter(|f| Some(f) != regular.as_ref())
                .filter(|f| !f.extension().is_some_and(|e| e.eq_ignore_ascii_case("ttc")))
                .and_then(|f| std::fs::read(f).ok());
            if let Some((font, bytes)) = bytes.and_then(|b| Some((macroquad::text::load_ttf_font_from_bytes(&b).ok()?, b))) {
                // Not `fonts_changed`: only the texts of this face are measured with it.
                self.fonts.insert(key.to_string(), font);
                self.remember_chars(key, &bytes);
                return true;
            }
        }
        let _ = (base, bold, italic);
        self.faces_missing.insert(key.to_string());
        false
    }

    pub fn add_font_nearest(&mut self, name: String, mut font: macroquad::text::Font) {
        font.set_filter(macroquad::miniquad::FilterMode::Nearest);
        self.fonts.insert(name, font);
        self.fonts_changed();
    }

    /// The width of `text` on one line, as the `implicit_width` of a Text with this `font`
    /// ("": the default one) and size. A binding that reads it follows the fonts. 0 before
    /// the first `process_events` (no window to measure with yet).
    pub fn text_width(&self, text: &str, font: &str, font_size: f32) -> f32 {
        self.binds.track_name(FONTS);
        if text.is_empty() || !self.has_window {
            return 0.0;
        }
        let size = (font_size * self.text_scale) as u16;
        macroquad::text::measure_text(text, self.get_effective_font(font), size, 1.0).width
    }

    /// Draw the texts `scale` times their `font_size` (1: as given), as a larger or smaller
    /// font chosen by the user: they are measured again, the bindings on
    /// [`Self::text_width`] follow.
    pub fn set_text_scale(&mut self, scale: f32) {
        let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
        if scale != self.text_scale {
            self.text_scale = scale;
            self.fonts_changed();
        }
    }

    pub fn text_scale(&self) -> f32 {
        self.text_scale
    }

    /// The texts are measured again at the next layout.
    fn fonts_changed(&mut self) {
        self.fonts_generation = self.fonts_generation.wrapping_add(1);
        self.binds.notify_name(FONTS, &mut self.jobs);
        self.changes += 1;
        self.mark_root_layout(layout::NEEDS_SUBTREE);
    }

    pub fn set_fonts_filter_nearest(&mut self) {
        for font in self.fonts.values_mut() {
            font.set_filter(macroquad::miniquad::FilterMode::Nearest);
        }
    }

    /// Set the global fallback font used when a node has no explicit `font` property.
    /// Whether a font named `name` was added ([`Self::add_font`]).
    pub fn has_font(&self, name: &str) -> bool {
        self.fonts.contains_key(name)
    }

    pub fn set_default_font(&mut self, name: &str) {
        self.default_font = Some(name.to_string());
        self.fonts_changed();
    }

    pub fn get_font(&self, name: &str) -> Option<&macroquad::text::Font> {
        self.fonts.get(name)
    }

    /// Returns the font for `node_font_name`, falling back to the global default font when
    /// `node_font_name` is empty.
    pub fn get_effective_font(&self, node_font_name: &str) -> Option<&macroquad::text::Font> {
        if !node_font_name.is_empty() {
            self.fonts.get(node_font_name)
        } else {
            self.default_font
                .as_deref()
                .and_then(|name| self.fonts.get(name))
        }
    }

    pub fn add_texture(&mut self, name: String, texture: macroquad::texture::Texture2D) {
        self.textures.insert(name, texture);
    }

    pub fn get_texture(&self, name: &str) -> Option<&macroquad::texture::Texture2D> {
        self.textures.get(name)
    }

    /// The icon `name` of the system (`document-save`, `edit-delete`…, see [`system`]) at
    /// `size` pixels, tinted with `tint` if given: the name of its texture, for the `source`
    /// of a Texture; "" when there is none. Each is made once.
    ///
    /// Without the feature `system`: always "".
    pub fn icon(&mut self, name: &str, size: f32, tint: Option<Color>) -> String {
        self.binds.track_name(ICONS);
        #[cfg(feature = "system")]
        {
            if name.is_empty() || size < 1.0 {
                return String::new();
            }
            let px = size.round() as u32;
            let theme = system::icon_theme();
            let key = format!("icon:{theme}:{name}:{px}:{}", tint.map(color::color_to_hex).unwrap_or_default());
            if self.textures.contains_key(&key) {
                return key;
            }
            if let Some(texture) = system::icon_texture(name, px, tint) {
                self.add_texture(key.clone(), texture);
                return key;
            }
        }
        let _ = (name, size, tint);
        String::new()
    }

    /// Use the icon theme `theme` (see [`system::icon_themes`]; "": that of the desktop): the
    /// icons shown change. Without the feature `system`: nothing.
    pub fn set_icon_theme(&mut self, theme: &str) {
        #[cfg(feature = "system")]
        {
            system::set_icon_theme((!theme.is_empty()).then_some(theme));
            self.icons_changed();
        }
        let _ = theme;
    }

    /// The icons are made again where they are shown.
    #[cfg(feature = "system")]
    fn icons_changed(&mut self) {
        self.textures.retain(|name, _| !name.starts_with("icon:"));
        self.binds.notify_name(ICONS, &mut self.jobs);
        self.changes += 1;
    }

    /// Add an icon of the application, an SVG or PNG file (`include_bytes!("logo.svg")`), for
    /// the component Icon, the `icon` of Button and BorderlessWindow…: found by `name` before
    /// those of the system. Without the feature `system`: nothing.
    pub fn add_icon(&mut self, name: &str, file: &[u8]) {
        #[cfg(feature = "system")]
        {
            system::add_icon(name, file);
            self.icons_changed();
        }
        let _ = (name, file);
    }

    /// Give the window the icon `name` (see [`Self::icon`]), in the task bar and the window
    /// switcher: false when there is none. BorderlessWindow does it with its `icon`. Needs the
    /// features `system` and `borderless`; only on X11 for now (see [`window::set_icon`]).
    pub fn set_window_icon(&mut self, name: &str) -> bool {
        #[cfg(feature = "system")]
        {
            let mut images: Vec<(u32, u32, Vec<u8>)> = Vec::new();
            for size in [16, 24, 32, 48, 64, 128] {
                if let Some(icon) = system::icon_pixels(name, size, None) {
                    let (w, h) = (u32::from(icon.width), u32::from(icon.height));
                    if !images.iter().any(|image| (image.0, image.1) == (w, h)) {
                        images.push((w, h, icon.rgba));
                    }
                }
            }
            if !images.is_empty() {
                window::set_icon(images);
                return true;
            }
        }
        let _ = name;
        false
    }

    /// Load the font of the system for `family` (`sans-serif`, `monospace`, a family name),
    /// named `name` for the `font` of the texts: false when there is none, or without the
    /// feature `system`.
    pub fn load_system_font(&mut self, name: &str, family: &str) -> bool {
        #[cfg(feature = "system")]
        {
            if let Some(bytes) = system::font_bytes(family) {
                if !self.add_font_bytes(name, &bytes) {
                    return false;
                }
                self.font_families.insert(name.to_string(), family.to_string());
                return true;
            }
        }
        let _ = (name, family);
        false
    }
}

/// The name of the `bold`, `italic` face of the font `name`.
fn face_key(name: &str, bold: bool, italic: bool) -> String {
    let style = match (bold, italic) {
        (true, true) => "bold-italic",
        (true, false) => "bold",
        _ => "italic",
    };
    format!("{name}:{style}")
}

impl Drop for RmlEngine {
    /// The threads of the ThreadRunners are cancelled: none keeps running for nothing.
    fn drop(&mut self) {
        for state in self.threads.values() {
            state.cancel(&self.hub);
        }
    }
}

/// The value of a constant property written in RML ([`RmlEngine::add_literal_props`]).
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub enum PropLiteral {
    Null,
    Number(f32),
    Bool(bool),
    Str(&'static str),
    Color([f32; 4]),
}

pub mod prelude {
    pub use macroquad::prelude::*;
    pub use std::collections::HashMap;

    pub use super::{
        chart,
        darker_color,
        decompose_color_string,
        emit,
        get_key_event,
        // model methods are on RmlEngine: attach_model_fns, model_push, model_remove, model_get, model_iter
        get_mouse_event_pos,
        get_mouse_wheel_delta_x,
        get_mouse_wheel_delta_y,
        i18n::system_language,
        invert_color,
        lighter_color,
        parse_color,
        rgb,
        rgba,
        today,
        system_preset,
        AbstractValue,
        Easing,
        EventType,
        ItemTypeEnum,
        KeyMods,
        NodeId,
        Property,
        RmlEngine,
        RmlTableModel,
        RmlProxy,
        IntoSortKey,
        SortKey,
        SystemEvent,
        ThreadJob,
        SharedProp,
        SharedModel,
        ThreadResult,
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use macroquad::color::{BLACK, WHITE};

    #[test]
    fn a_bold_without_its_face_is_drawn() {
        let mut engine = RmlEngine::new();
        // No font: no face found, the bold drawn, no italic.
        assert_eq!(engine.font_face("", false, false), (String::new(), false));
        assert_eq!(engine.font_face("ui", true, false), ("ui".to_string(), true));
        assert_eq!(engine.font_face("ui", false, true), ("ui".to_string(), false));
        assert!(engine.faces_missing.contains("ui:bold"));
    }

    #[test]
    fn declared_properties_leave_out_those_of_the_type() {
        let mut engine = RmlEngine::new();
        let nid = engine.create_node("s".to_string(), ItemTypeEnum::Node).unwrap();
        engine.create_property(nid, "theme", AbstractValue::String("dracula".into()));
        engine.create_property(nid, "font_size", AbstractValue::Number(14.0));
        engine.create_property(nid, "id", AbstractValue::String("s".into()));
        engine.create_property(nid, "opacity", AbstractValue::Number(1.0));
        assert_eq!(engine.declared_properties("s"), ["font_size", "theme"]);
        assert!(engine.declared_properties("missing").is_empty());
    }

    #[test]
    fn create_node_gives_the_default_properties() {
        let mut engine = RmlEngine::new();
        engine
            .create_node("t".to_string(), ItemTypeEnum::Text)
            .unwrap();
        assert_eq!(
            engine.get_string_property_of_node("t", "node_name", String::new()),
            "Text"
        );
        assert_eq!(
            engine.get_string_property_of_node("t", "node_id", String::new()),
            "t"
        );
        assert_eq!(
            engine.get_color_property_of_node("t", "color", BLACK),
            WHITE
        );
        assert!(engine.get_bool_property_of_node("t", "visible", false));
        assert_eq!(
            engine.get_number_property_of_node("t", "font_size", 0.0),
            16.0
        );
        assert_eq!(
            engine.get_string_property_of_node("t", "rendering", String::new()),
            "smooth"
        );
        // Not a Rectangle property.
        assert_eq!(
            engine.get_number_property_of_node("t", "border_width", -1.0),
            -1.0
        );
    }
    /// A list of lines, which can be changed.
    struct Lines(Vec<String>);

    impl RmlTableModel for Lines {
        fn row_count(&self) -> usize {
            self.0.len()
        }
        fn col_count(&self) -> usize {
            1
        }
        fn data(&self, row: usize, _: usize, _: &str) -> AbstractValue {
            AbstractValue::String(self.0[row].clone())
        }
        fn set_data(&mut self, row: usize, _: usize, _: &str, value: AbstractValue) -> bool {
            self.0[row] = value.to_string();
            true
        }
        fn insert_row(&mut self, at: usize, roles: &[(&str, AbstractValue)]) -> bool {
            self.0.insert(at, roles.first().map(|(_, v)| v.to_string()).unwrap_or_default());
            true
        }
        fn remove_row(&mut self, row: usize) -> bool {
            self.0.remove(row);
            true
        }
    }

    #[test]
    fn the_changes_of_a_model_are_known() {
        let mut engine = RmlEngine::new();
        engine.attach_table_model("m", Box::new(Lines(vec!["a".into(), "b".into()])));
        let start = engine.model_generation("m");
        let text = |s: &str| [("text", AbstractValue::String(s.into()))];
        engine.model_insert_row("m", &text("c"));
        assert!(engine.model_insert_row_at("m", 1, &text("x")));
        engine.model_remove_row("m", 0);
        engine.model_rows_changed("m", 1, 2);
        assert_eq!(
            engine.model_changes_since("m", start),
            Some(vec![
                ModelChange::Inserted { at: 2, count: 1 },
                ModelChange::Inserted { at: 1, count: 1 },
                ModelChange::Removed { at: 0, count: 1 },
                ModelChange::Changed { at: 1, count: 2 },
            ])
        );
        let rows: Vec<String> = (0..engine.model_row_count("m")).map(|r| engine.model_get_cell("m", r, 0, "text").to_string()).collect();
        assert_eq!(rows, ["x", "b", "c"]);
        // Attached again: everything to read again.
        let now = engine.model_generation("m");
        engine.attach_table_model("m", Box::new(Lines(vec![])));
        assert_eq!(engine.model_changes_since("m", now), Some(vec![ModelChange::Reset]));
        assert_eq!(engine.model_changes_since("m", start), None);
    }

    #[test]
    fn the_changes_of_a_shared_model_are_known() {
        let mut engine = RmlEngine::new();
        engine.attach_shared_model("s", Lines(vec!["a".into()]));
        let start = engine.model_generation("s");
        let shared = engine.shared_model("s");
        let text = |s: &str| [("text", AbstractValue::String(s.into()))];
        std::thread::spawn(move || {
            shared.add(&text("b"));
            shared.insert(0, &text("z"));
            shared.remove(1);
            shared.set(0, "text", AbstractValue::String("y".into()));
        })
        .join()
        .unwrap();
        engine.poll_threads();
        assert_eq!(
            engine.model_changes_since("s", start),
            Some(vec![
                ModelChange::Inserted { at: 1, count: 1 },
                ModelChange::Inserted { at: 0, count: 1 },
                ModelChange::Removed { at: 1, count: 1 },
                ModelChange::Changed { at: 0, count: 1 },
            ])
        );
        assert_eq!(engine.model_row_count("s"), 2);
    }

    /// A model of `rows` rows and 7 columns.
    struct Grid(usize);

    impl RmlTableModel for Grid {
        fn row_count(&self) -> usize {
            self.0
        }
        fn col_count(&self) -> usize {
            7
        }
        fn data(&self, _: usize, _: usize, _: &str) -> AbstractValue {
            AbstractValue::Null
        }
    }

    #[test]
    fn a_grid_shows_its_model_attached_again_as_a_grid_from_its_start() {
        let mut engine = RmlEngine::new();
        let grid = engine.create_node("g".to_string(), ItemTypeEnum::Node).unwrap();
        for name in ["_total_rows", "_total_cols", "scroll_x", "scroll_y"] {
            let property = engine.add_property(Property::new(AbstractValue::Number(0.0)));
            engine.add_property_to_node(grid, name, property);
        }
        engine.register_virtual_grid("g", "m", "pool", 2, 2, 100.0, 24.0);
        engine.attach_table_model("m", Box::new(Grid(3)));
        engine.virtual_grid_scroll("g", 50.0, 30.0);
        engine.set_property_of_node("g", "scroll_y", AbstractValue::Number(30.0));

        engine.attach_table_model("m", Box::new(Grid(5)));
        let number = |name| engine.get_number_property_of_node("g", name, -1.0);
        assert_eq!((number("_total_rows"), number("_total_cols")), (5.0, 7.0));
        assert_eq!((number("scroll_x"), number("scroll_y")), (0.0, 0.0));
    }

    #[test]
    fn a_cell_notified_refreshes_the_grids_even_in_a_row_inserted() {
        let mut engine = RmlEngine::new();
        let grid = engine.create_node("g".to_string(), ItemTypeEnum::Node).unwrap();
        let property = engine.add_property(Property::new(AbstractValue::Number(0.0)));
        engine.add_property_to_node(grid, "_total_rows", property);
        engine.register_virtual_grid("g", "m", "pool", 2, 2, 100.0, 24.0);
        engine.attach_table_model("m", Box::new(Grid(3)));
        // As after an insertion, which adds one key and not one per column.
        engine.models.get_mut("m").unwrap().keys.truncate(15);
        engine.set_property_of_node("g", "_total_rows", AbstractValue::Number(0.0));
        engine.model_notify_cell("m", 2, 6);
        assert_eq!(engine.get_number_property_of_node("g", "_total_rows", -1.0), 3.0);
    }
}
