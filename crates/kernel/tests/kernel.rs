mod common;
use common::*;
use kernel::{Pipe, Terminal, Tty};
use std::{cell::RefCell, rc::Rc};
use usi::*;

// ---- Pipes and terminals ----

#[tokio::test] async fn pipe_blocks_when_full_and_signals_both_ends() { local(async {
    let p = Pipe::new(4); let mut w = Box::pin(p.write(b"abcdef")); assert!(blocked(&mut w).await); assert_eq!(p.read(3).await, b"abc"); assert!(!blocked(&mut w).await);
    p.close_writer(); assert_eq!(p.read(9).await, b"def"); assert_eq!(p.read(9).await, b""); let q = Pipe::new(4); q.close_reader(); err!(q.write(b"x"), EPIPE);
}).await }
fn tty() -> (Rc<Tty>, Rc<RefCell<String>>, Rc<RefCell<Vec<Vec<Pid>>>>) { let (o, i) = (Rc::new(RefCell::new(String::new())), Rc::new(RefCell::new(vec![]))); let (o2, i2) = (o.clone(), i.clone());
    (Tty::new((80, 24), Box::new(move |b| o2.borrow_mut().push_str(std::str::from_utf8(b).unwrap())), Box::new(move |p| i2.borrow_mut().push(p.to_vec()))), o, i) }
#[tokio::test] async fn cooked_lines_are_edited_and_echoed() { local(async { let (t, out, _) = tty();
    t.input("héx\x7fllo\r".as_bytes()); assert_eq!(t.read(99).await, "héllo\n".as_bytes()); assert_eq!(*out.borrow(), "héx\x08 \x08llo\r\n");
    out.borrow_mut().clear(); t.input("日\x7f\r".as_bytes()); assert_eq!(*out.borrow(), "日\x08\x08  \x08\x08\r\n"); assert_eq!(t.read(9).await, b"\n");
    t.input(b"junk\x15two words\x17ok\rnext\r"); assert_eq!(t.read(99).await, b"two ok\n"); assert_eq!(t.read(2).await, b"ne"); assert_eq!(t.read(99).await, b"xt\n"); }).await }
#[tokio::test] async fn ctrl_d_ctrl_c_and_raw_mode() { local(async { let (t, _, intr) = tty(); t.input(b"ab\x04"); assert_eq!(t.read(9).await, b"ab"); t.input(b"\x04"); assert_eq!(t.read(9).await, b""); t.input(b"c\r"); assert_eq!(t.read(9).await, b"c\n");
    t.set_foreground(vec![7]); t.input(b"par\x03x\r"); assert_eq!(*intr.borrow(), [[7]]); assert_eq!(t.read(9).await, b"x\n"); t.set_raw(true); t.input(b"\x03\r"); assert_eq!(t.read(9).await, b"\x03\r"); assert_eq!(intr.borrow().len(), 1); }).await }
#[tokio::test] async fn split_characters_dropped_readers_and_hangup() { local(async { let (t, _, _) = tty(); let mut dead = Box::pin(t.read(9)); assert!(blocked(&mut dead).await); drop(dead); let b = "é\r".as_bytes(); t.input(&b[..1]); t.input(&b[1..]); assert_eq!(t.read(9).await, "é\n".as_bytes());
    let mut r = Box::pin(t.read(9)); assert!(blocked(&mut r).await); t.hangup(); assert_eq!(r.await, b""); }).await }
#[tokio::test] async fn output_waits_for_the_screen() { local(async { let n = Rc::new(RefCell::new(0)); let m = n.clone(); let t = Tty::new((80, 24), Box::new(move |b| *m.borrow_mut() += b.len()), Box::new(|_| {}));
    t.write(&vec![b'a'; 300 << 10]).await.unwrap(); let mut w = Box::pin(t.write(b"x\n")); assert!(blocked(&mut w).await); let k = *n.borrow(); t.ack(k); w.await.unwrap(); assert_eq!(*n.borrow(), k + 3, "newline becomes CR LF"); }).await }

// ---- Processes ----

t!(spawn_passes_arguments_environment_and_streams, |t| { t.file("/home/a/f", b"").await;
    let p = t.spawn(&["cat", "x"], |s| { s.env = Some(vec![("PATH".into(), "/none:/bin".into()), ("PWD".into(), "stale".into())]); s.cwd = Some("/home/a".into()); }).await.unwrap();
    let i = t.h.started.borrow()[0].clone(); assert_eq!((i.pid, i.argv), (p, strs(&["cat", "x"]))); assert!(i.env.contains(&("PWD".into(), "/home/a".into())) && !i.env.contains(&("PWD".into(), "stale".into())));
    assert_eq!(t.k.call(p, Req::Getcwd).await, Ok(Val::Text("/home/a".into()))); assert_eq!(t.k.call(p, Req::Stat { at: "f".into() }).await.unwrap().stat().unwrap().kind, NodeKind::File);
    err!(t.spawn(&["nope"], |_| ()), ENOENT); err!(t.spawn(&["/bin"], |_| ()), EACCES); err!(t.spawn(&[], |_| ()), EINVAL); });
t!(working_directory_preopens, |t| { t.spawn(&["/bin/cat"], |s| s.cwd = Some("/home".into())).await.unwrap(); let p = t.h.started.borrow()[0].pid; let names = async |pid| { let mut v = vec![]; for fd in 3.. { match t.k.call(pid, Req::FdInfo { fd }).await { Ok(i) => v.push(i.fd_info().unwrap().preopen.unwrap()), Err(_) => break } } v };
    assert_eq!(names(p).await, ["/home", "/tmp", "/usr", "/dev", "/proc", "/sys", "."], "unaware programs: last entry wins for relative paths");
    let null = usi::OpenFlags { write: true, create: true, truncate: true, ..usi::OpenFlags::default() }; assert!(t.k.call(p, Req::Open { at: At { dir: Some(6), path: "null".into() }, flags: null }).await.is_ok(), "clang -MF /dev/null"); let mut aware = WASM.to_vec(); aware.extend([0, 9, 7]); aware.extend(b"ure.cwd1"); t.file("/bin/aware", &aware).await; t.spawn(&["/bin/aware"], |_| ()).await.unwrap(); let p = t.h.started.borrow()[1].pid; assert_eq!(names(p).await, ["/"]); });
// Programs for Linux (sdk/musl) import from the module `linux`; their paths start at the root, so no directory is open when they start.
t!(linux_programs_start_with_only_their_streams, |t| { let mut linux = WASM.to_vec(); linux.extend([2, 17, 1, 5]); linux.extend(b"linux"); linux.push(7); linux.extend(b"syscall"); linux.extend([0, 0]); t.file("/bin/linux", &linux).await;
    let p = t.spawn(&["/bin/linux"], |_| ()).await.unwrap(); err!(t.k.call(p, Req::FdInfo { fd: 3 }), EBADF); assert_eq!(t.fd(p, "/bin", R).await, Ok(3)); });
