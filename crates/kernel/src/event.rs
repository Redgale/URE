use crate::wait::Waiters;
use std::{cell::Cell, rc::Rc, sync::atomic::{AtomicU64, Ordering}};
use usi::{Code, Result};

/// A counter that reads take and writes add to, as Linux's `eventfd`. Event loops wake each other with it.
pub struct Event { count: Cell<u64>, semaphore: bool, pub changed: Waiters, pub ino: u64 }
/// Numbers of their own, far above those of files, so that a program can tell two apart.
static NEXT: AtomicU64 = AtomicU64::new(1 << 48);
impl Event {
    pub fn new(count: u64, semaphore: bool) -> Rc<Event> { Rc::new(Event { count: Cell::new(count), semaphore, changed: Waiters::default(), ino: NEXT.fetch_add(1, Ordering::Relaxed) }) }
    pub fn readable(&self) -> bool { self.count.get() > 0 }
    pub fn writable(&self) -> bool { self.count.get() < u64::MAX - 1 }
    /// Waits until the counter is not zero, then takes all of it, or one in semaphore mode.
    pub async fn take(&self) -> u64 {
        self.changed.until(|| self.readable().then_some(())).await;
        let (c, v) = (self.count.get(), if self.semaphore { 1 } else { self.count.get() });
        self.count.set(c - v); self.changed.wake();
        v
    }
    /// Adds what fits now; the largest value cannot be added at all.
    pub fn add_now(&self, v: u64) -> Result<()> {
        if v == u64::MAX { return Err(Code::EINVAL.into()); }
        if self.count.get() > u64::MAX - 1 - v { return Err(Code::EAGAIN.into()); }
        self.count.set(self.count.get() + v); self.changed.wake();
        Ok(())
    }
    /// Waits for room, then adds.
    pub async fn add(&self, v: u64) -> Result<()> {
        if v == u64::MAX { return Err(Code::EINVAL.into()); }
        self.changed.until(|| (self.count.get() <= u64::MAX - 1 - v).then_some(())).await;
        self.add_now(v)
    }
}
