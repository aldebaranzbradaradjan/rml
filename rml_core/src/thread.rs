//! Threads: the `ThreadRunner` node and the `mutex` properties (see `docs/THREADS.md`).
//!
//! - A `mutex` property keeps its value twice: in the engine, where bindings and handlers
//!   read it as any other, and in a [`SharedProp`] (`Arc<Mutex<…>>`) that threads read and
//!   write. A write on the thread of the interface goes to both (to the shared value when it
//!   is free: never waiting for it); a write of a thread goes to the shared value, then is
//!   posted to the [`Hub`] and copied into the engine at its next `process_events`.
//! - A `ThreadRunner` gives its thread a [`ThreadJob`]: whether it was cancelled, the wait for a
//!   change of a `mutex` property, the emission of signals. Its end (`Ok`, error or panic) is
//!   posted too: `running` goes back to `false`, then `on_done` or `on_error` runs.

use std::cell::Cell;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use macroquad::color::Color;

use crate::arena::NodeId;
use crate::model::RmlTableModel;
use crate::properties::AbstractValue;
use crate::PropertyId;

/// What `run` returns: `?` takes any error (`io::Error`, a `String`…).
pub type ThreadResult = Result<(), Box<dyn std::error::Error + Send + Sync>>;

/// A mutex, also after a panic of the thread that held it: the value is still there.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the threads post to the thread of the interface.
pub(crate) enum Post {
    /// A `mutex` property was written, with the value written: each value is copied into
    /// the engine in turn, its watchers see every one.
    Changed(PropertyId, AbstractValue),
    /// `$.node.signal()` in a thread.
    Signal(String, String),
    /// A shared model was changed by a thread (or by a guard): its views follow it.
    ModelChanged(String),
    /// Rows of a shared model were inserted, removed or changed: its views follow them.
    ModelRows(String, crate::ModelChange),
    /// The `run` of a ThreadRunner ended (its generation: a restarted one ignores the end
    /// of the run before), with its error if it failed.
    Done { node: NodeId, generation: u64, error: Option<String> },
}

/// The link between the threads and the engine: the posts, and the version of the `mutex`
/// properties (bumped at each change) the threads wait on.
#[derive(Default)]
pub struct Hub {
    posts: Mutex<Vec<Post>>,
    version: Mutex<u64>,
    changed: Condvar,
}

impl Hub {
    pub(crate) fn post(&self, post: Post) {
        lock(&self.posts).push(post);
    }

    pub(crate) fn take_posts(&self) -> Vec<Post> {
        std::mem::take(&mut *lock(&self.posts))
    }

    /// A `mutex` property changed: the threads waiting wake up.
    fn bump(&self) {
        *lock(&self.version) += 1;
        self.changed.notify_all();
    }

    /// Wake the threads waiting (a cancellation), without a change.
    pub(crate) fn wake(&self) {
        let _version = lock(&self.version);
        self.changed.notify_all();
    }

    fn version(&self) -> u64 {
        *lock(&self.version)
    }
}

/// A type a `mutex` property holds, for a guard: `String`, `f32`, `bool` or `Color`.
pub trait SharedValue: Clone {
    fn from_value(value: &AbstractValue) -> Self;
    fn into_value(self) -> AbstractValue;
}

impl SharedValue for String {
    fn from_value(value: &AbstractValue) -> Self {
        match value {
            AbstractValue::Null => String::new(),
            other => other.to_string(),
        }
    }
    fn into_value(self) -> AbstractValue {
        AbstractValue::String(self)
    }
}

impl SharedValue for f32 {
    fn from_value(value: &AbstractValue) -> Self {
        value.to_number().unwrap_or(0.0)
    }
    fn into_value(self) -> AbstractValue {
        AbstractValue::Number(self)
    }
}

impl SharedValue for bool {
    fn from_value(value: &AbstractValue) -> Self {
        value.to_bool().unwrap_or(false)
    }
    fn into_value(self) -> AbstractValue {
        AbstractValue::Bool(self)
    }
}

impl SharedValue for Color {
    fn from_value(value: &AbstractValue) -> Self {
        value.to_color().unwrap_or(Color::new(0.0, 0.0, 0.0, 0.0))
    }
    fn into_value(self) -> AbstractValue {
        AbstractValue::Color(self)
    }
}