t!(refuses_foreign_formats_with_a_reason, |t| { for (b, why) in [(&b"\x7fELF\x02\x01"[..], "never emulates"), (b"MZ\x90\0", "never emulates"), (b"\0asm\x0d\0\x01\0", "component"), (b"hello", "not a WebAssembly")] { t.file("/bin/x", b).await; let e = t.spawn(&["/bin/x"], |_| ()).await.unwrap_err(); assert_eq!(e.code, Code::ENOEXEC); assert!(e.detail.contains(why), "{e}"); } });
t!(applets_and_scripts, |t| { t.file("/bin/kitty", b"#!ure-applet /bin/cat\n").await; t.spawn(&["/bin/kitty", "a"], |_| ()).await.unwrap(); assert_eq!(t.h.started.borrow()[0].argv, strs(&["/bin/kitty", "a"])); t.file("/bin/s", b"#!/bin/cat -x\nbody").await; t.spawn(&["/bin/s", "a"], |_| ()).await.unwrap(); assert_eq!(t.h.started.borrow()[1].argv, strs(&["/bin/cat", "-x", "/bin/s", "a"])); t.file("/bin/loop", b"#!/bin/loop\n").await; err!(t.spawn(&["/bin/loop"], |_| ()), ELOOP); });
t!(exit_wait_and_kill, |t| { let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); let (a, _) = futures::join!(t.c(Req::Wait { pid: p }), t.k.call(p, Req::Exit { code: 3, error: None })); assert_eq!(a.unwrap().status().unwrap(), ExitStatus { code: 3, signal: None, error: None }); assert_eq!(*t.h.stopped.borrow(), [p]);
    err!(t.k.call(p, Req::Getcwd), ESRCH); let q = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); let mut r = Box::pin(t.k.call(q, Req::Read { fd: 0, len: 9, at: None })); assert!(blocked(&mut r).await); t.c(Req::Kill { pid: q, signal: Signal::Kill }).await.unwrap(); err!(r, EINTR);
    assert_eq!(t.c(Req::Wait { pid: q }).await.unwrap().status().unwrap(), ExitStatus { code: 137, signal: Some(Signal::Kill), error: None }); err!(t.c(Req::Kill { pid: 999, signal: Signal::Kill }), ESRCH); err!(t.c(Req::Wait { pid: 999 }), ECHILD); });
t!(exit_closes_pipes_and_broken_pipe_kills_writer, |t| { let (r, w) = t.pipe().await; let (i, _) = t.pipe().await; let p = t.spawn(&["/bin/cat"], |s| s.stdio = Some([i, w, w])).await.unwrap(); t.c(Req::Close { fd: w }).await.unwrap(); t.k.call(p, Req::Write { fd: 1, data: b"hi".to_vec(), at: None }).await.unwrap(); t.k.call(p, Req::Exit { code: 0, error: None }).await.ok();
    assert_eq!(t.read(r, 9, None).await.unwrap(), b"hi"); assert_eq!(t.read(r, 9, None).await.unwrap(), b""); let (r, w) = t.pipe().await; let q = t.spawn(&["/bin/cat"], |s| s.stdio = Some([i, w, w])).await.unwrap(); t.c(Req::Close { fd: r }).await.unwrap(); t.k.call(q, Req::Write { fd: 1, data: b"x".to_vec(), at: None }).await.unwrap_err(); assert_eq!(t.c(Req::Wait { pid: q }).await.unwrap().status().unwrap().signal, Some(Signal::Pipe)); });
t!(processes_only_signal_their_own_session, |t| { let a = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); let b = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); let c = t.k.call(a, Req::Spawn(SpawnArgs { argv: strs(&["/bin/cat"]), ..Default::default() })).await.unwrap().num().unwrap() as Pid; err!(t.k.call(a, Req::Kill { pid: b, signal: Signal::Term }), EPERM); err!(t.k.call(a, Req::Kill { pid: t.d, signal: Signal::Term }), EPERM); t.k.call(c, Req::Kill { pid: a, signal: Signal::Term }).await.unwrap(); });
t!(terminal_session, |t| { let out = Rc::new(RefCell::new(vec![])); let o = out.clone(); let term: Terminal = t.k.open_terminal((80, 24), Box::new(move |b| o.borrow_mut().extend_from_slice(b))); let p = term.spawn(SpawnArgs { argv: strs(&["/bin/cat"]), ..Default::default() }).await.unwrap(); assert_eq!(t.k.call(p, Req::TtySize { fd: 0 }).await, Ok(Val::Size { cols: 80, rows: 24 }));
    let c = t.k.call(p, Req::Spawn(SpawnArgs { argv: strs(&["/bin/cat"]), ..Default::default() })).await.unwrap().num().unwrap() as Pid; t.k.call(p, Req::TtyForeground { fd: 0, pids: vec![c] }).await.unwrap(); term.tty.input(b"\x03"); assert_eq!(t.k.call(p, Req::Wait { pid: c }).await.unwrap().status().unwrap().signal, Some(Signal::Int)); t.k.call(p, Req::Write { fd: 1, data: b"hey".to_vec(), at: None }).await.unwrap(); assert!(out.borrow().ends_with(b"hey"));
    term.close(); assert_eq!(t.k.processes().iter().find(|i| i.pid == p).unwrap().status.as_ref().unwrap().signal, Some(Signal::Hup)); });
t!(threads_need_the_multithreaded_build, |t| { let mut m = WASM.to_vec(); m.extend([2, 15, 1, 3]); m.extend(b"env"); m.push(6); m.extend(b"memory"); m.extend([2, 3, 1, 4]); m[9] = (m.len() - 10) as u8; t.file("/bin/mt", &m).await; let e = t.spawn(&["/bin/mt"], |_| ()).await.unwrap_err(); assert!(e.detail.contains("multithreaded"), "{e}"); });

// ---- Files ----

t!(descriptors, |t| { t.file("/f", b"abcdef").await; let a = t.fd(t.d, "/f", OpenFlags { append: true, write: true, ..R }).await.unwrap(); t.c(Req::Write { fd: a, data: b"gh".to_vec(), at: None }).await.unwrap(); let fd = t.fd(t.d, "/f", R).await.unwrap();
    assert_eq!(t.c(Req::Seek { fd, offset: -2, whence: Whence::End }).await, Ok(Val::Num(6))); assert_eq!(t.read(fd, 9, None).await.unwrap(), b"gh"); assert_eq!(t.read(fd, 2, Some(1)).await.unwrap(), b"bc"); err!(t.c(Req::Write { fd, data: vec![1], at: None }), EBADF); err!(t.c(Req::Seek { fd, offset: -1, whence: Whence::Set }), EINVAL);
    t.c(Req::Renumber { from: fd, to: a }).await.unwrap(); assert_eq!(t.read(a, 1, Some(0)).await.unwrap(), b"a"); err!(t.read(fd, 1, None), EBADF); let (r, _) = t.pipe().await; err!(t.c(Req::Seek { fd: r, offset: 0, whence: Whence::Set }), ESPIPE);
    let n = t.fd(t.d, "/dev/null", OpenFlags { write: true, ..R }).await.unwrap(); assert_eq!(t.read(n, 9, None).await.unwrap(), b""); t.c(Req::Write { fd: n, data: vec![1], at: None }).await.unwrap(); err!(t.fd(t.d, "/f/", R), ENOTDIR); });
t!(directory_capabilities_cannot_be_escaped, |t| { t.file("/tmp/x", b"1").await; let dir = t.fd(t.d, "/tmp", OpenFlags { directory: true, ..R }).await.unwrap(); let at = |p: &str| At { dir: Some(dir), path: p.into() }; assert!(t.c(Req::Stat { at: at("x") }).await.is_ok()); for p in ["../home", "/tmp/x", "a/../../home"] { err!(t.c(Req::Stat { at: at(p) }), ENOTCAPABLE); }
    let p = t.spawn(&["/bin/cat"], |s| s.cwd = Some("/home".into())).await.unwrap(); let mut left = false; for fd in 3..12 { if t.k.call(p, Req::FdInfo { fd }).await.is_ok_and(|i| i.fd_info().unwrap().preopen.as_deref() == Some(".")) { t.k.call(p, Req::Stat { at: At { dir: Some(fd), path: "../tmp/x".into() } }).await.expect("the working folder is no border"); left = true; } } assert!(left);
    assert_eq!(t.c(Req::Readdir { fd: dir }).await.unwrap().entries().unwrap()[0].name, "x"); err!(t.read(dir, 1, None), EISDIR); err!(t.fd(t.d, "/tmp/x", OpenFlags { directory: true, ..R }), ENOTDIR); });
