//! What event loops wait with, as on Linux: `epoll`, `timerfd` and `signalfd`. They are descriptors, so they are inherited, closed and
//! waited for like all others.
use super::*;
use std::{cell::Ref, task::Context};
use futures::FutureExt;
use usi::{Code, EpollChange, Interest, Want, epoll::*};

/// Expires at a time and then again after each interval. Times are those of the clock, in ms.
#[derive(Default)]
pub struct Timer { next: Cell<Option<f64>>, interval: Cell<f64>, /** Counts settings, so that an old one does nothing. */ setting: Cell<u64>, pub changed: Waiters }
impl Timer {
    pub fn left(&self, now: f64) -> (f64, f64) { (self.next.get().map_or(0.0, |n| (n - now).max(0.001)), self.interval.get()) }
    /// How often it has expired since it was last read.
    pub fn expired(&self, now: f64) -> u64 { match self.next.get() { Some(n) if now >= n => 1 + if self.interval.get() > 0.0 { ((now - n) / self.interval.get()) as u64 } else { 0 }, _ => 0 } }
    pub fn set(self: &Rc<Self>, clock: &Rc<dyn vfs::Clock>, next: Option<f64>, interval: f64) {
        self.setting.set(self.setting.get() + 1);
        self.next.set(next); self.interval.set(interval);
        self.changed.wake();
        self.clone().wait(clock.clone());
    }
    fn wait(self: Rc<Self>, clock: Rc<dyn vfs::Clock>) {
        let (Some(next), setting, now) = (self.next.get(), self.setting.get(), clock.now_ms()) else { return };
        let t = Rc::downgrade(&self);
        let again = clock.clone();
        // The clock may be a little ahead of the browser's timers.
        clock.after((next - now).max(0.0), async move { if let Some(t) = t.upgrade().filter(|t| t.setting.get() == setting) { if t.expired(again.now_ms()) > 0 { t.changed.wake(); } else { t.wait(again); } } }.boxed_local());
    }
    /// The expirations until now. The next one is still to come.
    pub fn take(self: &Rc<Self>, clock: &Rc<dyn vfs::Clock>) -> u64 {
        let n = self.expired(clock.now_ms());
        if let (Some(next), true) = (self.next.get(), n > 0) {
            let interval = self.interval.get();
            self.next.set((interval > 0.0).then_some(next + n as f64 * interval));
            self.setting.set(self.setting.get() + 1);
            self.clone().wait(clock.clone());
        }
        n
    }
}

/// Reads give the signals that wait for the process and that it holds back.
pub struct SignalFd { pub set: Cell<u64>, pub of: std::rc::Weak<Proc> }

