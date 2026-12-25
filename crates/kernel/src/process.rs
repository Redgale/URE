//! What Unix shells need of processes: fork, exec, groups, signals with handlers, stopping, and who owns the terminal.
use super::*;
use std::future::poll_fn;
use std::task::Poll;
use usi::{Change, TtyAsk, Who};

/// Masks with bit n - 1 for signal n.
#[derive(Default)]
pub struct Signals { handled: Cell<u64>, ignored: Cell<u64>, blocked: Cell<u64>, pending: Cell<u64>, /** Counts alarms, so that an old one does nothing. */ alarm: Cell<u64>, alarm_at: Cell<Option<f64>>, /** The two that count computing: how much the process has done when each rings. */ pub(super) cpu: [Cell<Option<f64>>; 2], /** Somebody will look at those. */ pub(super) looks: Cell<bool>, /** Of each signal that has come: which process sent it. */ senders: RefCell<BTreeMap<i32, Pid>> }
impl Signals {
    /// The program has a handler to run.
    pub fn waiting(&self) -> bool { self.due() != 0 }
    pub fn masks(&self) -> (u64, u64, u64) { (self.handled.get(), self.ignored.get(), self.blocked.get()) }
    /// Some have come that the program holds back.
    pub fn held(&self) -> bool { self.pending.get() & self.blocked.get() != 0 }
    pub fn pending(&self) -> u64 { self.pending.get() }
    fn due(&self) -> u64 { self.pending.get() & self.handled.get() & !self.blocked.get() }
    fn set(&self, (handled, ignored, blocked): (u64, u64, u64)) {
        let never = Signal::Kill.bit() | Signal::Stop.bit();
        self.handled.set(handled & !never); self.ignored.set(ignored & !handled & !never); self.blocked.set(blocked & !never);
    }
}
fn stops(s: Signal) -> bool { matches!(s, Signal::Stop | Signal::Tstp | Signal::Ttin | Signal::Ttou) }
fn harmless(s: Signal) -> bool { matches!(s, Signal::Chld | Signal::Cont | Signal::Winch | Signal::Urg) }

impl Kernel {
    /// Delivers a signal of the kernel's own. False when that changed nothing.
    pub(super) fn signal(&self, p: &Proc, s: Signal) -> bool { self.signal_from(p, s, 0) }
    pub(super) fn signal_from(&self, p: &Proc, s: Signal, sender: Pid) -> bool {
        if !p.alive() { return false; }
        let g = &p.signals;
        // One that waits already is not followed by a second one.
        if g.pending.get() & s.bit() == 0 { g.senders.borrow_mut().insert(s.number(), sender); }
        if s == Signal::Cont {
            g.pending.set(g.pending.get() & !(Signal::Stop.bit() | Signal::Tstp.bit() | Signal::Ttin.bit() | Signal::Ttou.bit()));
            if p.stopped.take().is_some() { p.news.set(Some(None)); p.changed.wake(); self.tell_parent(p); self.host.changed(); }
        }
        if g.ignored.get() & s.bit() != 0 { return false; }
        if (g.handled.get() | g.blocked.get()) & s.bit() != 0 {
            g.pending.set(g.pending.get() | s.bit());
            p.changed.wake();
            return g.waiting();
        }
        if harmless(s) { return false; }
        if stops(s) {
            if p.stopped.replace(Some(s)).is_none() { p.news.set(Some(Some(s))); p.changed.wake(); self.tell_parent(p); self.host.changed(); }
        } else { self.finish(p, ExitStatus { code: 128 + s.number(), signal: Some(s), error: None }); }
        true
    }
    fn group(&self, group: Pid) -> Vec<Rc<Proc>> { self.procs.borrow().values().filter(|p| p.alive() && p.ppid != 0 && p.group.get() == group).cloned().collect() }
    pub(super) fn signal_group(&self, group: Pid, s: Signal) -> bool { let mut any = false; for p in self.group(group) { any |= self.signal(&p, s); } any }
    /// A child ended, stopped or went on.
    pub(super) fn tell_parent(&self, p: &Proc) {
        let Some(parent) = self.proc(p.ppid).filter(|q| q.alive() && q.ppid != 0) else { return };
        if !p.alive() && parent.signals.ignored.get() & Signal::Chld.bit() != 0 { p.reaped.set(true); }
        self.signal(&parent, Signal::Chld);
    }
    /// A stopped program gets no answers, so it waits at its next system call.
    pub(super) async fn while_stopped(&self, p: &Proc) { if p.stopped.get().is_some() { p.changed.until(|| (p.stopped.get().is_none() || !p.alive()).then_some(())).await; } }
    /// There are signals for which the program should run its handlers now (`usi::DUE`), or that it holds back (`usi::HELD`).
    pub fn signals_waiting(&self, pid: Pid) -> u32 { self.proc(pid).filter(|p| p.alive()).map_or(0, |p| p.signals.waiting() as u32 * usi::DUE + p.signals.held() as u32 * usi::HELD) }