t!(poll, |t| { let (r, w) = t.pipe().await; assert_eq!(t.c(Req::Poll { subs: vec![(r, Want::Read)], timeout_ms: Some(2.0) }).await, Ok(Val::Ready(vec![]))); let (a, b) = futures::join!(t.c(Req::Poll { subs: vec![(r, Want::Read)], timeout_ms: None }), t.c(Req::Write { fd: w, data: vec![1], at: None })); b.unwrap(); assert_eq!(a, Ok(Val::Ready(vec![0]))); });

// ---- Permissions ----

t!(grants_confine_a_process, |t| { t.file("/home/a/ok", b"ok").await; t.file("/secret", b"s").await; t.file("/home/ab", b"s").await; let p = t.spawn(&["/bin/cat"], |s| s.grants = Some(vec![Grant::ro("/home/a"), Grant::rw("/tmp"), Grant::ro("/bin")])).await.unwrap();
    t.fd(p, "/home/a/ok", R).await.unwrap(); err!(t.fd(p, "/home/a/../../secret", R), EACCES); err!(t.fd(p, "/home/ab", R), EACCES); err!(t.fd(p, "/home/a/ok", OpenFlags { write: true, ..R }), EACCES); err!(t.fd(p, "/home/a/ok", OpenFlags { truncate: true, ..R }), EACCES); err!(t.fd(p, "/home/a/new", W), EACCES); t.fd(p, "/tmp/n", W).await.unwrap();
    err!(t.k.call(p, Req::Stat { at: "/secret".into() }), EACCES); err!(t.k.call(p, Req::Rename { from: "/home/a/ok".into(), to: "/tmp/z".into() }), EACCES); err!(t.k.call(p, Req::SetTimes { at: "/home/a/ok".into(), mtime_ms: Some(0.0), atime_ms: None, follow: true }), EACCES); err!(t.k.call(p, Req::Chdir { path: "/".into() }), EACCES);
    let sub = |g| Req::Spawn(SpawnArgs { argv: strs(&["/bin/cat"]), grants: Some(vec![g]), ..Default::default() }); err!(t.k.call(p, sub(Grant::ro("/"))), EPERM); err!(t.k.call(p, sub(Grant::rw("/home/a"))), EPERM); let c = t.k.call(p, sub(Grant::ro("/tmp"))).await.unwrap().num().unwrap() as Pid; err!(t.fd(c, "/tmp/n", W), EACCES); });
t!(metadata_is_protected_from_everyone, |t| { err!(t.c(Req::Mkdir { at: "/.ure".into() }), EACCES); err!(t.fd(t.d, "/.ure/x", W), EACCES); err!(t.c(Req::Rename { from: "/bin".into(), to: "/.ure/b".into() }), EACCES); });
t!(revocation_closes_open_files, |t| { let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); let fd = t.fd(p, "/w", W).await.unwrap(); let r = t.fd(p, "/bin/cat", R).await.unwrap(); t.k.set_grants(p, vec![Grant::ro("/")]).unwrap(); err!(t.k.call(p, Req::Write { fd, data: vec![1], at: None }), EBADF); t.k.call(p, Req::Read { fd: r, len: 1, at: None }).await.unwrap(); err!(t.fd(p, "/w", W), EACCES); });

#[tokio::test] async fn input_typed_ahead_survives_mode_changes() { local(async {
    // Typed while a program ran: the shell's line editor gets it, finished lines and the unfinished one.
    let (t, _, _) = tty(); t.input(b"one\rtw"); t.set_raw(true);
    assert_eq!(t.read(99).await, b"one\n"); assert_eq!(t.read(99).await, b"tw");
    // Typed or pasted after a command line: the program gets it, as lines, and nothing is printed twice.
    let (t, out, _) = tty(); t.set_raw(true); t.input(b"cmd\rfirst\rsec"); assert_eq!(t.read(99).await, b"cmd\r"); t.set_raw(false);
    assert_eq!(t.read(99).await, b"first\n"); assert_eq!(*out.borrow(), ""); t.input(b"ond\r"); assert_eq!(t.read(99).await, b"second\n");
}).await }
t!(a_fork_bomb_hits_a_limit, |t| { let mut pids = vec![]; let e = loop { match t.spawn(&["/bin/cat"], |_| ()).await { Ok(p) => pids.push(p), Err(e) => break e } assert!(pids.len() < 1000, "no limit"); };
    assert_eq!(e.code, Code::EAGAIN); assert_eq!(t.k.call(pids[0], Req::ThreadSpawn { arg: 0 }).await.unwrap_err().code, Code::EAGAIN); t.k.call(t.d, Req::Kill { pid: pids[0], signal: Signal::Kill }).await.unwrap(); t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); });
t!(ctrl_c_reaches_what_the_foreground_program_started, |t| { t.file("/p", WASM).await; let term = t.k.open_terminal((80, 24), Box::new(|_| {})); let sh = term.spawn(SpawnArgs { argv: strs(&["/p"]), ..Default::default() }).await.unwrap();
    let child = |of: Pid| { let k = t.k.clone(); async move { k.call(of, Req::Spawn(SpawnArgs { argv: strs(&["/p"]), ..Default::default() })).await.unwrap().num().unwrap() as Pid } };
    let driver = child(sh).await; let compiler = child(driver).await; let other = child(sh).await; t.k.call(sh, Req::TtyForeground { fd: 0, pids: vec![driver] }).await.unwrap(); term.tty.input(b"\x03");
    let alive: Vec<Pid> = t.k.processes().iter().filter(|p| p.status.is_none()).map(|p| p.pid).collect(); assert!(!alive.contains(&driver) && !alive.contains(&compiler)); assert!(alive.contains(&sh) && alive.contains(&other)); });

// ---- Windows ----

