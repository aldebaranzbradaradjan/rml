//! Property bindings, with their dependencies found at run time.
//!
//! A binding computes the value of one property, its target. While it is evaluated, the
//! engine records what it reads: property values, the children or the properties of a
//! node, and the string ids it looked up without finding a node. The binding is evaluated
//! again when one of these changes. The dependencies are those of the code that actually
//! ran: the functions it calls, `childrens[i]`, the branch taken, nodes created later.
//!
//! The order (push-pull): a change queues the bindings that read it ("dirty") and marks,
//! without evaluating anything, those that read their targets, and so on ("to check"). A
//! binding is then brought up to date its sources first: the bindings it read last time that
//! are dirty or to check are brought up to date before it, and it is evaluated only if it is
//! dirty by then. A binding never sees a source of the old value and another of the new one
//! (`a` changed with `b`, read through a binding), and is evaluated once. A source read for
//! the first time (a branch not taken before) is brought up to date after the evaluation,
//! and the binding evaluated again before its target is written if it changed. Not covered:
//! what a model gives (`model_track`), read through no property.
//!
//! The handlers (`on_x_changed`, signals) run once the bindings have settled: they see the
//! properties up to date, never halfway through a change. What they write is a new change,
//! settled before the next handlers.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

use slotmap::{SecondaryMap, SlotMap};

use crate::{AbstractValue, CallbackId, NodeId, PropName, Property, PropertyId, RmlEngine};

slotmap::new_key_type! {
    /// Id of a property binding. The id of a removed binding resolves to nothing.
    pub struct BindingId;
}

type BindingFn = Arc<dyn Eval>;

/// The code of a binding. A trait of its own rather than `dyn Fn`: the table of a `dyn Fn`
/// also holds `call_mut` and `call_once`, a copy of each closure that is never called, and
/// `rml!` makes a closure per binding.
pub(crate) trait Eval: Send + Sync {
    fn eval(&self, engine: &mut RmlEngine) -> AbstractValue;
}

impl<F: Fn(&mut RmlEngine) -> AbstractValue + Send + Sync> Eval for F {
    fn eval(&self, engine: &mut RmlEngine) -> AbstractValue {
        self(engine)
    }
}

/// Something a binding read during its last evaluation.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum Dep {
    /// The value of a property: it changes, or the property is removed.
    Prop(PropertyId),
    /// A node: its children or its set of properties change, or it is removed.
    Node(NodeId),
    /// A string id that matched no node: a node with this id is created.
    Name(Box<str>),
}

struct Binding {
    node: NodeId,
    name: PropName,
    target: PropertyId,
    eval: BindingFn,
    /// What the last evaluation read, sorted and without duplicates.
    deps: Vec<Dep>,
    /// Bumped when the binding subscribes again. A subscription made for an older epoch is
    /// stale: it is dropped when met instead of being searched for and removed.
    epoch: u32,
    /// Subscribe again after the next evaluation even if `deps` don't change (a name list
    /// it was in has been consumed).
    resubscribe: bool,
    /// Waiting in the job queue (a binding is queued at most once): something it read
    /// changed, it is to be evaluated again ("dirty").
    queued: bool,
    /// Something one of its sources read changed: a source may change, this binding with it
    /// ("to check"). Evaluated once its sources are up to date, if one of them changed.
    check: bool,
    /// Its sources being brought up to date (a binding loop when met again).
    visiting: bool,
}

/// Work queued by changes, done by [`RmlEngine::run_callbacks`].
#[derive(Clone, Copy, Debug)]
pub(crate) enum Job {
    /// A callback watching a property (`on_<prop>_changed`, signal handler).
    Callback(CallbackId),
    /// A binding to evaluate again.
    Binding(BindingId),
}

type Subscription = (BindingId, u32);

/// The bindings of an engine and who read what.
#[derive(Default)]
pub(crate) struct Bindings {
    store: SlotMap<BindingId, Binding>,
    /// The binding of each bound property (at most one).
    by_target: SecondaryMap<PropertyId, BindingId>,
    // Reverse index of the dependencies. Stale subscriptions are dropped lazily: when the
    // list is walked, or before it grows.
    on_prop: SecondaryMap<PropertyId, Vec<Subscription>>,
    on_node: SecondaryMap<NodeId, Vec<Subscription>>,
    on_name: HashMap<Box<str>, Vec<Subscription>, foldhash::fast::RandomState>,
    /// Reads recorded by the bindings being evaluated: one frame per evaluation, nested
    /// when a binding creates nodes whose bindings evaluate in turn.
    frames: RefCell<Vec<Vec<Dep>>>,
    depth: Cell<u32>,
    /// The bindings marked "to check", cleared once the queue is empty.
    checked: Vec<BindingId>,
}

fn is_live(store: &SlotMap<BindingId, Binding>, (id, epoch): Subscription) -> bool {
    store.get(id).is_some_and(|binding| binding.epoch == epoch)
}

