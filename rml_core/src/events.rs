use macroquad::input::utils::{register_input_subscriber, repeat_all_miniquad_input};
use macroquad::miniquad::{self, KeyMods};
use macroquad::prelude::*;
use slotmap::SecondaryMap;
use std::collections::HashSet;
use std::sync::Mutex;
use crate::{CallbackId, NodeId};

#[derive(Debug, Clone, PartialEq)]
pub enum SystemEvent {
    // Mouse events
    MouseMove { node_id: NodeId, x: f32, y: f32, delta_x: f32, delta_y: f32 },
    MouseWheel { node_id: NodeId, delta_x: f32, delta_y: f32 },
    MouseEnter { node_id: NodeId },
    MouseLeave { node_id: NodeId },
    MouseDown { node_id: NodeId, button: MouseButton, x: f32, y: f32 },
    MouseUp { node_id: NodeId, button: MouseButton, x: f32, y: f32 },
    Click { node_id: NodeId, button: MouseButton, x: f32, y: f32 },
    
    // Window events
    WindowResize { node_id: NodeId, width: f32, height: f32 },
    WindowFocus { node_id: NodeId },
    WindowLostFocus { node_id: NodeId },

    // Keyboard events. `mods`: the modifiers held when the key went down (KeyUp: when it
    // went up).
    KeyDown { node_id: NodeId, key: KeyCode, mods: KeyMods },
    KeyUp { node_id: NodeId, key: KeyCode, mods: KeyMods },
    KeyPressed { node_id: NodeId, key: KeyCode, mods: KeyMods },

    // TextInput events
    Submit { node_id: NodeId },
    CharInput { node_id: NodeId, ch: char },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EventType {
    KeyDown,
    KeyUp,
    KeyPressed,
    MouseDown,
    MouseUp,
    MouseMove,
    MouseWheel,
    MouseEnter,
    MouseLeave,
    Click,
    WindowResize,
    WindowFocus,
    WindowLostFocus,
    Submit,
    CharInput,
}

impl EventType {
    /// Events of the window, given to all their handlers whatever their node.
    pub fn is_window_event(self) -> bool {
        matches!(self, EventType::WindowResize | EventType::WindowFocus | EventType::WindowLostFocus)
    }
}

impl SystemEvent {
    pub fn event_type(&self) -> EventType {
        match self {
            SystemEvent::KeyDown { .. } => EventType::KeyDown,
            SystemEvent::KeyUp { .. } => EventType::KeyUp,
            SystemEvent::KeyPressed { .. } => EventType::KeyPressed,
            SystemEvent::Submit { .. } => EventType::Submit,
            SystemEvent::CharInput { .. } => EventType::CharInput,
            SystemEvent::MouseDown { .. } => EventType::MouseDown,
            SystemEvent::MouseUp { .. } => EventType::MouseUp,
            SystemEvent::MouseMove { .. } => EventType::MouseMove,
            SystemEvent::MouseWheel { .. } => EventType::MouseWheel,
            SystemEvent::MouseEnter { .. } => EventType::MouseEnter,
            SystemEvent::MouseLeave { .. } => EventType::MouseLeave,
            SystemEvent::Click { .. } => EventType::Click,
            SystemEvent::WindowResize { .. } => EventType::WindowResize,
            SystemEvent::WindowFocus { .. } => EventType::WindowFocus,
            SystemEvent::WindowLostFocus { .. } => EventType::WindowLostFocus,
        }
    }
}

#[derive(Debug, Clone)]
pub struct EventHandler {
    pub callback_id: CallbackId,
    pub event_type: EventType,
    pub node_id: NodeId,
}

#[derive(Debug, Default)]
pub struct EventManager {
    /// The handlers of each node, in the order they were added.
    handlers: SecondaryMap<NodeId, Vec<EventHandler>>,
    /// The handlers of the window events, in the order they were added.
    window_handlers: Vec<EventHandler>,
    
    // Current mouse state
    mouse_position: (f32, f32),
    previous_mouse_position: (f32, f32),
    mouse_buttons_pressed: HashSet<MouseButton>,
    
    // Nodes currently under mouse cursor
    pub hovered_nodes: Vec<NodeId>,

    // Nodes that received a MouseDown, per button, until the button is released: they get
    // the MouseUp even if the mouse left them, the mouse moves meanwhile (grab), and they
    // are the only candidates for the Click.
    pub pressed_nodes: Vec<(MouseButton, NodeId)>,
    
    // Focused node for keyboard events
    focused_node: Option<NodeId>,
    
    // Window state
    window_size: (f32, f32),

