//! WASI Preview 1 (and WASI threads, and URE's own `ure_v0`) as a thin layer over USI.
use crate::{Core, unit};
use usi::{RIGHT_READ, RIGHT_WRITE};
use std::{future::Future, pin::Pin, rc::Rc};
use usi::{At, Code, Error, Fd, FdInfo, FdKind, NodeKind, OpenFlags, Req, Result, Val, Want, Whence, WindowEvent, WindowSetting, ChooseKind, Choosing, SoundControl};
use wasm_bindgen::{JsCast, JsValue, prelude::wasm_bindgen};

const P1: &str = "wasi_snapshot_preview1";
/// Set on stored rights to tell "the program set them" from "use the defaults".
const RIGHTS_SET: u64 = 1 << 63;
const RIGHT_SEEK: u64 = 1 << 2;
const RIGHT_TELL: u64 = 1 << 5;
/// DSYNC, RSYNC and SYNC: every write waits until it has reached the folder.
const SYNC: u32 = 2 | 8 | 16;
const RIGHTS_FILE: u64 = 0x820_01ff | 1 << 27;
const RIGHTS_DIR: u64 = 0xfff_fe00 & !(1 << 22) | 0x18;
const RIGHTS_ALL: u64 = (1 << 30) - 1;

pub struct Dirent { pub name: Vec<u8>, pub kind: u8, pub ino: u64 }

macro_rules! imports { ($($id:literal $module:ident $name:literal)*) => {
    pub fn import_id(module: &str, name: &str) -> i32 { match (module, name) { $((m, $name) if imports!(@m $module m) => $id,)* _ => -1 } }
    #[cfg(test)]
    #[test]
    fn every_import_has_a_name_and_a_number_of_its_own() {
        let all = [$(($id, stringify!($module), $name)),*];
        for (i, a) in all.iter().enumerate() { for b in &all[..i] { assert!(a.0 != b.0 && (a.1, a.2) != (b.1, b.2), "{a:?} {b:?}"); } }
    }
}; (@m p1 $m:ident) => { $m == P1 }; (@m wasi $m:ident) => { $m == "wasi" && cfg!(feature = "threads") }; (@m ure $m:ident) => { $m == "ure_v0" }; (@m linux $m:ident) => { $m == "linux" }; }
imports! {
    0 p1 "args_get" 1 p1 "args_sizes_get" 2 p1 "environ_get" 3 p1 "environ_sizes_get" 4 p1 "clock_res_get" 5 p1 "clock_time_get"
    6 p1 "fd_advise" 7 p1 "fd_allocate" 8 p1 "fd_close" 9 p1 "fd_datasync" 10 p1 "fd_fdstat_get" 11 p1 "fd_fdstat_set_flags" 12 p1 "fd_fdstat_set_rights"
    13 p1 "fd_filestat_get" 14 p1 "fd_filestat_set_size" 15 p1 "fd_filestat_set_times" 16 p1 "fd_pread" 17 p1 "fd_prestat_get" 18 p1 "fd_prestat_dir_name"
    19 p1 "fd_pwrite" 20 p1 "fd_read" 21 p1 "fd_readdir" 22 p1 "fd_renumber" 23 p1 "fd_seek" 24 p1 "fd_sync" 25 p1 "fd_tell" 26 p1 "fd_write"
    27 p1 "path_create_directory" 28 p1 "path_filestat_get" 29 p1 "path_filestat_set_times" 30 p1 "path_link" 31 p1 "path_open" 32 p1 "path_readlink"
    33 p1 "path_remove_directory" 34 p1 "path_rename" 35 p1 "path_symlink" 36 p1 "path_unlink_file" 37 p1 "poll_oneoff" 38 p1 "proc_exit" 39 p1 "proc_raise"
    40 p1 "random_get" 41 p1 "sched_yield" 42 p1 "sock_accept" 43 p1 "sock_recv" 44 p1 "sock_send" 45 p1 "sock_shutdown"
    50 wasi "thread-spawn" 60 ure "call" 61 ure "reply"
    62 ure "window_open" 63 ure "window_title" 64 ure "window_present" 65 ure "window_event"
    66 ure "spawn" 67 ure "wait" 68 ure "kill" 69 ure "getpid" 70 ure "pipe" 71 ure "dup"
    72 ure "fork" 73 ure "exec" 74 ure "wait_for" 75 ure "close_on_exec" 76 ure "dup_above" 77 ure "group" 78 ure "signals" 79 ure "take_signals" 80 ure "alarm"
    81 ure "tty_group" 82 ure "tty_mode" 83 ure "tty_size" 84 ure "poll_signals" 85 ure "pause" 86 ure "getppid" 87 ure "sync" 88 ure "fd_path" 89 ure "max_fds" 90 ure "lock" 91 ure "locked_by" 92 ure "spawn_with"
    93 ure "socket" 94 ure "bind" 95 ure "listen" 96 ure "connect" 97 ure "accept" 98 ure "socket_name" 99 ure "eventfd"
    100 ure "window_create" 101 ure "window_set" 102 ure "window_cursor" 103 ure "choose" 104 ure "sound_open" 105 ure "sound_control"
    106 ure "datagram" 107 ure "send_to" 108 ure "receive_from" 109 ure "socket_error"
    110 linux "start_size" 111 linux "start" 112 linux "syscall" 126 linux "syscall64" 113 linux "borrow" 127 ure "borrow" 114 ure "limit" 115 ure "chmod" 116 ure "umask" 117 ure "mkfifo" 118 ure "next_mode" 119 ure "priority" 120 ure "cuts" 121 ure "window_pointer" 122 ure "space" 123 ure "chdir" 124 ure "cpu_alarm" 125 ure "await_signal"
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = performance, js_name = now)]
    pub fn performance_now() -> f64;
    #[wasm_bindgen(js_namespace = performance, js_name = timeOrigin, thread_local_v2)]
    static TIME_ORIGIN: f64;
}
/// When this worker's `performance.now` was 0.
pub fn time_origin() -> f64 { TIME_ORIGIN.with(|t| *t) }
/// A file's time. In one step the last digits would be lost.
pub fn file_ns(ms: f64) -> i64 { let whole = ms.floor(); (whole as i64).saturating_mul(1_000_000).saturating_add(((ms - whole) * 1e6).round() as i64) }
fn monotonic_ns() -> u64 { (performance_now() * 1e6) as u64 }
fn realtime_ns() -> u64 { js_sys::Date::now() as u64 * 1_000_000 }