fn subscribe(subs: &mut Vec<Subscription>, sub: Subscription, store: &SlotMap<BindingId, Binding>) {
    // Drop the stale subscriptions before the list grows: its length stays proportional
    // to its live subscriptions.
    if subs.len() == subs.capacity() && subs.len() >= 4 {
        subs.retain(|&s| is_live(store, s));
    }
    subs.push(sub);
}

/// Queue the live bindings of `subs`, dropping the stale subscriptions.
fn queue(subs: &mut Vec<Subscription>, store: &mut SlotMap<BindingId, Binding>, jobs: &mut Vec<Job>) {
    subs.retain(|&(id, epoch)| match store.get_mut(id) {
        Some(binding) if binding.epoch == epoch => {
            if !binding.queued {
                binding.queued = true;
                jobs.push(Job::Binding(id));
            }
            true
        }
        _ => false,
    });
}

impl Bindings {
    pub(crate) fn len(&self) -> usize {
        self.store.len()
    }

    // ── Recording reads (called from the engine's `&self` accessors) ────────────────

    #[inline]
    pub(crate) fn track_prop(&self, id: PropertyId) {
        if self.depth.get() > 0 {
            self.record(Dep::Prop(id));
        }
    }

    #[inline]
    pub(crate) fn track_node(&self, id: NodeId) {
        if self.depth.get() > 0 {
            self.record(Dep::Node(id));
        }
    }

    /// Whether binding `id` is still there.
    pub(crate) fn contains(&self, id: BindingId) -> bool {
        self.store.contains_key(id)
    }

    /// Whether a binding is being evaluated.
    pub(crate) fn evaluating(&self) -> bool {
        self.depth.get() > 0
    }

    pub(crate) fn track_name(&self, name: &str) {
        if self.depth.get() > 0 {
            self.record(Dep::Name(name.into()));
        }
    }

    fn record(&self, dep: Dep) {
        if let Some(frame) = self.frames.borrow_mut().last_mut() {
            frame.push(dep);
        }
    }

    /// Start recording reads (a frame of their own: those of a caller are kept apart).
    pub(crate) fn begin(&self) {
        self.frames.borrow_mut().push(Vec::new());
        self.depth.set(self.depth.get() + 1);
    }

    pub(crate) fn end(&self) -> Vec<Dep> {
        self.depth.set(self.depth.get() - 1);
        self.frames.borrow_mut().pop().unwrap_or_default()
    }

    // ── Notifications (queue the bindings that read what changed) ──────────────────

    pub(crate) fn notify_prop(&mut self, id: PropertyId, jobs: &mut Vec<Job>) {
        let start = jobs.len();
        if let Some(subs) = self.on_prop.get_mut(id) {
            queue(subs, &mut self.store, jobs);
        }
        self.mark_downstream(&jobs[start..]);
    }

    pub(crate) fn notify_node(&mut self, id: NodeId, jobs: &mut Vec<Job>) {
        let start = jobs.len();
        if let Some(subs) = self.on_node.get_mut(id) {
            queue(subs, &mut self.store, jobs);
        }
        self.mark_downstream(&jobs[start..]);
    }

    /// The bindings of `queued`, just queued, may change their targets: those that read them
    /// are "to check", and those that read these in turn. Stops at a binding marked already
    /// (its own were marked with it). Nothing is evaluated.
    fn mark_downstream(&mut self, queued: &[Job]) {
        let Self { store, on_prop, checked, .. } = self;
        let mut targets: Vec<PropertyId> = (queued.iter())
            .filter_map(|job| match job {
                Job::Binding(id) => store.get(*id).map(|b| b.target),
                Job::Callback(_) => None,
            })
            .collect();
        while let Some(target) = targets.pop() {
            let Some(subs) = on_prop.get(target) else { continue };
            for &(id, epoch) in subs {
                match store.get_mut(id) {
                    Some(binding) if binding.epoch == epoch && !binding.queued && !binding.check => {
                        binding.check = true;
                        checked.push(id);
                        targets.push(binding.target);
                    }
                    _ => {}
                }
            }
        }
    }

    /// The bindings "to check" that none of their sources changed: up to date.
    pub(crate) fn clear_checks(&mut self) {
        for id in std::mem::take(&mut self.checked) {
            if let Some(binding) = self.store.get_mut(id) {
                binding.check = false;
            }
        }
    }


    /// Whether some binding waits for a node id to appear.
    pub(crate) fn waits_for_names(&self) -> bool {
        !self.on_name.is_empty()
    }

    /// A node called `name` was created. The list is consumed: the bindings it wakes
    /// subscribe again after their evaluation.
    pub(crate) fn notify_name(&mut self, name: &str, jobs: &mut Vec<Job>) {
        let Some(subs) = self.on_name.remove(name) else {
            return;
        };
        let start = jobs.len();
        for (id, epoch) in subs {
            if let Some(binding) = self.store.get_mut(id).filter(|b| b.epoch == epoch) {
                binding.resubscribe = true;
                if !binding.queued {
                    binding.queued = true;
                    jobs.push(Job::Binding(id));
                }
            }
        }
        self.mark_downstream(&jobs[start..]);
    }