struct SharedInner {
    value: Mutex<AbstractValue>,
    /// The thread holding a guard on it, if any: reading the property again from that
    /// thread would wait for itself forever, it panics instead.
    owner: Mutex<Option<ThreadId>>,
    node: NodeId,
    prop: PropertyId,
    /// The property's name, to copy its value into the engine.
    name: String,
    hub: Arc<Hub>,
}

/// The shared value of a `mutex` property, as a thread sees it. Each access takes the lock
/// for as long as it lasts; [`SharedProp::lock`] keeps it until its guard is dropped.
#[derive(Clone)]
pub struct SharedProp(Arc<SharedInner>);

impl SharedProp {
    pub(crate) fn new(node: NodeId, prop: PropertyId, name: &str, value: AbstractValue, hub: Arc<Hub>) -> Self {
        SharedProp(Arc::new(SharedInner {
            value: Mutex::new(value),
            owner: Mutex::new(None),
            node,
            prop,
            name: name.to_string(),
            hub,
        }))
    }

    pub(crate) fn node(&self) -> NodeId {
        self.0.node
    }

    pub(crate) fn name(&self) -> &str {
        &self.0.name
    }

    /// The value, when no thread holds it (the thread of the interface never waits).
    pub(crate) fn try_get(&self) -> Option<AbstractValue> {
        self.0.value.try_lock().ok().map(|v| v.clone())
    }

    /// Write from the thread of the interface, when no thread holds it: the threads waiting
    /// wake up. Returns `false` when it is held (the write is retried at the next frame).
    pub(crate) fn try_set_from_ui(&self, value: AbstractValue) -> bool {
        let Ok(mut current) = self.0.value.try_lock() else {
            return false;
        };
        if *current != value {
            *current = value;
            drop(current);
            self.0.hub.bump();
        }
        true
    }

    fn check_owner(&self) {
        if *lock(&self.0.owner) == Some(std::thread::current().id()) {
            panic!(
                "the mutex property `{}` is read or written while this thread holds its lock: use the guard \
                 returned by `lock()` until it is dropped",
                self.0.name
            );
        }
    }

    /// A write of a thread: the engine copies it at its next frame; the threads waiting wake up.
    fn changed(&self, value: AbstractValue) {
        self.0.hub.post(Post::Changed(self.0.prop, value));
        self.0.hub.bump();
    }

    pub fn get(&self) -> AbstractValue {
        self.check_owner();
        lock(&self.0.value).clone()
    }

    pub fn get_as<T: SharedValue>(&self) -> T {
        T::from_value(&self.get())
    }

    pub fn set(&self, value: AbstractValue) {
        self.check_owner();
        let mut current = lock(&self.0.value);
        if *current == value {
            return;
        }
        *current = value.clone();
        // Posted under the lock: the posts of two threads writing it are in the order of
        // their writes.
        self.changed(value);
    }

    /// `x += v`… : read and written under a single lock.
    pub fn update<T: SharedValue>(&self, f: impl FnOnce(T) -> T) {
        self.check_owner();
        let mut current = lock(&self.0.value);
        let value = f(T::from_value(&current)).into_value();
        if *current == value {
            return;
        }
        *current = value.clone();
        self.changed(value);
    }

    /// The lock, until the guard is dropped (end of its block, `?`, `continue`, `drop(g)`,
    /// a panic). The guard derefs to the value; a change is published when it is dropped.
    pub fn lock<T: SharedValue>(&self) -> SharedGuard<'_, T> {
        self.check_owner();
        let guard = lock(&self.0.value);
        *lock(&self.0.owner) = Some(std::thread::current().id());
        let value = T::from_value(&guard);
        SharedGuard { prop: self, guard: Some(guard), value, dirty: false }
    }
}

/// The lock of a `mutex` property ([`SharedProp::lock`]).
pub struct SharedGuard<'a, T: SharedValue> {
    prop: &'a SharedProp,
    guard: Option<MutexGuard<'a, AbstractValue>>,
    value: T,
    dirty: bool,
}

impl<T: SharedValue> Deref for SharedGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.value
    }
}

impl<T: SharedValue> DerefMut for SharedGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        self.dirty = true;
        &mut self.value
    }
}