/// Everything returns a WASI errno, except the non-WASI imports, which return their own number.
pub fn dispatch(c: Rc<Core>, id: u32, a: Vec<i64>) -> Pin<Box<dyn Future<Output = i32>>> {
    Box::pin(async move {
        match id {
            50 => return match c.sys(Req::ThreadSpawn { arg: u(&a, 0) as i32 }).await.and_then(Val::num) { Ok(tid) => tid as i32, Err(e) => -(e.code as i32) },
            60 => { let Ok(req) = c.memory.get(u(&a, 0), u(&a, 1)) else { return -1 }; let r = c.raw(&req).await; let n = r.len() as i32; *c.reply.borrow_mut() = r; return n; }
            61 => { let r = std::mem::take(&mut *c.reply.borrow_mut()); return c.memory.put(u(&a, 0), &r).map_or(-1, |_| 0); }
            62..=65 => return window(&c, id, &a).await.unwrap_or_else(|e| -if c.linux.get() { crate::linux::errno(e.code) } else { e.code as i32 }),
            66..=99 => return process(&c, id, &a).await.unwrap_or_else(|e| -(e.code as i32)),
            100..=105 => return window(&c, id, &a).await.unwrap_or_else(|e| -if c.linux.get() { crate::linux::errno(e.code) } else { e.code as i32 }),
            110 => return crate::linux::start_size(&c),
            111 => return crate::linux::start(&c, u(&a, 0)).map_or(-1, |_| 0),
            113 | 127 => return crate::linux::borrow(&c, u(&a, 0)).await,
            126 => return crate::linux64::call(&c, u(&a, 0), u(&a, 1)).await,
            112 => return crate::linux::call(&c, u(&a, 0), std::array::from_fn(|i| u(&a, i + 1))).await,
            106..=109 | 114..=125 => return process(&c, id, &a).await.unwrap_or_else(|e| -(e.code as i32)),
            _ => {}
        }
        wasi(&c, id, &a).await.map_or_else(|e| e.code as i32, |_| 0)
    })
}
/// The calls of sdk/c/ure.h: plain arguments instead of encoded messages. Their result is a number, or a negative error code.
async fn window(c: &Core, id: u32, a: &[i64]) -> Result<i32> {
    let fd = u(a, 0);
    match id {
        62 => { let title = c.memory.text(u(a, 0), u(a, 1))?; let fd = c.sys(Req::WindowOpen { title, width: u(a, 2), height: u(a, 3), options: usi::WindowOptions::default() }).await?.num()? as Fd; c.sizes.borrow_mut().insert(fd, (u(a, 2), u(a, 3))); Ok(fd as i32) }
        100 => {
            let (title, flags, owner) = (c.memory.text(u(a, 0), u(a, 1))?, u(a, 5), u(a, 4) as i32);
            let options = usi::WindowOptions { owner: (owner >= 0).then_some(owner as usi::Fd), popup: flags & 1 != 0, transparent: flags & 2 != 0, at: (flags & 4 != 0).then_some((u(a, 6) as i32, u(a, 7) as i32)) };
            if flags & !7 != 0 { return Err(Code::EINVAL.into()); }
            let fd = c.sys(Req::WindowOpen { title, width: u(a, 2), height: u(a, 3), options }).await?.num()? as Fd;
            c.sizes.borrow_mut().insert(fd, (u(a, 2), u(a, 3)));
            Ok(fd as i32)
        }
        101 => {
            let (x, y) = (u(a, 2) as i32, u(a, 3) as i32);
            let change = match u(a, 1) { 1 => WindowSetting::Position { x, y }, 2 => WindowSetting::Size { width: x.max(0) as u32, height: y.max(0) as u32 }, 3 => WindowSetting::Resizable(x != 0), 4 => WindowSetting::Grab(x != 0), 5 => WindowSetting::Bare(x != 0), 6 => WindowSetting::Drag { x, y }, 7 => WindowSetting::Maximized(x != 0), 8 => WindowSetting::Minimize, _ => return Err(Code::EINVAL.into()) };
            c.sys(Req::WindowSet { fd, change }).await.map(|_| 0)
        }
        102 => { let name = c.memory.text(u(a, 1), u(a, 2))?; c.sys(Req::WindowSet { fd, change: WindowSetting::Cursor(name) }).await.map(|_| 0) }
        103 => {
            // window, kind, title, its length, folder, its length, name, its length, filters, their length, out, its room
            let kind = match u(a, 1) { 0 => ChooseKind::Open, 1 => ChooseKind::OpenMany, 2 => ChooseKind::Save, 3 => ChooseKind::Folder, _ => return Err(Code::EINVAL.into()) };
            let text = |i: usize| c.memory.text(u(a, i), u(a, i + 1));
            // Filters: a line each, the name, a tab, then the patterns with spaces between them.
            let filters = text(8)?.lines().filter_map(|l| l.split_once('\t')).map(|(n, p)| (n.to_string(), p.split_whitespace().map(String::from).collect())).collect();
            let owner = (fd as i32 >= 0).then_some(fd);
            let paths = c.sys(Req::Choose(Choosing { kind, title: text(2)?, folder: text(4)?, name: text(6)?, filters, owner })).await?.text()?;
            if paths.len() > u(a, 11) as usize { return Err(Code::ERANGE.into()); }
            c.memory.put(u(a, 10), paths.as_bytes())?;
            Ok(paths.len() as i32)
        }
        // Sound (ADR 0026): rate, channels, format; and sound, what, value.
        104 => {
            let format = match u(a, 2) { 1 => usi::SoundFormat::S16, 2 => usi::SoundFormat::F32, _ => return Err(Code::EINVAL.into()) };
            Ok(c.sys(Req::SoundOpen { rate: u(a, 0), channels: u(a, 1), format }).await?.num()? as i32)
        }
        105 => {
            let what = match u(a, 1) { 0 => SoundControl::Queued, 1 => SoundControl::Drain, 2 => SoundControl::Drop, 3 => SoundControl::Pause(u(a, 2) != 0), _ => return Err(Code::EINVAL.into()) };
            Ok(match c.sys(Req::SoundControl { fd, what }).await? { Val::Num(n) => n.min(i32::MAX as u64) as i32, _ => 0 })
        }
        63 => { let title = c.memory.text(u(a, 1), u(a, 2))?; c.sys(Req::WindowTitle { fd, title }).await.map(|_| 0) }
        64 => {
            let (width, height) = (u(a, 2), u(a, 3));
            let bytes = width.checked_mul(height).and_then(|n| n.checked_mul(4)).filter(|_| width.max(height) <= usi::MAX_WINDOW).ok_or(Code::EINVAL)?;
            let pixels = c.memory.copy(u(a, 1), bytes)?;
            usi::decode::<usi::Reply>(&c.raw_with(&usi::encode(&Req::WindowPresent { fd, width, height }), Some(pixels.into())).await)?.map(|_| 0)
        }
        _ => {
            let timeout = u(a, 2) as i32;
            if timeout != 0 { c.sys(Req::Poll { subs: vec![(fd, Want::Read)], timeout_ms: (timeout > 0).then_some(timeout as f64) }).await?; }
            match c.sys(Req::WindowEvent { fd }).await?.window_event()? {
                Some(e) => { if let WindowEvent::Resize { width, height, .. } = e { c.sizes.borrow_mut().insert(fd, (width, height)); } c.memory.put(u(a, 1), &e.to_c()).map(|_| 1) }
                None => Ok(0)
            }
        }
    }
}
/// The calls of sdk/libc/process.c. Their result is a number, or a negative error code.
async fn process(c: &Core, id: u32, a: &[i64]) -> Result<i32> {
    // Argument lists come as text with a zero byte after each entry.
    let list = |i: usize| -> Result<Vec<String>> { let b = c.memory.get(u(a, i), u(a, i + 1))?; Ok(b.split_inclusive(|b| *b == 0).map(|s| usi::text_of(s.strip_suffix(&[0]).unwrap_or(s))).collect()) };
    let env = |i: usize| Ok::<_, Error>(list(i)?.into_iter().filter_map(|e| e.split_once('=').map(|(k, v)| (k.to_string(), v.to_string()))).collect::<Vec<_>>());
    let option = |i: usize| Some(u(a, i)).filter(|v| *v != u32::MAX);
    match id {
        66 => {
            let stdio = [c.memory.u32(u(a, 6))?, c.memory.u32(u(a, 6) + 4)?, c.memory.u32(u(a, 6) + 8)?];
            let args = usi::SpawnArgs { argv: list(0)?, env: Some(env(2)?), cwd: Some(c.memory.text(u(a, 4), u(a, 5))?), stdio: Some(stdio), ..usi::SpawnArgs::default() };
            Ok(c.sys(Req::Spawn(args)).await?.num()? as i32)
        }
        92 => {
            let args = usi::SpawnArgs { argv: list(0)?, env: Some(env(2)?), cwd: Some(c.memory.text(u(a, 4), u(a, 5))?), ..usi::SpawnArgs::default() };
            let fds = (0..u(a, 8).min(4096)).map(|i| Ok((c.memory.u32(u(a, 7) + i * 8)?, Some(c.memory.u32(u(a, 7) + i * 8 + 4)?).filter(|f| *f != u32::MAX)))).collect::<Result<_>>()?;
            number(c, Req::SpawnWith { args, closed_from: option(6), fds }).await
        }
        // Without a name, a pair goes to the address that follows.
        93 => match u(a, 2) {
            0 => number(c, Req::Socket { unnamed: c.memory.text(u(a, 0), u(a, 1))? }).await,
            p => { let Val::Fds(x, y) = c.sys(Req::SocketPair).await? else { return Err(Code::EIO.into()) }; c.memory.put_u32(p, x)?; c.memory.put_u32(p + 4, y).map(|_| 0) }
        },
        94 => { let name = c.memory.text(u(a, 1), u(a, 2))?; c.sys(Req::Bind { fd: u(a, 0), name }).await.map(|_| 0) }
        95 => c.sys(Req::Listen { fd: u(a, 0), backlog: u(a, 1) }).await.map(|_| 0),
        96 => { let name = c.memory.text(u(a, 1), u(a, 2))?; c.sys(Req::Connect { fd: u(a, 0), name }).await.map(|_| 0) }
        97 => number(c, Req::Accept { fd: u(a, 0) }).await,
        99 => number(c, Req::EventFd { count: u(a, 0) as u64, semaphore: u(a, 1) != 0 }).await,
        // datagram(unnamed, n); send_to(fd, name, n, data, len), with no name for where it is connected;
        // receive_from(fd, to, len, peek, name, size, *name_length): the length of the datagram, cut to `len`.
        106 => number(c, Req::Datagram { unnamed: c.memory.text(u(a, 0), u(a, 1))? }).await,
        107 => {
            let to = if u(a, 2) == 0 { None } else { Some(c.memory.text(u(a, 1), u(a, 2))?) };
            number(c, Req::SendTo { fd: u(a, 0), to, data: c.memory.get(u(a, 3), u(a, 4))? }).await
        }
        108 => {
            let Val::Received { data, from } = c.sys(Req::ReceiveFrom { fd: u(a, 0), len: u(a, 2).min(usi::MAX_IO as u32), peek: u(a, 3) != 0 }).await? else { return Err(Code::EIO.into()) };
            let from = usi::bytes_of(&from);
            c.memory.put(u(a, 1), &data)?;
            let n = from.len().min(u(a, 5) as usize);
            c.memory.put(u(a, 4), &from[..n])?; c.memory.put_u32(u(a, 6), from.len() as u32)?;
            Ok(data.len() as i32)
        }
        98 => {
            let name = c.sys(Req::SocketName { fd: u(a, 0), peer: u(a, 1) != 0 }).await?.text()?;
            let name = usi::bytes_of(&name);
            if name.len() > u(a, 3) as usize { return Err(Code::ENAMETOOLONG.into()); }
            c.memory.put(u(a, 2), &name)?;
            Ok(name.len() as i32)
        }
        109 => c.sys(Req::SocketError { fd: u(a, 0) }).await?.num().map(|n| n as i32),
        67 => {
            let pids = (0..u(a, 1).min(4096)).map(|i| c.memory.u32(u(a, 0) + i * 4)).collect::<Result<Vec<_>>>()?;
            let Some((pid, s)) = c.sys(Req::WaitAny { pids, block: u(a, 2) != 0 }).await?.child()? else { return Ok(0) };
            c.memory.put_u32(u(a, 3), unix_status(&s))?;
            Ok(pid as i32)
        }
        68 => kill(c, u(a, 0) as i32, u(a, 1)).await,
        69 if crate::linux::as_child(c) => Ok(c.borrowed.borrow()[&c.thread.get()].last().map_or(0, |b| b.child as i32)),
        69 => Ok(c.init.pid as i32),
        73 => { let req = Req::Exec { path: c.memory.text(u(a, 0), u(a, 1))?, argv: list(2)?, env: env(4)?, cwd: c.memory.text(u(a, 6), u(a, 7))? }; c.sys(req).await?; if crate::linux::as_child(c) { Ok(0) } else { Err(Code::EIO.into()) } }
        74 => {
            let (pid, flags) = (u(a, 0) as i32, u(a, 1));
            let who = match pid { -1 => usi::Who::Any, 0 => usi::Who::Group(0), p if p < 0 => usi::Who::Group(p.unsigned_abs()), p => usi::Who::Pid(p as u32) };
            let Some((pid, change)) = c.sys(Req::WaitFor { who, block: flags & 1 == 0, stopped: flags & 2 != 0, continued: flags & 8 != 0, peek: flags & 0x100_0000 != 0 }).await?.change()? else { return Ok(0) };
            c.memory.put_u32(u(a, 2), match &change { usi::Change::Exited(s) => unix_status(s), usi::Change::Stopped(s) => (s.number() as u32) << 8 | 0x7f, usi::Change::Continued => 0xffff })?;
            Ok(pid as i32)
        }
        75 => number(c, Req::CloseOnExec { fd: u(a, 0), to: option(1).map(|v| v != 0) }).await,
        76 => number(c, Req::DupAbove { fd: u(a, 0), least: u(a, 1), cloexec: u(a, 2) != 0 }).await,
        77 => number(c, Req::Group { pid: u(a, 0), to: option(1) }).await,
        78 => number(c, Req::Signals { set: (u(a, 0) != 0).then(|| (u(a, 1) as u64, u(a, 2) as u64, u(a, 3) as u64)) }).await,
        79 => number(c, Req::TakeSignals).await,
        80 => number(c, Req::Alarm { ms: option(0).map(f64::from) }).await,
        124 => number(c, Req::CpuAlarm { signal: usi::Signal::from_number(u(a, 0)).ok_or(Code::EINVAL)?, ms: option(1).map(f64::from) }).await,
        81 => number(c, Req::TtyGroup { fd: u(a, 0), to: option(1) }).await,
        82 => {
            let (p, flag) = (u(a, 2), |b: u8| b != 0);
            let to = if u(a, 1) != 0 { let b = c.memory.get(p, 7)?; Some(usi::TtyMode { echo: flag(b[0]), canonical: flag(b[1]), signals: flag(b[2]), cr_to_nl: flag(b[3]), nl_to_crnl: flag(b[4]), min: b[5], time: b[6], ..c.sys(Req::TtyMode { fd: u(a, 0), to: None }).await?.tty_mode()? }) } else { None };
            let m = c.sys(Req::TtyMode { fd: u(a, 0), to }).await?.tty_mode()?;
            c.memory.put(p, &[m.echo as u8, m.canonical as u8, m.signals as u8, m.cr_to_nl as u8, m.nl_to_crnl as u8, m.min, m.time]).map(|_| 0)
        }
        83 => { let Val::Size { cols, rows } = c.sys(Req::TtySize { fd: u(a, 0) }).await? else { return Err(Code::EIO.into()) }; c.memory.put_u32(u(a, 1), cols as u32)?; c.memory.put_u32(u(a, 1) + 4, rows as u32).map(|_| 0) }
        // Every answer says whether signals wait, so any call will do. One now and then is enough.
        84 => { if performance_now() - c.last_call.get() > 25.0 { c.sys(Req::Getpid).await?; } Ok(0) }
        87 => c.sys(Req::Sync { fd: None }).await.map(|_| 0),
        88 => { let p = c.sys(Req::PathOf { fd: u(a, 0) }).await?.text()?; let p = usi::bytes_of(&p); if p.len() > u(a, 2) as usize { return Err(Code::ENAMETOOLONG.into()); } c.memory.put(u(a, 1), &p)?; Ok(p.len() as i32) }
        // The number of the limit, whether to set it, and `struct rlimit`.
        114 => {
            let (what, p) = (u(a, 0), u(a, 2)); let to = if u(a, 1) != 0 { Some((c.memory.u64(p)?, c.memory.u64(p + 8)?)) } else { None };
            let (now, most) = c.sys(Req::Limit { pid: 0, what, to }).await?.limits()?; c.memory.put_u64(p, now)?; c.memory.put_u64(p + 8, most).map(|_| 0)
        }
        115 | 117 => {
            let (fd, mode) = (u(a, 0), u(a, 3) as u16);
            if id == 115 && u(a, 2) == 0 {
                // An open file. What is no file has no mode to change.
                if !matches!(c.info(fd).await?.kind, FdKind::File | FdKind::Dir) { return Ok(0); }
                return c.sys(Req::Chmod { at: At { dir: Some(fd), path: String::new() }, mode: mode & 0o7777 }).await.map(|_| 0);
            }
            let at = c.at(fd, u(a, 1), u(a, 2))?;
            c.sys(if id == 115 { Req::Chmod { at, mode: mode & 0o7777 } } else if mode & 0o170000 == 0o140000 { Req::MakeSocket { at, mode: mode & 0o7777 } } else { Req::MakePipe { at, mode: mode & 0o7777 } }).await.map(|_| 0)
        }
        116 => number(c, Req::Umask { to: option(0).map(|m| m as u16) }).await,
        119 => number(c, Req::Priority { which: u(a, 0), who: u(a, 1), to: (u(a, 2) != 0).then_some(u(a, 3) as i32) }).await,
        // window, width, height, x, y, pixels
        121 => {
            let (width, height) = (u(a, 1), u(a, 2));
            if width > usi::POINTER_MOST || height > usi::POINTER_MOST { return Err(Code::EINVAL.into()); }
            let pixels = c.memory.get(u(a, 5), width * height * 4)?;
            c.sys(Req::WindowSet { fd: u(a, 0), change: WindowSetting::Pointer { width, height, x: u(a, 3), y: u(a, 4), pixels } }).await.map(|_| 0)
        }
        120 => c.sys(Req::Cuts { fd: u(a, 0), on: u(a, 1) != 0 }).await.map(|_| 0),
        123 => c.sys(Req::Chdir { path: c.memory.text(u(a, 0), u(a, 1))? }).await.map(|_| 0),
        122 => {
            let (all, free) = c.sys(Req::Space).await?.span()?;
            c.memory.put(u(a, 0), &[(all as u64).to_le_bytes(), (free as u64).to_le_bytes()].concat()).map(|_| 0)
        }
        118 => { c.next_mode.set(Some(u(a, 0) as u16 & 0o7777)); Ok(0) }
        89 => number(c, Req::MaxFds { to: option(0) }).await,
        90 | 91 => {
            let kind = match u(a, 1) { 0 => usi::LockKind::Process, 1 => usi::LockKind::File, _ => usi::LockKind::Flock };
            let (fd, start, len) = (u(a, 0), a[2] as u64, a[3] as u64);
            if id == 90 { return c.sys(Req::Lock { fd, kind, start, len, to: match u(a, 4) { 0 => Some(false), 1 => Some(true), _ => None }, block: u(a, 5) != 0 }).await.map(|_| 0); }
            let Some(l) = c.sys(Req::LockedBy { fd, kind, start, len, exclusive: u(a, 4) != 0 }).await?.lock()? else { return Ok(0) };
            let mut b = [l.start.to_le_bytes(), l.len.to_le_bytes()].concat();
            b.extend((l.exclusive as u32).to_le_bytes());
            c.memory.put(u(a, 5), &b)?;
            Ok(l.pid as i32)
        }
        85 => c.sys(Req::Poll { subs: vec![], timeout_ms: None }).await.map(|_| 0),
        125 => c.sys(Req::AwaitSignal).await.map(|_| 0),
        86 => Ok(c.sys(Req::Ps).await?.procs()?.iter().find(|p| p.pid == c.init.pid).map_or(1, |p| p.ppid) as i32),
        70 => { let Val::Fds(r, w) = c.sys(Req::Pipe).await? else { return Err(Code::EIO.into()) }; c.memory.put_u32(u(a, 0), r)?; c.memory.put_u32(u(a, 0) + 4, w)?; Ok(0) }
        _ => { let to = Some(u(a, 1)).filter(|t| *t != u32::MAX); if let Some(t) = to.filter(|t| *t != u(a, 0)) { c.forget(t); } Ok(c.sys(Req::Dup { fd: u(a, 0), to }).await?.num()? as i32) }
    }
}
/// Sends a signal, or with 0 only asks whether the process is there. A negative number means a group.
pub async fn kill(c: &Core, pid: i32, n: u32) -> Result<i32> {
    let signal = if n == 0 { None } else { Some(usi::Signal::from_number(n).ok_or(Code::EINVAL)?) };
    match (pid, signal) {
        (-1, _) => Err(Code::EPERM.into()),
        (p, signal) if p <= 0 => c.sys(Req::KillGroup { group: p.unsigned_abs(), signal }).await.map(|_| 0),
        (p, Some(signal)) => c.sys(Req::Kill { pid: p as u32, signal }).await.map(|_| 0),
        (p, None) => { let all = c.sys(Req::Ps).await?.procs()?; if all.iter().any(|q| q.pid == p as u32 && q.status.is_none()) { Ok(0) } else { Err(Code::ESRCH.into()) } }
    }
}
/// Fills with random bytes from the browser.
pub fn random(b: &mut [u8]) -> Result<()> {
    let crypto = js_sys::global().unchecked_into::<web_sys::WorkerGlobalScope>().crypto().map_err(|_: JsValue| Code::ENOTSUP)?;
    for part in b.chunks_mut(65536) { crypto.get_random_values_with_u8_array(part).map_err(|_| Code::EIO)?; }
    Ok(())
}
async fn number(c: &Core, r: Req) -> Result<i32> { Ok(c.sys(r).await?.num()? as i32) }
pub fn unix_status(s: &usi::ExitStatus) -> u32 { s.signal.map_or(((s.code & 255) << 8) as u32, |s| s.number() as u32) }
fn u(a: &[i64], i: usize) -> u32 { a.get(i).copied().unwrap_or_default() as u32 }

