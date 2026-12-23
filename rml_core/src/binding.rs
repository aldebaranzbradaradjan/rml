//! Property bindings, with their dependencies found at run time.
//!
//! A binding computes the value of one property, its target. While it is evaluated, the
//! engine records what it reads: property values, the children or the properties of a
//! node, and the string ids it looked up without finding a node. The binding is evaluated
//! again when one of these changes. The dependencies are those of the code that actually
//! ran: the functions it calls, `childrens[i]`, the branch taken, nodes created later.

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
enum Dep {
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
    /// Waiting in the job queue (a binding is queued at most once).
    queued: bool,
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

    fn begin(&self) {
        self.frames.borrow_mut().push(Vec::new());
        self.depth.set(self.depth.get() + 1);
    }

    fn end(&self) -> Vec<Dep> {
        self.depth.set(self.depth.get() - 1);
        self.frames.borrow_mut().pop().unwrap_or_default()
    }

    // ── Notifications (queue the bindings that read what changed) ──────────────────

    pub(crate) fn notify_prop(&mut self, id: PropertyId, jobs: &mut Vec<Job>) {
        if let Some(subs) = self.on_prop.get_mut(id) {
            queue(subs, &mut self.store, jobs);
        }
    }

    pub(crate) fn notify_node(&mut self, id: NodeId, jobs: &mut Vec<Job>) {
        if let Some(subs) = self.on_node.get_mut(id) {
            queue(subs, &mut self.store, jobs);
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
        for (id, epoch) in subs {
            if let Some(binding) = self.store.get_mut(id).filter(|b| b.epoch == epoch) {
                binding.resubscribe = true;
                if !binding.queued {
                    binding.queued = true;
                    jobs.push(Job::Binding(id));
                }
            }
        }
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
        });
        self.binds.by_target.insert(target, id);
        self.evaluate_binding(id);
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

    /// Evaluate a binding, record what it read and write its target.
    pub(crate) fn evaluate_binding(&mut self, id: BindingId) {
        let Some(binding) = self.binds.store.get_mut(id) else {
            return;
        };
        binding.queued = false;
        let (eval, node, name, target) =
            (binding.eval.clone(), binding.node, binding.name, binding.target);

        self.binds.begin();
        let value = eval.eval(self);
        let mut deps = self.binds.end();

        deps.sort_unstable();
        deps.dedup();
        // A binding doesn't depend on its own value.
        deps.retain(|dep| *dep != Dep::Prop(target));
        // The evaluation may have removed the binding (or its node): then nothing to do.
        if !self.binds.store.contains_key(id) {
            return;
        }
        self.binds.set_deps(id, deps);
        self.set_prop_nid(node, name.as_str(), value);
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
    }
}