    // ── Removal ─────────────────────────────────────────────────────────────────────

    fn remove(&mut self, id: BindingId) {
        // Its subscriptions become stale and are dropped when met.
        if let Some(binding) = self.store.remove(id) {
            if self.by_target.get(binding.target) == Some(&id) {
                self.by_target.remove(binding.target);
            }
        }
    }

    /// A property is gone: drop its binding and the list of the bindings that read it.
    pub(crate) fn forget_prop(&mut self, id: PropertyId) {
        if let Some(binding) = self.by_target.remove(id) {
            self.store.remove(binding);
        }
        self.on_prop.remove(id);
    }

    /// A node is gone: drop the list of the bindings that read it.
    pub(crate) fn forget_node(&mut self, id: NodeId) {
        self.on_node.remove(id);
    }

    /// Record what an evaluation of binding `id` read.
    fn set_deps(&mut self, id: BindingId, deps: Vec<Dep>) {
        let epoch = match self.store.get_mut(id) {
            Some(binding) if binding.resubscribe || binding.deps != deps => {
                binding.resubscribe = false;
                binding.epoch = binding.epoch.wrapping_add(1);
                binding.deps = deps;
                binding.epoch
            }
            _ => return,
        };
        // The old subscriptions are stale now: subscribe to everything again.
        let Self { store, on_prop, on_node, on_name, .. } = self;
        let store = &*store;
        let sub = (id, epoch);
        for dep in &store[id].deps {
            match dep {
                Dep::Prop(prop) => {
                    if let Some(entry) = on_prop.entry(*prop) {
                        subscribe(entry.or_default(), sub, store);
                    }
                }
                Dep::Node(node) => {
                    if let Some(entry) = on_node.entry(*node) {
                        subscribe(entry.or_default(), sub, store);
                    }
                }
                Dep::Name(name) => match on_name.get_mut(&**name) {
                    Some(subs) => subscribe(subs, sub, store),
                    None => {
                        on_name.insert(name.clone(), vec![sub]);
                    }
                },
            }
        }
    }
}

impl RmlEngine {
    /// Bind property `name` of `node` to `f`: the property takes the value of `f` now, and
    /// again whenever something `f` read changes (another property, the children of a
    /// node, a node created with an id `f` looked for). Replaces the property's previous
    /// binding; creates the property if the node doesn't have it.
    ///
    /// Returns `None` (and binds nothing) if `node` doesn't exist.
    pub fn bind_property<F>(&mut self, node: NodeId, name: &str, f: F) -> Option<BindingId>
    where
        F: Fn(&mut RmlEngine) -> AbstractValue + Send + Sync + 'static,
    {
        // Generic only to box `f`: the work is done once in the binary, not once per
        // binding of the application (the macro emits a closure per binding). A `Box` of a
        // closure that captures nothing doesn't allocate: the `Arc` is made in shared code.
        self.bind_property_dyn(node, name, Box::new(f))
    }

    fn bind_property_dyn(
        &mut self,
        node: NodeId,
        name: &str,
        eval: Box<dyn Eval>,
    ) -> Option<BindingId> {
        let target = match self.arena.get_node(node)?.get_property(name) {
            Some(target) => target,
            None => {
                let target = self.add_property(Property::new(AbstractValue::Null));
                self.add_property_to_node(node, name, target);
                target
            }
        };
        if let Some(&old) = self.binds.by_target.get(target) {
            self.binds.remove(old);
        }
        let id = self.binds.store.insert(Binding {
            node,
            name: PropName::intern(name),
            target,
            eval: Arc::from(eval),
            deps: Vec::new(),
            epoch: 0,
            resubscribe: true,
            queued: false,
            check: false,
            visiting: false,
        });
        self.binds.by_target.insert(target, id);
        self.binding_stats.created += 1;
        let before = self.binding_stats.time_ns;
        self.evaluate_binding(id);
        if !self.binds.evaluating() {
            self.binding_stats.created_ns += self.binding_stats.time_ns - before;
        }
        Some(id)
    }

    /// [`Self::bind_property`] for the node with string id `node_name`.
    pub fn bind_property_of_node<F>(&mut self, node_name: &str, name: &str, f: F) -> Option<BindingId>
    where
        F: Fn(&mut RmlEngine) -> AbstractValue + Send + Sync + 'static,
    {
        let node = self.arena.id_to_node_id.get(node_name).copied()?;
        self.bind_property(node, name, f)
    }

    /// Remove the binding of property `name` of `node`; the property keeps its current
    /// value. Returns whether there was a binding.
    pub fn unbind_property(&mut self, node: NodeId, name: &str) -> bool {
        let Some(target) = self.arena.get_node(node).and_then(|n| n.get_property(name)) else {
            return false;
        };
        match self.binds.by_target.get(target) {
            Some(&id) => {
                self.binds.remove(id);
                true
            }
            None => false,
        }
    }