impl Core {
    pub async fn info(&self, fd: Fd) -> Result<FdInfo> { self.sys(Req::FdInfo { fd }).await?.fd_info() }
    pub fn forget(&self, fd: Fd) { self.listings.borrow_mut().remove(&fd); self.places.borrow_mut().remove(&fd); self.options.borrow_mut().retain(|k, _| k.0 != fd); self.synced.borrow_mut().remove(&fd); }
    /// How long calls may wait is known here: what `new` shares with `old`, or has from it.
    pub fn same_limits(&self, old: Fd, new: Fd) { let mut all = self.options.borrow_mut(); let more: Vec<_> = all.iter().filter(|(k, _)| k.0 == old).map(|(k, v)| ((new, k.1, k.2), v.clone())).collect(); all.extend(more); }
    fn at(&self, dir: Fd, ptr: u32, len: u32) -> Result<At> { let path = self.memory.text(ptr, len)?; if path.is_empty() { return Err(Code::ENOENT.into()); } Ok(At { dir: Some(dir), path }) }
    fn strings(&self, items: &[String], mut table: u32, mut buf: u32) -> Result<()> {
        for s in items { let s = usi::bytes_of(s); self.memory.put_u32(table, buf)?; self.memory.put(buf, &s)?; self.memory.put(buf + s.len() as u32, &[0])?; table += 4; buf += s.len() as u32 + 1; }
        Ok(())
    }
    pub fn env(&self) -> Vec<String> { self.init.env.iter().map(|(k, v)| format!("{k}={v}")).collect() }
    /// Scatter list as (pointer, length), and its total length.
    pub fn iovs(&self, ptr: u32, n: u32) -> Result<(Vec<(u32, u32)>, u64)> {
        if n > 1024 { return Err(Code::EINVAL.into()); }
        let v = (0..n).map(|i| Ok(if self.wide.get() { (self.memory.u32(ptr + i * 16)?, self.memory.u32(ptr + i * 16 + 8)?) } else { (self.memory.u32(ptr + i * 8)?, self.memory.u32(ptr + i * 8 + 4)?) })).collect::<Result<Vec<_>>>()?;
        let total = v.iter().map(|(_, l)| *l as u64).sum();
        Ok((v, total))
    }
    async fn read_into(&self, fd: Fd, iovs: (u32, u32), at: Option<u64>, out: u32) -> Result<()> {
        let (v, total) = self.iovs(iovs.0, iovs.1)?;
        let data = self.sys(Req::Read { fd, len: total.min(usi::MAX_IO as u64) as u32, at }).await?.data()?;
        let mut rest = &data[..];
        for (p, l) in v { let n = rest.len().min(l as usize); self.memory.put(p, &rest[..n])?; rest = &rest[n..]; }
        self.memory.put_u32(out, data.len() as u32)
    }
    async fn write_from(&self, fd: Fd, iovs: (u32, u32), at: Option<u64>, out: u32) -> Result<()> {
        let mut data = vec![];
        for (p, l) in self.iovs(iovs.0, iovs.1)?.0 { let n = (usi::MAX_IO - data.len()).min(l as usize); data.extend(self.memory.get(p, n as u32)?); }
        let n = self.sys(Req::Write { fd, data, at }).await?.num()?;
        if self.synced.borrow().contains_key(&fd) { self.sys(Req::Sync { fd: Some(fd) }).await?; }
        self.memory.put_u32(out, n as u32)
    }
    fn put_filestat(&self, ptr: u32, kind: u8, ino: u64, size: u64, (atime_ms, mtime_ms): (f64, f64), (mode, links): (Option<u16>, u32)) -> Result<()> {
        let mut b = [0u8; 64];
        // Programs that only know WASI refuse to read from what is neither a file nor a terminal. For others the device number tells.
        // It carries the mode too, if somebody set one: WASI has no place for it.
        let (kind, device) = match kind { DEVICE => (4, 2), k => (k, 1) };
        b[0] = device; if let Some(m) = mode { b[2..4].copy_from_slice(&(m | 0x8000).to_le_bytes()); } b[8..16].copy_from_slice(&ino.to_le_bytes()); b[16] = kind; b[24..28].copy_from_slice(&links.to_le_bytes()); b[32..40].copy_from_slice(&size.to_le_bytes());
        for (o, ms) in [(40, atime_ms), (48, mtime_ms), (56, mtime_ms)] { b[o..o + 8].copy_from_slice(&file_ns(ms).to_le_bytes()); }
        self.memory.put(ptr, &b)
    }
    /// The browser stores only modification times, so access times are accepted and ignored.
    async fn set_times(&self, at: At, follow: bool, (atim, mtim): (u64, u64), flags: u32) -> Result<()> {
        if flags & 3 == 3 || flags & 12 == 12 { return Err(Code::EINVAL.into()); }
        let one = |t: u64, given: u32| if flags & given != 0 { { let t = t as i64; Some(t.div_euclid(1_000_000) as f64 + t.rem_euclid(1_000_000) as f64 / 1e6) } } else if flags & given << 1 != 0 { Some(js_sys::Date::now()) } else { None };
        let (atime_ms, mtime_ms) = (one(atim, 1), one(mtim, 4));
        if flags & 15 == 0 { return unit(self.sys(Req::Stat { at }).await.map(|_| Val::Unit)); }
        unit(self.sys(Req::SetTimes { at, mtime_ms, atime_ms, follow }).await)
    }
    pub async fn listing(&self, fd: Fd, cookie: u64) -> Result<Rc<Vec<Dirent>>> {
        if cookie != 0 && let Some(l) = self.listings.borrow().get(&fd) { return Ok(l.clone()); }
        let entries = self.sys(Req::Readdir { fd }).await?.entries()?;
        let own = self.info(fd).await?.ino;
        let dots = [".", ".."].map(|n| Dirent { name: n.as_bytes().into(), kind: 3, ino: own });
        let l = Rc::new(dots.into_iter().chain(entries.into_iter().map(|e| Dirent { name: usi::bytes_of(&e.name).into(), kind: node_type(e.kind), ino: e.ino })).collect::<Vec<_>>());
        self.listings.borrow_mut().insert(fd, l.clone());
        Ok(l)
    }
    async fn poll(&self, subs: u32, out: u32, n: u32, count: u32) -> Result<()> {
        if n == 0 { return Err(Code::EINVAL.into()); }
        struct Sub { user: [u8; 8], tag: u8, deadline_ms: f64, fd: Fd }
        let now = performance_now();
        let mut v = vec![];
        for i in 0..n {
            let b = self.memory.get(subs + i * 48, 48)?;
            let int = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap_or_default());
            let (id, ns) = (int(16) as u32, int(24));
            if b[8] > 2 || (b[8] == 0 && id > 1) { return Err(Code::EINVAL.into()); }
            let wait = if b[40] & 1 == 0 { ns } else { ns.saturating_sub(if id == 0 { realtime_ns() } else { monotonic_ns() }) };
            v.push(Sub { user: b[..8].try_into().unwrap_or_default(), tag: b[8], deadline_ms: now + wait as f64 / 1e6, fd: id });
        }
        let soonest = v.iter().filter(|s| s.tag == 0).map(|s| s.deadline_ms).fold(f64::INFINITY, f64::min);
        let mut events = 0;
        let mut event = |s: &Sub, code: u16, bytes: u64, hangup: bool| { let mut b = [0u8; 32]; b[..8].copy_from_slice(&s.user); b[8..10].copy_from_slice(&code.to_le_bytes()); b[10] = s.tag; b[16..24].copy_from_slice(&bytes.to_le_bytes()); b[24] = hangup as u8; events += 1; self.memory.put(out + (events - 1) * 32, &b) };
        let mut files = vec![];
        for s in v.iter().filter(|s| s.tag != 0) { match self.info(s.fd).await { Ok(i) => files.push((s, i)), Err(e) => event(s, e.code as u16, 0, false)? } }
        if files.len() as u32 + v.iter().filter(|s| s.tag == 0).count() as u32 == n {
            let timeout_ms = || soonest.is_finite().then(|| (soonest - performance_now()).max(0.0));
            let want: Vec<_> = files.iter().map(|(s, _)| (s.fd, if s.tag == 1 { Want::Read } else { Want::Write })).collect();
            let first = matches!(self.thread.get(), 0 | crate::ASIDE);
            let ready = loop { match self.sys(Req::Poll { subs: want.clone(), timeout_ms: timeout_ms() }).await { Err(e) if e.code == Code::EINTR && !first => {} r => break r?.ready()? } };
            for i in ready {
                let (gone, (s, info)) = (i & usi::GONE != 0, &files[(i & usi::READY) as usize]);
                // More may have come since.
                let bytes = if s.tag != 1 { 0 } else if gone { self.info(s.fd).await?.size } else { info.size };
                event(s, 0, bytes, gone)?;
            }
            let now = performance_now() + 0.001;
            for s in v.iter().filter(|s| s.tag == 0 && s.deadline_ms <= now) { event(s, 0, 0, false)?; }
            if events == 0 && let Some(s) = v.iter().find(|s| s.tag == 0 && s.deadline_ms == soonest) { let mut b = [0u8; 32]; b[..8].copy_from_slice(&s.user); self.memory.put(out, &b)?; events = 1; }
        }
        self.memory.put_u32(count, events)
    }
}
const DEVICE: u8 = 255;
fn node_type(k: NodeKind) -> u8 { match k { NodeKind::Dir => 3, NodeKind::File => 4, NodeKind::Device => DEVICE, NodeKind::Link => 7, NodeKind::Pipe => 0, NodeKind::Socket => 6 } }
fn fd_type(k: FdKind) -> u8 { match k { FdKind::Dir => 3, FdKind::File => 4, FdKind::Link => 7, FdKind::Tty | FdKind::Null => 2, FdKind::Pipe | FdKind::Window | FdKind::Event | FdKind::Sound | FdKind::Watcher => 0, FdKind::Socket | FdKind::Packets => 6, FdKind::Datagram => 5 } }
fn rights(i: &FdInfo) -> (u64, u64) {
    if i.rights.0 & RIGHTS_SET != 0 { return (i.rights.0 & !RIGHTS_SET, i.rights.1); }
    if i.kind == FdKind::Dir { return (RIGHTS_DIR, RIGHTS_ALL); }
    let mut r = RIGHTS_FILE;
    if !i.flags.read { r &= !RIGHT_READ; }
    if !i.flags.write { r &= !RIGHT_WRITE; }
    if matches!(i.kind, FdKind::Tty | FdKind::Pipe | FdKind::Window | FdKind::Socket | FdKind::Packets | FdKind::Datagram | FdKind::Event | FdKind::Sound | FdKind::Watcher) { r &= !(RIGHT_SEEK | RIGHT_TELL); }
    (r, 0)
}

