//! Linux's system calls (ADR 0032) for programs built with musl (sdk/musl): the numbers and structures of a 32-bit processor with
//! the generic table and 64-bit time, as 32-bit RISC-V has. Results are Linux's too: a number, or a negative error number.
use crate::{Core, unit, wasi::{self, Dirent}};
use std::{collections::HashMap, rc::Rc};
use usi::{Signal, At, TtyAsk, Change, Code, DspAsk, DspState, Error, Fd, FdInfo, FdKind, LockKind, NodeKind, OpenFlags, Pid, Req, Result, Stat, TtyMode, Val, Want, Whence, Who};

/// A child that runs in this process's memory until it starts a program or ends (sdk/musl/src/ure/borrow.c), and what this process
/// gets back then.
pub struct Borrowed { pub child: Pid, memory: Option<(u32, js_sys::Uint8Array)>, listings: HashMap<Fd, Rc<Vec<Dirent>>>, places: HashMap<Fd, u64>, synced: HashMap<Fd, u8>, /** What this process knew ahead, while the child has its own (addresses only). */ pub ahead: Option<crate::ahead::Ahead> }
/// 0 ends the innermost one of this thread, and -1 - N makes it exit with the code N before that; 1 begins one; 2 as well, and its end
/// brings the memory back; an address does the same, but what is below it (the free part of the stack) is not kept. Returns the child.
pub async fn borrow(c: &Rc<Core>, kind: u32) -> i32 {
    let thread = c.thread.get();
    if kind == 0 || kind > !256 {
        if kind != 0 { c.sys(Req::Exit { code: !kind as i32, error: None }).await.ok(); }
        let Some(b) = c.borrowed.borrow_mut().get_mut(&thread).and_then(Vec::pop) else { return -errno(Code::EINVAL) };
        if let Some((from, m)) = b.memory { c.memory.restore(from, &m).ok(); }
        if let Some(a) = b.ahead { let child = c.ahead.replace(a); c.ahead.borrow_mut().child_left(child, c.held.get()); }
        (*c.listings.borrow_mut(), *c.places.borrow_mut(), *c.synced.borrow_mut()) = (b.listings, b.places, b.synced);
        return b.child as i32;
    }
    let begin = async {
        let child = number(c, Req::Borrow).await? as Pid;
        let memory = match kind { 1 => None, 2 => Some((0, c.memory.from(0)?)), from => Some((from, c.memory.from(from)?)) };
        c.borrowed.borrow_mut().entry(thread).or_default().push(Borrowed { child, memory, ahead: if kind > 2 { let own = c.ahead.borrow_mut().child(); Some(c.ahead.replace(own)) } else { None }, listings: c.listings.borrow().clone(), places: c.places.borrow().clone(), synced: c.synced.borrow().clone() });
        Ok(child as i32)
    };
    begin.await.unwrap_or_else(|e: Error| -errno(e.code))
}
pub fn as_child(c: &Core) -> bool { c.borrowed.borrow().get(&c.thread.get()).is_some_and(|v| !v.is_empty()) }

/// Which Linux the interface is that of. Programs compare this with what they need.
const RELEASE: &str = usi::LINUX_RELEASE;
const PAGE: u32 = 4096;
/// A number that Linux does not use, for sdk/musl/src/ure/signal.c.
const SIGNAL_SENDER: u32 = 0x10001;
pub const UID: u32 = 1000;
const AT_FDCWD: i32 = -100;
const AT_SYMLINK_NOFOLLOW: u32 = 0x100;
const AT_SYMLINK_FOLLOW: u32 = 0x400;
const AT_REMOVEDIR: u32 = 0x200;
const AT_EACCESS: u32 = 0x200;
const AT_EMPTY_PATH: u32 = 0x1000;
const O_CREAT: u32 = 0o100;
const O_EXCL: u32 = 0o200;
const O_TRUNC: u32 = 0o1000;
const O_APPEND: u32 = 0o2000;
pub const O_NONBLOCK: u32 = 0o4000;
const O_DSYNC: u32 = 0o10000;
const O_DIRECTORY: u32 = 0o200000;
pub const O_CLOEXEC: u32 = 0o2000000;
const O_NOFOLLOW: u32 = 0o400000;
const O_NOCTTY: u32 = 0o400;
const O_PATH: u32 = 0o10000000;

pub fn errno(c: Code) -> i32 {
    use Code::*;
    match c {
        E2BIG => 7, EPERM => 1, ENOENT => 2, ESRCH => 3, EINTR => 4, EIO => 5, ENXIO => 6, ENOEXEC => 8, EBADF => 9, EXDEV => 18, ECHILD => 10, EAGAIN => 11, ENOMEM => 12, EACCES => 13, EFAULT => 14, EBUSY => 16,
        EEXIST => 17, ENOTDIR => 20, EISDIR => 21, EINVAL => 22, EMFILE => 24, ENOTTY => 25, EFBIG => 27, ENOSPC => 28, ESPIPE => 29, EPIPE => 32, ERANGE => 34, ENAMETOOLONG => 36, ENOSYS => 38,
        ENOTEMPTY => 39, ELOOP => 40, ENOTSOCK => 88, EDESTADDRREQ => 89, EMSGSIZE => 90, EPROTOTYPE => 91, ENOTSUP => 95, EADDRINUSE => 98, EISCONN => 106, ENOTCONN => 107, ENETUNREACH => 101, ECONNRESET => 104, ETIMEDOUT => 110, ECONNREFUSED => 111, EALREADY => 114, EINPROGRESS => 115, EHOSTUNREACH => 113, ECANCELED => 125,
        // Where URE does not let a program go, Linux would say that it lacks permission.
        ENOTCAPABLE => 13,
    }
}
fn no(c: Code) -> Result<i32> { Err(c.into()) }
fn wide(low: u32, high: u32) -> u64 { low as u64 | (high as u64) << 32 }

/// Numbers in the order in which a structure has them.
#[derive(Default)]
pub struct Out(pub Vec<u8>);
impl Out {
    pub fn u16(mut self, v: u16) -> Self { self.0.extend(v.to_le_bytes()); self }
    pub fn u32(mut self, v: u32) -> Self { self.0.extend(v.to_le_bytes()); self }
    pub fn u64(mut self, v: u64) -> Self { self.0.extend(v.to_le_bytes()); self }
    /// `struct statx_timestamp`.
    pub fn time(self, ms: f64) -> Self { let ns = wasi::file_ns(ms); self.u64(ns.div_euclid(1_000_000_000) as u64).u32(ns.rem_euclid(1_000_000_000) as u32).u32(0) }
}

/// What a file is, for `statx`.
pub struct Node { pub mode: u32, pub size: u64, pub mtime_ms: f64, pub atime_ms: f64, pub ino: u64, pub links: u32, pub device: (u32, u32) }
/// The process of a thread, by the number that `gettid` gives it. A process's own number is what it was.
fn process_of(id: u32) -> Pid { if (id as i32) < 0 { id } else { id % 0x4000 } }
/// `SCHED_RESET_ON_FORK`, and the size of `struct sched_attr` in its first version.
const RESET_ON_FORK: u32 = 0x4000_0000;
const ATTR: u32 = 48;
/// The numbers that Linux gives to these devices.
fn numbers(path: &str) -> (u32, u32) { match path { "/dev/null" => (1, 3), "/dev/zero" => (1, 5), "/dev/full" => (1, 7), "/dev/random" => (1, 8), "/dev/urandom" => (1, 9), "/dev/tty" => (5, 0), "/dev/ptmx" => (5, 2), "/dev/dsp" => (14, 3), _ => path.strip_prefix("/dev/pts/").and_then(|n| n.parse().ok()).map_or((0, 0), |n| (136, n)) } }
/// Of an open terminal: its path and numbers. Its `ino` is that of Linux's file system for them.
fn terminal(ino: u64) -> (String, (u32, u32)) { match ino { 0 => ("/dev/tty".into(), (5, 0)), 2 => ("/dev/ptmx".into(), (5, 2)), n => (format!("/dev/pts/{}", n - 3), (136, n as u32 - 3)) } }
impl Node {
    fn of(s: &Stat, path: &str) -> Node {
        let (kind, usual) = match s.kind { NodeKind::File => (0o100000, 0o644), NodeKind::Dir => (0o40000, 0o755), NodeKind::Device => (0o20000, 0o666), NodeKind::Link => (0o120000, 0o777), NodeKind::Pipe => (0o10000, 0o644), NodeKind::Socket => (0o140000, 0o777) };
        let mode = kind | s.mode.unwrap_or(usual) as u32;
        Node { mode, size: s.size, mtime_ms: s.mtime_ms, atime_ms: s.atime_ms, ino: if s.kind == NodeKind::Device && s.ino == u64::MAX { numbers(path).1 as u64 } else { s.ino }, links: s.links, device: numbers(path) }
    }
    pub fn open(i: &FdInfo) -> Node {
        let mode = match i.kind {
            FdKind::File => 0o100644, FdKind::Dir => 0o40755, FdKind::Tty | FdKind::Null => 0o20666, FdKind::Pipe => 0o10600, FdKind::Socket | FdKind::Packets | FdKind::Datagram => 0o140777,
            // Linux gives these no kind either.
            FdKind::Window | FdKind::Event | FdKind::Sound | FdKind::Watcher => 0o600,
            FdKind::Link => 0o120777,
        };
        let mode = i.mode.map_or(mode, |m| mode & 0o170000 | m as u32);
        let device = match i.kind { FdKind::Null if i.ino == 0 => (0, 0), FdKind::Null => (if i.ino > 255 { i.ino as u32 >> 8 } else { 1 }, i.ino as u32 & 255), FdKind::Tty => terminal(i.ino).1, _ => (0, 0) };
        Node { mode, size: if matches!(i.kind, FdKind::File | FdKind::Link) { i.size } else { 0 }, mtime_ms: i.mtime_ms, atime_ms: i.atime_ms, ino: if i.kind == FdKind::Null { i.ino & 255 } else { i.ino }, links: i.links, device }
    }
    /// `struct statx`, 256 bytes.
    fn statx(&self) -> Vec<u8> {
        let mut o = Out::default().u32(0xfff).u32(PAGE).u64(0).u32(self.links).u32(UID).u32(UID).u16(self.mode as u16).u16(0).u64(self.ino).u64(self.size).u64(self.size.div_ceil(PAGE as u64) * (PAGE as u64 / 512)).u64(0);
        // Read, made, its data or anything else about it changed.
        for ms in [self.atime_ms, self.mtime_ms, self.mtime_ms, self.mtime_ms] { o = o.time(ms); }
        // The devices, the terminals and everything else are three file systems, as on Linux. Some of their files have the same `ino`.
        let on = match self.device.0 { 0 => 1, 136 => 6, _ => 5 };
        let mut b = o.u32(self.device.0).u32(self.device.1).u32(0).u32(on).0;
        b.resize(256, 0);
        b
    }
}