    /// [`Self::unbind_property`] for the node with string id `node_name`.
    pub fn unbind_property_of_node(&mut self, node_name: &str, name: &str) -> bool {
        match self.arena.id_to_node_id.get(node_name).copied() {
            Some(node) => self.unbind_property(node, name),
            None => false,
        }
    }

    /// An assignment written in RML code (`$.node.prop = value`, `+=`...): as in QML, the
    /// value replaces the property's binding, which is removed. The other setters
    /// ([`Self::set_prop_nid`], [`Self::set_property_of_node`]...) keep the binding: the
    /// engine, the models and the components update bound properties through them.
    pub fn assign_property(&mut self, node: NodeId, name: &str, value: AbstractValue) -> bool {
        self.unbind_property(node, name);
        self.set_prop_nid(node, name, value)
    }

    /// [`Self::assign_property`] for the node with string id `node_name`.
    pub fn assign_property_of_node(&mut self, node_name: &str, name: &str, value: AbstractValue) -> bool {
        match self.arena.id_to_node_id.get(node_name).copied() {
            Some(node) => self.assign_property(node, name, value),
            None => {
                self.warn_not_loaded(node_name, name);
                false
            }
        }
    }

    /// Whether property `name` of `node` is bound.
    pub fn has_binding(&self, node: NodeId, name: &str) -> bool {
        self.arena
            .get_node(node)
            .and_then(|n| n.get_property(name))
            .is_some_and(|target| self.binds.by_target.contains_key(target))
    }

    /// Number of live bindings.
    pub fn binding_count(&self) -> usize {
        self.binds.len()
    }

    /// Bring binding `id` up to date, its sources first: those of the bindings it read last
    /// time that are to be evaluated ("dirty") or checked are brought up to date, which may
    /// make it dirty (a source changed); then it is evaluated if it is dirty. A binding it
    /// meets again on the way (a loop) is left for the next pass, as before.
    pub(crate) fn update_binding(&mut self, id: BindingId) {
        let sources: Vec<BindingId> = {
            let Bindings { store, by_target, .. } = &mut self.binds;
            let Some(binding) = store.get_mut(id) else { return };
            if binding.visiting || !(binding.queued || binding.check) {
                return;
            }
            binding.visiting = true;
            let binding = &store[id];
            (binding.deps.iter())
                .filter_map(|dep| match dep {
                    Dep::Prop(prop) => by_target.get(*prop).copied(),
                    Dep::Node(_) | Dep::Name(_) => None,
                })
                .filter(|source| store.get(*source).is_some_and(|s| s.queued || s.check))
                .collect()
        };
        for source in sources {
            self.update_binding(source);
        }
        let Some(binding) = self.binds.store.get_mut(id) else { return };
        binding.visiting = false;
        binding.check = false;
        if binding.queued {
            self.evaluate_binding(id);
        }
    }

    /// Evaluate a binding, record what it read and write its target. If it read a source
    /// not up to date (a binding still to evaluate or to check, read for the first time: a
    /// branch not taken before), the source is brought up to date and, if it changed, the
    /// binding evaluated again before its target is written: the value of a stale source is
    /// never written.
    pub(crate) fn evaluate_binding(&mut self, id: BindingId) {
        // A source that keeps changing as it is read again (a loop through the sources) is
        // left to the next pass.
        const RETRIES: u32 = 4;
        for attempt in 0.. {
            let Some((node, name, value)) = self.evaluate_once(id) else { return };
            let stale = self.stale_sources(id);
            if stale.is_empty() || attempt == RETRIES {
                self.set_prop_nid(node, name.as_str(), value);
                return;
            }
            self.binds.store[id].visiting = true;
            for source in stale {
                self.update_binding(source);
            }
            let Some(binding) = self.binds.store.get_mut(id) else { return };
            binding.visiting = false;
            // Queued again by a source that changed: evaluated again, the job left in the
            // queue finds it up to date. Otherwise the sources didn't change: the value holds.
            if !binding.queued {
                self.set_prop_nid(node, name.as_str(), value);
                return;
            }
        }
    }

    /// The bindings that `id` read last time and are still to evaluate or to check (not
    /// those whose sources are being brought up to date: a loop).
    fn stale_sources(&self, id: BindingId) -> Vec<BindingId> {
        let Bindings { store, by_target, .. } = &self.binds;
        (store[id].deps.iter())
            .filter_map(|dep| match dep {
                Dep::Prop(prop) => by_target.get(*prop).copied(),
                Dep::Node(_) | Dep::Name(_) => None,
            })
            .filter(|&source| {
                source != id && store.get(source).is_some_and(|s| (s.queued || s.check) && !s.visiting)
            })
            .collect()
    }

