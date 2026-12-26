//! The URE kernel. It knows nothing about browsers: storage, workers and time come in through traits.

mod calls;
mod clipboard;
mod dsp;
mod demand;
mod event;
use event::Event;
mod exec;
mod inotify;
mod lock;
mod pipe;
mod process;
mod procfs;
mod socket;
mod sound;
use sound::Sound;
pub mod builtin;
pub mod packed;
pub mod root;
mod tty;
mod wait;
mod net;
mod watch;
mod work;
mod window;

pub use exec::{ModuleInfo, inspect};
pub use net::{CHOICE, Choice, Link, Network, SERVER};
pub use pipe::Pipe;
pub use tty::Tty;

use std::{any::Any, cell::{Cell, RefCell}, collections::{BTreeMap, BTreeSet, HashMap}, rc::{Rc, Weak}};
use futures::FutureExt;
use usi::{Access, Choosing, Code, Error, ExitStatus, Fd, FdFlags, Grant, NodeKind, Pid, ProcInfo, ProcessInit, Reply, Req, Result, Signal, SoundFormat, SpawnArgs, Val, WindowEvent, WindowSetting};
use vfs::{Clock, NodeRef, Vfs, path};
use wait::Waiters;
use window::Window;

/// A compiled module, opaque to the kernel.
pub type Module = Rc<dyn Any>;
#[async_trait::async_trait(?Send)]
pub trait Host {
    async fn compile(&self, wasm: Vec<u8>) -> Result<Module>;
    /// Starts a worker that runs the module's `_start` and sends system calls back as `init.pid`.
    /// `image` is the memory of a forked process, as the program's worker sent it.
    fn start(&self, init: ProcessInit, module: &Module, image: Option<Box<dyn Any>>) -> Result<Box<dyn Worker>>;
    fn random(&self, bytes: &mut [u8]);
    fn threads(&self) -> bool;
    /// What the browser tells about the computer.
    fn machine(&self) -> usi::Machine;
    /// How much may be stored, and how much of it is free, in bytes.
    async fn space(&self) -> Option<(u64, u64)>;
    /// A WebSocket to a wisp server, which offers these protocols. `tell` hears what comes, after this has returned.
    fn link(&self, url: &str, offer: &[&str], tell: Rc<dyn Fn(Network)>) -> Result<Box<dyn Link>>;
    /// The process table changed.
    fn changed(&self);
    fn window(&self, id: u32, change: WindowChange);
    fn sound(&self, id: u32, change: SoundChange);
    /// A program put this on the clipboard.
    fn copied(&self, text: String);
    /// Asks the user for files (ADR 0024). `owner` is a window's id. None when the user cancels.
    async fn choose(&self, pid: Pid, ask: Choosing, owner: Option<u32>) -> Option<Vec<String>>;
    /// Opens a terminal's window, and returns when it is closed.
    async fn terminal(&self, pid: Pid, ask: usi::Terminal);
}
/// What the desktop has to do to a window.
pub enum WindowChange { /** `owner` is a window's id. */ Open { pid: Pid, title: String, width: u32, height: u32, owner: Option<u32>, popup: bool, transparent: bool, at: Option<(i32, i32)> }, Title(String), Set(WindowSetting), /** Pixels in whatever form the host uses. */ Frame { width: u32, height: u32, pixels: Box<dyn Any> }, Close }
/// What the desktop has to do to a sound (ADR 0026).
pub enum SoundChange { Open { pid: Pid, rate: u32, channels: u32, format: SoundFormat }, /** Interleaved PCM to play after what came before. */ Play { generation: u32, pcm: Vec<u8> }, Pause(bool), /** Stop, forget what waits, and report frames under this count from now on. */ Drop { generation: u32 }, Close }
pub trait Worker {
    fn start_thread(&self, init: ProcessInit) -> Result<()>;
    /// Stops all of the process's threads immediately, whatever they are doing.
    fn terminate(&self);
}

/// Ended processes that the process list still shows, and those kept for a parent that has not asked yet.
const EXITED_KEPT: usize = 100;
/// `SCHED_RESET_ON_FORK`: children do not get the policy's privileges, nor this.
const RESET_ON_FORK: u32 = 0x4000_0000;
const UNASKED_KEPT: usize = 10_000;