/// What a terminal does with keys and line ends, as `struct termios` of the kernel (36 bytes).
fn termios(m: &TtyMode) -> Vec<u8> {
    let set = |flags: u32, on: bool, bits: u32| if on { flags | bits } else { flags & !bits };
    let [input, output, control, local] = m.flags;
    // Both bits of the output have to be set. When they are not, it is as it was given.
    let output = if (output & 5 == 5) == m.nl_to_crnl { output } else { set(output, m.nl_to_crnl, 5) };
    let mut b = Out::default().u32(set(input, m.cr_to_nl, 0x100)).u32(output).u32(control).u32(set(set(set(local, m.signals, 1), m.canonical, 2), m.echo, 8)).0;
    let mut keys = m.keys;
    keys[5] = m.time; keys[6] = m.min;
    b.push(0); b.extend(keys);
    b
}
fn tty_mode(b: &[u8]) -> TtyMode {
    let word = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let (input, output, local) = (word(0), word(4), word(12));
    TtyMode { echo: local & 8 != 0, canonical: local & 2 != 0, signals: local & 1 != 0, cr_to_nl: input & 0x100 != 0, nl_to_crnl: output & 5 == 5, min: b[17 + 6], time: b[17 + 5],
        flags: [input, output, word(8), local], keys: std::array::from_fn(|i| match i { 5 => 0, 6 => 1, _ => b[17 + i] }) }
}

/// What a program finds on its stack at the start: the number of arguments, the arguments, the environment and the auxiliary vector.
/// Its addresses are for `at`.
fn stack(c: &Core, at: u32) -> Vec<u8> {
    let (argv, env) = (&c.init.argv, c.env());
    let mut random = [0u8; 16];
    wasi::random(&mut random).ok();
    // AT_PAGESZ, AT_CLKTCK, AT_UID, AT_EUID, AT_GID, AT_EGID, AT_SECURE, AT_HWCAP; then AT_RANDOM, AT_EXECFN and AT_PLATFORM, which are addresses.
    let numbers = [(6, PAGE), (17, 100), (11, UID), (12, UID), (13, UID), (14, UID), (23, 0), (16, 0)];
    let words = 1 + argv.len() + 1 + env.len() + 1 + 2 * (numbers.len() + 3 + 1);
    let mut text = random.to_vec();
    let base = at + words as u32 * 4;
    let mut place = |s: &str| { let p = base + text.len() as u32; text.extend(usi::bytes_of(s).iter()); text.push(0); p };
    let mut o = Out::default().u32(argv.len() as u32);
    let args: Vec<u32> = argv.iter().map(|a| place(a)).collect();
    for p in &args { o = o.u32(*p); }
    o = o.u32(0);
    for e in &env { o = o.u32(place(e)); }
    o = o.u32(0);
    for (k, v) in numbers { o = o.u32(k).u32(v); }
    let platform = place("wasm32");
    let mut b = o.u32(25).u32(base).u32(31).u32(args.first().copied().unwrap_or(base)).u32(15).u32(platform).u32(0).u32(0).0;
    b.extend(text);
    b
}
/// The imports of module `linux` other than `syscall` (sdk/musl/crt/wasm32/crt1.c).
pub fn start_size(c: &Core) -> i32 { stack(c, 0).len() as i32 }
pub fn start(c: &Core, at: u32) -> Result<()> {
    let b = stack(c, at);
    let length = |v: &[String]| v.iter().map(|a| usi::bytes_of(a).len() as u32 + 1).sum::<u32>();
    let first = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
    if first != 0 { c.arguments.set((first, length(&c.init.argv), length(&c.env()))); }
    c.memory.put(at, &b)
}
/// The arguments as they are now: programs write something else over them. Linux looks when somebody asks. URE cannot look into another's
/// memory, so this is for when a program sets its name, which goes with it. As there, what no longer ends where it did goes on over the environment.
fn arguments(c: &Core) -> Option<Vec<String>> {
    let (at, args, env) = c.arguments.get();
    let mut b = c.memory.get(at, args + env).ok()?;
    let end = if args == 0 { return None } else if b[args as usize - 1] == 0 { args as usize } else { b.iter().position(|b| *b == 0).unwrap_or(b.len()) };
    b.truncate(end);
    while b.last() == Some(&0) { b.pop(); }
    Some(b.split(|b| *b == 0).map(usi::text_of).collect())
}

/// Milliseconds since the system started, the same clock for all programs.
pub fn uptime_ms(c: &Core) -> f64 { (wasi::time_origin() + wasi::performance_now() - c.init.booted_ms).max(0.0) }
/// Clocks that say how long a program has computed, also those of a process's or a thread's number. The parts of threads are known to `thread_ms` in
/// threads.js, which the C library asks first.
fn computed(c: &Core, id: u32) -> Result<bool> {
    if (id as i32) >= 0 { return Ok(matches!(id, 2 | 3)); }
    let of = process_of(!((id as i32) >> 3) as u32);
    if !matches!(id & 7, 2 | 6) || of != 0 && of != c.init.pid { return Err(Code::EINVAL.into()); }
    Ok(true)
}
async fn clock_now(c: &Core, id: u32) -> Result<u64> { if computed(c, id)? { Ok((c.sys(Req::Times).await?.span()?.0 * 1e6) as u64) } else { clock_ns(c, id) } }
fn clock_ns(c: &Core, id: u32) -> Result<u64> {
    // The number of nanoseconds is more than a float holds exactly.
    if matches!(id, 0 | 5 | 8 | 11) { return Ok(js_sys::Date::now() as u64 * 1_000_000); }
    Ok(match id { 1 | 4 | 6 | 7 | 9 => uptime_ms(c) * 1e6, 2 | 3 => wasi::performance_now() * 1e6, _ => return Err(Code::EINVAL.into()) } as u64)
}
/// A length of time from `struct __kernel_timespec`. Null is none.
pub fn span_ms(c: &Core, ptr: u32) -> Result<Option<f64>> {
    if ptr == 0 { return Ok(None); }
    let (s, ns) = (c.memory.u64(ptr)? as i64, c.memory.u32(ptr + 8)? as i32);
    if s < 0 || !(0..1_000_000_000).contains(&ns) { return Err(Code::EINVAL.into()); }
    Ok(Some(s as f64 * 1e3 + ns as f64 / 1e6))
}
fn put_time(c: &Core, ptr: u32, ns: u64) -> Result<()> { c.memory.put(ptr, &Out::default().u64(ns / 1_000_000_000).u64(ns % 1_000_000_000).0) }

/// A path as Linux takes it: from the working directory, or from the directory `dir`, which it may leave.
async fn at(c: &Core, dir: u32, path: u32, flags: u32) -> Result<At> {
    let (path, dir) = (c.memory.c_text(path)?, dir as i32);
    if path.is_empty() {
        if flags & AT_EMPTY_PATH == 0 { return Err(Code::ENOENT.into()); }
        return Ok(if dir == AT_FDCWD { At::from(".") } else { At { dir: Some(dir as Fd), path } });
    }
    if path.starts_with('/') || dir == AT_FDCWD { return Ok(At { dir: None, path }); }
    let dir = dir as Fd;
    if !path.split('/').any(|p| p == "..") { return Ok(At { dir: Some(dir), path }); }
    if c.info(dir).await?.kind != FdKind::Dir { return Err(Code::ENOTDIR.into()); }
    Ok(At { dir: None, path: format!("{}/{path}", c.sys(Req::PathOf { fd: dir }).await?.text()?) })
}
/// Where the links in `/proc` lead: those of any process to its program and folders, and the caller's own to its open files.
async fn link(c: &Core, path: &str) -> Result<Option<String>> {
    let Some((of, rest)) = path.strip_prefix("/proc/").and_then(|p| p.split_once('/')) else { return Ok(None) };
    let me = c.init.pid;
    let of = if of == "self" { me } else if let Ok(pid) = of.parse() { pid } else { return Ok(None) };
    Ok(match rest {
        "exe" | "cwd" | "root" => { let pid = if of == me && as_child(c) { number(c, Req::Getpid).await? as Pid } else { of }; Some(c.sys(Req::ProcLink { pid, name: rest.into() }).await?.text()?) }
        _ if of != me => None,
        _ => match rest.strip_prefix("fd/").and_then(|n| n.parse::<Fd>().ok()) {
            None => None,
            Some(fd) => {
                let i = c.info(fd).await.map_err(|_| Code::ENOENT)?;
                Some(match i.kind {
                    FdKind::File | FdKind::Dir | FdKind::Link => c.sys(Req::PathOf { fd }).await?.text()?,
                    FdKind::Pipe | FdKind::Socket if let Ok(Val::Text(path)) = c.sys(Req::PathOf { fd }).await => path,
                    FdKind::Tty => terminal(i.ino).0, FdKind::Null => "/dev/null".into(),
                    FdKind::Pipe => format!("pipe:[{}]", i.ino), FdKind::Socket | FdKind::Packets | FdKind::Datagram => format!("socket:[{}]", i.ino),
                    FdKind::Event => "anon_inode:[eventfd]".into(), FdKind::Watcher => "anon_inode:inotify".into(), FdKind::Window => "anon_inode:[ure-window]".into(), FdKind::Sound => "anon_inode:[ure-sound]".into(),
                })
            }
        },
    })
}