impl<T: SharedValue + std::fmt::Debug> std::fmt::Debug for SharedGuard<'_, T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.value.fmt(f)
    }
}

impl<T: SharedValue> Drop for SharedGuard<'_, T> {
    fn drop(&mut self) {
        if let Some(mut guard) = self.guard.take() {
            if self.dirty {
                let value = self.value.clone().into_value();
                if *guard != value {
                    *guard = value.clone();
                    self.prop.changed(value);
                }
            }
            *lock(&self.prop.0.owner) = None;
            drop(guard);
        }
    }
}

/// What the thread of a ThreadRunner knows of it.
pub struct ThreadJob {
    hub: Arc<Hub>,
    cancel: Arc<AtomicBool>,
    /// The version of the `mutex` properties last seen by `wait`.
    seen: Cell<u64>,
}

impl ThreadJob {
    pub(crate) fn new(hub: Arc<Hub>, cancel: Arc<AtomicBool>) -> Self {
        let seen = Cell::new(hub.version());
        ThreadJob { hub, cancel, seen }
    }

    /// `cancel()` was called, the ThreadRunner restarted or removed, or the engine dropped.
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    /// Sleep until a `mutex` property changes (of any node, by any thread) since the last
    /// `wait`, or the job is cancelled. Returns `false` when cancelled. No change is missed:
    /// one made while the thread was busy makes the next `wait` return at once.
    pub fn wait(&self) -> bool {
        self.wait_until(None)
    }

    /// [`ThreadJob::wait`], for at most `ms` milliseconds.
    pub fn wait_timeout(&self, ms: u64) -> bool {
        self.wait_until(Some(Instant::now() + Duration::from_millis(ms)))
    }

    fn wait_until(&self, deadline: Option<Instant>) -> bool {
        let mut version = lock(&self.hub.version);
        loop {
            if self.cancelled() {
                return false;
            }
            if *version != self.seen.get() {
                self.seen.set(*version);
                return true;
            }
            version = match deadline {
                None => self.hub.changed.wait(version).unwrap_or_else(PoisonError::into_inner),
                Some(deadline) => {
                    let now = Instant::now();
                    if now >= deadline {
                        return true;
                    }
                    let (v, _) =
                        self.hub.changed.wait_timeout(version, deadline - now).unwrap_or_else(PoisonError::into_inner);
                    v
                }
            };
        }
    }

    /// `$.node.signal()`: its handlers run on the thread of the interface.
    pub fn signal(&self, node: &str, signal: &str) {
        self.hub.post(Post::Signal(node.to_string(), signal.to_string()));
    }
}

/// A ThreadRunner, for the engine.
pub(crate) struct ThreadState {
    /// Bumped at each `start()`: the end of an older run is ignored.
    pub generation: u64,
    pub cancel: Arc<AtomicBool>,
    pub on_done: Option<crate::CallbackId>,
    pub on_error: Option<crate::CallbackId>,
}

impl ThreadState {
    pub(crate) fn cancel(&self, hub: &Hub) {
        self.cancel.store(true, Ordering::SeqCst);
        hub.wake();
    }
}

/// The message of a panic.
pub(crate) fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        format!("panic: {s}")
    } else if let Some(s) = payload.downcast_ref::<String>() {
        format!("panic: {s}")
    } else {
        "panic".to_string()
    }
}

// ── Shared models ────────────────────────────────────────────────────────────

/// A model that can be shared: any `Send` table model.
pub trait SharedModelData: RmlTableModel + Send {
    fn as_any(&self) -> &dyn std::any::Any;
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any;
}

impl<T: RmlTableModel + Send> SharedModelData for T {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

struct SharedModelInner {
    name: String,
    model: Mutex<Option<Box<dyn SharedModelData>>>,
    owner: Mutex<Option<ThreadId>>,
    hub: Arc<Hub>,
}

/// A model both the thread of the interface and threads read and write
/// (`engine.attach_shared_model`): one copy of the data, behind a lock. Each operation takes
/// the lock for as long as it lasts; [`SharedModel::lock`] keeps it until its guard is
/// dropped. The interface may wait for it: keep the guards short.
#[derive(Clone)]
pub struct SharedModel(Arc<SharedModelInner>);

impl SharedModel {
    pub(crate) fn new(name: &str, hub: Arc<Hub>) -> Self {
        SharedModel(Arc::new(SharedModelInner {
            name: name.to_string(),
            model: Mutex::new(None),
            owner: Mutex::new(None),
            hub,
        }))
    }