impl T {
    async fn window(&self, pid: Pid) -> Result<Fd> { self.k.call(pid, Req::WindowOpen { title: "Draw".into(), width: 300, height: 200, options: WindowOptions::default() }).await?.num().map(|n| n as Fd) }
    async fn event(&self, pid: Pid, fd: Fd) -> Option<WindowEvent> { match self.k.call(pid, Req::WindowEvent { fd }).await.unwrap() { Val::WindowEvent(e) => e, v => panic!("{v:?}") } }
    fn seen(&self) -> Vec<(u32, String)> { std::mem::take(&mut *self.h.windows.borrow_mut()) }
}
fn pointer(action: PointerAction, x: i32, buttons: u32) -> WindowEvent { WindowEvent::Pointer { action, x, y: 5, button: 0, buttons, modifiers: 0, time: 0 } }
t!(a_window_lives_as_long_as_its_descriptor, |t| {
    let a = t.spawn(&["/bin/cat"], |_| {}).await.unwrap(); let fd = t.window(a).await.unwrap(); let FdInfo { kind, .. } = t.k.call(a, Req::FdInfo { fd }).await.unwrap().fd_info().unwrap(); assert_eq!(kind, FdKind::Window);
    t.k.call(a, Req::WindowTitle { fd, title: "Draw - new".into() }).await.unwrap(); let seen = t.seen(); let id = seen[0].0; assert_eq!(seen, [(id, format!("open {a} Draw 300x200")), (id, "title Draw - new".into())]);
    t.k.call(a, Req::Close { fd }).await.unwrap(); assert_eq!(t.seen(), [(id, "close".into())]); t.k.window_event(id, WindowEvent::Close);
    t.window(a).await.unwrap(); let id2 = t.seen()[0].0; assert_ne!(id, id2); t.c(Req::Kill { pid: a, signal: Signal::Kill }).await.unwrap(); assert_eq!(t.seen(), [(id2, "close".into())]);
    let b = t.spawn(&["/bin/cat"], |_| {}).await.unwrap(); err!(t.k.call(b, Req::WindowOpen { title: "".into(), width: 0, height: 5, options: WindowOptions::default() }), EINVAL); err!(t.k.call(b, Req::WindowEvent { fd: 0 }), EINVAL);
    for _ in 0..16 { t.window(b).await.unwrap(); } err!(t.window(b), EMFILE);
});
t!(window_events_arrive_in_order_and_wake_a_poll, |t| {
    let a = t.spawn(&["/bin/cat"], |_| {}).await.unwrap(); let fd = t.window(a).await.unwrap(); let id = t.seen()[0].0; assert_eq!(t.event(a, fd).await, None);
    let mut poll = Box::pin(t.k.call(a, Req::Poll { subs: vec![(fd, Want::Read)], timeout_ms: None })); assert!(blocked(&mut poll).await);
    use PointerAction::*; for e in [pointer(Move, 1, 0), pointer(Move, 2, 0), pointer(Down, 2, 1), pointer(Move, 3, 1), pointer(Move, 4, 1), pointer(Up, 4, 0), WindowEvent::Text("é".into())] { t.k.window_event(id, e); }
    assert_eq!(poll.await.unwrap(), Val::Ready(vec![0])); let mut got = vec![]; while let Some(e) = t.event(a, fd).await { got.push(e); }
    // A slow program sees where the pointer is, not everywhere it has been.
    assert_eq!(got, [pointer(Move, 2, 0), pointer(Down, 2, 1), pointer(Move, 4, 1), pointer(Up, 4, 0), WindowEvent::Text("é".into())]);
    for _ in 0..5000 { t.k.window_event(id, WindowEvent::Text("x".into())); } t.k.window_event(id, WindowEvent::Close); let (mut n, mut last) = (0, None); while let Some(e) = t.event(a, fd).await { n += 1; last = Some(e); } assert!(n < 2000, "{n}"); assert_eq!(last, Some(WindowEvent::Close), "a request to close is never lost");
});
t!(owned_windows_popups_and_settings_reach_the_desktop, |t| {
    let a = t.spawn(&["/bin/cat"], |_| {}).await.unwrap(); let main = t.window(a).await.unwrap(); let id = t.seen()[0].0;
    let open = |title: &str, options| t.k.call(a, Req::WindowOpen { title: title.into(), width: 80, height: 60, options });
    let fd = open("Menu", WindowOptions { owner: Some(main), popup: true, transparent: true, at: Some((-5, 40)) }).await.unwrap().num().unwrap() as Fd;
    open("Ask", WindowOptions { owner: Some(main), ..Default::default() }).await.unwrap(); let seen = t.seen();
    assert_eq!(seen.iter().map(|s| s.1.as_str()).collect::<Vec<_>>(), [format!("open {a} Menu 80x60 popup transparent of {id} at -5,40"), format!("open {a} Ask 80x60 of {id}")]);
    // A popup belongs to a window of the same process, which its descriptor names.
    err!(open("Lost", WindowOptions { popup: true, ..Default::default() }), EINVAL); err!(open("Pipe", WindowOptions { owner: Some(0), ..Default::default() }), EINVAL); err!(open("Gone", WindowOptions { owner: Some(77), ..Default::default() }), EBADF);
    let set = |change| t.k.call(a, Req::WindowSet { fd, change });
    for c in [WindowSetting::Position { x: 10, y: -20 }, WindowSetting::Size { width: 50, height: 40 }, WindowSetting::Resizable(false), WindowSetting::Grab(true), WindowSetting::Cursor("ew-resize".into())] { set(c).await.unwrap(); }
    let pid = seen[0].0; assert_eq!(t.seen(), [(pid, "position 10,-20".into()), (pid, "size 50x40".into()), (pid, "resizable false".into()), (pid, "grab true".into()), (pid, "cursor ew-resize".into())]);
    err!(set(WindowSetting::Size { width: 0, height: 4 }), EINVAL); err!(set(WindowSetting::Cursor("url(x.png)".into())), EINVAL); err!(t.k.call(a, Req::WindowSet { fd: 0, change: WindowSetting::Grab(true) }), EINVAL);
    for c in [WindowSetting::Bare(true), WindowSetting::Drag { x: 0, y: 0 }, WindowSetting::Drag { x: -1, y: 1 }, WindowSetting::Maximized(true), WindowSetting::Minimize] { set(c).await.unwrap(); }
    assert_eq!(t.seen().into_iter().map(|s| s.1).collect::<Vec<_>>(), ["bare true", "drag 0,0", "drag -1,1", "maximized true", "minimize"]); err!(set(WindowSetting::Drag { x: 2, y: 0 }), EINVAL);
    // Where the window is: only the latest position counts.
    for x in [1, 2] { t.k.window_event(pid, WindowEvent::Move { x, y: 0, desktop_width: 900, desktop_height: 700, left: 1, top: 35 }); } t.k.window_event(pid, WindowEvent::Outside);
    assert_eq!(t.event(a, fd).await, Some(WindowEvent::Move { x: 2, y: 0, desktop_width: 900, desktop_height: 700, left: 1, top: 35 })); assert_eq!(t.event(a, fd).await, Some(WindowEvent::Outside));
});
// `xterm -e`: what runs in it may do what the program that asks may do, and no more.
t!(programs_open_terminals, |t| {
    let p = t.spawn(&["/bin/cat"], |s| { s.grants = Some(vec![Grant::rw("/home/a"), Grant::ro("/bin")]); s.cwd = Some("/home/a".into()); s.env = Some(vec![("A".into(), "1".into())]); }).await.unwrap();
    let ask = |argv: &[&str]| Req::Terminal(usi::Terminal { args: SpawnArgs { argv: strs(argv), grants: Some(vec![Grant::rw("/")]), stdio: Some([0, 1, 2]), ..Default::default() }, title: Some("T".into()), hold: true });
    assert_eq!(t.k.call(p, ask(&["ls", "-l"])).await, Ok(Val::Unit)); let (by, what) = t.h.asked.borrow_mut().pop().unwrap(); assert_eq!(by, p);
    assert!(what.starts_with(r#"["ls", "-l"] in /home/a with [("A", "1")"#) && what.contains(r#"[Grant { path: "/home/a", access: ReadWrite }, Grant { path: "/usr/bin", access: ReadOnly }], Some("T"), hold true"#), "{what}");
    err!(t.k.call(p, ask(&[])), EINVAL);
});
t!(programs_ask_the_desktop_to_choose_files, |t| {
    let a = t.spawn(&["/bin/cat"], |_| {}).await.unwrap(); let main = t.window(a).await.unwrap(); let id = t.seen()[0].0;
    let ask = |kind, owner| Req::Choose(Choosing { kind, title: "Pick".into(), folder: "/home/a".into(), name: "new.txt".into(), filters: vec![("Text".into(), vec!["*.txt".into(), "*.md".into()])], owner });
    *t.h.chosen.borrow_mut() = Some(vec!["/home/a/x.txt".into(), "/home/a/y.txt".into()]);
    // The paths come as one text, each followed by a zero byte; the desktop knows the owner as a window.
    assert_eq!(t.k.call(a, ask(ChooseKind::OpenMany, Some(main))).await.unwrap(), Val::Text("/home/a/x.txt\0/home/a/y.txt\0".into()));
    assert_eq!(t.h.asked.borrow_mut().pop(), Some((a, format!("OpenMany Pick in /home/a as new.txt, Text: *.txt *.md, of {id}"))));
    *t.h.chosen.borrow_mut() = None; assert_eq!(t.k.call(a, ask(ChooseKind::Save, None)).await.unwrap(), Val::Text(String::new()), "cancelled");
    err!(t.k.call(a, ask(ChooseKind::Folder, Some(0))), EINVAL);
    // A program that ends while the user is choosing stops waiting.
    t.h.waits.set(true); let mut waiting = Box::pin(t.k.call(a, ask(ChooseKind::Open, None))); assert!(blocked(&mut waiting).await);
    t.c(Req::Kill { pid: a, signal: Signal::Kill }).await.unwrap(); assert!(waiting.await.is_err());
});
t!(frames_wait_until_the_screen_has_shown_the_previous_one, |t| {
    let a = t.spawn(&["/bin/cat"], |_| {}).await.unwrap(); let fd = t.window(a).await.unwrap(); let id = t.seen()[0].0;
    let show = |width, what: &'static str| t.k.call_with(a, Req::WindowPresent { fd, width, height: 2 }, Some(Box::new(what)));
    show(2, "one").await.unwrap(); let mut second = Box::pin(show(2, "two")); assert!(blocked(&mut second).await); assert_eq!(t.seen(), [(id, "frame 2x2 one".into())]);
    t.k.window_shown(id); second.await.unwrap(); assert_eq!(t.seen(), [(id, "frame 2x2 two".into())]);
    // `poll` tells who has more to do than to wait for the screen.
    let ready = || t.k.call(a, Req::Poll { subs: vec![(fd, Want::Write)], timeout_ms: Some(0.0) });
    assert_eq!(ready().await, Ok(Val::Ready(vec![]))); t.k.window_shown(id); assert_eq!(ready().await, Ok(Val::Ready(vec![0])));
    // `epoll` hears of it as well.
    let e = t.k.call(a, Req::Epoll).await.unwrap().num().unwrap() as Fd;
    t.k.call(a, Req::EpollControl { fd: e, of: fd, change: usi::EpollChange::Add(usi::Interest { events: usi::epoll::IN | usi::epoll::OUT, data: 7 }) }).await.unwrap();
    let told = || t.k.call(a, Req::EpollWait { fd: e, most: 4, timeout_ms: Some(0.0) });
    assert_eq!(told().await.unwrap().events().unwrap(), vec![(usi::epoll::OUT, 7)]);
    err!(show(0, "none"), EINVAL); err!(show(20000, "huge"), EINVAL); err!(t.k.call(a, Req::WindowPresent { fd, width: 2, height: 2 }), EINVAL);
});
t!(a_pointer_of_the_programs_own_must_be_a_picture, |t| {
    let a = t.spawn(&["/bin/cat"], |_| {}).await.unwrap(); let fd = t.k.call(a, Req::WindowOpen { title: "w".into(), width: 9, height: 9, options: Default::default() }).await.unwrap().num().unwrap() as Fd; t.h.windows.borrow_mut().clear();
    let set = |width, height, x, y, n: usize| t.k.call(a, Req::WindowSet { fd, change: usi::WindowSetting::Pointer { width, height, x, y, pixels: vec![9; n] } });
    set(16, 8, 15, 7, 512).await.unwrap(); set(128, 128, 0, 0, 65536).await.unwrap();
    for (w, h, x, y, n) in [(0, 8, 0, 0, 0), (129, 1, 0, 0, 516), (16, 8, 16, 0, 512), (16, 8, 0, 8, 512), (16, 8, 0, 0, 511)] { err!(set(w, h, x, y, n), EINVAL); }
    assert_eq!(t.h.windows.borrow().iter().map(|w| w.1.as_str()).collect::<Vec<_>>(), ["pointer 16x8 at 15,7, 512 bytes", "pointer 128x128 at 0,0, 65536 bytes"]);
});
t!(sound_keeps_the_pace_of_what_is_heard, |t| {
    let a = t.spawn(&["/bin/cat"], |_| {}).await.unwrap();
    let open = |rate, channels| t.k.call(a, Req::SoundOpen { rate, channels, format: SoundFormat::S16 });
    err!(open(100, 2), EINVAL); err!(open(8000, 0), EINVAL); err!(open(8000, 9), EINVAL);
    // 8,000 stereo frames of 4 bytes a second: a quarter of a second is 2,000 frames.
    let fd = open(8000, 2).await.unwrap().num().unwrap() as Fd; let sounds = || std::mem::take(&mut *t.h.sounds.borrow_mut());
    let id = sounds()[0].0; let w = |n: usize| t.k.call(a, Req::Write { fd, data: vec![1; n], at: None }); let ctl = |what| t.k.call(a, Req::SoundControl { fd, what });
    // A part of a frame waits for the rest; a write that does not fit takes what fits.
    assert_eq!(w(6).await, Ok(Val::Num(6))); assert_eq!(w(9000).await, Ok(Val::Num(1999 * 4 - 2)));
    assert_eq!(sounds(), [(id, "play 0, 4 bytes".into()), (id, "play 0, 7996 bytes".into())]); assert_eq!(ctl(SoundControl::Queued).await, Ok(Val::Num(2000)));
    // Full: a write waits until the page says some was heard; poll and O_NONBLOCK agree.
    assert_eq!(t.k.call(a, Req::Poll { subs: vec![(fd, Want::Write)], timeout_ms: Some(0.0) }).await, Ok(Val::Ready(vec![])));
    t.k.call(a, Req::SetFdFlags { fd, append: false, nonblock: true }).await.unwrap(); err!(w(8), EAGAIN); t.k.call(a, Req::SetFdFlags { fd, append: false, nonblock: false }).await.unwrap();
    let mut more = Box::pin(w(8)); assert!(blocked(&mut more).await); t.k.sound_played(id, 0, 1000); assert_eq!(more.await, Ok(Val::Num(8)));
    assert_eq!(t.k.call(a, Req::Poll { subs: vec![(fd, Want::Write)], timeout_ms: Some(0.0) }).await, Ok(Val::Ready(vec![0])));
    assert_eq!(ctl(SoundControl::Queued).await, Ok(Val::Num(1002))); sounds();
    // Drain waits until everything is heard.
    let mut drain = Box::pin(ctl(SoundControl::Drain)); assert!(blocked(&mut drain).await); t.k.sound_played(id, 0, 1002); assert_eq!(drain.await, Ok(Val::Unit));
    // Drop throws away what waits; reports about it that were already on their way count for nothing.
    w(4000).await.unwrap(); assert_eq!(ctl(SoundControl::Drop).await, Ok(Val::Unit)); assert_eq!(ctl(SoundControl::Queued).await, Ok(Val::Num(0)));
    t.k.sound_played(id, 0, 1000); w(4).await.unwrap(); assert_eq!(ctl(SoundControl::Queued).await, Ok(Val::Num(1)));
    assert_eq!(ctl(SoundControl::Pause(true)).await, Ok(Val::Unit)); err!(t.k.call(a, Req::Read { fd, len: 4, at: None }), EBADF);
    assert_eq!(sounds(), [(id, "play 0, 4000 bytes".into()), (id, "drop 1".into()), (id, "play 1, 4 bytes".into()), (id, "pause true".into())]);
    // Closing tells the page, which still plays what it has.
    t.k.call(a, Req::Close { fd }).await.unwrap(); assert_eq!(sounds(), [(id, "close".into())]);
    err!(t.k.call(a, Req::SoundControl { fd: 1, what: SoundControl::Queued }), EINVAL);
    for _ in 0..16 { open(48000, 1).await.unwrap(); } err!(open(48000, 1), EMFILE);
});

t!(reading_on_brings_more_of_a_file_than_was_asked_for, |t| {
    let a = t.spawn(&["/bin/cat"], |_| {}).await.unwrap(); let open = async |p: &str, f| t.k.call(a, Req::Open { at: p.into(), flags: f }).await.unwrap().num().unwrap() as Fd; let f = OpenFlags { read: true, write: true, create: true, ..OpenFlags::default() };
    let fd = open("/tmp/f", f).await; t.k.call(a, Req::Write { fd, data: b"abcdefghij".to_vec(), at: None }).await.unwrap(); t.k.call(a, Req::Seek { fd, offset: 1, whence: usi::Whence::Set }).await.unwrap();
    let on = |fd, len, more| t.k.call(a, Req::ReadOn { fd, len, more }); let pos = || t.k.call(a, Req::Seek { fd, offset: 0, whence: usi::Whence::Cur });
    assert_eq!(on(fd, 2, 4).await, Ok(Val::Ran { data: b"bcdefg".to_vec(), at: 3 })); assert_eq!(pos().await, Ok(Val::Num(3)), "the rest was not read");
    assert_eq!(on(fd, 5, 100).await, Ok(Val::Ran { data: b"defghij".to_vec(), at: 8 })); assert_eq!(on(fd, 5, 100).await, Ok(Val::Ran { data: b"ij".to_vec(), at: 10 })); assert_eq!(on(fd, 5, 100).await, Ok(Val::Ran { data: vec![], at: 10 }));
    // Of a pipe nobody takes more than was asked for.
    let Val::Fds(r, w) = t.k.call(a, Req::Pipe).await.unwrap() else { panic!() }; t.k.call(a, Req::Write { fd: w, data: b"abcdef".to_vec(), at: None }).await.unwrap();
    assert_eq!(on(r, 2, 100).await, Ok(Val::Data(b"ab".to_vec()))); assert_eq!(on(r, 100, 100).await, Ok(Val::Data(b"cdef".to_vec())));
});
t!(dev_dsp_is_a_sound_with_settings, |t| {
    use usi::{DspAsk, DspState};
    let a = t.spawn(&["/bin/cat"], |_| {}).await.unwrap(); let sounds = || std::mem::take(&mut *t.h.sounds.borrow_mut());
    let open = |f: OpenFlags| t.k.call(a, Req::Open { at: "/dev/dsp".into(), flags: f }); let write = OpenFlags { write: true, ..OpenFlags::default() };
    // There is no microphone.
    err!(open(OpenFlags { read: true, ..OpenFlags::default() }), ENXIO);
    let fd = open(write).await.unwrap().num().unwrap() as Fd;
    let ask = |ask| { let r = t.k.call(a, Req::Dsp { fd, ask }); async { match r.await { Ok(Val::Dsp(s)) => s, other => panic!("{other:?}") } } };
    let w = |data: Vec<u8>| t.k.call(a, Req::Write { fd, data, at: None });
    // As Linux has it at first. Nothing is played until something is written.
    let s = ask(DspAsk::State).await; assert_eq!((s.rate, s.channels, s.wide, s.queued, s.heard), (8000, 1, false, 0, 0)); assert!(sounds().is_empty());
    assert_eq!(t.k.call(a, Req::Poll { subs: vec![(fd, Want::Write)], timeout_ms: Some(0.0) }).await, Ok(Val::Ready(vec![0])));
    // 8 bits without a sign become 16 with one.
    assert_eq!(w(vec![128, 255, 0]).await, Ok(Val::Num(3))); let id = sounds()[0].0; assert_eq!(*t.h.pcm.borrow(), [0, 0, 0, 127, 0, 128]); let s = ask(DspAsk::State).await; assert_eq!((s.queued, s.heard), (3, 0));
    t.k.sound_played(id, 0, 2); let s = ask(DspAsk::State).await; assert_eq!((s.queued, s.heard), (1, 2));
    // Wishes: the nearest that can be had. A change ends the sound, and the next write begins another.
    assert_eq!(ask(DspAsk::Rate(1)).await.rate, 8000); assert_eq!(ask(DspAsk::Rate(1_000_000)).await.rate, 192_000); assert_eq!(ask(DspAsk::Rate(48000)).await.rate, 48000);
    assert_eq!(ask(DspAsk::Channels(0)).await.channels, 1); assert_eq!(ask(DspAsk::Channels(99)).await.channels, 8); assert_eq!(ask(DspAsk::Channels(2)).await.channels, 2); assert!(ask(DspAsk::Wide(true)).await.wide);
    assert_eq!(sounds(), [(id, "close".into())]);
    // The parts are as asked for, and as many as a tenth of a second needs at least: 19,200 bytes.
    let s = ask(DspAsk::Parts { count: 2, size: 4096 }).await; assert_eq!((s.part, s.parts, s.queued, s.heard), (4096, 5, 0, 0));
    assert_eq!(w(vec![1; 30000]).await, Ok(Val::Num(20480))); let id = sounds()[0].0; assert_eq!(ask(DspAsk::State).await.queued, 20480);
    assert_eq!(t.k.call(a, Req::Poll { subs: vec![(fd, Want::Write)], timeout_ms: Some(0.0) }).await, Ok(Val::Ready(vec![])));
    // The same wish again changes nothing.
    ask(DspAsk::Rate(48000)).await; assert!(sounds().is_empty());
    let mut more = Box::pin(w(vec![1; 8])); assert!(blocked(&mut more).await); t.k.sound_played(id, 0, 5120); assert_eq!(more.await, Ok(Val::Num(8)));
    let mut drain = Box::pin(ask(DspAsk::Drain)); assert!(blocked(&mut drain).await); t.k.sound_played(id, 0, 2); assert_eq!(drain.await, DspState { rate: 48000, channels: 2, wide: true, part: 4096, parts: 5, queued: 0, heard: 20488 });
    sounds(); w(vec![1; 8]).await.unwrap(); assert_eq!(ask(DspAsk::Drop).await.queued, 0); ask(DspAsk::Pause(true)).await; assert_eq!(sounds(), [(id, "play 0, 8 bytes".into()), (id, "drop 1".into()), (id, "pause true".into())]);
    t.k.call(a, Req::Close { fd }).await.unwrap(); assert_eq!(sounds(), [(id, "close".into())]);
    err!(t.k.call(a, Req::Dsp { fd: 1, ask: DspAsk::State }), ENOTTY);
    assert!(t.k.call(a, Req::Stat { at: "/dev/dsp".into() }).await.unwrap().stat().unwrap().kind == usi::NodeKind::Device);
});

// ---- What a shell needs ----

t!(a_line_at_a_time_from_files_and_pipes, |t| {
    t.file("/tmp/l", b"one\ntwo\nrest").await; let fd = t.fd(t.d, "/tmp/l", R).await.unwrap(); let (r, w) = t.pipe().await; t.c(Req::Write { fd: w, data: b"one\ntwo\nrest".to_vec(), at: None }).await.unwrap(); t.c(Req::Close { fd: w }).await.unwrap();
    for fd in [fd, r] { for want in ["one\n", "two\n", "re", "st", ""] { let len = if want == "re" { 2 } else { 100 }; assert_eq!(t.c(Req::ReadLine { fd, len }).await.unwrap().data().unwrap(), want.as_bytes()); } }
    let long = [&vec![b'x'; 10000][..], b"\ny"].concat(); t.file("/tmp/long", &long).await; let fd = t.fd(t.d, "/tmp/long", R).await.unwrap(); assert_eq!(t.c(Req::ReadLine { fd, len: 1 << 20 }).await.unwrap().data().unwrap().len(), 10001);
    let a = t.spawn(&["/bin/cat"], |_| {}).await.unwrap(); assert_eq!(t.k.call(a, Req::Getpid).await.unwrap(), Val::Num(a as u64));
});
#[tokio::test] async fn ctrl_c_is_counted_and_ends_a_read_when_nothing_is_in_the_foreground() { local(async { let (t, _, intr) = tty(); assert_eq!(t.interrupts(), 0);
    let mut r = Box::pin(t.read(9)); assert!(blocked(&mut r).await); t.input(b"ab\x03"); assert_eq!(r.await, b""); assert_eq!(t.interrupts(), 1); assert_eq!(*intr.borrow(), [[0; 0]]);
    t.set_foreground(vec![3]); t.input(b"\x03"); assert_eq!(t.interrupts(), 2); let mut r = Box::pin(t.read(9)); assert!(blocked(&mut r).await); }).await }
