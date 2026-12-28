//! Minimal stand-in for the nsh reactive primitives used by the daemon's
//! session state. The daemon runs all session state on one engine thread, so
//! signals are thread-local cells with copyable handles. Writes mark a dirty
//! flag that the daemon uses to publish desktop/mobile snapshots.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::fmt;
use std::future::Future;
use std::marker::PhantomData;
use std::path::PathBuf;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};
use std::time::Duration;

type CellHandle = Rc<RefCell<Box<dyn Any>>>;

struct CellSlot {
    generation: u32,
    cell: Option<CellHandle>,
}

#[derive(Default)]
struct CellArena {
    slots: Vec<CellSlot>,
    free: Vec<usize>,
}

thread_local! {
    static CELLS: RefCell<CellArena> = RefCell::new(CellArena::default());
    static DIRTY: Cell<bool> = const { Cell::new(false) };
    static DIRTY_GENERATION: Cell<u64> = const { Cell::new(0) };
    static DATA_DIR: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

pub fn set_data_dir(dir: Option<PathBuf>) {
    DATA_DIR.with(|slot| *slot.borrow_mut() = dir);
}

pub fn data_dir() -> Option<PathBuf> {
    DATA_DIR.with(|slot| slot.borrow().clone())
}

pub fn mark_dirty() {
    DIRTY.with(|dirty| dirty.set(true));
    DIRTY_GENERATION.with(|generation| generation.set(generation.get().wrapping_add(1)));
}

pub fn take_dirty() -> bool {
    DIRTY.with(|dirty| dirty.replace(false))
}

/// Monotonic count of state mutations, used to wake remote push tasks without
/// polling the engine when nothing changed.
pub fn dirty_generation() -> u64 {
    DIRTY_GENERATION.with(|generation| generation.get())
}

pub fn mark_dirty_now() {
    mark_dirty();
}

fn push_cell(value: Box<dyn Any>) -> (usize, u32) {
    let cell: CellHandle = Rc::new(RefCell::new(value));
    CELLS.with(|cells| {
        let mut arena = cells.borrow_mut();
        let index = if let Some(index) = arena.free.pop() {
            index
        } else {
            arena.slots.push(CellSlot {
                generation: 0,
                cell: None,
            });
            arena.slots.len() - 1
        };
        let slot = &mut arena.slots[index];
        slot.generation = slot.generation.wrapping_add(1);
        if slot.generation == 0 {
            slot.generation = 1;
        }
        slot.cell = Some(cell);
        (index, slot.generation)
    })
}

fn get_cell(index: usize, generation: u32) -> CellHandle {
    CELLS.with(|cells| {
        let arena = cells.borrow();
        let slot = arena
            .slots
            .get(index)
            .unwrap_or_else(|| panic!("signal {index} has no arena slot"));
        assert_eq!(
            slot.generation, generation,
            "signal {index} was used after it was released"
        );
        slot.cell
            .as_ref()
            .unwrap_or_else(|| panic!("signal {index} was released"))
            .clone()
    })
}

fn release_cell(index: usize, generation: u32) {
    CELLS.with(|cells| {
        let mut arena = cells.borrow_mut();
        let Some(slot) = arena.slots.get_mut(index) else {
            return;
        };
        if slot.generation != generation {
            return;
        }
        if slot.cell.take().is_some() {
            arena.free.push(index);
        }
    })
}

#[derive(Debug)]
pub struct SharedString(String);

impl SharedString {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Clone for SharedString {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl PartialEq for SharedString {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}
impl Eq for SharedString {}

impl From<String> for SharedString {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl From<&str> for SharedString {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

impl From<SharedString> for String {
    fn from(value: SharedString) -> Self {
        value.0
    }
}

impl AsRef<str> for SharedString {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl std::ops::Deref for SharedString {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SharedString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

pub struct Signal<T> {
    index: usize,
    generation: u32,
    _marker: PhantomData<fn() -> T>,
}

impl<T> Clone for Signal<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Signal<T> {}
impl<T> PartialEq for Signal<T> {
    fn eq(&self, other: &Self) -> bool {
        self.index == other.index && self.generation == other.generation
    }
}
impl<T> Eq for Signal<T> {}
impl<T> fmt::Debug for Signal<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Signal({})", self.index)
    }
}

pub fn signal<T: PartialEq + 'static>(value: T) -> Signal<T> {
    let (index, generation) = push_cell(Box::new(value));
    Signal {
        index,
        generation,
        _marker: PhantomData,
    }
}

pub fn signal_with<T: 'static>(value: T, _never: SignalEquals) -> Signal<T> {
    let (index, generation) = push_cell(Box::new(value));
    Signal {
        index,
        generation,
        _marker: PhantomData,
    }
}

pub enum SignalEquals {
    Never,
}

impl<T: 'static> Signal<T> {
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        let cell = get_cell(self.index, self.generation);
        let borrow = cell.borrow();
        let value = borrow.downcast_ref::<T>().expect("a signal holds its type");
        f(value)
    }

    pub fn with_untracked<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        self.with(f)
    }

    pub fn get(&self) -> T
    where
        T: Clone,
    {
        self.with(T::clone)
    }

    pub fn get_untracked(&self) -> T
    where
        T: Clone,
    {
        self.with(T::clone)
    }

    pub fn try_get(&self) -> Option<T>
    where
        T: Clone,
    {
        Some(self.get())
    }

    pub fn set(&self, value: T) {
        self.set_silent(value);
        mark_dirty();
    }

    /// Update the cell without marking snapshots dirty (UI-only signals such as
    /// the live clock or dialog visibility).
    pub fn set_silent(&self, value: T) {
        let cell = get_cell(self.index, self.generation);
        let mut borrow = cell.borrow_mut();
        let slot = borrow.downcast_mut::<T>().expect("a signal holds its type");
        *slot = value;
    }

    pub fn try_set(&self, value: T) -> bool {
        self.set(value);
        true
    }

    pub fn update(&self, f: impl FnOnce(&mut T))
    where
        T: Clone,
    {
        let cell = get_cell(self.index, self.generation);
        let mut borrow = cell.borrow_mut();
        let slot = borrow.downcast_mut::<T>().expect("a signal holds its type");
        f(slot);
        drop(borrow);
        mark_dirty();
    }

    /// Drop this cell's value and return its arena slot for reuse. Call only
    /// once the owning model is removed and no live code holds a copy.
    pub(crate) fn dispose(self) {
        release_cell(self.index, self.generation);
    }
}