pub async fn number(c: &Core, r: Req) -> Result<i32> { Ok(c.sys(r).await?.num()? as i32) }
pub async fn done(c: &Core, r: Req) -> Result<i32> { unit(c.sys(r).await).map(|_| 0) }
pub async fn keep(c: &Core, fd: i32, flags: u32) -> Result<i32> { if flags & O_CLOEXEC != 0 { c.sys(Req::CloseOnExec { fd: fd as Fd, to: Some(true) }).await?; } Ok(fd) }

async fn open(c: &Core, dir: u32, path: u32, flags: u32, mode: u32) -> Result<i32> {
    let only_place = flags & O_PATH != 0;
    let flags = if only_place { flags & (O_PATH | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW) } else { flags };
    let f = OpenFlags {
        read: !only_place && matches!(flags & 3, 0 | 2), write: matches!(flags & 3, 1 | 2), append: flags & O_APPEND != 0, nonblock: flags & O_NONBLOCK != 0,
        create: flags & O_CREAT != 0, exclusive: flags & O_CREAT != 0 && flags & O_EXCL != 0, truncate: flags & O_TRUNC != 0, directory: flags & O_DIRECTORY != 0, rights: (0, 0), mode: (flags & O_CREAT != 0).then_some((mode & 0o7777) as u16), asks: c.wide.get(),
    };
    if f.directory && f.create { return no(Code::EINVAL); }
    let mut at = at(c, dir, path, 0).await?;
    if at.dir.is_none() && let Some(l) = link(c, &at.path).await? && l.starts_with('/') { at.path = l; }
    let terminal = at.path.starts_with("/dev/pts/");
    let fd = number(c, if flags & O_NOFOLLOW != 0 { Req::LinkOpen { at, flags: f } } else { Req::Open { at, flags: f } }).await?;
    c.forget(fd as Fd);
    // The first terminal that the leader of a session without one opens is its own, unless it says no.
    if flags & O_NOCTTY == 0 && terminal { c.sys(Req::Tty { fd: fd as Fd, ask: TtyAsk::Take }).await.ok(); }
    if flags & O_DSYNC != 0 { c.synced.borrow_mut().insert(fd as Fd, 0); }
    keep(c, fd, flags).await
}
/// Whether a file without a mode looks like a program or a script.
async fn at_file(c: &Core, dir: u32, path: u32) -> Result<bool> {
    let known = { let at = at(c, dir, path, 0).await?; c.sys(Req::Stat { at }).await.and_then(Val::stat).is_ok_and(|s| s.mode.is_some()) };
    if known { return Ok(false); }
    let fd = open(c, dir, path, 0, 0).await? as Fd;
    let head = c.sys(Req::Read { fd, len: 4, at: Some(0) }).await;
    c.sys(Req::Close { fd }).await?;
    let head = head?.data()?;
    Ok(head.starts_with(b"#!") || head == b"\0asm")
}
pub async fn node(c: &Core, dir: u32, path: u32, flags: u32) -> Result<Node> {
    let mut at = at(c, dir, path, flags).await?;
    if let (Some(fd), true) = (at.dir, at.path.is_empty()) { return Ok(Node::open(&c.info(fd).await?)); }
    // What a process has open is a link itself only if it was opened as one.
    let mut opened = false;
    if at.dir.is_none() && let Some(to) = link(c, &at.path).await? {
        if flags & AT_SYMLINK_NOFOLLOW != 0 { return Ok(Node { mode: 0o120777, size: 0, mtime_ms: js_sys::Date::now(), atime_ms: js_sys::Date::now(), ino: 1, links: 1, device: (0, 0) }); }
        if !to.starts_with('/') { let fd = at.path.rsplit('/').next().and_then(|n| n.parse().ok()).ok_or(Code::ENOENT)?; return Ok(Node::open(&c.info(fd).await?)); }
        at.path = to; opened = true;
    }
    let path = at.path.clone();
    Ok(Node::of(&c.sys(if flags & AT_SYMLINK_NOFOLLOW != 0 || opened { Req::LinkStat { at } } else { Req::Stat { at } }).await?.stat()?, &path))
}

async fn read(c: &Core, fd: Fd, parts: &[(u32, u32)], place: Option<u64>) -> Result<i32> {
    let total: u64 = parts.iter().map(|p| p.1 as u64).sum();
    let data = match c.sys(Req::Read { fd, len: total.min(usi::MAX_IO as u64) as u32, at: place }).await {
        // A folder that was opened only as a place.
        Err(e) if e.code == Code::EISDIR && !c.info(fd).await?.flags.read => return no(Code::EBADF),
        r => r?.data()?,
    };
    let mut rest = &data[..];
    for (p, l) in parts { let n = rest.len().min(*l as usize); c.memory.put(*p, &rest[..n])?; rest = &rest[n..]; }
    Ok(data.len() as i32)
}
async fn write(c: &Core, fd: Fd, parts: &[(u32, u32)], place: Option<u64>) -> Result<i32> {
    let mut data = vec![];
    for (p, l) in parts { let n = (usi::MAX_IO - data.len()).min(*l as usize); data.extend(c.memory.get(*p, n as u32)?); }
    let n = number(c, Req::Write { fd, data, at: place }).await?;
    if c.synced.borrow().contains_key(&fd) { c.sys(Req::Sync { fd: Some(fd) }).await?; }
    Ok(n)
}
pub async fn seek(c: &Core, fd: Fd, offset: i64, whence: u32) -> Result<u64> {
    let whence = match whence { 0 => Whence::Set, 1 => Whence::Cur, 2 => Whence::End, _ => return Err(Code::EINVAL.into()) };
    match c.sys(Req::Seek { fd, offset, whence }).await {
        // The place in a directory is kept here, beside its listing.
        Err(e) if e.code == Code::EBADF && c.info(fd).await?.kind == FdKind::Dir => {
            let mut places = c.places.borrow_mut();
            let to = if whence == Whence::Cur { places.get(&fd).copied().unwrap_or(0) as i64 + offset } else { offset };
            if to < 0 || whence == Whence::End { return Err(Code::EINVAL.into()); }
            places.insert(fd, to as u64);
            Ok(to as u64)
        }
        r => r?.num(),
    }
}
/// `getdents64`: each entry has its number, the place after it, its length, its kind and its name.
async fn entries(c: &Core, fd: Fd, ptr: u32, room: u32) -> Result<i32> {
    if c.info(fd).await?.kind != FdKind::Dir { return no(Code::ENOTDIR); }
    let mut place = c.places.borrow().get(&fd).copied().unwrap_or(0);
    let list = c.listing(fd, place).await?;
    let mut out = vec![];
    for Dirent { name, kind, ino } in list.iter().skip(place as usize) {
        let size = (19 + name.len() + 1).next_multiple_of(8);
        if out.len() + size > room as usize { if out.is_empty() { return no(Code::EINVAL); } break; }
        place += 1;
        let end = out.len() + size;
        out.extend(Out::default().u64((*ino).max(1)).u64(place).u16(size as u16).0);
        out.push(match kind { 0 => 1, 3 => 4, 4 => 8, 6 => 12, 7 => 10, _ => 2 });
        out.extend(name);
        out.resize(end, 0);
    }
    c.places.borrow_mut().insert(fd, place);
    c.memory.put(ptr, &out)?;
    Ok(out.len() as i32)
}

/// POLLIN and POLLRDNORM, POLLOUT and POLLWRNORM.
const READS: u16 = 0x41;
const WRITES: u16 = 0x104;
const POLLERR: u16 = 8;
const POLLHUP: u16 = 16;
const POLLNVAL: u16 = 32;
const POLLRDHUP: u16 = 0x2000;
async fn poll(c: &Core, ptr: u32, n: u32, timeout_ms: Option<f64>) -> Result<i32> {
    if n > 4096 { return no(Code::EINVAL); }
    let mut asked = vec![];
    for i in 0..n { asked.push((c.memory.u32(ptr + i * 8)? as i32, c.memory.u32(ptr + i * 8 + 4)? as u16)); }
    let got = poll_these(c, &asked, timeout_ms).await?;
    for (i, g) in got.iter().enumerate() { c.memory.put(ptr + i as u32 * 8 + 6, &g.to_le_bytes())?; }
    Ok(got.iter().filter(|g| **g != 0).count() as i32)
}
/// Sets of descriptors as bits: to read, to write, and for what else may happen, which nothing in URE does.
async fn select(c: &Core, n: u32, sets: [u32; 3], timeout_ms: Option<f64>) -> Result<i32> {
    if n > 1024 { return no(Code::EINVAL); }
    let words = n.div_ceil(32);
    let mut bits = [[0u32; 32]; 3];
    for (set, ptr) in bits.iter_mut().zip(sets) { if ptr != 0 { for w in 0..words { set[w as usize] = c.memory.u32(ptr + w * 4)?; } } }
    let has = |set: &[u32; 32], fd: u32| set[fd as usize / 32] >> (fd % 32) & 1 != 0;
    let asked: Vec<(i32, u16)> = (0..n).filter(|fd| bits.iter().any(|s| has(s, *fd))).map(|fd| (fd as i32, if has(&bits[0], fd) { 1 } else { 0 } | if has(&bits[1], fd) { 4 } else { 0 })).collect();
    let got = poll_these(c, &asked, timeout_ms).await?;
    if got.contains(&POLLNVAL) { return no(Code::EBADF); }
    let (mut out, mut count) = ([[0u32; 32]; 3], 0);
    for ((fd, events), got) in asked.iter().zip(got) {
        for (set, wants, ready) in [(0, 1, READS | POLLHUP | POLLERR), (1, 4, WRITES | POLLERR)] {
            if events & wants != 0 && got & ready != 0 { out[set][*fd as usize / 32] |= 1 << (fd % 32); count += 1; }
        }
    }
    for (set, ptr) in out.iter().zip(sets) { if ptr != 0 { for w in 0..words { c.memory.put_u32(ptr + w * 4, set[w as usize])?; } } }
    Ok(count)
}
/// What has happened to each of these descriptors, once something has or the time is over.
async fn poll_these(c: &Core, asked: &[(i32, u16)], timeout_ms: Option<f64>) -> Result<Vec<u16>> {
    let end = timeout_ms.map(|t| wasi::performance_now() + t);
    let mut got = vec![0u16; asked.len()];
    let mut subs = vec![];
    for (i, (fd, events)) in asked.iter().enumerate() {
        if *fd < 0 { continue; }
        let (r, w) = (events & READS != 0, events & WRITES != 0);
        // Whoever asks for nothing hears about errors.
        if r || !w { subs.push((i, *fd as Fd, Want::Read)); }
        if w { subs.push((i, *fd as Fd, Want::Write)); }
    }
    let ready = loop {
        let left = end.map(|e| (e - wasi::performance_now()).max(0.0));
        match c.sys(Req::Poll { subs: subs.iter().map(|(_, fd, w)| (*fd, *w)).collect(), timeout_ms: left }).await {
            Err(e) if e.code == Code::EINTR && c.spurious() => {}
            Err(e) if e.code == Code::EBADF => {
                for (i, fd, _) in &subs { if c.info(*fd).await.is_err() { got[*i] = POLLNVAL; } }
                if got.iter().all(|g| *g == 0) { return Err(e); }
                subs.retain(|(i, ..)| got[*i] == 0);
                // The others are only looked at.
                break if subs.is_empty() { vec![] } else { c.sys(Req::Poll { subs: subs.iter().map(|(_, fd, w)| (*fd, *w)).collect(), timeout_ms: Some(0.0) }).await?.ready()? };
            }
            r => break r?.ready()?,
        }
    };
    for r in ready {
        let (gone, (i, fd, want)) = (r & usi::GONE != 0, &subs[(r & usi::READY) as usize]);
        let events = asked[*i].1;
        for (bit, says) in [(usi::FAILED, POLLERR), (usi::SILENT, events & POLLRDHUP), (usi::CUT, POLLHUP)] { if r & bit != 0 { got[*i] |= says; } }
        got[*i] |= match want {
            Want::Write => events & WRITES | if gone { POLLERR } else { 0 },
            Want::Read if !gone => events & READS,
            Want::Read => { let info = c.info(*fd).await?; if !info.flags.read { POLLERR } else { POLLHUP | if info.size > 0 { events & READS } else { 0 } } }
        };
    }
    Ok(got)
}