    fn check_owner(&self) {
        if *lock(&self.0.owner) == Some(std::thread::current().id()) {
            panic!(
                "the shared model `{}` is used while this thread holds its lock: use the guard returned by \
                 `lock()` until it is dropped",
                self.0.name
            );
        }
    }

    /// The data, locked (for the adapter of the engine too).
    fn data(&self) -> MutexGuard<'_, Option<Box<dyn SharedModelData>>> {
        self.check_owner();
        lock(&self.0.model)
    }

    /// The views of the model follow a change: posted, handled at the next frame.
    pub fn changed(&self) {
        self.0.hub.post(Post::ModelChanged(self.0.name.clone()));
        self.0.hub.bump();
    }

    /// The views follow `count` rows inserted before row `at` (made through a guard, say):
    /// they keep what they know of the other rows (see `RmlEngine::model_changes_since`).
    pub fn rows_inserted(&self, at: usize, count: usize) {
        self.rows(crate::ModelChange::Inserted { at, count });
    }

    /// The views follow `count` rows removed from row `at`.
    pub fn rows_removed(&self, at: usize, count: usize) {
        self.rows(crate::ModelChange::Removed { at, count });
    }

    /// The views follow `count` rows changed from row `at`.
    pub fn rows_changed(&self, at: usize, count: usize) {
        self.rows(crate::ModelChange::Changed { at, count });
    }

    fn rows(&self, change: crate::ModelChange) {
        self.0.hub.post(Post::ModelRows(self.0.name.clone(), change));
        self.0.hub.bump();
    }

    pub(crate) fn put(&self, model: Box<dyn SharedModelData>) {
        *self.data() = Some(model);
    }

    pub fn row_count(&self) -> usize {
        self.data().as_ref().map_or(0, |m| m.row_count())
    }

    /// Role `role` of row `row` (column 0); `Null` outside the model.
    pub fn get(&self, row: usize, role: &str) -> AbstractValue {
        self.get_cell(row, 0, role)
    }

    pub fn get_cell(&self, row: usize, col: usize, role: &str) -> AbstractValue {
        match self.data().as_ref() {
            Some(m) if row < m.row_count() && col < m.col_count() => m.data(row, col, role),
            _ => AbstractValue::Null,
        }
    }

    /// Set role `role` of row `row`; its views follow.
    pub fn set(&self, row: usize, role: &str, value: AbstractValue) -> bool {
        let done = match self.data().as_mut() {
            Some(m) if row < m.row_count() => m.set_data(row, 0, role, value),
            _ => false,
        };
        if done {
            self.rows_changed(row, 1);
        }
        done
    }

    /// Add a row at the end; its views follow.
    pub fn add(&self, roles: &[(&str, AbstractValue)]) -> bool {
        self.insert(usize::MAX, roles)
    }

    /// Insert a row before row `at` (at the end past it); its views follow.
    pub fn insert(&self, at: usize, roles: &[(&str, AbstractValue)]) -> bool {
        let done = match self.data().as_mut() {
            Some(m) => {
                let at = at.min(m.row_count());
                m.insert_row(at, roles).then_some(at)
            }
            None => None,
        };
        if let Some(at) = done {
            self.rows_inserted(at, 1);
        }
        done.is_some()
    }

    /// Remove row `row`; its views follow.
    pub fn remove(&self, row: usize) -> bool {
        let done = match self.data().as_mut() {
            Some(m) if row < m.row_count() => m.remove_row(row),
            _ => false,
        };
        if done {
            self.rows_removed(row, 1);
        }
        done
    }

    /// Replace the data with `model`; its views follow (where they are scrolled to).
    pub fn replace<M: RmlTableModel + Send>(&self, model: M) {
        self.put(Box::new(model));
        self.changed();
    }