/// What an open descriptor refers to. Shared by every descriptor inherited or duplicated from it.
struct Desc { file: File, pos: Cell<u64>, flags: Cell<FdFlags>, rights: Cell<(u64, u64)>, vfs: Vfs, locks: Rc<lock::Locks>, watchers: Rc<inotify::Watchers> }
enum File { Node(NodeRef), Dir { /** Another one when it moves. */ path: RefCell<String>, preopen: Option<String> }, PipeRead(Rc<Pipe>), PipeWrite(Rc<Pipe>), /** One with a name, opened for both. */ PipeBoth(Rc<Pipe>), Tty(Rc<Tty>), /** The other end of a pseudo-terminal, for the program that plays the screen. */ Screen(Rc<Tty>), Null, Zero, /** Reads like `Zero` and has no room. */ Full, /** Its number: Linux has two. */ Random(u8), /** What cannot be read as it is, opened only as a place (Linux's `O_PATH`): a link itself, a named pipe, the place of a socket. */ Spot(String), Clipboard(clipboard::Clip), Dsp(dsp::Dsp), Window(Rc<Window>), Sound(Rc<Sound>), Socket(Rc<socket::Socket>), Datagram(Rc<socket::Datagram>), Event(Rc<event::Event>), Epoll(Rc<watch::Epoll>), Timer { timer: Rc<watch::Timer>, since_start: bool }, Signals(watch::SignalFd), Watcher(Rc<inotify::Watcher>), /** Text made when it was opened, like the files in `/proc`. */ Made(Rc<Vec<u8>>) }
impl Drop for Desc {
    fn drop(&mut self) {
        self.locks.desc_gone(self);
        if self.watchers.any() {
            let bits = if self.flags.get().write { inotify::CLOSE_WRITE } else { inotify::CLOSE_NOWRITE };
            match &self.file { File::Node(n) => if let Some(p) = n.path() { self.watchers.tell(&p, bits); }, File::Dir { path, .. } => self.watchers.tell(&path.borrow(), bits | inotify::ISDIR), _ => {} }
        }
        match &self.file { File::Node(n) => self.vfs.release(n.clone()), File::PipeRead(p) => p.close_reader(), File::PipeWrite(p) => p.close_writer(), File::PipeBoth(p) => { p.close_reader(); p.close_writer(); } File::Tty(t) => t.closed(), File::Screen(t) => t.screen_gone(), _ => {} }
    }
}