    pub(super) async fn process_call(&self, p: &Rc<Proc>, req: Req, attached: Option<Box<dyn Any>>) -> Reply {
        let num = |n: u64| Ok(Val::Num(n));
        match req {
            Req::Fork { stack } => self.fork(p, stack, attached.ok_or(Code::EINVAL)?).map(|pid| Val::Num(pid as u64)),
            Req::Borrow => { self.room_for_worker()?; self.room_for_process(p)?; let c = self.copy(p); c.borrowing.set(true); self.host.changed(); num(c.pid as u64) }
            Req::As { child, req } => {
                let c = self.proc(child).filter(|c| c.ppid == p.pid && c.borrowing.get() && c.alive()).ok_or(Code::ESRCH)?;
                Box::pin(self.call_with(c.pid, *req, attached)).await
            }
            Req::Keyed { key, req } => {
                p.keys.borrow_mut().insert(key, false);
                let mut f = Box::pin(self.call_with(p.pid, *req, attached));
                let r = std::future::poll_fn(|cx| { let was = self.key.replace(key); let r = f.as_mut().poll(cx); self.key.set(was); r }).await;
                p.keys.borrow_mut().remove(&key);
                r
            }
            Req::Interrupt { key } => { if let Some(k) = p.keys.borrow_mut().get_mut(&key) { *k = true; } p.changed.wake(); Ok(Val::Unit) }
            Req::Exec { path, argv, env, cwd } => self.exec(p, path, argv, env, cwd).await.map(|_| Val::Unit),
            Req::CloseOnExec { fd, to } => {
                p.fd(fd)?;
                let mut c = p.close_on_exec.borrow_mut();
                match to { Some(true) => { c.insert(fd); } Some(false) => { c.remove(&fd); } None => {} }
                num(c.contains(&fd) as u64)
            }
            Req::DupAbove { fd, least, cloexec } => {
                let new = p.add_fd_above(least, p.fd(fd)?)?;
                if cloexec { p.close_on_exec.borrow_mut().insert(new); }
                num(new as u64)
            }
            Req::Group { pid, to } => {
                let q = if pid == 0 || pid == p.pid { p.clone() } else { self.proc(pid).filter(|q| (to.is_none() || q.ppid == p.pid) && (q.alive() || !q.reaped.get())).ok_or(Code::ESRCH)? };
                if let Some(to) = to {
                    if q.sid.get() == q.pid || q.sid != p.sid { return Err(Code::EPERM.into()); }
                    let to = if to == 0 { q.pid } else { to };
                    // The group's leader may have ended already.
                    if to != q.pid && !self.procs.borrow().values().any(|o| o.group.get() == to && o.sid == q.sid && !o.reaped.get()) { return Err(Code::EPERM.into()); }
                    q.group.set(to);
                }
                num(q.group.get() as u64)
            }
            Req::Session { pid, new } => {
                if !new { let q = if pid == 0 { p.clone() } else { self.proc(pid).filter(|q| q.alive() || !q.reaped.get()).ok_or(Code::ESRCH)? }; return num(q.sid.get() as u64); }
                if self.procs.borrow().values().any(|q| q.group.get() == p.pid && !q.reaped.get()) { return Err(Code::EPERM.into()); }
                p.sid.set(p.pid); p.group.set(p.pid);
                drop(p.terminal.take());
                num(p.pid as u64)
            }
            Req::KillGroup { group, signal } => {
                let members: Vec<_> = self.group(if group == 0 { p.group.get() } else { group }).into_iter().filter(|q| p.ppid == 0 || q.session == p.session).collect();
                if members.is_empty() { return Err(Code::ESRCH.into()); }
                // The caller last, because it may end itself.
                if let Some(s) = signal { for q in members.iter().filter(|q| q.pid != p.pid).chain(members.iter().filter(|q| q.pid == p.pid)) { self.signal_from(q, s, p.pid); } }
                Ok(Val::Unit)
            }
            Req::Signals { set } => {
                if let Some(masks) = set {
                    let g = &p.signals;
                    g.set(masks);
                    g.pending.set(g.pending.get() & !g.ignored.get());
                    // What was held back and has no handler takes effect now.
                    let now = g.pending.get() & !g.handled.get() & !g.blocked.get();
                    g.pending.set(g.pending.get() & !now);
                    for s in (1..=31).filter_map(Signal::from_number).filter(|s| now & s.bit() != 0) { self.signal(p, s); }
                }
                num(p.signals.ignored.get())
            }
            Req::TakeSignals => { let due = p.signals.due(); p.signals.pending.set(p.signals.pending.get() & !due); num(due) }
            Req::SignalsPending => num(p.signals.pending.get()),
            Req::Priority { which, who, to } => {
                let mine = |own: Pid| if who == 0 { own } else { who };
                let all: Vec<Rc<Proc>> = self.procs.borrow().values().filter(|q| q.alive() && match which { 0 => q.pid == mine(p.pid), 1 => q.group.get() == mine(p.group.get()), _ => matches!(who, 0 | 1000) }).cloned().collect();
                if which > 2 { return Err(Code::EINVAL.into()); }
                if let Some(to) = to {
                    let to = to.clamp(-20, 19);
                    if which == 0 && all.iter().any(|q| q.ppid == 0) { return Err(Code::EPERM.into()); }
                    // Whoever has made itself wait cannot take that back, as on Linux without privileges.
                    let (free, fixed): (Vec<_>, Vec<_>) = all.iter().filter(|q| q.ppid != 0).partition(|q| to >= q.nice.get());
                    free.iter().for_each(|q| q.nice.set(to));
                    if !fixed.is_empty() { return Err(Code::EACCES.into()); }
                }
                all.iter().map(|q| q.nice.get()).min().ok_or(Code::ESRCH.into()).and_then(|n| num((20 - n) as u64))
            }
            Req::SignalSender { signal } => num(p.signals.senders.borrow().get(&signal.number()).copied().unwrap_or(0) as u64),
            Req::WaitSignal { set, ms } => {
                let late = Rc::new(Cell::new(ms.is_some_and(|ms| ms <= 0.0)));
                if let Some(ms) = ms.filter(|ms| *ms > 0.0) { let (p, late) = (Rc::downgrade(p), late.clone()); self.clock.after(ms, Box::pin(async move { late.set(true); if let Some(p) = p.upgrade() { p.changed.wake(); } })); }
                let g = &p.signals;
                let came = p.changed.until(|| { let due = g.pending.get() & set; if due != 0 { Some(due.trailing_zeros() + 1) } else { late.get().then_some(0) } });
                match self.interruptible(p, came).await? { 0 => Err(Code::EAGAIN.into()), n => { g.pending.set(g.pending.get() & !(1 << (n - 1))); num(n as u64) } }
            }
            Req::Alarm { ms } => {
                let (g, now) = (&p.signals, self.clock.now_ms());
                let left = g.alarm_at.replace(ms.map(|ms| now + ms)).map_or(0.0, |at| (at - now).max(1.0));
                let id = g.alarm.get() + 1;
                g.alarm.set(id);
                if let Some(ms) = ms {
                    let (k, p) = (self.me.clone(), Rc::downgrade(p));
                    self.clock.after(ms.max(0.0), Box::pin(async move { if let (Some(k), Some(p)) = (k.upgrade(), p.upgrade()) && p.signals.alarm.get() == id { p.signals.alarm_at.set(None); k.signal(&p, Signal::Alrm); } }));
                }
                num(left as u64)
            }
            Req::Processors { pid, to } => {
                let of = if pid == 0 { p.clone() } else { self.proc(pid).filter(|q| q.alive()).ok_or(Code::ESRCH)? };
                let cores = self.machine.cores as usize;
                let mut all = vec![0u8; cores.div_ceil(8)];
                for i in 0..cores { all[i / 8] |= 1 << (i % 8); }
                if let Some(mut to) = to {
                    to.resize(all.len(), 0);
                    for (t, a) in to.iter_mut().zip(&all) { *t &= a; }
                    if to.iter().all(|b| *b == 0) { return Err(Code::EINVAL.into()); }
                    *of.processors.borrow_mut() = to;
                }
                let kept = of.processors.borrow().clone();
                Ok(Val::Data(if kept.is_empty() { all } else { kept }))
            }
            Req::Policy { pid, to } => {
                let of = if pid == 0 { p.clone() } else { self.proc(pid).filter(|q| q.alive()).ok_or(Code::ESRCH)? };
                if let Some((to, priority)) = to {
                    let (kind, before) = (to & !RESET_ON_FORK, of.policy.get());
                    // SCHED_FIFO and SCHED_RR have priorities, and need privileges, as does taking back SCHED_IDLE or SCHED_RESET_ON_FORK.
                    let fits = match kind { 0 | 3 | 5 => priority == 0, 1 | 2 => (1..=99).contains(&priority), _ => false };
                    if !fits { return Err(Code::EINVAL.into()); }
                    let idle = before & !RESET_ON_FORK == 5;
                    if of.ppid == 0 || matches!(kind, 1 | 2) || idle && kind != 5 || before & !to & RESET_ON_FORK != 0 { return Err(Code::EPERM.into()); }
                    of.policy.set(to);
                }
                num(of.policy.get() as u64)
            }
            Req::WhenParentEnds { to } => {
                if let Some(n) = to { p.parent_ends.set(if n == 0 { None } else { Some(Signal::from_number(n).ok_or(Code::EINVAL)?) }); }
                num(p.parent_ends.get().map_or(0, |s| s.number()) as u64)
            }
            Req::CpuAlarm { signal, ms } => {
                let at = p.signals.cpu.get(match signal { Signal::Vtalrm => 0, Signal::Prof => 1, _ => return Err(Code::EINVAL.into()) }).expect("two");
                let now = p.work.ms(self.clock.steady_ms());
                let left = at.replace(ms.map(|ms| now + ms.max(0.0))).map_or(0.0, |at| (at - now).max(1.0));
                self.look_at_cpu_alarms(p);
                num(left as u64)
            }
            Req::WaitFor { who, block, stopped, continued, peek } => {
                let wait = poll_fn(|cx| {
                    let mut any = false;
                    for c in self.procs.borrow().values().filter(|c| c.ppid == p.pid && !c.reaped.get()) {
                        if !match who { Who::Any => true, Who::Pid(q) => c.pid == q, Who::Group(0) => c.group.get() == p.group.get(), Who::Group(g) => c.group.get() == g } { continue; }
                        any = true;
                        if let Some(s) = c.status.borrow().clone() { if !peek { self.reap(c); } return Poll::Ready(Ok(Some((c.pid, Change::Exited(s))))); }
                        match c.news.get() {
                            Some(Some(s)) if stopped => { if !peek { c.news.set(None); } return Poll::Ready(Ok(Some((c.pid, Change::Stopped(s))))); }
                            Some(None) if continued => { if !peek { c.news.set(None); } return Poll::Ready(Ok(Some((c.pid, Change::Continued)))); }
                            _ => c.changed.add(cx.waker()),
                        }
                    }
                    if !any { Poll::Ready(Err(Error::from(Code::ECHILD))) } else if !block { Poll::Ready(Ok(None)) } else { Poll::Pending }
                });
                self.interruptible(p, wait).await?.map(Val::Change)
            }
            Req::TtyGroup { fd, to } => {
                let t = self.tty(p, fd)?;
                if let Some(to) = to {
                    if !self.group(to).iter().any(|q| q.session == p.session) { return Err(Code::EPERM.into()); }
                    t.set_group(to);
                }
                num(t.group() as u64)
            }
            Req::Tty { fd, ask } => {
                let (d, t) = (p.fd(fd)?, self.tty(p, fd)?);
                let screen = matches!(d.file, File::Screen(_));
                let done = Ok(Val::Unit);
                match ask {
                    TtyAsk::Take => {
                        if p.sid.get() != p.pid { return Err(Code::EPERM.into()); }
                        if t.session.get() == p.pid { return done; }
                        if p.terminal.borrow().is_some() || t.session.get() != 0 || screen { return Err(Code::EPERM.into()); }
                        *p.terminal.borrow_mut() = Some(t.clone());
                        t.session.set(p.pid); t.set_group(p.group.get());
                        done
                    }
                    TtyAsk::Leave => {
                        if !p.terminal.borrow().as_ref().is_some_and(|own| Rc::ptr_eq(own, &t)) { return Err(Code::ENOTTY.into()); }
                        self.leaves_terminal(p);
                        drop(p.terminal.take());
                        done
                    }
                    TtyAsk::Session => if t.session.get() == 0 || !screen && !p.terminal.borrow().as_ref().is_some_and(|own| Rc::ptr_eq(own, &t)) { Err(Code::ENOTTY.into()) } else { num(t.session.get() as u64) },
                    TtyAsk::Number if screen => num(t.number.get() as u64),
                    TtyAsk::Locked(to) if screen => { if let Some(to) = to { t.locked.set(to); } num(t.locked.get() as u64) }
                    TtyAsk::Other if screen => num(p.add_fd(self.desc(File::Tty(t), FdFlags { read: true, write: true, ..FdFlags::default() }, (0, 0)))? as u64),
                    TtyAsk::Number | TtyAsk::Locked(_) | TtyAsk::Other => Err(Code::ENOTTY.into()),
                    TtyAsk::Flush { typed, printed } => { t.flush(typed, printed); done }
                    TtyAsk::Resize { cols, rows } => { t.resize(cols, rows); done }
                    TtyAsk::Waiting => num(t.waiting(screen) as u64),
                }
            }
            Req::TtyMode { fd, to } => { let t = self.tty(p, fd)?; if let Some(m) = to { t.set_mode(m); } Ok(Val::TtyMode(t.mode())) }
            Req::MaxFds { to } => { let (was, most) = p.limit(calls::NOFILE)?; if let Some(n) = to { if n as u64 > most { return Err(Code::EPERM.into()); } p.set_limit(calls::NOFILE, n as u64, most); } num(was) }
            Req::Limit { pid, what, to } => {
                // The first program, URE itself, keeps its own.
                let other = if pid == 0 || pid == p.pid { None } else { Some(self.procs.borrow().get(&pid).filter(|q| q.alive()).cloned().ok_or(Code::ESRCH)?) };
                let p = other.as_ref().unwrap_or(p);
                if p.ppid == 0 && other.is_some() { return Err(Code::EPERM.into()); }
                let (_, most) = p.limit(what)?;
                if let Some((now, max)) = to {
                    if now > max { return Err(Code::EINVAL.into()); }
                    if max > most { return Err(Code::EPERM.into()); }
                    p.set_limit(what, now, max);
                }
                p.limit(what).map(|(now, most)| Val::Limits(now, most))
            }
            Req::PathOf { fd } if let File::Tty(t) = &p.fd(fd)?.file => Ok(Val::Text(format!("/dev/pts/{}", t.number.get()))),
            Req::PathOf { fd } => p.resolve(&self.vfs, &usi::At { dir: Some(fd), path: String::new() }, calls::Last::Follow).map(|w| Val::Text(w.path)),
            _ => Err(Code::ENOSYS.into()),
        }
    }