async fn wasi(c: &Rc<Core>, id: u32, a: &[i64]) -> Result<()> {
    let (m, fd) = (&c.memory, u(a, 0));
    let long = |i: usize| a.get(i).copied().unwrap_or_default() as u64;
    let sizes = |s: &[String]| { m.put_u32(u(a, 0), s.len() as u32)?; m.put_u32(u(a, 1), s.iter().map(|s| usi::bytes_of(s).len() as u32 + 1).sum()) };
    let offset = |v: u64| if v > i64::MAX as u64 { Err(Error::from(Code::EINVAL)) } else { Ok(Some(v)) };
    match id {
        0 => c.strings(&c.init.argv, u(a, 0), u(a, 1)),
        1 => sizes(&c.init.argv),
        2 => c.strings(&c.env(), u(a, 0), u(a, 1)),
        3 => sizes(&c.env()),
        4 => match u(a, 0) { 0 => m.put_u64(u(a, 1), 1_000_000), 1 => m.put_u64(u(a, 1), 5_000), _ => Err(Code::EINVAL.into()) },
        5 => match u(a, 0) { 0 => m.put_u64(u(a, 2), realtime_ns()), 1..=3 => m.put_u64(u(a, 2), monotonic_ns()), _ => Err(Code::EINVAL.into()) },
        6 => { if u(a, 3) > 5 { return Err(Code::EINVAL.into()); } match c.info(fd).await?.kind { FdKind::File => Ok(()), FdKind::Dir => Err(Code::EBADF.into()), _ => Err(Code::ESPIPE.into()) } }
        7 => Err(if c.info(fd).await?.kind == FdKind::Dir { Code::EBADF } else { Code::ENOTSUP }.into()),
        8 => { c.forget(fd); unit(c.sys(Req::Close { fd }).await) }
        9 | 24 => unit(c.sys(Req::Sync { fd: Some(fd) }).await),
        10 => {
            let i = c.info(fd).await?;
            let mut b = [0u8; 24];
            let (base, inheriting) = rights(&i);
            b[0] = fd_type(i.kind); b[2] = i.flags.append as u8 | (i.flags.nonblock as u8) << 2 | c.synced.borrow().get(&fd).copied().unwrap_or_default();
            b[8..16].copy_from_slice(&base.to_le_bytes()); b[16..24].copy_from_slice(&inheriting.to_le_bytes());
            m.put(u(a, 1), &b)
        }
        11 => { let f = u(a, 1); if f & !5 != 0 { return Err(Code::ENOTSUP.into()); } unit(c.sys(Req::SetFdFlags { fd, append: f & 1 != 0, nonblock: f & 4 != 0 }).await) }
        12 => {
            let (now, (base, inheriting)) = (rights(&c.info(fd).await?), (long(1), long(2)));
            if base & !now.0 != 0 || inheriting & !now.1 != 0 { return Err(Code::ENOTCAPABLE.into()); }
            unit(c.sys(Req::SetRights { fd, rights: (base | RIGHTS_SET, inheriting) }).await)
        }
        13 => { let i = c.info(fd).await?; c.put_filestat(u(a, 1), if i.kind == FdKind::Null { DEVICE } else { fd_type(i.kind) }, i.ino, if i.kind == FdKind::File { i.size } else { 0 }, (i.atime_ms, i.mtime_ms), (i.mode, i.links)) }
        14 => unit(c.sys(Req::Truncate { fd, size: offset(long(1))?.unwrap_or_default() }).await),
        15 => c.set_times(At { dir: Some(fd), path: String::new() }, true, (long(1), long(2)), u(a, 3)).await,
        16 => c.read_into(fd, (u(a, 1), u(a, 2)), offset(long(3))?, u(a, 4)).await,
        17 => { let name = c.info(fd).await?.preopen.ok_or(Code::EBADF)?; m.put_u32(u(a, 1), 0)?; m.put_u32(u(a, 1) + 4, name.len() as u32) }
        18 => { let name = c.info(fd).await?.preopen.ok_or(Code::EBADF)?; if (u(a, 2) as usize) < name.len() { return Err(Code::ENAMETOOLONG.into()); } m.put(u(a, 1), name.as_bytes()) }
        19 => c.write_from(fd, (u(a, 1), u(a, 2)), offset(long(3))?, u(a, 4)).await,
        20 => c.read_into(fd, (u(a, 1), u(a, 2)), None, u(a, 3)).await,
        21 => {
            let (buf, cap, cookie) = (u(a, 1), u(a, 2), long(3));
            let mut out = vec![];
            for (i, e) in c.listing(fd, cookie).await?.iter().enumerate().skip(cookie as usize) {
                if out.len() >= cap as usize { break; }
                out.extend((i as u64 + 1).to_le_bytes()); out.extend(e.ino.to_le_bytes()); out.extend((e.name.len() as u32).to_le_bytes()); out.extend([e.kind, 0, 0, 0]); out.extend(&e.name);
            }
            out.truncate(cap as usize);
            m.put(buf, &out)?; m.put_u32(u(a, 4), out.len() as u32)
        }
        22 => { c.forget(u(a, 1)); let moved = c.synced.borrow_mut().remove(&fd); if let Some(s) = moved { c.synced.borrow_mut().insert(u(a, 1), s); } unit(c.sys(Req::Renumber { from: fd, to: u(a, 1) }).await) }
        23 => { let whence = match u(a, 2) { 0 => Whence::Set, 1 => Whence::Cur, 2 => Whence::End, _ => return Err(Code::EINVAL.into()) }; let n = c.sys(Req::Seek { fd, offset: a.get(1).copied().unwrap_or_default(), whence }).await?.num()?; m.put_u64(u(a, 3), n) }
        25 => { let n = c.sys(Req::Seek { fd, offset: 0, whence: Whence::Cur }).await?.num()?; m.put_u64(u(a, 1), n) }
        26 => c.write_from(fd, (u(a, 1), u(a, 2)), None, u(a, 3)).await,
        27 => { let at = c.at(fd, u(a, 1), u(a, 2))?; unit(c.sys(Req::MakeDir { at, mode: c.next_mode.take().unwrap_or(0o777) }).await) }
        28 => { let at = c.at(fd, u(a, 2), u(a, 3))?; let s = c.sys(if u(a, 1) & 1 != 0 { Req::Stat { at } } else { Req::LinkStat { at } }).await?.stat()?; c.put_filestat(u(a, 4), node_type(s.kind), s.ino, s.size, (s.atime_ms, s.mtime_ms), (s.mode, s.links)) }
        29 => c.set_times(c.at(fd, u(a, 2), u(a, 3))?, u(a, 1) & 1 != 0, (long(4), long(5)), u(a, 6)).await,
        30 => { let (from, to) = (c.at(fd, u(a, 2), u(a, 3))?, c.at(u(a, 4), u(a, 5), u(a, 6))?); unit(c.sys(Req::Name { from, to, follow: u(a, 1) & 1 != 0 }).await) }
        31 => {
            let (at, oflags, base, fdflags) = (c.at(fd, u(a, 2), u(a, 3))?, u(a, 4), long(5), u(a, 7));
            let directory = oflags & 2 != 0;
            if directory && oflags & 1 != 0 { return Err(Code::EINVAL.into()); }
            if directory && base & RIGHT_WRITE != 0 { return Err(Code::EISDIR.into()); }
            let flags = OpenFlags { asks: false, read: base & RIGHT_READ != 0, write: base & RIGHT_WRITE != 0, append: fdflags & 1 != 0, nonblock: fdflags & 4 != 0, create: oflags & 1 != 0, directory, exclusive: oflags & 4 != 0, truncate: oflags & 8 != 0, rights: (0, 0), mode: c.next_mode.take() };
            let n = c.sys(if u(a, 1) & 1 != 0 { Req::Open { at, flags } } else { Req::LinkOpen { at, flags } }).await?.num()?;
            c.forget(n as Fd);
            if fdflags & SYNC != 0 { c.synced.borrow_mut().insert(n as Fd, (fdflags & SYNC) as u8); }
            m.put_u32(u(a, 8), n as u32)
        }
        32 => {
            let to = c.sys(Req::LinkRead { at: c.at(fd, u(a, 1), u(a, 2))? }).await?.text()?;
            let b = usi::bytes_of(&to);
            let n = b.len().min(u(a, 4) as usize);
            m.put(u(a, 3), &b[..n])?;
            m.put_u32(u(a, 5), n as u32)
        }
        33 => unit(c.sys(Req::Rmdir { at: c.at(fd, u(a, 1), u(a, 2))? }).await),
        34 => unit(c.sys(Req::Rename { from: c.at(fd, u(a, 1), u(a, 2))?, to: c.at(u(a, 3), u(a, 4), u(a, 5))? }).await),
        35 => unit(c.sys(Req::LinkMake { target: m.text(u(a, 0), u(a, 1))?, at: c.at(u(a, 2), u(a, 3), u(a, 4))? }).await),
        36 => unit(c.sys(Req::Unlink { at: c.at(fd, u(a, 1), u(a, 2))? }).await),
        37 => c.poll(u(a, 0), u(a, 1), u(a, 2), u(a, 3)).await,
        // The kernel ends this worker, so control must never return to the program.
        38 => { c.exit(u(a, 0) as i32, None).await; std::future::pending().await }
        39 => Err(Code::ENOTSUP.into()),
        40 => {
            let (ptr, len) = (u(a, 0), u(a, 1));
            m.get(ptr, 0)?;
            for o in (0..len).step_by(65536) { let mut b = vec![0u8; (len - o).min(65536) as usize]; random(&mut b)?; m.put(ptr + o, &b)?; }
            Ok(())
        }
        41 => Ok(()),
        42..=45 if !matches!(c.info(fd).await?.kind, FdKind::Socket | FdKind::Packets | FdKind::Datagram) => Err(Code::ENOTSOCK.into()),
        42 => {
            let n = c.sys(Req::Accept { fd }).await?.num()? as Fd;
            c.forget(n);
            if u(a, 1) & 4 != 0 { c.sys(Req::SetFdFlags { fd: n, append: false, nonblock: true }).await?; }
            m.put_u32(u(a, 2), n)
        }
        // Peeking needs one place for the data, the first.
        43 if u(a, 3) & 1 != 0 => {
            let (at, len) = (m.u32(u(a, 1))?, m.u32(u(a, 1) + 4)?);
            let b = c.sys(Req::Peek { fd, len }).await?.data()?;
            m.put(at, &b)?; m.put(u(a, 5), &[0, 0])?; m.put_u32(u(a, 4), b.len() as u32)
        }
        43 => { c.read_into(fd, (u(a, 1), u(a, 2)), None, u(a, 4)).await?; m.put(u(a, 5), &[0, 0]) }
        44 => c.write_from(fd, (u(a, 1), u(a, 2)), None, u(a, 4)).await,
        45 => unit(c.sys(Req::Shutdown { fd, read: u(a, 1) & 1 != 0, write: u(a, 1) & 2 != 0 }).await),
        _ => Err(Code::ENOSYS.into()),
    }
}