struct Proc {
    pid: Pid, ppid: Pid, /** The process at the top of this terminal or launch. */ session: Pid, /** What programs call their session (`setsid`); at first the same. */ sid: Cell<Pid>,
    argv: RefCell<Vec<String>>, env: RefCell<Vec<(String, String)>>, cwd: RefCell<String>, grants: RefCell<Vec<Grant>>,
    fds: RefCell<BTreeMap<Fd, Rc<Desc>>>, close_on_exec: RefCell<BTreeSet<Fd>>, program: RefCell<Option<(Module, Rc<ModuleInfo>)>>, status: RefCell<Option<ExitStatus>>, changed: Waiters, /** The requests that can be interrupted (`Req::Keyed`), and whether they are. */ keys: RefCell<HashMap<u32, bool>>,
    worker: RefCell<Option<Box<dyn Worker>>>, /** Runs in its parent's memory (`Req::Borrow`). */ borrowing: Cell<bool>, threads: Cell<u32>, next_thread: Cell<u32>,
    group: Cell<Pid>, max_fds: Cell<u32>, umask: Cell<u16>, nice: Cell<i32>, /** `Req::Policy` */ policy: Cell<u32>, /** `Req::Processors`: empty for all. */ processors: RefCell<Vec<u8>>, /** `Req::WhenParentEnds`. */ parent_ends: Cell<Option<usi::Signal>>, /** Limits that were set, by Linux's numbers. */ limits: RefCell<HashMap<u32, (u64, u64)>>, terminal: RefCell<Option<Rc<Tty>>>, signals: process::Signals, /** Set while stopped. */ stopped: Cell<Option<Signal>>, /** Stopped or continued, and the parent has not been told. */ news: Cell<Option<Option<Signal>>>, /** The parent has been told how it ended. */ reaped: Cell<bool>,
    started_ms: f64, ended_ms: Cell<Option<f64>>, syscalls: Cell<u64>, memory_bytes: Cell<u64>,
    /** The file of its program. */ exe: RefCell<String>, /** The name it gave itself. */ name: RefCell<Option<String>>, work: work::Work,
}
impl Proc {
    fn begin(&self, cwd: Option<(usi::At, usi::Stat, usi::Changes)>) -> usi::Begin { usi::Begin { fds: self.fds.borrow().keys().copied().collect(), signals: self.signals.masks(), waits: self.signals.held(), cwd } }
    fn alive(&self) -> bool { self.status.borrow().is_none() }
    fn fd(&self, fd: Fd) -> Result<Rc<Desc>> { self.fds.borrow().get(&fd).cloned().ok_or(Code::EBADF.into()) }
    fn allowed(&self, p: &str, write: bool) -> bool {
        if write && path::within(p, "/.ure") { return false; }
        self.grants.borrow().iter().any(|g| path::within(p, &g.path) && (!write || g.access == Access::ReadWrite))
    }
    /// A socket, and whether calls on it wait. One for datagrams does not do what only connections do.
    fn socket(&self, fd: Fd) -> Result<(Rc<socket::Socket>, bool)> { let d = self.fd(fd)?; match &d.file { File::Socket(s) => Ok((s.clone(), !d.flags.get().nonblock)), File::Datagram(_) => Err(Code::ENOTSUP.into()), _ => Err(Code::ENOTSOCK.into()) } }
    fn datagram(&self, fd: Fd) -> Result<Option<(Rc<socket::Datagram>, bool)>> { let d = self.fd(fd)?; match &d.file { File::Datagram(s) => Ok(Some((s.clone(), !d.flags.get().nonblock))), File::Socket(_) => Ok(None), _ => Err(Code::ENOTSOCK.into()) } }
    fn check(&self, p: &str, write: bool) -> Result<()> { if self.allowed(p, write) && !(write && path::within(p, "/dev")) { Ok(()) } else { Err(Error::new(Code::EACCES, p)) } }
    fn info(&self) -> ProcInfo {
        ProcInfo { pid: self.pid, ppid: self.ppid, argv: self.argv.borrow().clone(), cwd: self.cwd.borrow().clone(), status: self.status.borrow().clone(), started_ms: self.started_ms, ended_ms: self.ended_ms.get(), syscalls: self.syscalls.get(),
            memory_bytes: self.memory_bytes.get(), threads: self.threads.get(), open_fds: self.fds.borrow().len() as u32, grants: self.grants.borrow().clone() }
    }
}

type Compiled = (f64, u64, Module, Rc<ModuleInfo>);
/// What the first bytes of a file with this time and size say.
type Head = (f64, u64, exec::Program);
pub struct Kernel {
    /// How often somebody may see something else than before.
    regrants: Cell<u32>, /** Terminals by their numbers. */ ttys: RefCell<BTreeMap<u32, Weak<Tty>>>,
    me: Weak<Kernel>, pub vfs: Vfs, host: Rc<dyn Host>, clock: Rc<dyn Clock>, /** When the system started. */ booted_ms: f64,
    procs: RefCell<BTreeMap<Pid, Rc<Proc>>>, next_pid: Cell<Pid>, modules: RefCell<HashMap<String, Compiled>>, heads: RefCell<HashMap<String, Head>>,
    locks: Rc<lock::Locks>, watchers: Rc<inotify::Watchers>, next_pair: Cell<u64>, /** Those with a name that somebody has open, by their number. */ pipes: RefCell<HashMap<u64, Weak<Pipe>>>, sockets: Rc<socket::Names>, clipboard: Rc<clipboard::Clipboard>, demand: demand::Demand, windows: RefCell<BTreeMap<u32, Weak<Window>>>, next_window: Cell<u32>,
    sounds: RefCell<BTreeMap<u32, Weak<Sound>>>, next_sound: Cell<u32>, /** The number of the request that runs now, if it has one (`Req::Keyed`). */ key: Cell<u32>, load: work::Load, net: Rc<net::Net>, machine: usi::Machine,
}