    /// Takes the first waiting signal of a set, as Linux's `struct signalfd_siginfo`.
    pub(super) fn take_signal_info(&self, p: &Proc, set: u64) -> Option<Vec<u8>> {
        let g = &p.signals;
        let due = g.pending.get() & set;
        if due == 0 { return None; }
        let n = due.trailing_zeros() + 1;
        g.pending.set(g.pending.get() & !(1 << (n - 1)));
        let sender = g.senders.borrow().get(&(n as i32)).copied().unwrap_or(0);
        let child = (n == Signal::Chld.number() as u32).then(|| self.procs.borrow().values().find_map(|c| if c.ppid == p.pid && !c.reaped.get() { c.status.borrow().as_ref().map(|s| (c.pid, s.clone())) } else { None })).flatten();
        // Its code: from a process, from the kernel, or a child that exited or was ended by a signal.
        let (code, pid, status) = match &child { Some((pid, s)) => match s.signal { None => (1, *pid, s.code & 255), Some(n) => (2, *pid, n.number()) }, None => (if sender == 0 { 0x80 } else { 0 }, sender, 0) };
        let mut b = vec![0; 128];
        for (at, v) in [(0, n), (8, code), (12, pid), (16, if pid == 0 { 0 } else { 1000 }), (40, status as u32)] { b[at..at + 4].copy_from_slice(&v.to_le_bytes()); }
        Some(b)
    }
    fn fork(&self, p: &Rc<Proc>, stack: u32, image: Box<dyn Any>) -> Result<Pid> {
        if p.threads.get() > 1 { return Err(Error::new(Code::ENOTSUP, "a program with threads cannot fork")); }
        let (module, info) = p.program.borrow().clone().ok_or(Code::ENOTSUP)?;
        if info.shared_memory.is_some() { return Err(Error::new(Code::ENOTSUP, "a program with threads cannot fork")); }
        self.room_for_worker()?; self.room_for_process(p)?;
        let c = self.copy(p);
        self.launch(&c, module, info, Some((stack, image)), None)?;
        Ok(c.pid)
    }
    /// Children that run in the memory of `p`, which it loses.
    pub(super) fn end_borrowers(&self, p: &Proc) {
        let all: Vec<_> = self.procs.borrow().values().filter(|c| c.ppid == p.pid && c.borrowing.get() && c.alive()).cloned().collect();
        for c in all { self.finish(&c, ExitStatus { code: 128 + Signal::Kill.number(), signal: Some(Signal::Kill), error: None }); }
    }
    /// A child with what a fork copies, except memory.
    fn copy(&self, p: &Proc) -> Rc<Proc> {
        let c = self.add(p.pid, Some(p.session), p.argv.borrow().clone(), p.env.borrow().clone(), p.cwd.borrow().clone(), p.grants.borrow().clone());
        *c.fds.borrow_mut() = p.fds.borrow().clone();
        *c.close_on_exec.borrow_mut() = p.close_on_exec.borrow().clone();
        c.sid.set(p.sid.get());
        *c.terminal.borrow_mut() = p.terminal.borrow().clone();
        c.group.set(p.group.get());
        *c.exe.borrow_mut() = p.exe.borrow().clone(); *c.name.borrow_mut() = p.name.borrow().clone();
        c.umask.set(p.umask.get()); c.nice.set(p.nice.get()); c.policy.set(p.policy.get() & !RESET_ON_FORK); *c.processors.borrow_mut() = p.processors.borrow().clone(); c.max_fds.set(p.max_fds.get()); *c.limits.borrow_mut() = p.limits.borrow().clone();
        c.signals.set((p.signals.handled.get(), p.signals.ignored.get(), p.signals.blocked.get()));
        c
    }
    async fn exec(&self, p: &Rc<Proc>, path: String, argv: Vec<String>, mut env: Vec<(String, String)>, cwd: String) -> Result<()> {
        if p.threads.get() > 1 { return Err(Error::new(Code::ENOTSUP, "a program with threads cannot start another in its place")); }
        let cwd = self.vfs.follow(&calls::absolute(&p.cwd.borrow(), &cwd), true, calls::usr)?;
        let at = self.find_program(p, &if path.contains('/') { path.clone() } else { format!("./{path}") }, &cwd, &env).await?;
        let argv = if argv.is_empty() { vec![path.clone()] } else { argv };
        p.may_pass(&argv, &env)?;
        let (at, argv) = self.resolve_program(p, at, argv, &env, Some(path)).await?;
        let (module, info) = self.module(&at).await?;
        if info.shared_memory.is_some() && !self.host.threads() { return Err(Error::new(Code::ENOEXEC, format!("{at}: this program uses threads, which need the multithreaded build of URE"))); }
        calls::working_directory(&mut env, &cwd, &info);
        let preopens = self.preopens(None, &cwd, &info).await?;
        let there = self.finds(p, &cwd, &info).await;
        // Nothing can fail from here on, except starting the worker.
        let (worker, closing) = {
            let (mut fds, cloexec) = (p.fds.borrow_mut(), std::mem::take(&mut *p.close_on_exec.borrow_mut()));
            let (keep, mut closing): (BTreeMap<_, _>, BTreeMap<_, _>) = std::mem::take(&mut *fds).into_iter().partition(|(fd, d)| !cloexec.contains(fd) && !matches!(d.file, File::Dir { preopen: Some(_), .. }));
            *fds = keep;
            for (fd, d) in preopens { if let Some(old) = fds.insert(fd, d) { closing.insert(fd, old); } }
            (p.worker.take(), closing)
        };
        if let Some(w) = worker { w.terminate(); }
        p.borrowing.set(false);
        self.end_borrowers(p);
        drop(closing);
        *p.exe.borrow_mut() = at; *p.name.borrow_mut() = None; *p.argv.borrow_mut() = argv; *p.env.borrow_mut() = env; *p.cwd.borrow_mut() = cwd;
        let g = &p.signals;
        g.set((0, g.ignored.get(), g.blocked.get()));
        self.launch(p, module, info, None, there)
    }
    /// Starts a process's worker. `fork` is where a fork continues, and its memory.
    fn launch(&self, p: &Proc, module: Module, info: Rc<ModuleInfo>, fork: Option<(u32, Box<dyn Any>)>, there: Option<(usi::At, usi::Stat, usi::Changes)>) -> Result<()> {
        let (stack, image) = fork.unzip();
        *p.program.borrow_mut() = Some((module.clone(), info.clone()));
        let init = ProcessInit { booted_ms: self.booted_ms, pid: p.pid, argv: p.argv.borrow().clone(), env: p.env.borrow().clone(), thread: None, shared_memory: info.shared_memory, fork: stack, begin: p.begin(there) };
        match self.host.start(init, &module, image) {
            Ok(w) => { *p.worker.borrow_mut() = Some(w); self.computes(p); }
            Err(e) => { if stack.is_some() { self.reap(p); } self.finish(p, ExitStatus { code: 126, signal: None, error: Some(e.to_string()) }); return Err(e); }
        }
        self.host.changed();
        Ok(())
    }