async fn ioctl(c: &Core, fd: Fd, request: u32, arg: u32) -> Result<i32> {
    let m = &c.memory;
    match request {
        0x5401 => { let t = c.sys(Req::TtyMode { fd, to: None }).await?.tty_mode()?; m.put(arg, &termios(&t)).map(|_| 0) }
        0x5402..=0x5404 => { let b = m.get(arg, 36)?; c.sys(Req::TtyMode { fd, to: Some(tty_mode(&b)) }).await.map(|_| 0) }
        0x5413 => { let Val::Size { cols, rows } = c.sys(Req::TtySize { fd }).await? else { return no(Code::EIO) }; m.put(arg, &Out::default().u16(rows).u16(cols).u32(0).0).map(|_| 0) }
        0x540f => { let g = number(c, Req::TtyGroup { fd, to: None }).await?; m.put_u32(arg, g as u32).map(|_| 0) }
        0x5414 => { let b = m.get(arg, 8)?; let word = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]); done(c, Req::Tty { fd, ask: TtyAsk::Resize { rows: word(0), cols: word(2) } }).await }
        0x540e => done(c, Req::Tty { fd, ask: TtyAsk::Take }).await,
        0x5422 => done(c, Req::Tty { fd, ask: TtyAsk::Leave }).await,
        0x5429 => { let n = number(c, Req::Tty { fd, ask: TtyAsk::Session }).await?; m.put_u32(arg, n as u32).map(|_| 0) }
        0x540b => { if arg > 2 { return no(Code::EINVAL); } done(c, Req::Tty { fd, ask: TtyAsk::Flush { typed: arg != 1, printed: arg != 0 } }).await }
        // Whatever was printed has been, and nobody holds the line.
        0x5409 | 0x540a | 0x5425 => c.sys(Req::TtyMode { fd, to: None }).await.map(|_| 0),
        0x8004_5430 => { let n = number(c, Req::Tty { fd, ask: TtyAsk::Number }).await?; m.put_u32(arg, n as u32).map(|_| 0) }
        0x4004_5431 => { let to = m.u32(arg)? != 0; done(c, Req::Tty { fd, ask: TtyAsk::Locked(Some(to)) }).await }
        0x8004_5439 => { let n = number(c, Req::Tty { fd, ask: TtyAsk::Locked(None) }).await?; m.put_u32(arg, n as u32).map(|_| 0) }
        0x5441 => { let fd = number(c, Req::Tty { fd, ask: TtyAsk::Other }).await?; c.forget(fd as Fd); keep(c, fd, arg).await }
        0x5410 => { let g = m.u32(arg)?; number(c, Req::TtyGroup { fd, to: Some(g) }).await.map(|_| 0) }
        0x541b => {
            let i = c.info(fd).await?;
            let n = match i.kind {
                FdKind::File => i.size.saturating_sub(c.sys(Req::Seek { fd, offset: 0, whence: Whence::Cur }).await?.num()?), FdKind::Pipe | FdKind::Watcher => i.size,
                FdKind::Socket | FdKind::Packets => match c.sys(Req::Peek { fd, len: usi::MAX_IO as u32 }).await { Ok(v) => v.data()?.len() as u64, Err(e) if e.code == Code::EAGAIN => 0, Err(e) => return Err(e) },
                FdKind::Tty => c.sys(Req::Tty { fd, ask: TtyAsk::Waiting }).await?.num()?,
                _ => return no(Code::ENOTTY),
            };
            m.put_u32(arg, n.min(i32::MAX as u64) as u32).map(|_| 0)
        }
        0x5421 => { let i = c.info(fd).await?; let on = m.u32(arg)? != 0; done(c, Req::SetFdFlags { fd, append: i.flags.append, nonblock: on }).await }
        0x5450 | 0x5451 => { c.sys(Req::CloseOnExec { fd, to: Some(request == 0x5451) }).await.map(|_| 0) }
        0x8910..=0x8942 if matches!(c.info(fd).await?.kind, FdKind::Socket | FdKind::Packets | FdKind::Datagram) => {
            // SIOCGIFCONF: how much room there is, and where. Without a place it asks how much it takes.
            if request == 0x8912 {
                let (room, to, one) = (m.u32(arg)?, m.u32(arg + 4)?, crate::interfaces::list()?);
                if to != 0 && room >= 32 { m.put(to, &one)?; }
                return m.put_u32(arg, if to == 0 || room >= 32 { 32 } else { 0 }).map(|_| 0);
            }
            match crate::interfaces::ask(request, m.get(arg, 32)?[..].try_into().expect("32 bytes")) { Some(Ok(b)) => m.put(arg, &b).map(|_| 0), Some(Err(e)) => Ok(-e), None => no(Code::ENOTTY) }
        }
        // OSS: `'P'` and a number.
        _ if request >> 8 & 0xff == 0x50 => dsp(c, fd, request, arg).await,
        _ => { c.info(fd).await?; no(Code::ENOTTY) }
    }
}
/// What programs ask of `/dev/dsp` (Linux's `linux/soundcard.h`).
async fn dsp(c: &Core, fd: Fd, request: u32, arg: u32) -> Result<i32> {
    let m = &c.memory;
    let ask = |ask| async move { match c.sys(Req::Dsp { fd, ask }).await? { Val::Dsp(s) => Ok(s), _ => Err(Error::from(Code::EIO)) } };
    const U8: u32 = 8;
    const S16: u32 = 16;
    let format = |s: DspState| if s.wide { S16 } else { U8 };
    let state = ask(DspAsk::State).await?;
    let answer = match request {
        0x5000 => { ask(DspAsk::Drop).await?; return Ok(0); }
        0x5001 => { ask(DspAsk::Drain).await?; return Ok(0); }
        // What was written begins at once anyway, and parts are not divided further.
        0x5008 | 0xc004_5009 => return Ok(0),
        0x500e => { let i = c.info(fd).await?; return done(c, Req::SetFdFlags { fd, append: i.flags.append, nonblock: true }).await; }
        0xc004_5002 => ask(DspAsk::Rate(m.u32(arg)?)).await?.rate,
        0x8004_5002 => state.rate,
        0xc004_5003 => ask(DspAsk::Channels(if m.u32(arg)? != 0 { 2 } else { 1 })).await?.channels - 1,
        0xc004_5004 => state.part,
        // 0 only asks. Any other format becomes 16 bits.
        0xc004_5005 => match m.u32(arg)? { 0 => format(state), wish => format(ask(DspAsk::Wide(wish != U8)).await?) },
        0x8004_5005 => format(state),
        // 0 only asks here too.
        0xc004_5006 => match m.u32(arg)? { 0 => state.channels, wish => ask(DspAsk::Channels(wish)).await?.channels },
        0x8004_5006 => state.channels,
        0xc004_500a => { let v = m.u32(arg)?; let s = ask(DspAsk::Parts { count: v >> 16, size: 1 << (v & 0xffff).clamp(8, 16) }).await?; s.parts << 16 | s.part.ilog2() }
        0x8004_500b => U8 | S16,
        // `audio_buf_info`: free parts, all parts, a part's bytes, free bytes.
        0x8010_500c => { let free = (state.part * state.parts).saturating_sub(state.queued); return m.put(arg, &Out::default().u32(free / state.part).u32(state.parts).u32(state.part).u32(free).0).map(|_| 0); }
        // No microphone, no memory shared with the card, both of which this would tell.
        0x8004_500f => 0,
        0x8004_5010 => 2,
        0x4004_5010 => { ask(DspAsk::Pause(m.u32(arg)? & 2 == 0)).await?; return Ok(0); }
        // `count_info`: bytes heard, parts heard, where in the buffer that is.
        0x800c_5012 => { let whole = (state.part * state.parts) as u64; return m.put(arg, &Out::default().u32(state.heard as u32).u32((state.heard / state.part as u64) as u32).u32((state.heard % whole) as u32).0).map(|_| 0); }
        0x8004_5017 => state.queued,
        _ => return no(Code::EINVAL),
    };
    m.put_u32(arg, answer).map(|_| 0)
}
async fn fcntl(c: &Core, fd: Fd, what: u32, arg: u32) -> Result<i32> {
    match what {
        0 | 1030 => { let new = number(c, Req::DupAbove { fd, least: arg, cloexec: what == 1030 }).await?; c.same_limits(fd, new as Fd); Ok(new) }
        1 => number(c, Req::CloseOnExec { fd, to: None }).await,
        2 => c.sys(Req::CloseOnExec { fd, to: Some(arg & 1 != 0) }).await.map(|_| 0),
        3 => {
            let f = c.info(fd).await?.flags;
            let mode = match (f.read, f.write) { (true, true) => 2, (false, true) => 1, (true, false) => 0, _ => O_PATH };
            Ok((mode | if f.append { O_APPEND } else { 0 } | if f.nonblock { O_NONBLOCK } else { 0 }) as i32)
        }
        4 => done(c, Req::SetFdFlags { fd, append: arg & O_APPEND != 0, nonblock: arg & O_NONBLOCK != 0 }).await,
        // Locks: of the process, and of the open file (36 to 38). `struct flock` has the kind, from where it counts, the start, the length and the process.
        5..=7 | 12..=14 | 36..=38 => {
            let kind = if what >= 36 { LockKind::File } else { LockKind::Process };
            let what = match what { 5 | 12 | 36 => 0, 6 | 13 | 37 => 1, _ => 2 };
            let head = c.memory.u32(arg)?;
            let (lock, whence, mut start, mut len) = (head & 0xffff, head >> 16, c.memory.u64(arg + 8)? as i64, c.memory.u64(arg + 16)? as i64);
            start += match whence { 0 => 0, 1 => c.sys(Req::Seek { fd, offset: 0, whence: Whence::Cur }).await?.num()? as i64, 2 => c.info(fd).await?.size as i64, _ => return no(Code::EINVAL) };
            if len < 0 { start += len; len = -len; }
            if start < 0 { return no(Code::EINVAL); }
            let (start, len) = (start as u64, len as u64);
            if what > 0 {
                let to = match lock { 0 => Some(false), 1 => Some(true), 2 => None, _ => return no(Code::EINVAL) };
                return c.sys(Req::Lock { fd, kind, start, len, to, block: what == 2 }).await.map(|_| 0);
            }
            match c.sys(Req::LockedBy { fd, kind, start, len, exclusive: lock == 1 }).await?.lock()? {
                None => c.memory.put(arg, &2u16.to_le_bytes()).map(|_| 0),
                Some(l) => c.memory.put(arg, &Out::default().u32(l.exclusive as u32).u32(0).u64(l.start).u64(l.len).u32(l.pid).0).map(|_| 0),
            }
        }
        1032 => match c.info(fd).await?.kind { FdKind::Pipe => Ok(64 << 10), _ => no(Code::EBADF) },
        _ => { c.info(fd).await?; no(Code::EINVAL) }
    }
}
async fn set_times(c: &Core, at: At, follow: bool, ptr: u32) -> Result<i32> {
    let now = js_sys::Date::now();
    let one = |ptr: u32| -> Result<Option<f64>> {
        let (s, ns) = (c.memory.u64(ptr)? as i64, c.memory.u32(ptr + 8)?);
        match ns { 0x3fff_ffff => Ok(Some(now)), 0x3fff_fffe => Ok(None), 0..=999_999_999 => Ok(Some(s as f64 * 1e3 + ns as f64 / 1e6)), _ => Err(Code::EINVAL.into()) }
    };
    let (atime_ms, mtime_ms) = if ptr == 0 { (Some(now), Some(now)) } else { (one(ptr)?, one(ptr + 16)?) };
    if atime_ms.is_none() && mtime_ms.is_none() { return Ok(0); }
    done(c, Req::SetTimes { at, mtime_ms, atime_ms, follow }).await
}
/// Copies from one file to another. The places are where to begin, if the program keeps track of them itself.
async fn copy(c: &Core, from: Fd, to: Fd, mut from_at: Option<u64>, mut to_at: Option<u64>, mut left: u32) -> Result<(i32, Option<u64>, Option<u64>)> {
    let mut all = 0;
    while left > 0 {
        let data = match c.sys(Req::Read { fd: from, len: left.min(usi::MAX_IO as u32), at: from_at }).await { Err(_) if all > 0 => break, r => r?.data()? };
        if data.is_empty() { break; }
        let read = data.len() as u32;
        let written = c.sys(Req::Write { fd: to, data, at: to_at }).await.and_then(|v| v.num());
        // What did not go counts as not read.
        let n = *written.as_ref().unwrap_or(&0) as u32;
        if n < read && from_at.is_none() { c.sys(Req::Seek { fd: from, offset: n as i64 - read as i64, whence: Whence::Cur }).await.ok(); }
        if all == 0 { written?; }
        from_at = from_at.map(|a| a + n as u64); to_at = to_at.map(|a| a + n as u64);
        all += n; left -= n;
        if n < read { break; }
    }
    Ok((all as i32, from_at, to_at))
}
/// Words that end with a null address, as text.
/// The start of `siginfo_t`, about a child.
fn about_child(change: Option<(Pid, Change)>) -> Vec<u8> {
    let (signal, code, pid, status) = match change {
        None => (0, 0, 0, 0),
        Some((pid, Change::Exited(s))) => match s.signal { None => (17, 1, pid, s.code as u32 & 255), Some(n) => (17, 2, pid, n.number() as u32) },
        Some((pid, Change::Stopped(s))) => (17, 5, pid, s.number() as u32),
        Some((pid, Change::Continued)) => (17, 6, pid, 18),
    };
    Out::default().u32(signal).u32(0).u32(code).u32(pid).u32(if pid == 0 { 0 } else { UID }).u32(status).0
}
async fn wait(c: &Core, who: Who, flags: u32) -> Result<Option<(Pid, Change)>> {
    c.sys(Req::WaitFor { who, block: flags & 1 == 0, stopped: flags & 2 != 0, continued: flags & 8 != 0, peek: flags & 0x100_0000 != 0 }).await?.change()
}
/// What kind of file system it is, its blocks of 4 KiB, and the free ones.
pub async fn file_system(c: &Core, n: u32, a: [u32; 6]) -> Result<(u32, u64, u64)> {
    let path = if n == 43 { let at = at(c, AT_FDCWD as u32, a[0], 0).await?; let path = at.path.clone(); c.sys(Req::Stat { at }).await?; path } else {
        match c.info(a[0]).await?.kind { FdKind::File | FdKind::Dir => c.sys(Req::PathOf { fd: a[0] }).await.and_then(Val::text).unwrap_or_default(), _ => String::new() }
    };
    Ok(if path.starts_with("/proc") { (0x9fa0, 0, 0) } else if path.starts_with("/sys/") || path == "/sys" { (0x6265_6572, 0, 0) } else {
        // The only number there is: how much the browser lets URE store. It does not tell the size of the disk.
        let (all, free) = match c.sys(Req::Space).await { Err(e) if e.code == Code::ENOSYS => (0.0, 0.0), r => r?.span()? };
        (0x0055_5245, (all / 4096.0) as u64, (free / 4096.0) as u64)
    })
}
fn list(c: &Core, mut ptr: u32) -> Result<Vec<String>> {
    let mut v = vec![];
    if ptr == 0 { return Ok(v); }
    loop { let p = c.memory.u32(ptr)?; if p == 0 { return Ok(v); } v.push(c.memory.c_text(p)?); ptr += if c.wide.get() { 8 } else { 4 }; }
}