impl Kernel {
    pub fn new(vfs: Vfs, host: Rc<dyn Host>, clock: Rc<dyn Clock>) -> Rc<Kernel> {
        let (also, later) = (clock.clone(), clock.clone());
        let k = Rc::new_cyclic(|me| Kernel { heads: RefCell::default(), regrants: Cell::new(0), ttys: RefCell::default(), me: me.clone(), vfs, machine: host.machine(), net: net::Net::new(host.clone()), clipboard: clipboard::Clipboard::new(host.clone()), host, load: work::Load::new(clock.steady_ms()), booted_ms: clock.steady_ms(), clock, procs: RefCell::default(), next_pid: Cell::new(1), modules: RefCell::default(), locks: Rc::default(), watchers: inotify::Watchers::new(also), next_pair: Cell::default(), pipes: RefCell::default(), sockets: Rc::default(), demand: demand::Demand::default(), windows: RefCell::default(), next_window: Cell::new(1), key: Cell::default(), sounds: RefCell::default(), next_sound: Cell::new(1) });
        let me = Rc::downgrade(&k);
        k.vfs.on_outside(Box::new(move |path, what| if let Some(k) = me.upgrade().filter(|k| k.watchers.any()) && k.watchers.report(path, what) { later.after(0.0, async move { while let Some((path, what)) = k.watchers.reported() { k.outside(path, what).await; } }.boxed_local()); }));
        k
    }
    fn proc(&self, pid: Pid) -> Option<Rc<Proc>> { self.procs.borrow().get(&pid).cloned() }
    fn add(&self, ppid: Pid, session: Option<Pid>, argv: Vec<String>, env: Vec<(String, String)>, cwd: String, grants: Vec<Grant>) -> Rc<Proc> {
        let pid = self.next_pid.replace(self.next_pid.get() + 1);
        let p = Rc::new(Proc { policy: Cell::default(), processors: RefCell::default(), parent_ends: Cell::default(), pid, ppid, session: session.unwrap_or(pid), sid: Cell::new(session.unwrap_or(pid)), argv: RefCell::new(argv), env: RefCell::new(env), cwd: RefCell::new(cwd), grants: RefCell::new(grants), fds: RefCell::default(), close_on_exec: RefCell::default(), program: RefCell::default(), group: Cell::new(pid), max_fds: Cell::new(calls::MAX_FDS), umask: Cell::new(0o022), nice: Cell::default(), limits: RefCell::default(), terminal: RefCell::default(), signals: process::Signals::default(), stopped: Cell::default(), news: Cell::default(), reaped: Cell::default(), status: RefCell::default(), changed: Waiters::default(), keys: RefCell::default(), worker: RefCell::default(), borrowing: Cell::default(), threads: Cell::new(1), next_thread: Cell::new(1),
            started_ms: self.clock.now_ms(), ended_ms: Cell::default(), syscalls: Cell::default(), memory_bytes: Cell::default(), exe: RefCell::default(), name: RefCell::default(), work: work::Work::default() });
        self.procs.borrow_mut().insert(pid, p.clone());
        p
    }
    /// Registers trusted code outside any worker (the desktop) as a process, so it uses the same calls as everyone else.
    pub fn create_root(&self, grants: Vec<Grant>) -> Pid { self.add(0, None, vec!["desktop".into()], vec![], "/".into(), grants).pid }
    pub fn processes(&self) -> Vec<ProcInfo> { self.procs.borrow().values().map(|p| ProcInfo { ppid: self.parent(p), ..p.info() }).collect() }
    /// Whether lists of processes have it: one that ended until its parent has asked, unless nobody is left to ask.
    fn listed(&self, p: &Proc) -> bool { !p.reaped.get() && (p.alive() || p.ppid == 0 || self.proc(p.ppid).is_some_and(|q| q.alive())) }
    /// The parent as others see it: when that has ended, the first process takes its place.
    fn parent(&self, p: &Proc) -> Pid { if p.ppid == 0 || self.proc(p.ppid).is_some_and(|q| q.alive()) { p.ppid } else { 1 } }
    pub fn note_memory(&self, pid: Pid, bytes: u64) { if let Some(p) = self.proc(pid) { p.memory_bytes.set(bytes); } }
    /// The process's worker failed outside the program itself.
    pub fn worker_failed(&self, pid: Pid, why: String) { if let Some(p) = self.proc(pid) { self.finish(&p, ExitStatus { code: 134, signal: None, error: Some(why) }); } }