    /// Evaluate binding `id` and record what it read; its node, its property and the value
    /// to write. `None` if the binding is gone (removed by its own evaluation).
    fn evaluate_once(&mut self, id: BindingId) -> Option<(NodeId, PropName, AbstractValue)> {
        let binding = self.binds.store.get_mut(id)?;
        binding.queued = false;
        let (eval, node, name, target) =
            (binding.eval.clone(), binding.node, binding.name, binding.target);

        let outer = !self.binds.evaluating();
        let clock = crate::timing::Stopwatch::start();
        self.binds.begin();
        let value = eval.eval(self);
        let mut deps = self.binds.end();
        self.binding_stats.evaluations += 1;
        if outer {
            let before = self.binding_stats.time_ns;
            clock.add_ns_to(&mut self.binding_stats.time_ns);
            let took = self.binding_stats.time_ns - before;
            if took > self.binding_stats.slowest.as_ref().map_or(0, |s| s.1) {
                let node = self.arena.get_node(node).map_or("?", |n| n.id.as_str());
                self.binding_stats.slowest = Some((format!("{node}.{name}"), took));
            }
        }

        deps.sort_unstable();
        deps.dedup();
        // A binding doesn't depend on its own value.
        deps.retain(|dep| *dep != Dep::Prop(target));
        // The evaluation may have removed the binding (or its node): then nothing to do.
        if !self.binds.store.contains_key(id) {
            return None;
        }
        self.binds.set_deps(id, deps);
        Some((node, name, value))
    }

    /// A loop among the bindings of `jobs`, by what each read last time: "a.x → b.y → a.x".
    /// `None` when they read each other through handlers, not through bindings alone.
    pub(crate) fn binding_cycle(&self, jobs: &[Job]) -> Option<String> {
        let Bindings { store, by_target, .. } = &self.binds;
        let sources = |id: BindingId| -> Vec<BindingId> {
            (store[id].deps.iter())
                .filter_map(|dep| match dep {
                    Dep::Prop(prop) => by_target.get(*prop).copied(),
                    _ => None,
                })
                .filter(|source| store.contains_key(*source))
                .collect()
        };
        // Depth-first, from each binding of `jobs`: a binding met again on the path closes
        // a loop. 0 not seen, 1 on the path, 2 done.
        let mut state: HashMap<BindingId, u8> = HashMap::new();
        for start in jobs.iter().filter_map(|job| match job {
            Job::Binding(id) if store.contains_key(*id) => Some(*id),
            _ => None,
        }) {
            if state.contains_key(&start) {
                continue;
            }
            let mut path = vec![start];
            let mut todo = vec![sources(start)];
            state.insert(start, 1);
            while let Some(next) = todo.last_mut() {
                let Some(source) = next.pop() else {
                    todo.pop();
                    if let Some(done) = path.pop() {
                        state.insert(done, 2);
                    }
                    continue;
                };
                match state.get(&source) {
                    Some(1) => {
                        // `path` from `source` on reads in turn: each reads the next one,
                        // shown the other way (a source before what reads it).
                        let from = path.iter().position(|&b| b == source).unwrap_or(0);
                        let name = |id: BindingId| {
                            let b = &store[id];
                            let node = self.arena.get_node(b.node).map_or("?", |n| n.id.as_str());
                            format!("{node}.{}", b.name)
                        };
                        let mut names: Vec<String> = path[from..].iter().rev().map(|&b| name(b)).collect();
                        names.push(name(path[path.len() - 1]));
                        return Some(names.join(" → "));
                    }
                    Some(_) => {}
                    None => {
                        state.insert(source, 1);
                        path.push(source);
                        todo.push(sources(source));
                    }
                }
            }
        }
        None
    }

    /// "node.property" for each live binding of `jobs`, sorted, for diagnostics.
    pub(crate) fn binding_names(&self, jobs: &[Job]) -> Vec<String> {
        let mut names: Vec<String> = jobs
            .iter()
            .filter_map(|job| match job {
                Job::Binding(id) => self.binds.store.get(*id),
                Job::Callback(_) => None,
            })
            .map(|binding| {
                let node = self.arena.get_node(binding.node).map_or("?", |n| n.id.as_str());
                format!("{}.{}", node, binding.name)
            })
            .collect();
        names.sort();
        names.dedup();
        names
    }
}

#[cfg(test)]
mod tests {
    use crate::{AbstractValue, ItemTypeEnum, NodeId, RmlEngine};

    fn node(engine: &mut RmlEngine, id: &str, parent: Option<NodeId>) -> NodeId {
        let nid = engine.add_node(id.to_string(), ItemTypeEnum::Node, Default::default()).unwrap();
        if let Some(parent) = parent {
            engine.add_child(parent, nid);
        }
        nid
    }

    fn num(engine: &RmlEngine, node: &str, prop: &str) -> f32 {
        engine.get_number_property_of_node(node, prop, f32::NAN)
    }

    fn set(engine: &mut RmlEngine, node: &str, prop: &str, value: f32) {
        engine.set_property_of_node(node, prop, AbstractValue::Number(value));
        engine.run_callbacks();
    }

