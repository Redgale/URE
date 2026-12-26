//! A kernel without a browser.
#![allow(dead_code)]
use futures::future::LocalBoxFuture;
use kernel::{Host, Kernel, Link, Network, Module, SoundChange, WindowChange, Worker};
use std::{any::Any, cell::RefCell, future::Future, rc::Rc, time::Duration};
use usi::*;
use vfs::{Clock, MemoryBackend, MemoryJournal, Options, Vfs};

pub struct TokioClock;
impl Clock for TokioClock {
    fn now_ms(&self) -> f64 { thread_local!(static START: std::time::Instant = std::time::Instant::now()); 1.7e12 + START.with(|s| s.elapsed().as_secs_f64() * 1000.0) }
    fn after(&self, ms: f64, f: LocalBoxFuture<'static, ()>) { tokio::task::spawn_local(async move { tokio::time::sleep(Duration::from_secs_f64(ms / 1000.0)).await; f.await }); }
}
/// Starts nothing: tests act as the process by calling the kernel with its pid.
#[derive(Default)]
pub struct FakeHost { pub started: RefCell<Vec<ProcessInit>>, pub stopped: Rc<RefCell<Vec<Pid>>>, pub threads: bool, pub images: RefCell<Vec<&'static str>>, pub windows: RefCell<Vec<(u32, String)>>, pub copied: RefCell<Vec<String>>, pub sounds: RefCell<Vec<(u32, String)>>, /** What was played last. */ pub pcm: RefCell<Vec<u8>>,
    /** What the user chooses, what was asked, and whether the user never answers. */ pub chosen: RefCell<Option<Vec<String>>>, pub asked: RefCell<Vec<(Pid, String)>>, pub waits: std::cell::Cell<bool>,
    /** Connections to a wisp server: where, what was offered, and how to speak as the server. */ pub links: RefCell<Vec<(String, Vec<String>, Rc<dyn Fn(Network)>)>>, pub sent: Rc<RefCell<Vec<Vec<u8>>>> }
struct FakeLink(Rc<RefCell<Vec<Vec<u8>>>>);
impl Link for FakeLink { fn send(&self, m: &[u8]) { self.0.borrow_mut().push(m.to_vec()); } }
struct FakeWorker(Pid, Rc<RefCell<Vec<Pid>>>);
impl Worker for FakeWorker { fn start_thread(&self, _: ProcessInit) -> Result<()> { Ok(()) } fn terminate(&self) { self.1.borrow_mut().push(self.0) } }
#[async_trait::async_trait(?Send)]
impl Host for FakeHost {
    async fn compile(&self, b: Vec<u8>) -> Result<Module> { Ok(Rc::new(b) as Rc<dyn Any>) }
    fn random(&self, b: &mut [u8]) { b.fill(4) }
    fn start(&self, i: ProcessInit, _: &Module, image: Option<Box<dyn Any>>) -> Result<Box<dyn Worker>> { self.images.borrow_mut().extend(image.map(|i| *i.downcast_ref::<&str>().unwrap())); let p = i.pid; self.started.borrow_mut().push(i); Ok(Box::new(FakeWorker(p, self.stopped.clone()))) }
    fn threads(&self) -> bool { self.threads }
    fn link(&self, url: &str, offer: &[&str], tell: Rc<dyn Fn(Network)>) -> Result<Box<dyn Link>> { self.links.borrow_mut().push((url.into(), strs(offer), tell)); Ok(Box::new(FakeLink(self.sent.clone()))) }
    fn machine(&self) -> Machine { Machine { cores: 4, memory: Some(8 << 30), browser: "Chrome 158".into() } }
    async fn space(&self) -> Option<(u64, u64)> { Some((1000 << 20, 900 << 20)) }
    fn changed(&self) {}
    fn copied(&self, text: String) { self.copied.borrow_mut().push(text); }
    async fn choose(&self, pid: Pid, c: Choosing, owner: Option<u32>) -> Option<Vec<String>> {
        let filters = c.filters.iter().map(|(n, p)| format!("{n}: {}", p.join(" "))).collect::<Vec<_>>().join("; ");
        self.asked.borrow_mut().push((pid, format!("{:?} {} in {} as {}, {filters}, of {}", c.kind, c.title, c.folder, c.name, owner.map_or("none".into(), |o| o.to_string()))));
        if self.waits.get() { futures::future::pending::<()>().await; }
        self.chosen.borrow().clone()
    }
    async fn terminal(&self, pid: Pid, a: usi::Terminal) {
        self.asked.borrow_mut().push((pid, format!("{:?} in {} with {:?}, {:?}, {:?}, hold {}", a.args.argv, a.args.cwd.unwrap(), a.args.env.unwrap(), a.args.grants.unwrap(), a.title, a.hold)));
        if self.waits.get() { futures::future::pending::<()>().await; }
    }
    fn sound(&self, id: u32, c: SoundChange) { if let SoundChange::Play { pcm, .. } = &c { *self.pcm.borrow_mut() = pcm.clone(); } self.sounds.borrow_mut().push((id, match c {
        SoundChange::Open { pid, rate, channels, format } => format!("open {pid} {rate}x{channels} {format:?}"), SoundChange::Play { generation, pcm } => format!("play {generation}, {} bytes", pcm.len()),
        SoundChange::Pause(p) => format!("pause {p}"), SoundChange::Drop { generation } => format!("drop {generation}"), SoundChange::Close => "close".into() })); }
    fn window(&self, id: u32, c: WindowChange) { self.windows.borrow_mut().push((id, match c { WindowChange::Open { pid, title, width, height, owner, popup, transparent, at } => format!("open {pid} {title} {width}x{height}{}{}{}{}", if popup { " popup" } else { "" }, if transparent { " transparent" } else { "" }, owner.map_or(String::new(), |o| format!(" of {o}")), at.map_or(String::new(), |(x, y)| format!(" at {x},{y}"))), WindowChange::Title(t) => format!("title {t}"),
        WindowChange::Set(s) => match s { WindowSetting::Position { x, y } => format!("position {x},{y}"), WindowSetting::Size { width, height } => format!("size {width}x{height}"), WindowSetting::Resizable(r) => format!("resizable {r}"), WindowSetting::Grab(g) => format!("grab {g}"), WindowSetting::Cursor(c) => format!("cursor {c}"), WindowSetting::Bare(b) => format!("bare {b}"), WindowSetting::Drag { x, y } => format!("drag {x},{y}"), WindowSetting::Maximized(m) => format!("maximized {m}"), WindowSetting::Minimize => "minimize".into(), WindowSetting::Pointer { width, height, x, y, pixels } => format!("pointer {width}x{height} at {x},{y}, {} bytes", pixels.len()) }, WindowChange::Frame { width, height, pixels } => format!("frame {width}x{height} {}", pixels.downcast_ref::<&str>().unwrap()), WindowChange::Close => "close".into() })); }
}
pub struct T { pub b: Rc<MemoryBackend>, pub k: Rc<Kernel>, pub h: Rc<FakeHost>, pub d: Pid }
impl T {
    pub async fn new() -> T {
        let b = Rc::new(MemoryBackend::default()); let vfs = Vfs::new(b.clone(), Rc::new(MemoryJournal::default()), Rc::new(TokioClock), Options { flush_delay_ms: 1e9, on_unsaved: None });
        let h = Rc::new(FakeHost::default()); let k = Kernel::new(vfs, h.clone(), Rc::new(TokioClock)); let d = k.create_root(vec![Grant::rw("/")]);
        let t = T { b, k, h, d }; for p in ["/usr", "/usr/bin", "/tmp", "/home", "/home/a"] { t.c(Req::Mkdir { at: p.into() }).await.unwrap(); } t.file("/bin/cat", WASM).await; t
    }
    pub async fn c(&self, r: Req) -> Reply { self.k.call(self.d, r).await }
    pub async fn fd(&self, pid: Pid, p: &str, f: OpenFlags) -> Result<Fd> { self.k.call(pid, Req::Open { at: p.into(), flags: f }).await?.num().map(|n| n as Fd) }
    pub async fn file(&self, p: &str, b: &[u8]) { let fd = self.fd(self.d, p, OpenFlags { truncate: true, ..W }).await.unwrap(); self.c(Req::Write { fd, data: b.to_vec(), at: None }).await.unwrap(); self.c(Req::Close { fd }).await.unwrap(); }
    pub async fn spawn(&self, a: &[&str], f: impl FnOnce(&mut SpawnArgs)) -> Result<Pid> { let (r, w) = self.pipe().await; let mut s = SpawnArgs { argv: a.iter().map(|s| s.to_string()).collect(), stdio: Some([r, w, w]), ..Default::default() }; f(&mut s); self.c(Req::Spawn(s)).await?.num().map(|n| n as Pid) }
    pub async fn pipe(&self) -> (Fd, Fd) { match self.c(Req::Pipe).await.unwrap() { Val::Fds(a, b) => (a, b), _ => panic!() } }
    pub async fn read(&self, fd: Fd, len: u32, at: Option<u64>) -> Result<Vec<u8>> { self.c(Req::Read { fd, len, at }).await?.data() }
}
pub const WASM: &[u8] = b"\0asm\x01\0\0\0";
pub const R: OpenFlags = OpenFlags { asks: false, read: true, write: false, append: false, nonblock: false, create: false, exclusive: false, truncate: false, directory: false, rights: (0, 0), mode: None };
pub const W: OpenFlags = OpenFlags { write: true, create: true, ..R };
pub fn strs(v: &[&str]) -> Vec<String> { v.iter().map(|s| s.to_string()).collect() }
pub async fn local<F: Future>(f: F) -> F::Output { tokio::task::LocalSet::new().run_until(async { tokio::time::timeout(Duration::from_secs(5), f).await.expect("test hung") }).await }
#[macro_export] macro_rules! t { ($name:ident, |$t:ident| $b:block) => { #[tokio::test(flavor = "current_thread")] async fn $name() { local(async { let $t = T::new().await; $b }).await } } }
#[macro_export] macro_rules! err { ($e:expr, $c:ident) => { assert_eq!($e.await.map(|_| ()).unwrap_err().code, Code::$c, "{}", stringify!($e)) } }
pub async fn blocked<F: Future + Unpin>(f: &mut F) -> bool { tokio::time::timeout(Duration::from_millis(5), f).await.is_err() }