struct Item { fd: Fd, of: std::rc::Weak<Desc>, interest: Interest, /** What was told last, and after how many changes. */ told: Cell<(u32, u64)>, /** Not after one event in `ONESHOT`. */ armed: Cell<bool> }
#[derive(Default)]
pub struct Epoll { items: RefCell<Vec<Item>>, pub changed: Waiters }
/// How deep one may contain another.
const DEEPEST: u32 = 5;
impl Epoll {
    fn items(&self) -> Ref<'_, Vec<Item>> { self.items.borrow_mut().retain(|i| i.of.strong_count() > 0); self.items.borrow() }
    fn contains(&self, d: &Rc<Desc>, depth: u32) -> bool { depth == 0 || self.items().iter().filter_map(|i| i.of.upgrade()).any(|o| Rc::ptr_eq(&o, d) || matches!(&o.file, File::Epoll(e) if e.contains(d, depth - 1))) }
    pub fn control(&self, own: &Rc<Desc>, fd: Fd, d: &Rc<Desc>, change: EpollChange) -> Result<()> {
        if Rc::ptr_eq(own, d) { return Err(Code::EINVAL.into()); }
        if matches!(d.file, File::Node(_) | File::Dir { .. } | File::Made(_) | File::Null | File::Zero | File::Full | File::Random(_)) { return Err(Code::EPERM.into()); }
        if let (File::Epoll(e), EpollChange::Add(_)) = (&d.file, &change) && e.contains(own, DEEPEST) { return Err(Code::ELOOP.into()); }
        let at = self.items().iter().position(|i| i.fd == fd && std::ptr::eq(i.of.as_ptr(), Rc::as_ptr(d)));
        let mut items = self.items.borrow_mut();
        let new = |interest| Item { fd, of: Rc::downgrade(d), interest, told: Cell::default(), armed: Cell::new(true) };
        match (change, at) {
            (EpollChange::Add(_), Some(_)) => return Err(Code::EEXIST.into()),
            (EpollChange::Add(i), None) => items.push(new(i)),
            (_, None) => return Err(Code::ENOENT.into()),
            (EpollChange::Modify(i), Some(at)) => items[at] = new(i),
            (EpollChange::Remove, Some(at)) => { items.remove(at); }
        }
        drop(items);
        self.changed.wake();
        Ok(())
    }
    /// What has happened, at most `most` of it. `take` marks it as told.
    pub fn events(&self, k: &Kernel, most: usize, take: bool) -> Vec<(u32, u64)> {
        let mut out = vec![];
        let mut told = vec![];
        for (n, i) in self.items().iter().enumerate() {
            let Some(d) = i.of.upgrade().filter(|_| i.armed.get()) else { continue };
            let (is, changes, was) = (k.state(&d) & (i.interest.events | ERR | HUP), d.changes(i.interest.events), i.told.get());
            let news = i.interest.events & EDGE == 0 || is & !was.0 != 0 || changes != was.1;
            if is == 0 || !news { if take { i.told.set((is, was.1)); } continue; }
            if out.len() == most { break; }
            out.push((is, i.interest.data));
            if take { i.told.set((is, changes)); if i.interest.events & ONESHOT != 0 { i.armed.set(false); } told.push(n); }
        }
        // Those that were told go behind the others, so that everyone has a turn when there is not room for all.
        if out.len() == most && !told.is_empty() { let mut items = self.items.borrow_mut(); let mut last = vec![]; for n in told.into_iter().rev() { last.push(items.remove(n)); } items.extend(last.into_iter().rev()); }
        out
    }
    pub fn watch(&self, cx: &mut Context<'_>) { self.changed.add(cx.waker()); for d in self.items().iter().filter_map(|i| i.of.upgrade()) { d.watch(cx); } }
}

impl Desc {
    /// Everything whose changes may make this ready.
    fn sources(&self, mut f: impl FnMut(&Waiters)) {
        match &self.file {
            File::PipeRead(p) | File::PipeWrite(p) | File::PipeBoth(p) => f(&p.changed), File::Tty(t) | File::Screen(t) => f(&t.changed), File::Window(w) => f(&w.changed), File::Sound(s) => f(&s.changed), File::Event(e) => f(&e.changed), File::Datagram(s) => f(&s.changed),
            File::Socket(s) => { f(&s.changed); if let Ok((a, b)) = s.pipes() { f(&a.changed); f(&b.changed); } }
            File::Timer { timer, .. } => f(&timer.changed),
            File::Signals(s) => if let Some(p) = s.of.upgrade() { f(&p.changed) },
            File::Epoll(e) => f(&e.changed),
            File::Watcher(w) => f(&w.changed),
            File::Clipboard(c) => f(c.changed()),
            File::Dsp(s) => s.changed(f),
            File::Node(_) | File::Dir { .. } | File::Null | File::Zero | File::Full | File::Random(_) | File::Spot(_) | File::Made(_) => {}
        }
    }
    pub(super) fn watch(&self, cx: &mut Context<'_>) { if let File::Epoll(e) = &self.file { e.watch(cx); } else { self.sources(|w| w.add(cx.waker())); } }
    /// How often there was something new for one who waits for `events`.
    fn changes(&self, events: u32) -> u64 {
        let (reading, writing) = (events & (IN | RDHUP) != 0, events & OUT != 0);
        match &self.file {
            File::PipeRead(p) | File::PipeWrite(p) | File::PipeBoth(p) => p.count(reading, writing),
            File::Socket(s) => s.changed.count() + s.pipes().map_or(0, |(from, to)| from.count(reading, false) + to.count(false, writing)),
            _ => { let mut n = 0; self.sources(|w| n += w.count()); n }
        }
    }
}
impl Kernel {
    /// The state of an open file in `epoll`'s terms.
    fn state(&self, d: &Desc) -> u32 {
        let on = |b: bool, bit: u32| if b { bit } else { 0 };
        match &d.file {
            File::PipeRead(p) => on(!p.is_empty(), IN) | on(p.writer_gone(), HUP),
            File::PipeWrite(p) => on(p.writable(), OUT) | on(p.reader_gone(), ERR),
            File::Socket(s) => {
                let (silent, cut) = s.ends();
                on(self.ready(d, Want::Read), IN) | on(self.ready(d, Want::Write), OUT) | on(s.failed.get().is_some(), ERR) | on(silent, RDHUP) | on(cut, HUP)
            }
            _ => on(d.flags.get().read && self.ready(d, Want::Read), IN) | on(d.flags.get().write && self.ready(d, Want::Write), OUT),
        }
    }
}