    #[test]
    fn counts_the_evaluations_and_their_waves() {
        // a ← root.n, b ← a, c ← a: a wave of 1 (a), then one of 2 (b and c).
        let mut engine = RmlEngine::new();
        let root = node(&mut engine, "root", None);
        engine.create_property(root, "n", AbstractValue::Number(1.0));
        engine.bind_property(root, "a", |e| AbstractValue::Number(num(e, "root", "n") + 1.0));
        engine.bind_property(root, "b", |e| AbstractValue::Number(num(e, "root", "a") * 2.0));
        engine.bind_property(root, "c", |e| AbstractValue::Number(num(e, "root", "a") * 3.0));
        let created = engine.take_binding_stats();
        assert_eq!((created.evaluations, created.created, created.waves), (3, 3, 0));
        set(&mut engine, "root", "n", 5.0);
        assert_eq!((num(&engine, "root", "b"), num(&engine, "root", "c")), (12.0, 18.0));
        let stats = engine.take_binding_stats();
        assert_eq!((stats.evaluations, stats.created, stats.waves, stats.largest_wave), (3, 0, 2, 2));
        assert_eq!(stats.wave_sizes, [1, 1, 0, 0, 0]);
    }

    #[test]
    fn a_binding_sees_its_sources_up_to_date() {
        // `key` reads `by` directly and `desc` through `down` (a binding): `by` and `desc`
        // changed together, `key` is evaluated once, `down` first, never with the new `by`
        // and the old `down` (the sort of a ProxyModel by a click on a column title).
        use std::sync::{Arc, Mutex};
        let mut engine = RmlEngine::new();
        let root = node(&mut engine, "root", None);
        engine.create_property(root, "by", AbstractValue::Number(1.0));
        engine.create_property(root, "desc", AbstractValue::Number(0.0));
        engine.bind_property(root, "down", |e| AbstractValue::Number(num(e, "root", "desc")));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        engine.bind_property(root, "key", move |e| {
            let state = (num(e, "root", "by"), num(e, "root", "down"));
            log.lock().unwrap().push(state);
            AbstractValue::Number(state.0 * 10.0 + state.1)
        });
        seen.lock().unwrap().clear();
        engine.set_property_of_node("root", "by", AbstractValue::Number(2.0));
        engine.set_property_of_node("root", "desc", AbstractValue::Number(1.0));
        engine.run_callbacks();
        assert_eq!(*seen.lock().unwrap(), [(2.0, 1.0)]);
        assert_eq!(num(&engine, "root", "key"), 21.0);

        // Deeper: `key` reads `by` and `top`, `top` reads `down`. Only `desc` changes, back
        // to what `down` was: `down` changes, `top` follows, `key` once.
        engine.bind_property(root, "top", |e| AbstractValue::Number(num(e, "root", "down") + 100.0));
        let log = seen.clone();
        engine.bind_property(root, "key", move |e| {
            let state = (num(e, "root", "by"), num(e, "root", "top"));
            log.lock().unwrap().push(state);
            AbstractValue::Number(state.0 + state.1)
        });
        seen.lock().unwrap().clear();
        engine.set_property_of_node("root", "by", AbstractValue::Number(3.0));
        engine.set_property_of_node("root", "desc", AbstractValue::Number(0.0));
        engine.run_callbacks();
        assert_eq!(*seen.lock().unwrap(), [(3.0, 100.0)]);
    }

    #[test]
    fn a_source_read_for_the_first_time_is_brought_up_to_date_first() {
        // `v` reads `mid` only when `flag` is set; `flag` and `n` change together, `v` queued
        // before `mid`: its first evaluation reads the old `mid`, a value never written. The
        // handler of `v` is called once, for the final value.
        use std::sync::{Arc, Mutex};
        let mut engine = RmlEngine::new();
        let root = node(&mut engine, "root", None);
        engine.create_property(root, "n", AbstractValue::Number(1.0));
        engine.create_property(root, "flag", AbstractValue::Bool(false));
        engine.bind_property(root, "mid", |e| AbstractValue::Number(num(e, "root", "n") * 2.0));
        engine.bind_property(root, "v", |e| {
            let on = e.get_bool_property_of_node("root", "flag", false);
            AbstractValue::Number(if on { num(e, "root", "mid") } else { -1.0 })
        });
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        let callback = engine.add_callback(move |e| log.lock().unwrap().push(num(e, "root", "v")));
        engine.bind_node_property_to_callback("root", "v", callback);
        engine.set_property_of_node("root", "flag", AbstractValue::Bool(true));
        engine.set_property_of_node("root", "n", AbstractValue::Number(5.0));
        engine.run_callbacks();
        assert_eq!(*seen.lock().unwrap(), [10.0]);
    }