t!(scripts_find_their_interpreter_where_ure_keeps_it, |t| {
    for p in ["/system", "/system/bin", "/opt"] { t.c(Req::Mkdir { at: p.into() }).await.unwrap(); } t.file("/system/bin/sh", WASM).await; t.file("/opt/tool", WASM).await; let argv = |t: &T| t.h.started.borrow().last().unwrap().argv.clone();
    t.file("/tmp/a", b"#!/bin/sh -e\n").await; t.spawn(&["/tmp/a", "x"], |_| {}).await.unwrap(); assert_eq!(argv(&t), ["/bin/sh", "-e", "/tmp/a", "x"]); t.spawn(&["./a"], |s| s.cwd = Some("/tmp".into())).await.unwrap(); assert_eq!(argv(&t), ["/bin/sh", "-e", "./a"]);
    t.file("/tmp/b", b"#!/usr/bin/env tool\n").await; t.spawn(&["/tmp/b", "y"], |s| s.env = Some(vec![("PATH".into(), "/opt".into())])).await.unwrap(); assert_eq!(argv(&t), ["tool", "/tmp/b", "y"]);
    t.file("/tmp/c", b"#!/bin/perl\n").await; let e = t.spawn(&["/tmp/c"], |_| {}).await.unwrap_err(); assert_eq!(e.code, Code::ENOENT); assert!(e.detail.contains("/bin/perl"), "{e}");
});