pub async fn call(c: &Rc<Core>, n: u32, a: [u32; 6]) -> i32 { c.linux.set(true); answer(c, n, a).await.unwrap_or_else(|e| -errno(e.code)) }
pub async fn answer(c: &Rc<Core>, n: u32, a: [u32; 6]) -> Result<i32> {
    let (m, fd) = (&c.memory, a[0]);
    let one = [(a[1], a[2])];
    if matches!(n, 63..=66 | 202 | 206 | 207 | 211 | 212 | 242) { crate::linux_socket::in_time(c, fd, matches!(n, 64 | 66 | 206 | 211)).await?; }
    let offset = |i: usize| { let v = wide(a[i], a[i + 1]); if v > i64::MAX as u64 { Err(Error::from(Code::EINVAL)) } else { Ok(v) } };
    match n {
        // Files
        19 => {
            let fd = number(c, Req::EventFd { count: a[0] as u64, semaphore: a[1] & 1 != 0 }).await?;
            if a[1] & O_NONBLOCK != 0 { c.sys(Req::SetFdFlags { fd: fd as Fd, append: false, nonblock: true }).await?; }
            keep(c, fd, a[1]).await
        }
        17 => { let p = c.sys(Req::Getcwd).await?.text()?; let mut b = usi::bytes_of(&p).to_vec(); b.push(0); if b.len() > a[1] as usize { return no(Code::ERANGE); } m.put(a[0], &b)?; Ok(b.len() as i32) }
        23 => { let new = number(c, Req::Dup { fd, to: None }).await?; c.same_limits(fd, new as Fd); Ok(new) }
        24 => {
            if a[0] == a[1] { return no(Code::EINVAL); }
            c.forget(a[1]);
            let to = number(c, Req::Dup { fd, to: Some(a[1]) }).await?;
            c.same_limits(fd, a[1]);
            keep(c, to, a[2]).await
        }
        25 => fcntl(c, fd, a[1], a[2]).await,
        29 => ioctl(c, fd, a[1], a[2]).await,
        32 => {
            let to = match a[1] & !4 { 1 => Some(false), 2 => Some(true), 8 => None, _ => return no(Code::EINVAL) };
            c.sys(Req::Lock { fd, kind: LockKind::Flock, start: 0, len: 0, to, block: a[1] & 4 == 0 }).await.map(|_| 0)
        }
        36 => done(c, Req::LinkMake { target: m.c_text(a[0])?, at: at(c, a[1], a[2], 0).await? }).await,
        34 => done(c, Req::MakeDir { at: at(c, a[0], a[1], 0).await?, mode: a[2] as u16 & 0o1777 }).await,
        // Pipes and empty files. Devices are for root.
        33 => {
            let mode = a[2] as u16 & 0o7777;
            match a[2] & 0o170000 {
                0o10000 => done(c, Req::MakePipe { at: at(c, a[0], a[1], 0).await?, mode }).await,
                0 | 0o100000 => { let fd = open(c, a[0], a[1], O_CREAT | O_EXCL | 1, mode as u32).await? as Fd; done(c, Req::Close { fd }).await }
                0o140000 => done(c, Req::MakeSocket { at: at(c, a[0], a[1], 0).await?, mode }).await,
                0o40000 => no(Code::EINVAL),
                _ => no(Code::EPERM),
            }
        }
        35 => { let at = at(c, a[0], a[1], 0).await?; done(c, if a[2] & AT_REMOVEDIR != 0 { Req::Rmdir { at } } else { Req::Unlink { at } }).await }
        37 => { if a[4] & !(AT_SYMLINK_FOLLOW | AT_EMPTY_PATH) != 0 { return no(Code::EINVAL); } let (from, to) = (at(c, a[0], a[1], a[4]).await?, at(c, a[2], a[3], 0).await?); done(c, Req::Name { from, to, follow: a[4] & AT_SYMLINK_FOLLOW != 0 }).await }
        45 => { let at = at(c, AT_FDCWD as u32, a[0], 0).await?; done(c, Req::TruncateAt { at, size: offset(1)? }).await }
        26 => {
            if a[0] & !(O_NONBLOCK | O_CLOEXEC) != 0 { return no(Code::EINVAL); }
            let fd = number(c, Req::Watcher).await?;
            if a[0] & O_NONBLOCK != 0 { c.sys(Req::SetFdFlags { fd: fd as Fd, append: false, nonblock: true }).await?; }
            keep(c, fd, a[0]).await
        }
        // IN_DONT_FOLLOW.
        27 => { let at = at(c, AT_FDCWD as u32, a[1], 0).await?; number(c, Req::Watch { fd, at, mask: a[2], follow: a[2] & 0x0200_0000 == 0 }).await }
        28 => done(c, Req::Unwatch { fd, watch: a[1] as i32 }).await,
        46 => done(c, Req::Truncate { fd, size: offset(1)? }).await,
        47 => {
            let (from, len) = (offset(2)?, offset(4)?);
            if a[1] != 0 { return no(Code::ENOTSUP); }
            let i = c.info(fd).await?;
            if !i.flags.write { return no(Code::EBADF); }
            if i.kind != FdKind::File { return no(Code::ESPIPE); }
            if len == 0 { return no(Code::EINVAL); }
            if from + len > i.size { done(c, Req::Truncate { fd, size: from + len }).await } else { Ok(0) }
        }
        48 | 439 => {
            if n == 439 && a[3] & !(AT_EACCESS | AT_SYMLINK_NOFOLLOW | AT_EMPTY_PATH) != 0 { return no(Code::EINVAL); }
            let node = node(c, a[0], a[1], if n == 439 { a[3] } else { 0 }).await?;
            if a[2] & !7 != 0 { return no(Code::EINVAL); }
            let (want, file) = (a[2], node.mode & 0o170000 == 0o100000);
            if !matches!(node.mode & 0o170000, 0o100000 | 0o40000 | 0o10000) { return Ok(0); }
            // Files without a mode of their own can be started when they look like programs.
            let unknown = file && node.mode & 0o7777 == 0o644 && want & 1 != 0 && at_file(c, a[0], a[1]).await?;
            if node.mode >> 6 & want & if unknown { 6 } else { 7 } == if unknown { want & 6 } else { want } { Ok(0) } else { no(Code::EACCES) }
        }
        49 => done(c, Req::Chdir { path: m.c_text(a[0])? }).await,
        50 => { if c.info(fd).await?.kind != FdKind::Dir { return no(Code::ENOTDIR); } let path = c.sys(Req::PathOf { fd }).await?.text()?; done(c, Req::Chdir { path }).await }
        52 => match c.info(fd).await? {
            // Opened only as a place.
            i if !i.flags.read && !i.flags.write => no(Code::EBADF),
            i => match i.kind {
            FdKind::File | FdKind::Dir | FdKind::Tty => done(c, Req::Chmod { at: At { dir: Some(fd), path: String::new() }, mode: a[1] as u16 & 0o7777 }).await,
            _ => Ok(0),
        } },
        53 | 452 => {
            let flags = if n == 452 { a[3] } else { 0 };
            if flags & AT_SYMLINK_NOFOLLOW != 0 && node(c, a[0], a[1], flags).await?.mode & 0o170000 == 0o120000 { return no(Code::ENOTSUP); }
            let mut at = at(c, a[0], a[1], flags).await?;
            if at.dir.is_none() && let Some(l) = link(c, &at.path).await? && l.starts_with('/') {
                if c.sys(Req::LinkStat { at: l.as_str().into() }).await?.stat()?.kind == NodeKind::Link { return no(Code::ENOTSUP); }
                at.path = l;
            }
            done(c, Req::Chmod { at, mode: a[2] as u16 & 0o7777 }).await
        }
        54 | 55 => {
            let (uid, gid) = if n == 54 { node(c, a[0], a[1], a[4]).await?; (a[2], a[3]) } else { c.info(fd).await?; (a[1], a[2]) };
            if [uid, gid].iter().all(|i| *i == UID || *i == u32::MAX) { Ok(0) } else { no(Code::EPERM) }
        }
        56 => open(c, a[0], a[1], a[2], a[3]).await,
        57 => { c.forget(fd); done(c, Req::Close { fd }).await }
        59 => {
            let Val::Fds(r, w) = c.sys(Req::Pipe).await? else { return no(Code::EIO) };
            for (fd, end) in [(r, 0), (w, 4)] { c.forget(fd); if a[1] & O_NONBLOCK != 0 { c.sys(Req::SetFdFlags { fd, append: false, nonblock: true }).await?; } keep(c, fd as i32, a[1]).await?; m.put_u32(a[0] + end, fd)?; }
            Ok(0)
        }
        61 => entries(c, fd, a[1], a[2]).await,
        62 => { let to = seek(c, fd, wide(a[2], a[1]) as i64, a[4]).await?; m.put_u64(a[3], to).map(|_| 0) }
        63 => read(c, fd, &one, None).await,
        64 => write(c, fd, &one, None).await,
        65 => read(c, fd, &c.iovs(a[1], a[2])?.0, None).await,
        66 => write(c, fd, &c.iovs(a[1], a[2])?.0, None).await,
        67 => read(c, fd, &one, Some(offset(3)?)).await,
        68 => write(c, fd, &one, Some(offset(3)?)).await,
        69 => read(c, fd, &c.iovs(a[1], a[2])?.0, Some(offset(3)?)).await,
        70 => write(c, fd, &c.iovs(a[1], a[2])?.0, Some(offset(3)?)).await,
        // preadv2 and pwritev2, with which musl asks for pwrite to leave O_APPEND aside, as it does here anyway. To wait less than usual
        // (RWF_NOWAIT) or not to be torn is more than URE can promise.
        286 | 287 => {
            const SYNC: u32 = 2 | 4; const APPEND: u32 = 0x10; const NO_APPEND: u32 = 0x20;
            let i = c.info(fd).await?;
            let known = if n == 286 { 1 } else { 1 | SYNC | APPEND | NO_APPEND };
            if a[5] & !known != 0 { return no(Code::ENOTSUP); }
            let parts = c.iovs(a[1], a[2])?.0;
            let place = if a[5] & APPEND != 0 { Some(i.size) } else if a[3] & a[4] == u32::MAX { None } else { Some(offset(3)?) };
            if n == 286 { return read(c, fd, &parts, place).await; }
            let n = write(c, fd, &parts, place).await?;
            if a[5] & SYNC != 0 { c.sys(Req::Sync { fd: Some(fd) }).await?; }
            Ok(n)
        }
        71 => {
            let from = if a[2] == 0 { None } else { Some(m.u64(a[2])?) };
            // Not from everything: programs try, and copy by themselves when this fails.
            let (to, of) = (c.info(a[0]).await?, c.info(a[1]).await?);
            match of.kind {
                _ if !of.flags.read || !to.flags.write => return no(Code::EBADF),
                FdKind::Pipe | FdKind::Socket | FdKind::Packets if from.is_some() => return no(Code::ESPIPE),
                FdKind::Socket | FdKind::Packets if to.kind == FdKind::Pipe => return number(c, Req::Splice { from: a[1], from_at: None, to: a[0], to_at: None, len: a[3], now: false }).await,
                FdKind::File | FdKind::Null if !to.flags.append => {}
                _ => return no(Code::EINVAL),
            }
            let (n, end, _) = copy(c, a[1], a[0], from, None, a[3]).await?;
            if let Some(e) = end { m.put_u64(a[2], e)?; }
            Ok(n)
        }
        76 => {
            let place = |p: u32| if p == 0 { Ok(None) } else { m.u64(p).map(Some) };
            let (from_at, to_at) = (place(a[1])?, place(a[3])?);
            let n = number(c, Req::Splice { from: a[0], from_at, to: a[2], to_at, len: a[4], now: a[5] & 2 != 0 }).await?;
            for (p, v) in [(a[1], from_at), (a[3], to_at)] { if let Some(v) = v { m.put_u64(p, v + n as u64)?; } }
            Ok(n)
        }
        285 => {
            let place = |p: u32| if p == 0 { Ok(None) } else { m.u64(p).map(Some) };
            if a[5] != 0 { return no(Code::EINVAL); }
            let (x, y) = (c.info(a[0]).await?, c.info(a[2]).await?);
            if x.kind == FdKind::Dir || y.kind == FdKind::Dir { return no(Code::EISDIR); }
            if x.kind != FdKind::File || y.kind != FdKind::File { return no(Code::EINVAL); }
            if y.flags.append { return no(Code::EBADF); }
            if x.ino == y.ino {
                // Not onto itself.
                let mut at = [0; 2];
                for (i, (fd, p)) in [(a[0], a[1]), (a[2], a[3])].into_iter().enumerate() { at[i] = if p != 0 { m.u64(p)? } else { c.sys(Req::Seek { fd, offset: 0, whence: Whence::Cur }).await?.num()? }; }
                let n = (a[4] as u64).min(x.size.saturating_sub(at[0]));
                if n > 0 && at[1] < at[0] + n && at[0] < at[1] + n { return no(Code::EINVAL); }
            }
            let (n, from, to) = copy(c, a[0], a[2], place(a[1])?, place(a[3])?, a[4]).await?;
            for (p, v) in [(a[1], from), (a[3], to)] { if let Some(v) = v { m.put_u64(p, v)?; } }
            Ok(n)
        }
        78 => {
            let at = at(c, a[0], a[1], AT_EMPTY_PATH).await?;
            let empty = c.memory.c_text(a[1])?.is_empty();
            let to = match if at.dir.is_none() { link(c, &at.path).await? } else { None } {
                Some(to) => to,
                None => match c.sys(Req::LinkRead { at }).await { Err(e) if empty && e.code == Code::EINVAL => return no(Code::ENOENT), r => r?.text()? },
            };
            let b = usi::bytes_of(&to);
            let n = b.len().min(a[3] as usize);
            m.put(a[2], &b[..n]).map(|_| n as i32)
        }
        81 => done(c, Req::Sync { fd: None }).await,
        82..=84 | 267 => done(c, Req::Sync { fd: Some(fd) }).await,
        140 => c.sys(Req::Priority { which: a[0], who: if a[0] == 0 { process_of(a[1]) } else { a[1] }, to: Some(a[2] as i32) }).await.map(|_| 0),
        141 => number(c, Req::Priority { which: a[0], who: if a[0] == 0 { process_of(a[1]) } else { a[1] }, to: None }).await,
        166 => number(c, Req::Umask { to: Some(a[0] as u16 & 0o777) }).await,
        223 => match c.info(fd).await?.kind { FdKind::File => Ok(0), FdKind::Pipe | FdKind::Socket | FdKind::Packets => no(Code::ESPIPE), _ => no(Code::EINVAL) },
        276 => {
            let (from, to) = (at(c, a[0], a[1], 0).await?, at(c, a[2], a[3], 0).await?);
            match a[4] { 0 => {} 1 => if c.sys(Req::LinkStat { at: to.clone() }).await.is_ok() { return no(Code::EEXIST); } _ => return no(Code::EINVAL) }
            done(c, Req::Rename { from, to }).await
        }
        291 => { let node = node(c, a[0], a[1], a[2]).await?; m.put(a[4], &node.statx()).map(|_| 0) }
        412 => { let at = if a[1] == 0 { At { dir: Some(fd), path: String::new() } } else { at(c, a[0], a[1], a[3]).await? }; set_times(c, at, a[1] == 0 || a[3] & AT_SYMLINK_NOFOLLOW == 0, a[2]).await }
        436 => { for fd in a[0]..=a[1].min(1023) { c.forget(fd); c.sys(if a[2] & 4 != 0 { Req::CloseOnExec { fd, to: Some(true) } } else { Req::Close { fd } }).await.ok(); } Ok(0) }

        // Waiting and time
        413 => { let t = span_ms(c, a[4])?; select(c, a[0], [a[1], a[2], a[3]], t).await }
        414 => { let t = span_ms(c, a[2])?; poll(c, a[0], a[1], t).await }
        403 => { let ns = clock_now(c, a[0]).await?; put_time(c, a[1], ns).map(|_| 0) }
        406 => {
            if !computed(c, a[0])? { clock_ns(c, a[0])?; }
            if a[1] != 0 { put_time(c, a[1], if matches!(a[0], 0 | 5 | 8 | 11) { 1_000_000 } else { 5_000 })?; } Ok(0) }
        404 => { clock_ns(c, a[0])?; no(Code::EPERM) }
        407 => {
            let mut ms = span_ms(c, a[2])?.ok_or(Code::EFAULT)?;
            if a[1] & 1 != 0 { ms -= clock_ns(c, a[0])? as f64 / 1e6; } else { clock_ns(c, a[0])?; }
            let end = wasi::performance_now() + ms;
            while ms > 0.0 {
                match c.sys(Req::Poll { subs: vec![], timeout_ms: Some(ms) }).await {
                    Err(e) if e.code == Code::EINTR && c.spurious() => {}
                    Err(e) => { if a[1] & 1 == 0 && a[3] != 0 { put_time(c, a[3], ((end - wasi::performance_now()).max(0.0) * 1e6) as u64)?; } return Err(e); }
                    Ok(_) => {}
                }
                ms = end - wasi::performance_now();
            }
            Ok(0)
        }

        // Processes
        93 | 94 if as_child(c) => done(c, Req::Exit { code: a[0] as i32 & 255, error: None }).await,
        93 | 94 => { c.exit(a[0] as i32 & 255, None).await; std::future::pending().await }
        96 | 172 | 178 if as_child(c) => number(c, Req::Getpid).await,
        96 | 172 | 178 => Ok(c.init.pid as i32),
        // Names: the first thread's is the process's.
        167 => match a[0] {
            // PR_GET_KEEPCAPS and PR_SET_KEEPCAPS: there is nothing to keep.
            7 => Ok(c.keeps_rights.get() as i32),
            8 => { if a[1] > 1 { return no(Code::EINVAL); } c.keeps_rights.set(a[1] == 1); Ok(0) }
            15 => {
                let mut name = m.get(a[1], 16)?; name.truncate(name.iter().position(|b| *b == 0).unwrap_or(15).min(15));
                let (name, thread) = (usi::text_of(&name), c.thread.get());
                if thread == 0 { c.sys(Req::Comm { to: Some(name), argv: arguments(c) }).await?; } else { c.names.borrow_mut().insert(thread, name); }
                Ok(0)
            }
            16 => {
                let own = c.names.borrow().get(&c.thread.get()).cloned();
                let name = match own { Some(n) => n, None => c.sys(Req::Comm { to: None, argv: None }).await?.text()? };
                let mut b = usi::bytes_of(&name).to_vec(); b.resize(16, 0); b[15] = 0;
                m.put(a[1], &b).map(|_| 0)
            }
            // Whether others may look into it, which nobody can.
            3 => Ok(0), 4 if a[1] < 2 => Ok(0),
            1 => c.sys(Req::WhenParentEnds { to: Some(a[1]) }).await.map(|_| 0),
            2 => { let n = number(c, Req::WhenParentEnds { to: None }).await?; m.put(a[1], &n.to_le_bytes()).map(|_| 0) }
            _ => no(Code::EINVAL),
        },
        173 => { let me = number(c, Req::Getpid).await? as Pid; Ok(c.sys(Req::Ps).await?.procs()?.iter().find(|p| p.pid == me).map_or(1, |p| p.ppid) as i32) }
        // A thread's number is not that of any process, whose numbers stay below 0x4000.
        220 => {
            if a[0] & 0x10000 == 0 { return no(Code::ENOSYS); }
            c.last_thread.set(c.last_thread.get() + 1);
            Ok((c.init.pid % 0x4000 + c.last_thread.get() % 0xffff * 0x4000) as i32)
        }
        // Of sdk/musl itself: who sent the last signal of this kind.
        SIGNAL_SENDER => number(c, Req::SignalSender { signal: Signal::from_number(a[0]).ok_or(Code::EINVAL)? }).await,
        136 => { let waiting = c.sys(Req::SignalsPending).await?.num()?; m.put(a[0], &waiting.to_le_bytes()[..a[1].min(8) as usize]).map(|_| 0) }
        421 => {
            if a[3] != 8 { return no(Code::EINVAL); }
            let (set, ms) = (m.u64(a[0])?, span_ms(c, a[2])?);
            let n = number(c, Req::WaitSignal { set, ms }).await? as u32;
            if a[1] != 0 {
                m.put(a[1], &[0; 128])?;
                let child = if n == 17 { wait(c, Who::Any, 0x100_000b).await.ok().flatten() } else { None };
                match child {
                    Some(_) => m.put(a[1], &about_child(child))?,
                    None => { let from = number(c, Req::SignalSender { signal: Signal::from_number(n).ok_or(Code::EINVAL)? }).await? as u32; m.put(a[1], &Out::default().u32(n).u32(0).u32(if from == 0 { 0x80 } else { 0 }).u32(from).u32(UID).0)?; }
                }
            }
            Ok(n as i32)
        }
        95 => {
            let who = match a[0] { 0 => Who::Any, 1 => Who::Pid(a[1]), 2 => Who::Group(a[1]), _ => return no(Code::EINVAL) };
            if a[3] & 0xe == 0 { return no(Code::EINVAL); }
            let got = wait(c, who, a[3]).await?;
            if a[2] != 0 { m.put(a[2], &about_child(got))?; }
            if a[4] != 0 { m.put(a[4], &[0; 72])?; }
            Ok(0)
        }
        260 => {
            let who = match a[0] as i32 { -1 => Who::Any, 0 => Who::Group(0), p if p < 0 => Who::Group(p.unsigned_abs()), p => Who::Pid(p as u32) };
            if a[2] & !0xb != 0 { return no(Code::EINVAL); }
            let Some((pid, change)) = wait(c, who, a[2]).await? else { return Ok(0) };
            if a[1] != 0 { m.put_u32(a[1], match &change { Change::Exited(s) => wasi::unix_status(s), Change::Stopped(s) => (s.number() as u32) << 8 | 0x7f, Change::Continued => 0xffff })?; }
            // What a child used is not measured.
            if a[3] != 0 { m.put(a[3], &[0; 72])?; }
            Ok(pid as i32)
        }
        129 => wasi::kill(c, a[0] as i32, a[1]).await,
        154 => { if (a[0] | a[1]) as i32 >= 0 { number(c, Req::Group { pid: a[0], to: Some(a[1]) }).await.map(|_| 0) } else { no(Code::EINVAL) } }
        155 => number(c, Req::Group { pid: a[0], to: None }).await,
        156 => number(c, Req::Session { pid: a[0], new: false }).await,
        157 => number(c, Req::Session { pid: 0, new: true }).await,
        221 => {
            let path = at(c, AT_FDCWD as u32, a[0], 0).await?.path;
            let path = link(c, &path).await?.unwrap_or(path);
            let env = list(c, a[2])?.into_iter().filter_map(|e| e.split_once('=').map(|(k, v)| (k.to_string(), v.to_string()))).collect();
            // Also if that has been removed.
            let pid = number(c, Req::Getpid).await? as Pid;
            let cwd = c.sys(Req::ProcLink { pid, name: "cwd".into() }).await?.text()?;
            c.sys(Req::Exec { path, argv: list(c, a[1])?, env, cwd }).await?;
            // Only a child in this memory gets here.
            Ok(0)
        }
        261 => {
            let to = if a[2] != 0 { Some((m.u64(a[2])?, m.u64(a[2] + 8)?)) } else { None };
            // The old one is wanted too.
            let (soft, hard) = c.sys(Req::Limit { pid: a[0], what: a[1], to: None }).await?.limits()?;
            if to.is_some() { c.sys(Req::Limit { pid: a[0], what: a[1], to }).await?; }
            if a[3] != 0 { m.put(a[3], &Out::default().u64(soft).u64(hard).0)?; }
            Ok(0)
        }
        // The user, who has no special rights.
        174..=177 => Ok(UID as i32),
        // What only root may do: umount2, mount, pivot_root, chroot, acct, init_module, delete_module, clock_settime, reboot, sethostname,
        // setdomainname, settimeofday, swapon, swapoff, finit_module.
        39 | 40 | 41 | 51 | 89 | 105 | 106 | 112 | 142 | 161 | 162 | 170 | 224 | 225 | 273 => no(Code::EPERM),
        144 | 146 => if a[0] == UID { Ok(0) } else { no(Code::EPERM) },
        151 | 152 => Ok(UID as i32),
        143 | 145 | 147 | 149 => if a[..if n < 147 { 2 } else { 3 }].iter().all(|i| *i == UID || *i == u32::MAX) { Ok(0) } else { no(Code::EPERM) },
        148 | 150 => { for p in &a[..3] { m.put_u32(*p, UID)?; } Ok(0) }
        158 => { if a[0] > 0 { m.put_u32(a[1], UID)?; } Ok(1) }
        159 => no(Code::EPERM),

        // The system
        179 => {
            let s = c.sys(Req::System).await?.system()?;
            // Counted in units of 4 KiB, as 32 bits do not hold every number of bytes.
            let pages = |b: u64| (b / 4096) as u32;
            let mut o = Out::default().u32((s.uptime_ms / 1e3) as u32);
            for l in s.loads { o = o.u32((l * 65536.0) as u32); }
            o = o.u32(pages(s.memory)).u32(pages(s.memory - s.used)).u32(0).u32(0).u32(0).u32(0).u16(s.processes as u16).u16(0).u32(0).u32(0).u32(4096);
            m.put(a[0], &o.0).map(|_| 0)
        }
        43 | 44 => {
            let (kind, blocks, free) = file_system(c, n, a).await?;
            let o = Out::default().u32(kind).u32(4096).u64(blocks).u64(free).u64(free).u64(0).u64(0).u64(0).u32(255).u32(4096).u32(0);
            m.put(a[2], &[&o.0[..], &[0; 20]].concat()).map(|_| 0)
        }
        // Its own part of what processes share. With one thread it has all of that already; the rest would need privileges.
        97 => {
            const OWN: u32 = 0x100 | 0x200 | 0x400 | 0x800 | 0x1_0000 | 0x4_0000;
            const SPACES: u32 = 0x80 | 0x2_0000 | 0x200_0000 | 0x400_0000 | 0x800_0000 | 0x1000_0000 | 0x2000_0000 | 0x4000_0000;
            if a[0] & !(OWN | SPACES) != 0 { no(Code::EINVAL) } else if a[0] & SPACES != 0 { no(Code::EPERM) } else { Ok(0) }
        }
        // sched_setparam, sched_setscheduler, sched_getscheduler, sched_getparam. Without privileges the priority is always 0.
        118..=121 => {
            let (pid, set) = (process_of(a[0]), matches!(n, 118 | 119));
            let param = if n == 119 { a[2] } else { a[1] };
            if (pid as i32) < 0 || n != 120 && param == 0 { return no(Code::EINVAL); }
            let priority = if set { m.u32(param)? } else { 0 };
            let now = number(c, Req::Policy { pid, to: None }).await?;
            match n {
                118 => number(c, Req::Policy { pid, to: Some((now as u32, priority)) }).await.map(|_| 0),
                119 => number(c, Req::Policy { pid, to: Some((a[1], priority)) }).await.map(|_| 0),
                120 => Ok(now),
                _ => m.put(param, &[0; 4]).map(|_| 0),
            }
        }
        // The most and the least priority of a policy.
        125 | 126 => match a[0] { 1 | 2 => Ok(if n == 125 { 99 } else { 1 }), 0 | 3 | 5..=7 => Ok(0), _ => no(Code::EINVAL) },
        // sched_rr_get_interval: how long a process computes before another gets its turn. The browser's system decides; Linux says 3 ms.
        127 | 423 => {
            if (a[0] as i32) < 0 { return no(Code::EINVAL); }
            number(c, Req::Policy { pid: process_of(a[0]), to: None }).await?;
            m.put(a[1], &[0u64.to_le_bytes(), 3_000_000u64.to_le_bytes()].concat()).map(|_| 0)
        }
        // sched_setattr: the policy and what `nice` sets, at once.
        274 => {
            if a[1] == 0 || (a[0] as i32) < 0 || a[2] != 0 { return no(Code::EINVAL); }
            let size = m.u32(a[1])?;
            if size != 0 && size < ATTR { m.put(a[1], &ATTR.to_le_bytes())?; return no(Code::E2BIG); }
            let b = m.get(a[1], ATTR)?;
            let word = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
            let (policy, flags, nice, priority) = (word(4), word(8), word(16) as i32, word(20));
            let now = number(c, Req::Policy { pid: process_of(a[0]), to: None }).await? as u32;
            if policy as i32 & i32::MIN != 0 || flags & !0x7f != 0 { return no(Code::EINVAL); }
            let kind = if flags & 8 != 0 { now & !RESET_ON_FORK } else { policy };
            if kind & RESET_ON_FORK != 0 { return no(Code::EINVAL); }
            number(c, Req::Policy { pid: process_of(a[0]), to: Some((kind | if flags & 1 != 0 { RESET_ON_FORK } else { 0 }, priority)) }).await?;
            if flags & 0x10 != 0 || !matches!(kind, 0 | 3) { return Ok(0); }
            match c.sys(Req::Priority { which: 0, who: process_of(a[0]), to: Some(nice) }).await { Err(e) if e.code == Code::EACCES => no(Code::EPERM), r => r.map(|_| 0) }
        }
        275 => {
            if a[1] == 0 || (a[0] as i32) < 0 || a[2] < ATTR || a[2] > 4096 || a[3] != 0 { return no(Code::EINVAL); }
            let now = number(c, Req::Policy { pid: process_of(a[0]), to: None }).await? as u32;
            let nice = 20 - number(c, Req::Priority { which: 0, who: process_of(a[0]), to: None }).await?;
            let head = [ATTR, now & !RESET_ON_FORK, (now & RESET_ON_FORK != 0) as u32, 0, nice as u32, 0];
            m.put(a[1], &[head.map(u32::to_le_bytes).concat(), vec![0; 24]].concat()).map(|_| 0)
        }
        122 => { let to = m.get(a[2], a[1].min(1024))?; c.sys(Req::Processors { pid: process_of(a[0]), to: Some(to) }).await.map(|_| 0) }
        // Which processors it may use. The browser chooses.
        123 => {
            if !a[1].is_multiple_of(4) { return no(Code::EINVAL); }
            let mut b = c.sys(Req::Processors { pid: process_of(a[0]), to: None }).await?.data()?;
            b.resize(b.len().next_multiple_of(4), 0);
            if (a[1] as usize) < b.len() { return no(Code::EINVAL); }
            m.put(a[2], &b).map(|_| b.len() as i32)
        }
        // How long it has computed. The parts spent in the system are not known apart.
        153 => {
            let (own, children) = c.sys(Req::Times).await?.span()?;
            let ticks = |ms: f64| (ms / 10.0) as u32;
            if a[0] != 0 { m.put(a[0], &Out::default().u32(ticks(own)).u32(0).u32(ticks(children)).u32(0).0)?; }
            Ok(ticks(uptime_ms(c)) as i32)
        }
        165 => {
            let (own, children) = c.sys(Req::Times).await?.span()?;
            let ms = match a[0] as i32 { 0 | 1 => own, -1 => children, _ => return no(Code::EINVAL) };
            m.put(a[1], &[&Out::default().u32((ms / 1e3) as u32).u32((ms % 1e3 * 1e3) as u32).0[..], &[0; 64]].concat()).map(|_| 0)
        }
        160 => {
            let mut b = vec![];
            for s in ["Linux", "ure", RELEASE, concat!("URE ", env!("CARGO_PKG_VERSION")), "wasm32", "(none)"] { b.extend(s.as_bytes()); b.resize(b.len().next_multiple_of(65), 0); }
            m.put(a[0], &b).map(|_| 0)
        }
        278 => { let mut b = vec![0; a[1].min(1 << 20) as usize]; wasi::random(&mut b)?; m.put(a[0], &b).map(|_| b.len() as i32) }
        _ => crate::linux_socket::answer(c, n, a).await.unwrap_or(no(Code::ENOSYS)),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_terminal_keeps_its_mode_through_termios() {
        for m in [TtyMode::COOKED, TtyMode::RAW, TtyMode { min: 0, time: 5, ..TtyMode::RAW }] { let b = termios(&m); assert_eq!(b.len(), 36); assert_eq!(tty_mode(&b), m); }
    }
    #[test]
    fn statx_has_linux_layout() {
        let b = Node { mode: 0o100644, size: 1025, mtime_ms: 1500.0, atime_ms: 2500.0, ino: 7, links: 2, device: (1, 3) }.statx();
        assert_eq!(b.len(), 256);
        assert_eq!((b[28], b[29]), (0xa4, 0x81));
        assert_eq!((b[32], b[40..42].to_vec(), b[48]), (7, vec![1, 4], 8));
        assert_eq!((b[136], b[140]), (0, 5), "devices are on a file system of their own");
        // The change time: seconds at 112, nanoseconds at 120. The device's numbers follow at 128.
        assert_eq!((b[112], u32::from_le_bytes([b[120], b[121], b[122], b[123]]), b[128], b[132]), (1, 500_000_000, 1, 3));
        assert_eq!(b[64], 2, "when it was read");
    }
}