    #[test]
    fn a_handler_sees_the_bindings_settled() {
        // `b` is bound to `a`; the handler of `a` reads `b`: it runs after `b` follows.
        use std::sync::{Arc, Mutex};
        let mut engine = RmlEngine::new();
        let root = node(&mut engine, "root", None);
        engine.create_property(root, "a", AbstractValue::Number(1.0));
        engine.bind_property(root, "b", |e| AbstractValue::Number(num(e, "root", "a") * 2.0));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        let callback = engine.add_callback(move |e| log.lock().unwrap().push(num(e, "root", "b")));
        engine.bind_node_property_to_callback("root", "a", callback);
        set(&mut engine, "root", "a", 3.0);
        assert_eq!(*seen.lock().unwrap(), [6.0]);
        // What a handler writes is settled before the handlers it queues.
        engine.create_property(root, "c", AbstractValue::Number(0.0));
        engine.bind_property(root, "d", |e| AbstractValue::Number(num(e, "root", "c") + 1.0));
        let writer = engine.add_callback(|e| {
            let b = num(e, "root", "b");
            e.set_property_of_node("root", "c", AbstractValue::Number(b));
        });
        engine.bind_node_property_to_callback("root", "b", writer);
        let log = seen.clone();
        let reader = engine.add_callback(move |e| log.lock().unwrap().push(num(e, "root", "d")));
        engine.bind_node_property_to_callback("root", "c", reader);
        seen.lock().unwrap().clear();
        set(&mut engine, "root", "a", 4.0);
        assert_eq!(*seen.lock().unwrap(), [8.0, 9.0]);
    }