pub struct Stored<T: 'static> {
    index: usize,
    generation: u32,
    _marker: PhantomData<fn() -> T>,
}

impl<T> Clone for Stored<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Stored<T> {}

pub fn stored<T: 'static>(value: T) -> Stored<T> {
    let (index, generation) = push_cell(Box::new(RefCell::new(value)));
    Stored {
        index,
        generation,
        _marker: PhantomData,
    }
}

impl<T: 'static> Stored<T> {
    pub fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        let cell = get_cell(self.index, self.generation);
        let mut borrow = cell.borrow_mut();
        let inner = borrow
            .downcast_mut::<RefCell<T>>()
            .expect("a stored value holds its type");
        let mut value = inner.borrow_mut();
        f(&mut value)
    }

    pub fn try_with<R>(&self, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        Some(self.with(f))
    }

    pub fn replace(&self, value: T) -> T {
        self.with(|slot| std::mem::replace(slot, value))
    }
}

impl<T: Clone + 'static> Stored<T> {
    pub fn get(&self) -> T {
        self.with(|value| value.clone())
    }
}

#[derive(Clone, Copy)]
pub struct Owner;

impl Owner {
    pub fn current() -> Self {
        Self
    }

    pub fn run<R>(&self, f: impl FnOnce() -> R) -> R {
        f()
    }
}

pub struct Spawned<T>(tokio::task::JoinHandle<T>);

impl<T> Spawned<T> {
    pub fn cancel(self) {
        self.0.abort();
    }
}

impl<T> Future for Spawned<T> {
    type Output = T;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        match Pin::new(&mut self.0).poll(cx) {
            Poll::Ready(Ok(value)) => Poll::Ready(value),
            Poll::Ready(Err(error)) => {
                if error.is_cancelled() {
                    Poll::Pending
                } else {
                    panic!("daemon task failed: {error}");
                }
            }
            Poll::Pending => Poll::Pending,
        }
    }
}

pub fn spawn<T: 'static>(future: impl Future<Output = T> + 'static) -> Spawned<T> {
    Spawned(tokio::task::spawn_local(future))
}

pub fn set_timeout(delay: Duration, f: impl FnOnce() + 'static) -> Spawned<()> {
    spawn(async move {
        tokio::time::sleep(delay).await;
        f();
    })
}

pub fn set_interval(period: Duration, f: impl Fn() + 'static) -> Spawned<()> {
    spawn(async move {
        let mut interval = tokio::time::interval(period);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            f();
        }
    })
}

pub fn blocking<R: Send + 'static>(
    f: impl FnOnce() -> R + Send + 'static,
) -> tokio::task::JoinHandle<R> {
    tokio::task::spawn_blocking(f)
}

pub fn background<F>(future: F) -> tokio::task::JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    tokio::task::spawn(future)
}

pub mod prelude {
    pub use super::{
        Owner, SharedString, Signal, SignalEquals, Spawned, Stored, background, blocking, data_dir,
        set_interval, set_timeout, signal, signal_with, spawn, stored,
    };
}

#[cfg(test)]
pub(crate) fn arena_live_cells() -> usize {
    CELLS.with(|cells| {
        let arena = cells.borrow();
        arena.slots.len() - arena.free.len()
    })
}

#[cfg(test)]
pub(crate) fn arena_slot_count() -> usize {
    CELLS.with(|cells| cells.borrow().slots.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disposed_signals_release_memory_and_reuse_arena_slots() {
        let live = arena_live_cells();
        let slots = arena_slot_count();
        let stale = signal(vec![7_u8; 64 * 1024]);
        assert_eq!(arena_live_cells(), live + 1);
        stale.dispose();
        assert_eq!(arena_live_cells(), live);
        assert_eq!(arena_slot_count(), slots + 1);

        // The released slot is reused without growing the arena, and the old
        // handle (generation mismatch) is rejected instead of reading new data.
        let fresh = signal(42_u32);
        assert_eq!(arena_live_cells(), live + 1);
        assert_eq!(arena_slot_count(), slots + 1);
        assert!(
            std::panic::catch_unwind(|| stale.get_untracked()).is_err(),
            "stale handle must not observe the reused slot"
        );
        fresh.dispose();
        assert_eq!(arena_live_cells(), live);
    }

    #[test]
    fn set_silent_updates_value_without_marking_dirty() {
        let sig = signal(1_u32);
        take_dirty();
        sig.set_silent(2);
        assert_eq!(sig.get_untracked(), 2);
        assert!(!take_dirty());

        sig.set(3);
        assert_eq!(sig.get_untracked(), 3);
        assert!(take_dirty());
    }
}