    /// The leader of a session gives up its terminal, or ends. Nobody in the session has it any more, and those in front hear of it.
    /// A window of the desktop closes itself (`Terminal::close`).
    pub(super) fn leaves_terminal(&self, p: &Proc) {
        let Some(t) = p.terminal.borrow().clone().filter(|t| t.is_pseudo() && t.session.get() == p.pid) else { return };
        t.session.set(0);
        for q in self.procs.borrow().values().filter(|q| q.pid != p.pid && q.sid.get() == p.pid) { drop(q.terminal.take()); }
        let front = t.group();
        t.set_group(0);
        if front != 0 { self.signal_group(front, Signal::Hup); self.signal_group(front, Signal::Cont); }
    }

    /// Only the foreground may read from a terminal; others are stopped until it is their turn.
    pub(super) async fn read_tty(&self, p: &Proc, t: &Rc<Tty>, len: usize) -> Result<Vec<u8>> {
        // Programs outside any job control share the terminal.
        let background = || p.ppid != 0 && t.group() != 0 && t.group() != p.group.get() && p.terminal.borrow().as_ref().is_some_and(|own| Rc::ptr_eq(own, t));
        let mode = t.mode();
        let timer = Rc::new(Cell::new(mode.canonical || mode.min > 0 || mode.time > 0));
        if !mode.canonical && mode.min == 0 && mode.time > 0 {
            let (t, done) = (t.clone(), timer.clone());
            self.clock.after(mode.time as f64 * 100.0, Box::pin(async move { done.set(false); t.changed.wake(); }));
        }
        loop {
            self.while_stopped(p).await;
            if background() {
                let g = &p.signals;
                if (g.ignored.get() | g.blocked.get()) & Signal::Ttin.bit() != 0 || !self.signal_group(p.group.get(), Signal::Ttin) { return Err(Code::EIO.into()); }
                if g.waiting() { return Err(Code::EINTR.into()); }
                continue;
            }
            let got = poll_fn(|cx| {
                if !p.alive() { return Poll::Ready(Some(Err(Code::EINTR.into()))); }
                if p.stopped.get().is_some() || background() { return Poll::Ready(None); }
                if let Some(b) = t.try_read(len) { return Poll::Ready(Some(Ok(b))); }
                if !timer.get() { return Poll::Ready(Some(Ok(vec![]))); }
                if p.signals.waiting() { return Poll::Ready(Some(Err(Code::EINTR.into()))); }
                t.changed.add(cx.waker()); p.changed.add(cx.waker());
                Poll::Pending
            }).await;
            if let Some(r) = got { return r; }
        }
    }
}