// ---- What libc needs to start programs ----

t!(descriptors_can_be_duplicated, |t| {
    t.file("/tmp/d", b"abcdef").await; let a = t.fd(t.d, "/tmp/d", R).await.unwrap(); let b = t.c(Req::Dup { fd: a, to: None }).await.unwrap().num().unwrap() as Fd; assert_ne!(a, b); assert_eq!(t.read(a, 2, None).await.unwrap(), b"ab"); assert_eq!(t.read(b, 2, None).await.unwrap(), b"cd");
    assert_eq!(t.c(Req::Dup { fd: a, to: Some(40) }).await.unwrap(), Val::Num(40)); t.c(Req::Close { fd: a }).await.unwrap(); assert_eq!(t.read(40, 9, None).await.unwrap(), b"ef"); let (r, w) = t.pipe().await; t.c(Req::Dup { fd: b, to: Some(w) }).await.unwrap(); assert_eq!(t.read(r, 9, None).await.unwrap(), b"", "the pipe's only writer was replaced");
    assert_eq!(t.c(Req::Dup { fd: b, to: Some(b) }).await.unwrap(), Val::Num(b as u64)); err!(t.c(Req::Dup { fd: 999, to: None }), EBADF); err!(t.c(Req::Dup { fd: b, to: Some(5000) }), EBADF);
});
t!(waiting_for_whichever_child_ends_first, |t| {
    let (a, b) = (t.spawn(&["/bin/cat"], |_| {}).await.unwrap(), t.spawn(&["/bin/cat"], |_| {}).await.unwrap()); let wait = |pids: Vec<Pid>, block| t.c(Req::WaitAny { pids, block });
    assert_eq!(wait(vec![a, b], false).await.unwrap(), Val::Child(None)); let mut w = Box::pin(wait(vec![a, b], true)); assert!(blocked(&mut w).await); t.k.call(b, Req::Exit { code: 4, error: None }).await.unwrap();
    let Val::Child(Some((pid, s))) = w.await.unwrap() else { panic!() }; assert_eq!((pid, s.code), (b, 4)); err!(wait(vec![], true), ECHILD); err!(wait(vec![a, 12345], false), ECHILD); err!(t.k.call(a, Req::WaitAny { pids: vec![b], block: false }), ECHILD);
});

