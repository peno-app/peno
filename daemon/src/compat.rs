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

thread_local! {
    static CELLS: RefCell<Vec<CellHandle>> = const { RefCell::new(Vec::new()) };
    static DIRTY: Cell<bool> = const { Cell::new(false) };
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
}

pub fn take_dirty() -> bool {
    DIRTY.with(|dirty| dirty.replace(false))
}

pub fn mark_dirty_now() {
    mark_dirty();
}

fn push_cell(value: Box<dyn Any>) -> usize {
    let cell: Rc<RefCell<Box<dyn Any>>> = Rc::new(RefCell::new(value));
    CELLS.with(|cells| {
        let mut cells = cells.borrow_mut();
        cells.push(cell);
        cells.len() - 1
    })
}

fn get_cell(index: usize) -> Rc<RefCell<Box<dyn Any>>> {
    CELLS.with(|cells| cells.borrow()[index].clone())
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
        self.index == other.index
    }
}
impl<T> Eq for Signal<T> {}
impl<T> fmt::Debug for Signal<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Signal({})", self.index)
    }
}

pub fn signal<T: PartialEq + 'static>(value: T) -> Signal<T> {
    Signal {
        index: push_cell(Box::new(value)),
        _marker: PhantomData,
    }
}

pub fn signal_with<T: 'static>(value: T, _never: SignalEquals) -> Signal<T> {
    Signal {
        index: push_cell(Box::new(value)),
        _marker: PhantomData,
    }
}

pub enum SignalEquals {
    Never,
}

impl<T: 'static> Signal<T> {
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        let cell = get_cell(self.index);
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
        let cell = get_cell(self.index);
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
        let cell = get_cell(self.index);
        let mut borrow = cell.borrow_mut();
        let slot = borrow.downcast_mut::<T>().expect("a signal holds its type");
        f(slot);
        drop(borrow);
        mark_dirty();
    }
}

pub struct Stored<T: 'static> {
    index: usize,
    _marker: PhantomData<fn() -> T>,
}

impl<T> Clone for Stored<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Stored<T> {}

pub fn stored<T: 'static>(value: T) -> Stored<T> {
    Stored {
        index: push_cell(Box::new(RefCell::new(value))),
        _marker: PhantomData,
    }
}

impl<T: 'static> Stored<T> {
    pub fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        let cell = get_cell(self.index);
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
mod tests {
    use super::*;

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
