//! Animated properties (`animate width: 200` in RML): when such a property gets a new
//! value, from its binding or from a setter, it goes there over a duration instead of at
//! once. While it goes, the property holds the value shown: what reads it follows.
//!
//! The values a node is created with are not animated: the animations start with the changes
//! that come after its first layout.

use crate::names::PropName;
use crate::{AbstractValue, NodeId, PropertyId, RmlEngine};
use macroquad::color::Color;
use slotmap::SecondaryMap;

/// How an animation progresses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Easing {
    Linear,
    /// Starts slowly.
    EaseIn,
    /// Ends slowly.
    #[default]
    EaseOut,
    EaseInOut,
}

impl Easing {
    /// The part of the way done, from the part `t` of the time elapsed (both 0 to 1).
    fn at(self, t: f32) -> f32 {
        match self {
            Easing::Linear => t,
            Easing::EaseIn => t * t * t,
            Easing::EaseOut => 1.0 - (1.0 - t).powi(3),
            Easing::EaseInOut if t < 0.5 => 4.0 * t * t * t,
            Easing::EaseInOut => 1.0 - (2.0 - 2.0 * t).powi(3) / 2.0,
        }
    }
}

/// A property declared animated.
struct Animation {
    node: NodeId,
    name: PropName,
    /// Milliseconds.
    duration: f32,
    easing: Easing,
    /// Its node was laid out since the declaration.
    ready: bool,
    run: Option<Run>,
}

/// A property going to a new value.
struct Run {
    from: AbstractValue,
    to: AbstractValue,
    /// When it started (s, [`RmlEngine::now`]).
    start: f64,
}

/// The animated properties of the engine.
pub(crate) struct Animations {
    enabled: bool,
    declared: SecondaryMap<PropertyId, Animation>,
    /// Declared since the last layout.
    new: Vec<PropertyId>,
    running: Vec<PropertyId>,
}

impl Animations {
    pub(crate) fn new(enabled: bool) -> Self {
        Animations { enabled, declared: SecondaryMap::new(), new: Vec::new(), running: Vec::new() }
    }

    pub(crate) fn forget_prop(&mut self, id: PropertyId) {
        self.declared.remove(id);
    }

    /// The values set from now on are animated, for the properties declared until now.
    pub(crate) fn layout_done(&mut self) {
        for id in self.new.drain(..) {
            if let Some(animation) = self.declared.get_mut(id) {
                animation.ready = true;
            }
        }
    }

    /// Property `id`, which is `current`, is given `value`: whether an animation takes it
    /// there, and whether that changes where it goes. `None`: to be set at once.
    pub(crate) fn go(&mut self, id: PropertyId, current: &AbstractValue, value: &AbstractValue, now: f64) -> Option<bool> {
        let animation = self.declared.get_mut(id)?;
        let goal = animation.run.as_ref().map_or(current, |run| &run.to);
        if goal == value {
            return Some(false);
        }
        let animated = self.enabled && animation.ready && animation.duration > 0.0;
        if !animated || between(current, value, 0.0).is_none() {
            animation.run = None;
            return None;
        }
        if animation.run.is_none() {
            self.running.push(id);
        }
        animation.run = Some(Run { from: current.clone(), to: value.clone(), start: now });
        Some(true)
    }
}

/// The value at the part `t` of the way from `from` to `to`, for two numbers or two colors.
fn between(from: &AbstractValue, to: &AbstractValue, t: f32) -> Option<AbstractValue> {
    let mix = |a: f32, b: f32| a + (b - a) * t;
    match (from, to) {
        (AbstractValue::Number(a), AbstractValue::Number(b)) => Some(AbstractValue::Number(mix(*a, *b))),
        (AbstractValue::Color(a), AbstractValue::Color(b)) => {
            Some(AbstractValue::Color(Color::new(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b), mix(a.a, b.a))))
        }
        _ => None,
    }
}

impl RmlEngine {
    /// Animate property `name` of `node` (`animate name: duration easing` in RML): its next
    /// values are reached over `duration` milliseconds. 0: at once.
    pub fn animate_property(&mut self, node: NodeId, name: &str, duration: f32, easing: Easing) {
        let Some(id) = self.arena.get_node(node).and_then(|n| n.get_property(name)) else {
            return;
        };
        let name = PropName::intern(name);
        self.animations.declared.insert(id, Animation { node, name, duration, easing, ready: false, run: None });
        self.animations.new.push(id);
    }

    /// Turn the animations on or off (on at first, off under a test driver, see
    /// [`crate::drive`]). Off, every property gets its value at once.
    pub fn set_animations_enabled(&mut self, enabled: bool) {
        self.animations.enabled = enabled;
    }

    pub fn animations_enabled(&self) -> bool {
        self.animations.enabled
    }