    /// Replaces a running process's grants and closes files it could no longer open.
    pub fn set_grants(&self, pid: Pid, grants: Vec<Grant>) -> Result<()> {
        let p = self.proc(pid).filter(|p| p.alive()).ok_or(Code::ESRCH)?;
        *p.grants.borrow_mut() = grants;
        self.regrants.set(self.regrants.get().wrapping_add(1));
        let lost: Vec<_> = p.fds.borrow().iter().filter(|(_, d)| match &d.file { File::Node(n) => n.path().is_some_and(|path| !p.allowed(&path, d.flags.get().write)), _ => false }).map(|(fd, _)| *fd).collect();
        let closed: Vec<_> = lost.iter().filter_map(|fd| p.fds.borrow_mut().remove(fd)).collect();
        drop(closed);
        self.host.changed();
        Ok(())
    }

    /// These processes and everything they started, directly or not. Pids only grow, so one pass finds them all.
    fn with_descendants(&self, pids: &[Pid]) -> Vec<Rc<Proc>> {
        let mut found: Vec<Rc<Proc>> = vec![];
        for p in self.procs.borrow().values() { if pids.contains(&p.pid) || found.iter().any(|f| f.pid == p.ppid) { found.push(p.clone()); } }
        found
    }
    fn finish(&self, p: &Proc, status: ExitStatus) {
        if !p.alive() { return; }
        if let Some(w) = p.worker.take() { w.terminate(); }
        self.waits(p);
        *p.status.borrow_mut() = Some(status);
        p.ended_ms.set(Some(self.clock.now_ms())); p.threads.set(0);
        // Closing descriptors wakes others (pipes), so nothing may be borrowed here.
        let fds = std::mem::take(&mut *p.fds.borrow_mut());
        drop(fds);
        self.locks.ended(p.pid);
        self.leaves_terminal(p);
        drop(p.terminal.take()); drop(p.program.take());
        p.changed.wake();
        self.demand.changed.wake();
        self.tell_parent(p);
        self.end_borrowers(p);
        let children: Vec<_> = self.procs.borrow().values().filter(|c| c.ppid == p.pid && c.alive()).cloned().collect();
        for c in children { if let Some(s) = c.parent_ends.get() { self.signal(&c, s); } }
        let mut procs = self.procs.borrow_mut();
        // A parent may still ask how its child ended.
        let (asked, unasked): (Vec<_>, Vec<_>) = procs.values().filter(|p| !p.alive()).partition(|p| p.reaped.get() || procs.get(&p.ppid).is_none_or(|q| !q.alive() || q.ppid == 0));
        let old: Vec<Pid> = [(asked, EXITED_KEPT), (unasked, UNASKED_KEPT)].iter().flat_map(|(v, keep)| v.iter().take(v.len().saturating_sub(*keep)).map(|p| p.pid).collect::<Vec<_>>()).collect();
        for pid in old { procs.remove(&pid); }
        drop(procs);
        self.host.changed();
    }

    /// A terminal whose programs die with it.
    pub fn open_terminal(&self, size: (u16, u16), on_output: Box<dyn Fn(&[u8])>) -> Terminal {
        let k = self.me.clone();
        let tty = Tty::new(size, on_output, Box::new(move |pids| { let Some(k) = k.upgrade() else { return }; for p in k.with_descendants(pids) { k.signal(&p, Signal::Int); } }));
        self.number(&tty);
        Terminal { tty, kernel: self.me.clone(), sessions: RefCell::default() }
    }