t!(programs_in_bin_are_found_where_ure_keeps_them, |t| {
    // Many programs start "/bin/sh" by that name.
    for p in ["/system", "/system/bin", "/opt"] { t.c(Req::Mkdir { at: p.into() }).await.unwrap(); } t.file("/system/bin/sh", WASM).await; t.file("/usr/bin/tool", WASM).await; let argv = |t: &T| t.h.started.borrow().last().unwrap().argv.clone();
    t.spawn(&["/bin/sh", "-c", "x"], |_| {}).await.unwrap(); assert_eq!(argv(&t), ["/bin/sh", "-c", "x"]); t.spawn(&["/usr/bin/sh"], |_| {}).await.unwrap(); t.spawn(&["/bin/tool"], |_| {}).await.unwrap(); err!(t.spawn(&["/bin/none"], |_| {}), ENOENT); err!(t.spawn(&["/opt/bin/sh"], |_| {}), ENOENT);
    for p in ["/bin/sh", "/bin/../bin/sh"] { assert_eq!(t.c(Req::Stat { at: p.into() }).await.unwrap().stat().unwrap().kind, NodeKind::File, "programs look before they start it"); } err!(t.c(Req::Stat { at: "/bin/none".into() }), ENOENT);
});
t!(writing_after_a_second_descriptor_closed_is_kept, |t| { let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); let w = |fd, at: u64, s: &str| t.k.call(p, Req::Write { fd, data: s.into(), at: Some(at) }); let rw = OpenFlags { read: true, write: true, create: true, truncate: true, ..R };
    let f = t.fd(p, "/tmp/f", rw).await.unwrap(); w(f, 0, "0123456789").await.unwrap();
    for (at, s) in [(0, "x"), (9, "!")] { let d = t.k.call(p, Req::DupAbove { fd: f, least: 3, cloexec: true }).await.unwrap().num().unwrap() as Fd; w(d, at, s).await.unwrap(); t.k.call(p, Req::Close { fd: d }).await.unwrap(); }
    t.k.call(p, Req::Exit { code: 0, error: None }).await.ok(); let q = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); let f = t.fd(q, "/tmp/f", R).await.unwrap(); assert_eq!(t.k.call(q, Req::Read { fd: f, len: 20, at: None }).await.unwrap().data().unwrap(), b"x12345678!"); });

// ---- Symbolic links (ADR 0037) ----

t!(links_are_followed_except_by_those_who_ask_for_them, |t| { t.file("/home/a/f", b"text").await; let ln = |to: &str, at: &str| t.c(Req::LinkMake { target: to.into(), at: at.into() });
    ln("a/f", "/home/l").await.unwrap(); ln("/home/a", "/home/d").await.unwrap(); ln("/home/new", "/home/n").await.unwrap(); ln("loop", "/home/loop").await.unwrap();
    let fd = t.fd(t.d, "/home/l", R).await.unwrap(); assert_eq!(t.read(fd, 9, None).await.unwrap(), b"text"); assert_eq!(t.c(Req::PathOf { fd }).await, Ok(Val::Text("/home/a/f".into())));
    let stat = async |p: &str| t.c(Req::Stat { at: p.into() }).await.unwrap().stat().unwrap(); let itself = async |p: &str| t.c(Req::LinkStat { at: p.into() }).await.unwrap().stat().unwrap();
    assert_eq!((stat("/home/l").await.kind, stat("/home/d").await.kind, itself("/home/l").await.kind, itself("/home/d/").await.kind, itself("/home/d/f").await.kind), (NodeKind::File, NodeKind::Dir, NodeKind::Link, NodeKind::Dir, NodeKind::File));
    assert_eq!(t.c(Req::LinkRead { at: "/home/l".into() }).await, Ok(Val::Text("a/f".into()))); err!(t.c(Req::LinkRead { at: "/home/a/f".into() }), EINVAL); err!(t.c(Req::LinkRead { at: "/home/no".into() }), ENOENT); err!(t.c(Req::Stat { at: "/home/n".into() }), ENOENT); err!(t.c(Req::Stat { at: "/home/loop".into() }), ELOOP);
    err!(t.c(Req::LinkOpen { at: "/home/l".into(), flags: R }), ELOOP); let c = |exclusive| OpenFlags { write: true, create: true, exclusive, ..R }; err!(t.fd(t.d, "/home/n", c(true)), EEXIST); t.fd(t.d, "/home/n", c(false)).await.unwrap(); assert_eq!(itself("/home/new").await.kind, NodeKind::File);
    t.c(Req::Chdir { path: "/home/d".into() }).await.unwrap(); assert_eq!(t.c(Req::Getcwd).await, Ok(Val::Text("/home/a".into()))); assert_eq!(stat("../l").await.kind, NodeKind::File);
    t.c(Req::SetTimes { at: "/home/l".into(), mtime_ms: Some(7000.0), atime_ms: None, follow: false }).await.unwrap(); assert_eq!(itself("/home/l").await.mtime_ms, 7000.0); assert_ne!(stat("/home/l").await.mtime_ms, 7000.0);
    t.c(Req::Unlink { at: "/home/d".into() }).await.unwrap(); assert_eq!(stat("/home/a/f").await.size, 4); });