    /// Whether a property is on its way to a new value.
    pub fn is_animating(&self) -> bool {
        !self.animations.running.is_empty()
    }

    /// Move the running animations to the time `now` (s), then run what follows them. Called
    /// at each frame by [`Self::process_events`]; by a test without a window.
    pub fn advance_animations(&mut self, now: f64) {
        self.now = now;
        if self.animations.running.is_empty() {
            return;
        }
        for id in std::mem::take(&mut self.animations.running) {
            let enabled = self.animations.enabled;
            let Some(animation) = self.animations.declared.get_mut(id) else {
                continue;
            };
            let Some(run) = &animation.run else {
                continue;
            };
            let elapsed = (now - run.start) * 1000.0 / f64::from(animation.duration);
            let (node, name) = (animation.node, animation.name);
            let value = if enabled && elapsed < 1.0 {
                self.animations.running.push(id);
                between(&run.from, &run.to, animation.easing.at(elapsed.max(0.0) as f32))
            } else {
                animation.run.take().map(|run| run.to)
            };
            if let Some(value) = value {
                self.write_property(node, name, id, value);
            }
        }
        self.run_callbacks();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ItemTypeEnum;

    /// A root with a box whose `width` (10) is animated over 100 ms, linearly, laid out.
    fn engine() -> (RmlEngine, NodeId) {
        let mut engine = RmlEngine::new();
        let root = engine.create_node("root".into(), ItemTypeEnum::Node).unwrap();
        let node = engine.create_node("box".into(), ItemTypeEnum::Rectangle).unwrap();
        engine.add_child(root, node);
        engine.animate_property(node, "width", 100.0, Easing::Linear);
        set(&mut engine, "width", 10.0);
        engine.layout((100.0, 100.0));
        (engine, node)
    }

    fn set(engine: &mut RmlEngine, name: &str, value: f32) -> bool {
        engine.set_property_of_node("box", name, AbstractValue::Number(value))
    }

    fn width(engine: &RmlEngine) -> f32 {
        engine.get_number_property_of_node("box", "width", -1.0)
    }

    #[test]
    fn a_value_is_reached_over_the_duration() {
        let (mut engine, _) = engine();
        // Set before the first layout: at once.
        assert_eq!(width(&engine), 10.0);
        assert!(set(&mut engine, "width", 20.0));
        assert!(!set(&mut engine, "width", 20.0), "already on its way");
        assert_eq!(width(&engine), 10.0);
        engine.advance_animations(0.05);
        assert_eq!(width(&engine), 15.0);
        // Another value on the way: from where it is, over the whole duration.
        set(&mut engine, "width", 5.0);
        engine.advance_animations(0.10);
        assert_eq!(width(&engine), 10.0);
        engine.advance_animations(0.16);
        assert_eq!(width(&engine), 5.0);
        assert!(!engine.is_animating());
        // Back to the value shown: it stays there.
        set(&mut engine, "width", 15.0);
        engine.advance_animations(0.21);
        assert_eq!(width(&engine), 10.0);
        set(&mut engine, "width", 10.0);
        engine.advance_animations(1.0);
        assert_eq!(width(&engine), 10.0);
        // The other properties are not animated.
        set(&mut engine, "height", 7.0);
        assert_eq!(engine.get_number_property_of_node("box", "height", 0.0), 7.0);
    }

    #[test]
    fn without_animations_a_value_is_set_at_once() {
        let (mut engine, node) = engine();
        set(&mut engine, "width", 20.0);
        engine.advance_animations(0.05);
        engine.set_animations_enabled(false);
        engine.advance_animations(0.06);
        assert_eq!(width(&engine), 20.0, "ended");
        set(&mut engine, "width", 30.0);
        assert_eq!(width(&engine), 30.0);
        // A node removed on the way.
        engine.set_animations_enabled(true);
        set(&mut engine, "width", 40.0);
        engine.remove_node(node);
        engine.advance_animations(0.1);
        assert!(!engine.is_animating());
        assert!(engine.animations.declared.is_empty());
    }

    #[test]
    fn easings_go_from_0_to_1() {
        for easing in [Easing::Linear, Easing::EaseIn, Easing::EaseOut, Easing::EaseInOut] {
            assert_eq!((easing.at(0.0), easing.at(1.0)), (0.0, 1.0), "{easing:?}");
            let steps: Vec<f32> = (0..=20).map(|i| easing.at(i as f32 / 20.0)).collect();
            assert!(steps.windows(2).all(|w| w[0] < w[1]), "{easing:?}: {steps:?}");
        }
        assert!(Easing::EaseIn.at(0.5) < 0.5 && Easing::EaseOut.at(0.5) > 0.5);
        assert_eq!(Easing::EaseInOut.at(0.5), 0.5);
    }
}