    // Macroquad input subscriber giving the keys and characters with their modifiers
    // (registered at the first frame).
    input_subscriber: Option<usize>,
}

/// The key presses and the characters of a frame, in order, each with the modifiers held
/// when it came: a Ctrl+A pressed and released within one frame is still a Ctrl+A.
#[derive(Default)]
struct FrameKeys {
    presses: Vec<(KeyCode, KeyMods)>,
    chars: Vec<(char, KeyMods)>,
}

impl miniquad::EventHandler for FrameKeys {
    fn update(&mut self) {}
    fn draw(&mut self) {}
    fn key_down_event(&mut self, key: KeyCode, mods: KeyMods, repeat: bool) {
        if !repeat {
            self.presses.push((key, mods));
        }
    }
    fn char_event(&mut self, ch: char, mods: KeyMods, _repeat: bool) {
        self.chars.push((ch, mods));
    }
}

/// The event of a character typed: Enter submits; a character typed with Ctrl is a
/// shortcut, not text (unless with Alt too: AltGr is Ctrl+Alt on Windows).
fn text_event(ch: char, mods: KeyMods) -> Option<SystemEvent> {
    if ch == '\r' || ch == '\n' {
        Some(SystemEvent::Submit { node_id: NodeId::default() })
    } else if !ch.is_control() && !(mods.ctrl && !mods.alt) {
        Some(SystemEvent::CharInput { node_id: NodeId::default(), ch })
    } else {
        None
    }
}

/// Input subscribers of the dropped event managers: macroquad can't remove one, so the next
/// event manager takes it over instead of registering another.
static FREE_SUBSCRIBERS: Mutex<Vec<usize>> = Mutex::new(Vec::new());

impl Drop for EventManager {
    fn drop(&mut self) {
        if let (Some(id), Ok(mut free)) = (self.input_subscriber.take(), FREE_SUBSCRIBERS.lock()) {
            free.push(id);
        }
    }
}

impl EventManager {
    pub fn new() -> Self {
        Self {
            handlers: SecondaryMap::new(),
            window_handlers: Vec::new(),
            mouse_position: (0.0, 0.0),
            previous_mouse_position: (0.0, 0.0),
            mouse_buttons_pressed: HashSet::new(),
            hovered_nodes: Vec::new(),
            pressed_nodes: Vec::new(),
            focused_node: None,
            window_size: (800.0, 600.0),
            input_subscriber: None,
        }
    }

    fn input_subscriber(&mut self) -> usize {
        if let Some(id) = self.input_subscriber {
            return id;
        }
        let reused = FREE_SUBSCRIBERS.lock().ok().and_then(|mut free| free.pop());
        let id = match reused {
            Some(id) => {
                // Without the input that came since its event manager was dropped.
                repeat_all_miniquad_input(&mut FrameKeys::default(), id);
                id
            }
            None => register_input_subscriber(),
        };
        self.input_subscriber = Some(id);
        id
    }
    
    pub fn add_event_handler(&mut self, event_type: EventType, node_id: NodeId, callback_id: CallbackId) {
        let handler = EventHandler {
            callback_id,
            event_type,
            node_id,
        };
        if event_type.is_window_event() {
            self.window_handlers.push(handler.clone());
        }
        if let Some(handlers) = self.handlers.entry(node_id) {
            handlers.or_default().push(handler);
        }
    }

    /// Forget the handlers of a removed node.
    pub fn remove_handlers(&mut self, node_id: NodeId) {
        if self.handlers.remove(node_id).is_some_and(|handlers| {
            handlers.iter().any(|h| h.event_type.is_window_event())
        }) {
            self.window_handlers.retain(|h| h.node_id != node_id);
        }
    }
    
    pub fn set_focused_node(&mut self, node_id: Option<NodeId>) {
        self.focused_node = node_id;
    }
    
    pub fn get_focused_node(&self) -> Option<NodeId> {
        self.focused_node
    }
    
    pub fn get_mouse_position(&self) -> (f32, f32) {
        self.mouse_position
    }

    pub fn set_mouse_position(&mut self, x: f32, y: f32) {
        self.previous_mouse_position = self.mouse_position;
        self.mouse_position = (x, y);
    }
    
    pub fn is_mouse_button_down(&self, button: MouseButton) -> bool {
        self.mouse_buttons_pressed.contains(&button)
    }
    
    pub fn is_node_hovered(&self, node_id: NodeId) -> bool {
        self.hovered_nodes.contains(&node_id)
    }

    pub fn get_handlers_for_node(&self, node_id: NodeId, event_type: &EventType) -> Vec<&EventHandler> {
        self.handlers
            .get(node_id)
            .map(|handlers| handlers.iter().filter(|h| h.event_type == *event_type).collect())
            .unwrap_or_default()
    }

    /// The handlers of an event type, whatever their node: for a window event
    /// (`WindowResize`, `WindowFocus`, `WindowLostFocus`) in the order they were added,
    /// otherwise grouped by node.
    pub fn get_handlers_for_event(&self, event_type: &EventType) -> Vec<&EventHandler> {
        if event_type.is_window_event() {
            self.window_handlers.iter().filter(|h| h.event_type == *event_type).collect()
        } else {
            self.handlers.values().flatten().filter(|h| h.event_type == *event_type).collect()
        }
    }
    