    /// The lock and the model itself, of type `M`, until the guard is dropped. A change
    /// through the guard is published when it is dropped.
    pub fn lock<M: RmlTableModel + Send>(&self) -> ModelGuard<M> {
        self.check_owner();
        let model = self.clone();
        let guard = lock(&model.0.model);
        // SAFETY: the guard borrows the mutex inside the `Arc` that `ModelGuard::model` keeps
        // alive; the heap value doesn't move, and `Drop` releases the guard before `model`
        // goes. The guard can then be held while the engine is used (`$.x = …` in a handler).
        let guard: MutexGuard<'static, Option<Box<dyn SharedModelData>>> = unsafe { std::mem::transmute(guard) };
        if let Some(m) = guard.as_ref() {
            assert!(
                m.as_any().is::<M>(),
                "the shared model `{}` is not a `{}`",
                self.0.name,
                std::any::type_name::<M>()
            );
        } else {
            panic!("the shared model `{}` is not attached yet (`engine.attach_shared_model`)", self.0.name);
        }
        *lock(&self.0.owner) = Some(std::thread::current().id());
        ModelGuard { guard: Some(guard), model, dirty: false, _type: std::marker::PhantomData }
    }
}

impl<M> ModelGuard<M> {
    /// What was changed through the guard, said precisely: posted instead of "anything
    /// changed" when it is dropped (see [`SharedModel::rows_inserted`]).
    pub fn rows_inserted(&mut self, at: usize, count: usize) {
        self.dirty = false;
        self.model.rows_inserted(at, count);
    }

    pub fn rows_removed(&mut self, at: usize, count: usize) {
        self.dirty = false;
        self.model.rows_removed(at, count);
    }

    pub fn rows_changed(&mut self, at: usize, count: usize) {
        self.dirty = false;
        self.model.rows_changed(at, count);
    }
}

/// The lock of a shared model ([`SharedModel::lock`]), giving the model.
pub struct ModelGuard<M> {
    // Before `model`: released first.
    guard: Option<MutexGuard<'static, Option<Box<dyn SharedModelData>>>>,
    model: SharedModel,
    dirty: bool,
    _type: std::marker::PhantomData<M>,
}

impl<M: 'static> Deref for ModelGuard<M> {
    type Target = M;
    fn deref(&self) -> &M {
        let model = self.guard.as_ref().and_then(|g| g.as_ref());
        model.and_then(|m| m.as_any().downcast_ref::<M>()).expect("checked by lock()")
    }
}

impl<M: 'static> DerefMut for ModelGuard<M> {
    fn deref_mut(&mut self) -> &mut M {
        self.dirty = true;
        let model = self.guard.as_mut().and_then(|g| g.as_mut());
        model.and_then(|m| m.as_any_mut().downcast_mut::<M>()).expect("checked by lock()")
    }
}

impl<M> Drop for ModelGuard<M> {
    fn drop(&mut self) {
        if let Some(guard) = self.guard.take() {
            *lock(&self.model.0.owner) = None;
            drop(guard);
            if self.dirty {
                self.model.changed();
            }
        }
    }
}

/// The model the engine holds for a shared model: each call takes the lock (and may wait for
/// a thread). Its changes don't post anything: the engine updates the views itself.
pub(crate) struct SharedModelAdapter(pub SharedModel);

impl RmlTableModel for SharedModelAdapter {
    fn row_count(&self) -> usize {
        self.0.row_count()
    }
    fn col_count(&self) -> usize {
        self.0.data().as_ref().map_or(1, |m| m.col_count())
    }
    fn data(&self, row: usize, col: usize, role: &str) -> AbstractValue {
        self.0.get_cell(row, col, role)
    }
    fn set_data(&mut self, row: usize, col: usize, role: &str, value: AbstractValue) -> bool {
        match self.0.data().as_mut() {
            Some(m) if row < m.row_count() && col < m.col_count() => m.set_data(row, col, role, value),
            _ => false,
        }
    }
    fn insert_row(&mut self, at: usize, roles: &[(&str, AbstractValue)]) -> bool {
        match self.0.data().as_mut() {
            Some(m) => {
                let at = at.min(m.row_count());
                m.insert_row(at, roles)
            }
            None => false,
        }
    }
    fn remove_row(&mut self, row: usize) -> bool {
        match self.0.data().as_mut() {
            Some(m) if row < m.row_count() => m.remove_row(row),
            _ => false,
        }
    }
    fn header_data(&self, section: usize, horizontal: bool, role: &str) -> AbstractValue {
        self.0.data().as_ref().map_or(AbstractValue::Null, |m| m.header_data(section, horizontal, role))
    }
}