    fn window(&self, id: u32) -> Option<Rc<Window>> { self.windows.borrow().get(&id).and_then(Weak::upgrade) }
    /// Something the user did in a window. Ignored when the window has just gone.
    pub fn window_event(&self, id: u32, e: WindowEvent) { if let Some(w) = self.window(id) { w.push(e); } }
    /// The latest frame of a window has reached the screen.
    pub fn window_shown(&self, id: u32) { if let Some(w) = self.window(id) { w.shown(); } }
    /// The page has played this many frames of a sound, counted since the drop that began `generation`.
    pub fn sound_played(&self, id: u32, generation: u32, frames: u64) { if let Some(s) = self.sounds.borrow().get(&id).and_then(Weak::upgrade) { s.played(generation, frames); } }

    pub async fn call(&self, pid: Pid, req: Req) -> Reply { self.call_with(pid, req, None).await }
    /// What every answer says, so that programs know whether what they saw still holds.
    pub fn changes(&self) -> usi::Changes { self.seen(self.vfs.changes()) }
    fn seen(&self, mut c: usi::Changes) -> usi::Changes { c.names = c.names.wrapping_add(self.regrants.get()); c }
    /// Performs one system call for a process. Calls that wait are abandoned if the process ends.
    pub async fn call_with(&self, pid: Pid, req: Req, attached: Option<Box<dyn Any>>) -> Reply {
        let p = self.proc(pid).filter(|p| p.alive()).ok_or(Code::ESRCH)?;
        p.syscalls.set(p.syscalls.get() + 1);
        let listens = match &req { Req::AwaitSignal => true, Req::Keyed { req, .. } => matches!(**req, Req::AwaitSignal), _ => false };
        if let Req::Idle(all) = req { p.work.idle.set(all); if all { self.waits(&p); } else { self.computes(&p); } return Ok(Val::Unit); }
        if !listens { p.work.calls.set(p.work.calls.get() + 1); self.waits(&p); }
        self.while_stopped(&p).await;
        let up = async { if p.ppid != 0 { for at in req.places().into_iter().flatten().filter(|a| a.path.contains("..")) { self.goes_up(&p, at).await?; } } Ok(()) }.await;
        let r = match up { Ok(()) => self.dispatch(&p, req, attached).await, Err(e) => Err(e) };
        self.while_stopped(&p).await;
        if !listens { p.work.calls.set(p.work.calls.get() - 1); self.computes(&p); }
        r
    }
}

pub struct Terminal { pub tty: Rc<Tty>, kernel: Weak<Kernel>, sessions: RefCell<Vec<Pid>> }
impl Terminal {
    /// Starts a program attached to this terminal, as a child of the desktop.
    pub async fn spawn(&self, args: SpawnArgs) -> Result<Pid> {
        let k = self.kernel.upgrade().ok_or(Code::ESRCH)?;
        let root = k.proc(1).ok_or(Code::ESRCH)?;
        let flags = FdFlags { read: true, write: true, ..FdFlags::default() };
        let d = k.desc(File::Tty(self.tty.clone()), flags, (0, 0));
        let pid = k.spawn(&root, args, (0..3).map(|fd| (fd, d.clone())).collect()).await?;
        if let Some(p) = k.proc(pid).filter(|p| p.alive()) { *p.terminal.borrow_mut() = Some(self.tty.clone()); self.tty.set_group(pid); self.tty.owner.set(p.session); self.tty.session.set(p.sid.get()); }
        self.sessions.borrow_mut().push(pid);
        Ok(pid)
    }
    /// Ends input and hangs up everything started from here.
    pub fn close(&self) {
        self.tty.hangup();
        let Some(k) = self.kernel.upgrade() else { return };
        let sessions = self.sessions.take();
        let ours: Vec<_> = k.procs.borrow().values().filter(|p| p.alive() && sessions.contains(&p.session)).cloned().collect();
        for p in ours { k.signal(&p, Signal::Hup); }
    }
}
fn unit(r: Result<()>) -> Reply { r.map(|_| Val::Unit) }