    #[test]
    fn a_binding_whose_sources_come_back_to_their_value_is_not_evaluated() {
        // `even` is the parity of `n`; `label` reads `even`. From 2 to 4, `even` stays true:
        // `label`, only to check, is left as it is.
        use std::sync::atomic::{AtomicU32, Ordering};
        use std::sync::Arc;
        let mut engine = RmlEngine::new();
        let root = node(&mut engine, "root", None);
        engine.create_property(root, "n", AbstractValue::Number(2.0));
        engine.bind_property(root, "even", |e| AbstractValue::Bool(num(e, "root", "n") % 2.0 == 0.0));
        let count = Arc::new(AtomicU32::new(0));
        let counted = count.clone();
        engine.bind_property(root, "label", move |e| {
            counted.fetch_add(1, Ordering::Relaxed);
            AbstractValue::Bool(e.get_bool_property_of_node("root", "even", false))
        });
        set(&mut engine, "root", "n", 4.0);
        assert_eq!(count.load(Ordering::Relaxed), 1);
        set(&mut engine, "root", "n", 5.0);
        assert_eq!(count.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn follows_the_branch_taken() {
        let mut engine = RmlEngine::new();
        let root = node(&mut engine, "root", None);
        engine.create_property(root, "flag", AbstractValue::Bool(true));
        engine.create_property(root, "a", AbstractValue::Number(1.0));
        engine.create_property(root, "b", AbstractValue::Number(2.0));
        engine.bind_property(root, "v", |e| {
            let prop = if e.get_bool_property_of_node("root", "flag", false) { "a" } else { "b" };
            AbstractValue::Number(e.get_number_property_of_node("root", prop, 0.0))
        });
        assert_eq!(num(&engine, "root", "v"), 1.0);
        set(&mut engine, "root", "b", 20.0);
        assert_eq!(num(&engine, "root", "v"), 1.0, "b is not read yet");
        engine.set_property_of_node("root", "flag", AbstractValue::Bool(false));
        engine.run_callbacks();
        assert_eq!(num(&engine, "root", "v"), 20.0);
        set(&mut engine, "root", "b", 30.0);
        assert_eq!(num(&engine, "root", "v"), 30.0, "b is read now");
    }

    #[test]
    fn waits_for_a_node_created_later() {
        let mut engine = RmlEngine::new();
        let root = node(&mut engine, "root", None);
        engine.bind_property(root, "v", |e| {
            AbstractValue::Number(e.get_number_property_of_node("later", "w", -1.0))
        });
        assert_eq!(num(&engine, "root", "v"), -1.0);
        let later = node(&mut engine, "later", Some(root));
        engine.create_property(later, "w", AbstractValue::Number(5.0));
        engine.run_callbacks();
        assert_eq!(num(&engine, "root", "v"), 5.0, "node created");
        set(&mut engine, "later", "w", 6.0);
        assert_eq!(num(&engine, "root", "v"), 6.0, "then its property is a dependency");
        engine.remove_node(later);
        engine.run_callbacks();
        assert_eq!(num(&engine, "root", "v"), -1.0, "node removed");
        let again = node(&mut engine, "later", Some(root));
        engine.create_property(again, "w", AbstractValue::Number(7.0));
        engine.run_callbacks();
        assert_eq!(num(&engine, "root", "v"), 7.0, "created again");
    }

    #[test]
    fn children_are_a_dependency() {
        let mut engine = RmlEngine::new();
        let root = node(&mut engine, "root", None);
        let list = node(&mut engine, "list", Some(root));
        engine.bind_property(root, "count", |e| {
            AbstractValue::Number(e.get_children_count_by_id("list") as f32)
        });
        assert_eq!(num(&engine, "root", "count"), 0.0);
        let a = node(&mut engine, "a", Some(list));
        node(&mut engine, "b", Some(list));
        engine.run_callbacks();
        assert_eq!(num(&engine, "root", "count"), 2.0);
        engine.remove_node(a);
        engine.run_callbacks();
        assert_eq!(num(&engine, "root", "count"), 1.0);
    }

    #[test]
    fn removed_with_its_node() {
        let mut engine = RmlEngine::new();
        let root = node(&mut engine, "root", None);
        engine.create_property(root, "w", AbstractValue::Number(1.0));
        let child = node(&mut engine, "child", Some(root));
        engine.bind_property(child, "w2", |e| {
            AbstractValue::Number(e.get_number_property_of_node("root", "w", 0.0) * 2.0)
        });
        assert_eq!(engine.binding_count(), 1);
        engine.remove_node(child);
        assert_eq!(engine.binding_count(), 0);
        set(&mut engine, "root", "w", 3.0); // the stale subscription is dropped, no panic
    }

    #[test]
    fn rebinding_replaces_and_unbinding_keeps_the_value() {
        let mut engine = RmlEngine::new();
        let root = node(&mut engine, "root", None);
        engine.create_property(root, "a", AbstractValue::Number(1.0));
        engine.bind_property(root, "v", |e| AbstractValue::Number(e.get_number_property_of_node("root", "a", 0.0)));
        engine.bind_property(root, "v", |e| AbstractValue::Number(e.get_number_property_of_node("root", "a", 0.0) + 100.0));
        assert_eq!(engine.binding_count(), 1);
        set(&mut engine, "root", "a", 2.0);
        assert_eq!(num(&engine, "root", "v"), 102.0);
        assert!(engine.unbind_property(root, "v"));
        assert!(!engine.has_binding(root, "v"));
        set(&mut engine, "root", "a", 3.0);
        assert_eq!(num(&engine, "root", "v"), 102.0);
    }

    #[test]
    fn an_assignment_removes_the_binding_a_set_keeps_it() {
        let mut engine = RmlEngine::new();
        let root = node(&mut engine, "root", None);
        engine.create_property(root, "a", AbstractValue::Number(1.0));
        engine.bind_property(root, "v", |e| AbstractValue::Number(e.get_number_property_of_node("root", "a", 0.0)));
        engine.bind_property(root, "w", |e| AbstractValue::Number(e.get_number_property_of_node("root", "a", 0.0)));
        // A set (engine, models, components) keeps the binding: it writes again on the next change.
        engine.set_property_of_node("root", "v", AbstractValue::Number(50.0));
        assert_eq!(num(&engine, "root", "v"), 50.0);
        set(&mut engine, "root", "a", 2.0);
        assert_eq!(num(&engine, "root", "v"), 2.0);
        // An assignment (`$.root.w = 50`) replaces it.
        assert!(engine.assign_property_of_node("root", "w", AbstractValue::Number(50.0)));
        assert!(!engine.has_binding(root, "w"));
        set(&mut engine, "root", "a", 3.0);
        assert_eq!(num(&engine, "root", "w"), 50.0);
        assert_eq!(num(&engine, "root", "v"), 3.0);
    }

    #[test]
    fn evaluated_once_per_change_and_not_on_its_own_value() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        let runs = Arc::new(AtomicUsize::new(0));
        let mut engine = RmlEngine::new();
        let root = node(&mut engine, "root", None);
        engine.create_property(root, "a", AbstractValue::Number(1.0));
        engine.create_property(root, "b", AbstractValue::Number(1.0));
        let counter = runs.clone();
        engine.bind_property(root, "v", move |e| {
            counter.fetch_add(1, Ordering::Relaxed);
            let own = e.get_number_property_of_node("root", "v", 0.0);
            let a = e.get_number_property_of_node("root", "a", 0.0);
            let b = e.get_number_property_of_node("root", "b", 0.0);
            AbstractValue::Number(a + b + own * 0.0)
        });
        assert_eq!(runs.load(Ordering::Relaxed), 1);
        engine.set_property_of_node("root", "a", AbstractValue::Number(2.0));
        engine.set_property_of_node("root", "b", AbstractValue::Number(3.0));
        engine.run_callbacks();
        assert_eq!(runs.load(Ordering::Relaxed), 2, "two changes, one evaluation");
        assert_eq!(num(&engine, "root", "v"), 5.0);
    }

    #[test]
    fn a_loop_is_reported_with_its_properties() {
        let mut engine = RmlEngine::new();
        let root = node(&mut engine, "root", None);
        engine.create_property(root, "a", AbstractValue::Number(0.0));
        engine.bind_property(root, "b", |e| AbstractValue::Number(e.get_number_property_of_node("root", "a", 0.0) + 1.0));
        engine.bind_property(root, "a", |e| AbstractValue::Number(e.get_number_property_of_node("root", "b", 0.0) + 1.0));
        engine.run_callbacks();
        let report = engine.binding_loop().expect("loop reported");
        assert!(report.contains("root.a") && report.contains("root.b"), "{report}");
        // The path of the loop, closed: each reads the one before it.
        assert!(report.contains("root.a → root.b → root.a") || report.contains("root.b → root.a → root.b"), "{report}");
    }
}