    // Update internal state based on macroquad input
    pub fn update_from_macroquad(&mut self) -> Vec<SystemEvent> {
        let mut events = Vec::new();
        
        // Update mouse position
        self.previous_mouse_position = self.mouse_position;
        self.mouse_position = mouse_position();
        
        let delta_x = self.mouse_position.0 - self.previous_mouse_position.0;
        let delta_y = self.mouse_position.1 - self.previous_mouse_position.1;
        
        if delta_x != 0.0 || delta_y != 0.0 {
            events.push(SystemEvent::MouseMove {
                node_id: NodeId::default(), // Placeholder, should be set based on hovered nodes
                x: self.mouse_position.0,
                y: self.mouse_position.1,
                delta_x,
                delta_y,
            });
        }
        
        // Check mouse buttons
        for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
            if is_mouse_button_pressed(button) {
                self.mouse_buttons_pressed.insert(button);
                events.push(SystemEvent::MouseDown {
                    node_id: NodeId::default(), // Placeholder, should be set based on hovered nodes
                    button,
                    x: self.mouse_position.0,
                    y: self.mouse_position.1,
                });
            }
            
            if is_mouse_button_released(button) {
                self.mouse_buttons_pressed.remove(&button);
                events.push(SystemEvent::MouseUp {
                    node_id: NodeId::default(), // Placeholder, should be set based on hovered nodes
                    button,
                    x: self.mouse_position.0,
                    y: self.mouse_position.1,
                });
                
                // Generate click event
                events.push(SystemEvent::Click {
                    node_id: NodeId::default(), // Placeholder, should be set based on hovered nodes
                    button,
                    x: self.mouse_position.0,
                    y: self.mouse_position.1,
                });
            }
        }
        
        // Check mouse wheel
        let (wheel_x, wheel_y) = mouse_wheel();
        if wheel_x != 0.0 || wheel_y != 0.0 {
            events.push(SystemEvent::MouseWheel { node_id: NodeId::default(), delta_x: wheel_x, delta_y: wheel_y });
        }
        
        // Keyboard: the presses and the characters of the frame, in order, with the
        // modifiers held at each.
        let mut keys = FrameKeys::default();
        repeat_all_miniquad_input(&mut keys, self.input_subscriber());
        // The characters come from `keys`; macroquad's queue is emptied, not to grow.
        while get_char_pressed().is_some() {}
        let held = KeyMods {
            shift: is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift),
            ctrl: is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl),
            alt: is_key_down(KeyCode::LeftAlt) || is_key_down(KeyCode::RightAlt),
            logo: is_key_down(KeyCode::LeftSuper) || is_key_down(KeyCode::RightSuper),
        };
        // A key pressed in this frame has the modifiers of its press, a key held since
        // before those held now.
        let mods_of = |key: KeyCode| {
            keys.presses.iter().rev().find(|(k, _)| *k == key).map_or(held, |(_, m)| *m)
        };
        for &(key, mods) in &keys.presses {
            events.push(SystemEvent::KeyPressed { node_id: NodeId::default(), key, mods });
        }
        // A key pressed and released within the frame was down too.
        let mut down: Vec<KeyCode> = get_keys_down().into_iter().collect();
        for &(key, _) in &keys.presses {
            if !down.contains(&key) {
                down.push(key);
            }
        }
        for key in down {
            events.push(SystemEvent::KeyDown { node_id: NodeId::default(), key, mods: mods_of(key) });
        }
        for key in get_keys_released() {
            events.push(SystemEvent::KeyUp { node_id: NodeId::default(), key, mods: held });
        }

        // Text typed, for the focused TextInput.
        events.extend(keys.chars.into_iter().filter_map(|(ch, mods)| text_event(ch, mods)));
        
        // Check window resize
        let current_size = (screen_width(), screen_height());
        if current_size != self.window_size {
            self.window_size = current_size;
            events.push(SystemEvent::WindowResize {
                node_id: NodeId::default(), 
                width: current_size.0,
                height: current_size.1,
            });
        }
        
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters_typed_with_ctrl_are_shortcuts() {
        let mods = |ctrl, alt| KeyMods { ctrl, alt, ..Default::default() };
        let ch = |c| Some(SystemEvent::CharInput { node_id: NodeId::default(), ch: c });
        assert_eq!(text_event('a', mods(false, false)), ch('a'));
        // Ctrl+A: select all, not an 'a'.
        assert_eq!(text_event('a', mods(true, false)), None);
        // AltGr+0 on Windows (Ctrl+Alt): the '@' of a French keyboard.
        assert_eq!(text_event('@', mods(true, true)), ch('@'));
        assert_eq!(text_event('\r', mods(false, false)), Some(SystemEvent::Submit { node_id: NodeId::default() }));
        assert_eq!(text_event('\u{8}', mods(false, false)), None);
    }
}
