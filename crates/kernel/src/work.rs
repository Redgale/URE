//! How long programs compute, and how many do. A program computes while none of its calls waits for an answer. One with several threads
//! counts as waiting while any of them waits for the system, since only the program knows that another has its turn, so it is told too little.
//! When all of them wait for each other or for time to pass, it says so (`Req::Idle`).
use super::{Kernel, Proc};
use std::cell::Cell;

#[derive(Default)]
pub(super) struct Work { /** Calls without an answer yet. */ pub calls: Cell<u32>, /** `Req::Idle`. */ pub idle: Cell<bool>, /** Since when it computes. */ since: Cell<Option<f64>>, done: Cell<f64>, pub children: Cell<f64> }
impl Work {
    pub(super) fn computing(&self) -> bool { self.since.get().is_some() }
    pub(super) fn ms(&self, now: f64) -> f64 { self.done.get() + self.since.get().map_or(0.0, |s| (now - s).max(0.0)) }
}
/// The average number of programs that computed, over 1, 5 and 15 minutes, as Linux weighs it.
pub(super) struct Load { averages: Cell<[f64; 3]>, at: Cell<f64>, computing: Cell<u32>, /** What all programs did together, in ms. */ total: Cell<f64> }
impl Load {
    pub(super) fn new(now: f64) -> Load { Load { averages: Cell::default(), at: Cell::new(now), computing: Cell::default(), total: Cell::default() } }
    pub(super) fn averages(&self, now: f64) -> [f64; 3] {
        let (ms, n) = ((now - self.at.replace(now)).max(0.0), self.computing.get() as f64);
        self.total.set(self.total.get() + ms * n);
        let mut a = self.averages.get();
        for (a, minutes) in a.iter_mut().zip([1.0, 5.0, 15.0]) { let keep = (-ms / (minutes * 60_000.0)).exp(); *a = *a * keep + n * (1.0 - keep); }
        self.averages.set(a);
        a
    }
    pub(super) fn total_ms(&self, now: f64) -> f64 { self.averages(now); self.total.get() }
}
impl Kernel {
    /// It goes on by itself, unless another of its calls still waits.
    pub(super) fn computes(&self, p: &Proc) {
        if p.work.calls.get() > 0 || p.work.idle.get() || p.work.computing() || !p.alive() || p.worker.borrow().is_none() { return; }
        let now = self.clock.steady_ms();
        self.load.averages(now);
        self.load.computing.set(self.load.computing.get() + 1);
        p.work.since.set(Some(now));
        self.look_at_cpu_alarms(p);
    }
    /// Rings the alarms that count computing, now or when the next is due at the earliest. While the process waits nobody looks.
    pub(super) fn look_at_cpu_alarms(&self, p: &Proc) {
        let g = &p.signals;
        if g.looks.get() || g.cpu.iter().all(|a| a.get().is_none()) { return; }
        let done = p.work.ms(self.clock.steady_ms());
        for (a, s) in g.cpu.iter().zip([usi::Signal::Vtalrm, usi::Signal::Prof]) { if a.get().is_some_and(|at| at <= done) { a.set(None); self.signal(p, s); } }
        let Some(next) = g.cpu.iter().filter_map(|a| a.get()).reduce(f64::min) else { return };
        if !p.work.computing() { return; }
        g.looks.set(true);
        let (k, pid) = (self.me.clone(), p.pid);
        self.clock.after((next - done).max(1.0), Box::pin(async move { if let Some(k) = k.upgrade() && let Some(p) = k.proc(pid) { p.signals.looks.set(false); if p.alive() { k.look_at_cpu_alarms(&p); } } }));
    }
    pub(super) fn waits(&self, p: &Proc) {
        if !p.work.computing() { return; }
        let now = self.clock.steady_ms();
        self.load.averages(now);
        self.load.computing.set(self.load.computing.get() - 1);
        p.work.done.set(p.work.ms(now)); p.work.since.set(None);
    }
    /// The parent has been told how `p` ended, and takes over what it used.
    pub(super) fn reap(&self, p: &Proc) {
        if p.reaped.replace(true) { return; }
        if let Some(parent) = self.proc(p.ppid) { parent.work.children.set(parent.work.children.get() + p.work.ms(self.clock.steady_ms()) + p.work.children.get()); }
    }
    pub(super) fn system(&self) -> usi::System {
        let now = self.clock.steady_ms();
        let procs = self.procs.borrow();
        let alive: Vec<_> = procs.values().filter(|p| p.alive()).collect();
        let used = alive.iter().map(|p| p.memory_bytes.get()).sum();
        // Where the browser does not tell, what one program can have.
        usi::System { machine: self.machine.clone(), memory: self.machine.memory.unwrap_or(4 << 30).max(used), used, uptime_ms: now - self.booted_ms, loads: self.load.averages(now), processes: alive.len() as u32 }
    }
}