t!(links_do_not_lead_out_of_what_a_program_may_see, |t| { t.file("/home/a/ok", b"ok").await; t.file("/secret", b"s").await; t.c(Req::LinkMake { target: "/secret".into(), at: "/home/a/l".into() }).await.unwrap(); t.c(Req::LinkMake { target: "/".into(), at: "/home/a/r".into() }).await.unwrap();
    let p = t.spawn(&["/bin/cat"], |s| s.grants = Some(vec![Grant::rw("/home/a"), Grant::ro("/bin")])).await.unwrap(); err!(t.fd(p, "/home/a/l", R), EACCES); err!(t.fd(p, "/home/a/r/secret", R), EACCES); err!(t.k.call(p, Req::Stat { at: "/home/a/l".into() }), EACCES); err!(t.k.call(p, Req::LinkMake { target: "x".into(), at: "/bin/l".into() }), EACCES);
    t.k.call(p, Req::LinkRead { at: "/home/a/l".into() }).await.unwrap(); t.k.call(p, Req::LinkMake { target: "/secret".into(), at: "/home/a/m".into() }).await.unwrap(); err!(t.fd(p, "/home/a/m", OpenFlags { write: true, ..R }), EACCES); err!(t.k.call(p, Req::LinkMake { target: "x".into(), at: "/.ure/l".into() }), EACCES); });
t!(programs_start_through_links, |t| { t.c(Req::LinkMake { target: "../../bin/cat".into(), at: "/home/run".into() }).await.unwrap(); t.spawn(&["/home/run", "x"], |_| ()).await.unwrap(); assert_eq!(t.h.started.borrow()[0].argv, strs(&["/home/run", "x"]));
    t.c(Req::LinkMake { target: "cat".into(), at: "/bin/dog".into() }).await.unwrap(); t.spawn(&["dog"], |s| s.env = Some(vec![("PATH".into(), "/bin".into())])).await.unwrap(); });

// ---- Fewer requests (ADR 0039) ----

t!(an_opened_file_brings_what_is_asked_next, |t| { t.file("/f", b"hello").await; t.file("/big", &vec![7; AHEAD_MAX as usize + 1]).await;
    let open = async |p: &str, flags| t.c(Req::OpenAhead { at: p.into(), flags, follow: true }).await; let opened = |v| match v { Ok(Val::Opened { fd, info, data }) => (fd, info, data), v => panic!("{v:?}") };
    let (fd, info, data) = opened(open("/f", R).await); assert_eq!(data.as_deref(), Some(&b"hello"[..])); assert_eq!(Ok(Val::FdInfo(info.unwrap())), t.c(Req::FdInfo { fd }).await); assert_eq!(t.read(fd, 9, None).await.unwrap(), b"hello", "the position has not moved");
    let (fd, info, data) = opened(open("/big", R).await); assert_eq!((info.unwrap().size, data), (AHEAD_MAX + 1, None)); t.c(Req::Close { fd }).await.unwrap();
    let (_, info, data) = opened(open("/dev/null", R).await); assert_eq!((info, data), (None, None)); let (_, info, _) = opened(open("/", R).await); assert_eq!(info, None);
    err!(open("/none", R), ENOENT); });
t!(requests_nobody_waits_for_come_first, |t| { t.file("/f", b"hello").await; let fd = t.fd(t.d, "/f", R).await.unwrap(); let other = t.fd(t.d, "/f", R).await.unwrap();
    let r = t.c(Req::After { before: vec![Req::Close { fd: other }, Req::Close { fd: 99 }, Req::Seek { fd, offset: 3, whence: Whence::Set }], req: Box::new(Req::Read { fd, len: 9, at: None }) }).await;
    assert_eq!(r, Ok(Val::Data(b"lo".to_vec()))); err!(t.read(other, 1, None), EBADF); });
t!(what_is_told_needs_no_answer, |t| { t.file("/f", b"hello").await; let fd = t.fd(t.d, "/f", R).await.unwrap();
    assert_eq!(t.c(Req::Told { what: vec![Req::Close { fd: 99 }, Req::Close { fd }] }).await, Ok(Val::Unit)); err!(t.read(fd, 1, None), EBADF); });
t!(a_look_says_how_long_it_holds, |t| { t.c(Req::Mkdir { at: "/d".into() }).await.unwrap(); t.file("/d/f", b"hello").await; t.k.vfs.symlink("/d", "/l").await.unwrap(); let look = async |p: &str, follow| match t.c(Req::Look { at: p.into(), follow }).await { Ok(Val::Looked { found, since }) => (found, since), v => panic!("{v:?}") };
    let (found, since) = look("/d/f", true).await; assert_eq!(Ok(Val::Stat(found.unwrap())), t.c(Req::Stat { at: "/d/f".into() }).await); assert_eq!(since, Some(t.k.changes())); let (none, since) = look("/d/none", true).await; assert_eq!((none.unwrap_err().code, since), (Code::ENOENT, Some(t.k.changes())));
    // Programs for WASI name everything from the root folder, and many say that they mean their own.
    let root = t.fd(t.d, "/", OpenFlags { directory: true, ..R }).await.unwrap(); for at in [At { dir: Some(root), path: "d/f".into() }, "./d/f".into()] { let Ok(Val::Looked { since, .. }) = t.c(Req::Look { at: at.clone(), follow: true }).await else { panic!() }; assert_eq!(since, Some(t.k.changes()), "{at:?}"); }
    for (p, follow) in [("/l/f", true), ("/l", true), ("/l", false), ("/l/none", true), ("/dev/null", true), ("/proc", true), ("/proc/none", true)] { assert_eq!(look(p, follow).await.1, None, "{p}"); }
    let names = async |what: Req| { let was = t.k.changes(); let r = t.c(what).await; r.unwrap(); t.k.changes().names != was.names }; let contents = async |what: Req| { let was = t.k.changes(); t.c(what).await.unwrap(); let is = t.k.changes(); (is.names == was.names, is.contents != was.contents) };
    assert!(names(Req::Mkdir { at: "/m".into() }).await); assert!(names(Req::Rename { from: "/m".into(), to: "/n".into() }).await); assert!(names(Req::Rmdir { at: "/n".into() }).await); assert!(names(Req::LinkMake { target: "/d".into(), at: "/k".into() }).await); assert!(names(Req::Unlink { at: "/k".into() }).await);
    let w = OpenFlags { write: true, create: true, ..R }; assert!(names(Req::Open { at: "/new".into(), flags: w }).await); assert!(names(Req::SetTimes { at: "/d".into(), mtime_ms: Some(5.0), atime_ms: None, follow: true }).await); assert!(!names(Req::Open { at: "/new".into(), flags: w }).await); assert!(!names(Req::Stat { at: "/new".into() }).await);
    let fd = t.fd(t.d, "/new", w).await.unwrap(); assert_eq!(contents(Req::Write { fd, data: vec![1], at: None }).await, (true, true)); assert_eq!(contents(Req::Truncate { fd, size: 0 }).await, (true, true)); assert_eq!(contents(Req::Read { fd, len: 1, at: None }).await, (true, false)); assert!(names(Req::Unlink { at: "/new".into() }).await);
    t.b.unwatched.set(true); assert_eq!(look("/d/f", true).await.1, None, "nobody would tell"); t.b.unwatched.set(false); let was = t.k.changes(); t.k.set_grants(t.d, vec![Grant::rw("/tmp")]).unwrap(); assert_ne!(t.k.changes().names, was.names, "what was seen may be hidden now"); });
