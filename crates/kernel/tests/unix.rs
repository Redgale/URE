//! What shells need from a Unix kernel: fork, exec, groups, signals with handlers, stopping, terminal modes.
mod common;
use common::*;
use kernel::Terminal;
use std::{cell::RefCell, rc::Rc, time::Duration};
use usi::*;

const fn bit(s: Signal) -> u64 { s.bit() }
impl T {
    async fn p(&self, pid: Pid, r: Req) -> Reply { self.k.call(pid, r).await }
    async fn fork(&self, pid: Pid) -> Result<Pid> { self.k.call_with(pid, Req::Fork { stack: 77 }, Some(Box::new("memory"))).await?.num().map(|n| n as Pid) }
    async fn wait(&self, pid: Pid, who: Who, block: bool) -> Result<Option<(Pid, Change)>> { self.p(pid, Req::WaitFor { who, block, stopped: true, continued: true, peek: false }).await?.change() }
    async fn exec(&self, pid: Pid, argv: &[&str]) -> Reply { self.p(pid, Req::Exec { path: argv[0].into(), argv: strs(argv), env: vec![("A".into(), "1".into())], cwd: "/tmp".into() }).await }
    async fn handle(&self, pid: Pid, handled: u64, ignored: u64, blocked: u64) { self.p(pid, Req::Signals { set: Some((handled, ignored, blocked)) }).await.unwrap(); }
    async fn taken(&self, pid: Pid) -> u64 { self.p(pid, Req::TakeSignals).await.unwrap().num().unwrap() }
    async fn kill(&self, pid: Pid, signal: Signal) { self.c(Req::Kill { pid, signal }).await.unwrap() ; }
    fn exited(code: i32) -> Change { Change::Exited(ExitStatus { code, signal: None, error: None }) }
    fn ended_by(s: Signal) -> Change { Change::Exited(ExitStatus { code: 128 + s.number(), signal: Some(s), error: None }) }
}

t!(fork_copies_the_process_and_shares_its_open_files, |t| { t.file("/tmp/f", b"abcdef").await; let p = t.spawn(&["/bin/cat", "x"], |_| ()).await.unwrap(); let f = t.fd(p, "/tmp/f", R).await.unwrap(); t.p(p, Req::Read { fd: f, len: 2, at: None }).await.unwrap();
    let c = t.fork(p).await.unwrap(); let i = t.h.started.borrow()[1].clone(); assert_eq!((i.pid, i.fork, i.argv), (c, Some(77), strs(&["/bin/cat", "x"]))); assert_eq!(*t.h.images.borrow(), ["memory"]);
    assert_eq!(t.p(c, Req::Read { fd: f, len: 2, at: None }).await.unwrap().data().unwrap(), b"cd"); assert_eq!(t.p(p, Req::Read { fd: f, len: 2, at: None }).await.unwrap().data().unwrap(), b"ef", "one position for both"); t.p(c, Req::Close { fd: f }).await.unwrap(); t.p(p, Req::FdInfo { fd: f }).await.unwrap();
    t.p(c, Req::Exit { code: 5, error: None }).await.unwrap(); t.p(p, Req::WaitFor { who: Who::Any, block: false, stopped: false, continued: false, peek: true }).await.unwrap().change().unwrap().expect("a look"); assert_eq!(t.wait(p, Who::Any, true).await.unwrap(), Some((c, T::exited(5)))); assert_eq!(t.wait(p, Who::Any, true).await.unwrap_err().code, Code::ECHILD, "waited for once"); err!(t.k.call(p, Req::Fork { stack: 0 }), EINVAL); });
t!(exec_replaces_the_program_and_keeps_the_process, |t| { let mut aware = WASM.to_vec(); aware.extend([0, 9, 7]); aware.extend(b"ure.cwd2"); t.file("/bin/aware", &aware).await; t.file("/bin/script", b"#!/bin/aware -x\n").await; t.file("/bin/text", b"echo hi\n").await;
    let p = t.spawn(&["/bin/aware"], |_| ()).await.unwrap(); let (a, b) = match t.p(p, Req::Pipe).await.unwrap() { Val::Fds(a, b) => (a, b), _ => panic!() }; assert_eq!((a, b), (3, 4), "the directory is out of the way"); assert_eq!(t.p(p, Req::FdInfo { fd: PREOPENS }).await.unwrap().fd_info().unwrap().preopen.unwrap(), "/");
    t.p(p, Req::CloseOnExec { fd: b, to: Some(true) }).await.unwrap(); assert_eq!(t.p(p, Req::CloseOnExec { fd: b, to: None }).await, Ok(Val::Num(1))); t.handle(p, bit(Signal::Usr1), bit(Signal::Int), 0).await;
    for (what, code) in [("/bin/none", Code::ENOENT), ("/bin/text", Code::ENOEXEC), ("/tmp", Code::EACCES)] { assert_eq!(t.exec(p, &[what]).await.unwrap_err().code, code); } assert!(t.h.stopped.borrow().is_empty());
    t.exec(p, &["/bin/script", "a"]).await.unwrap(); let i = t.h.started.borrow()[1].clone(); assert_eq!((i.pid, i.argv, i.fork), (p, strs(&["/bin/aware", "-x", "/bin/script", "a"]), None)); assert!(i.env.contains(&("A".into(), "1".into())) && i.env.contains(&("PWD".into(), "/tmp".into()))); assert_eq!(*t.h.stopped.borrow(), [p], "the old worker");
    t.p(p, Req::FdInfo { fd: a }).await.unwrap(); err!(t.p(p, Req::FdInfo { fd: b }), EBADF); assert_eq!(t.p(p, Req::Signals { set: None }).await, Ok(Val::Num(bit(Signal::Int)))); t.kill(p, Signal::Usr1).await; assert_eq!(t.c(Req::Wait { pid: p }).await.unwrap().status().unwrap().signal, Some(Signal::Usr1), "handlers are gone"); });
t!(exec_to_a_program_that_expects_its_directories_first, |t| { let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); let d = t.p(p, Req::DupAbove { fd: 0, least: 20, cloexec: false }).await.unwrap().num().unwrap() as Fd; assert_eq!(d, 20); t.exec(p, &["/bin/cat"]).await.unwrap(); assert!(t.p(p, Req::FdInfo { fd: 3 }).await.unwrap().fd_info().unwrap().preopen.is_some()); t.p(p, Req::FdInfo { fd: 20 }).await.unwrap(); });
t!(signals_end_interrupt_or_are_ignored, |t| { let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); t.handle(p, bit(Signal::Usr1), bit(Signal::Term), 0).await; t.kill(p, Signal::Term).await; t.kill(p, Signal::Chld).await; assert_eq!(t.taken(p).await, 0);
    let mut r = Box::pin(t.p(p, Req::Read { fd: 0, len: 9, at: None })); assert!(blocked(&mut r).await); t.kill(p, Signal::Usr1).await; assert_eq!(r.await.unwrap_err().code, Code::EINTR); assert_eq!(t.taken(p).await, bit(Signal::Usr1)); assert_eq!(t.taken(p).await, 0);
    t.handle(p, 0, 0, bit(Signal::Usr2)).await; t.kill(p, Signal::Usr2).await; t.p(p, Req::Getcwd).await.unwrap(); t.p(p, Req::Signals { set: Some((0, 0, 0)) }).await.ok(); assert_eq!(t.c(Req::Wait { pid: p }).await.unwrap().status().unwrap().signal, Some(Signal::Usr2), "blocked until now"); });
t!(what_was_written_before_a_signal_is_counted, |t| { let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); t.handle(p, bit(Signal::Alrm), 0, 0).await; let mut w = Box::pin(t.p(p, Req::Write { fd: 1, data: vec![0; 100 << 10], at: None })); assert!(blocked(&mut w).await); t.kill(p, Signal::Alrm).await; assert_eq!(w.await, Ok(Val::Num(64 << 10))); });
t!(broken_pipes_are_only_an_error_for_those_who_ask, |t| { let (r, w) = t.pipe().await; let p = t.spawn(&["/bin/cat"], |s| s.stdio = Some([r, w, w])).await.unwrap(); t.c(Req::Close { fd: r }).await.unwrap(); t.p(p, Req::Close { fd: 0 }).await.unwrap(); t.handle(p, 0, bit(Signal::Pipe), 0).await; err!(t.p(p, Req::Write { fd: 1, data: b"x".to_vec(), at: None }), EPIPE); t.p(p, Req::Getcwd).await.unwrap(); });
t!(alarms, |t| { let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); t.handle(p, bit(Signal::Alrm), 0, 0).await; t.p(p, Req::Alarm { ms: Some(5.0) }).await.unwrap(); t.p(p, Req::Alarm { ms: Some(20.0) }).await.unwrap(); err!(t.p(p, Req::Read { fd: 0, len: 1, at: None }), EINTR); assert_eq!(t.taken(p).await, bit(Signal::Alrm));
    t.p(p, Req::Alarm { ms: Some(5.0) }).await.unwrap(); t.p(p, Req::Alarm { ms: None }).await.unwrap(); tokio::time::sleep(Duration::from_millis(15)).await; assert_eq!(t.taken(p).await, 0); });
t!(stopping_and_continuing_is_reported_to_the_parent, |t| { let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); t.handle(p, bit(Signal::Chld), 0, 0).await; let c = t.fork(p).await.unwrap(); let (r, w) = t.pipe().await; let q = t.spawn(&["/bin/cat"], |s| s.stdio = Some([r, w, w])).await.unwrap(); let _ = q;
    let mut read = Box::pin(t.p(c, Req::Read { fd: 0, len: 9, at: None })); assert!(blocked(&mut read).await); t.p(p, Req::Kill { pid: c, signal: Signal::Tstp }).await.unwrap(); assert_eq!(t.wait(p, Who::Any, true).await.unwrap(), Some((c, Change::Stopped(Signal::Tstp)))); assert_eq!(t.wait(p, Who::Any, false).await.unwrap(), None, "told once"); assert_eq!(t.taken(p).await, bit(Signal::Chld));
    let mut other = Box::pin(t.p(c, Req::Getcwd)); assert!(blocked(&mut other).await, "a stopped process gets no answers"); t.p(p, Req::Kill { pid: c, signal: Signal::Cont }).await.unwrap(); other.await.unwrap(); assert_eq!(t.wait(p, Who::Pid(c), true).await.unwrap(), Some((c, Change::Continued)));
    t.p(p, Req::Kill { pid: c, signal: Signal::Stop }).await.unwrap(); t.p(p, Req::Kill { pid: c, signal: Signal::Kill }).await.unwrap(); assert_eq!(t.wait(p, Who::Pid(c), true).await.unwrap(), Some((c, T::ended_by(Signal::Kill)))); });
t!(groups_receive_signals_together, |t| { let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); let (a, b) = (t.fork(p).await.unwrap(), t.fork(p).await.unwrap()); assert_eq!(t.p(p, Req::Group { pid: 0, to: None }).await, Ok(Val::Num(p as u64))); t.p(p, Req::Group { pid: a, to: Some(0) }).await.unwrap(); t.p(p, Req::Group { pid: b, to: Some(a) }).await.unwrap(); assert_eq!(t.p(b, Req::Group { pid: 0, to: None }).await, Ok(Val::Num(a as u64)));
    err!(t.p(a, Req::Group { pid: p, to: Some(0) }), ESRCH); assert_eq!(t.wait(p, Who::Group(0), false).await.unwrap_err().code, Code::ECHILD); t.p(p, Req::KillGroup { group: a, signal: Some(Signal::Term) }).await.unwrap(); for _ in 0..2 { assert_eq!(t.wait(p, Who::Group(a), true).await.unwrap().unwrap().1, T::ended_by(Signal::Term)); } err!(t.p(p, Req::KillGroup { group: a, signal: None }), ESRCH);
    let (a, b) = (t.fork(p).await.unwrap(), t.fork(p).await.unwrap()); t.p(p, Req::Group { pid: a, to: Some(0) }).await.unwrap(); t.p(a, Req::Exit { code: 0, error: None }).await.unwrap(); t.p(b, Req::Group { pid: 0, to: Some(a) }).await.expect("the leader has ended, but nobody has waited for it"); t.p(p, Req::Getcwd).await.unwrap(); });
t!(the_terminal_belongs_to_one_group, |t| { let out = Rc::new(RefCell::new(vec![])); let o = out.clone(); let term: Terminal = t.k.open_terminal((80, 24), Box::new(move |b| o.borrow_mut().extend_from_slice(b))); let p = term.spawn(SpawnArgs { argv: strs(&["/bin/cat"]), ..Default::default() }).await.unwrap(); assert_eq!(t.p(p, Req::TtyGroup { fd: 0, to: None }).await, Ok(Val::Num(p as u64)));
    t.handle(p, bit(Signal::Int) | bit(Signal::Chld), 0, 0).await; let (a, b) = (t.fork(p).await.unwrap(), t.fork(p).await.unwrap()); for c in [a, b] { t.p(c, Req::Signals { set: Some((0, 0, 0)) }).await.unwrap(); t.p(p, Req::Group { pid: c, to: Some(0) }).await.unwrap(); } t.p(p, Req::TtyGroup { fd: 0, to: Some(a) }).await.unwrap();
    term.tty.input(b"\x1a"); assert_eq!(t.wait(p, Who::Any, true).await.unwrap(), Some((a, Change::Stopped(Signal::Tstp)))); assert!(String::from_utf8_lossy(&out.borrow()).contains("^Z")); term.tty.input(b"\x03"); assert_eq!(t.taken(p).await & bit(Signal::Int), 0);
    let mut r = Box::pin(t.p(b, Req::Read { fd: 0, len: 9, at: None })); assert!(blocked(&mut r).await); assert_eq!(t.wait(p, Who::Pid(b), true).await.unwrap(), Some((b, Change::Stopped(Signal::Ttin))), "a background process may not read"); t.p(p, Req::TtyGroup { fd: 0, to: Some(b) }).await.unwrap(); t.kill(b, Signal::Cont).await; term.tty.input(b"hi\r"); assert_eq!(r.await.unwrap().data().unwrap(), b"hi\n");
    t.p(p, Req::TtyGroup { fd: 0, to: Some(p) }).await.unwrap(); term.tty.input(b"\x03"); assert_eq!(t.taken(p).await & bit(Signal::Int), bit(Signal::Int)); });
t!(terminal_modes, |t| { let out = Rc::new(RefCell::new(vec![])); let o = out.clone(); let term: Terminal = t.k.open_terminal((80, 24), Box::new(move |b| o.borrow_mut().extend_from_slice(b))); let p = term.spawn(SpawnArgs { argv: strs(&["/bin/cat"]), ..Default::default() }).await.unwrap(); let read = async || t.p(p, Req::Read { fd: 0, len: 9, at: None }).await.unwrap().data().unwrap();
    let cooked = t.p(p, Req::TtyMode { fd: 0, to: None }).await.unwrap().tty_mode().unwrap(); assert_eq!(cooked, TtyMode::COOKED); t.p(p, Req::TtyMode { fd: 0, to: Some(TtyMode { echo: false, ..cooked }) }).await.unwrap(); term.tty.input(b"secret\r"); assert_eq!(read().await, b"secret\n"); assert_eq!(*out.borrow(), b"\r\n"[..0]);
    t.handle(p, bit(Signal::Int), 0, 0).await; t.p(p, Req::TtyMode { fd: 0, to: Some(TtyMode { echo: false, canonical: false, cr_to_nl: false, ..cooked }) }).await.unwrap(); term.tty.input(b"a"); assert_eq!(read().await, b"a"); term.tty.input(b"\r"); assert_eq!(read().await, b"\r"); term.tty.input(b"\x03"); assert_eq!(t.taken(p).await, bit(Signal::Int), "keys still make signals"); });
t!(descriptors_can_be_limited, |t| { let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); assert_eq!(t.p(p, Req::MaxFds { to: Some(30) }).await, Ok(Val::Num(1024))); let c = t.fork(p).await.unwrap(); err!(t.p(c, Req::DupAbove { fd: 0, least: 30, cloexec: false }), EINVAL); t.p(c, Req::DupAbove { fd: 0, least: 29, cloexec: false }).await.unwrap(); err!(t.p(c, Req::Dup { fd: 0, to: Some(30) }), EBADF); err!(t.p(c, Req::MaxFds { to: Some(5000) }), EPERM); });
t!(a_pipes_other_end_never_gets_ready, |t| { let (r, w) = t.pipe().await; assert_eq!(t.c(Req::Poll { subs: vec![(w, Want::Read), (r, Want::Write)], timeout_ms: Some(2.0) }).await, Ok(Val::Ready(vec![]))); });
t!(polling_tells_that_the_other_end_has_gone, |t| { let one = |fd, w| t.c(Req::Poll { subs: vec![(fd, w)], timeout_ms: Some(2.0) }); let gone = Ok(Val::Ready(vec![GONE])); let (r, w) = t.pipe().await; t.c(Req::Close { fd: r }).await.unwrap(); assert_eq!((one(w, Want::Read).await, one(w, Want::Write).await), (gone.clone(), gone.clone())); let (r, w) = t.pipe().await; t.c(Req::Close { fd: w }).await.unwrap(); assert_eq!(one(r, Want::Read).await, gone); });
t!(programs_are_where_scripts_expect_them, |t| {
    t.c(Req::Mkdir { at: "/system".into() }).await.ok(); t.c(Req::Mkdir { at: "/system/bin".into() }).await.ok();
    t.file("/usr/bin/one", b"1").await; t.file("/system/bin/two", b"2").await;
    let kind = async |p: &str| t.c(Req::Stat { at: p.into() }).await?.stat().map(|s| s.kind);
    for p in ["/bin/one", "/usr/bin/one", "/bin/two", "/usr/bin/two"] { assert_eq!(kind(p).await, Ok(NodeKind::File), "{p}"); let fd = t.fd(t.d, p, R).await.unwrap(); assert_eq!(t.read(fd, 9, None).await.unwrap().len(), 1); }
    assert_eq!(kind("/bin").await, Ok(NodeKind::Dir)); err!(kind("/bin/three"), ENOENT); err!(kind("/usr/lib/two"), ENOENT);
    // Writing makes a program of one's own, and the system's stays as it is.
    t.file("/bin/two", b"mine").await; let fd = t.fd(t.d, "/usr/bin/two", R).await.unwrap(); assert_eq!(t.read(fd, 9, None).await.unwrap(), b"mine");
    let fd = t.fd(t.d, "/system/bin/two", R).await.unwrap(); assert_eq!(t.read(fd, 9, None).await.unwrap(), b"2");
});
t!(applets_know_the_name_they_were_started_by, |t| {
    t.file("/usr/bin/kitty", b"#!ure-applet /bin/cat\n").await; let argv = |t: &T| t.h.started.borrow().last().unwrap().argv.clone();
    t.spawn(&["/bin/kitty", "a"], |_| ()).await.unwrap(); assert_eq!(argv(&t), ["/bin/kitty", "a"]);
    t.spawn(&["kitty"], |s| s.env = Some(vec![("PATH".into(), "/bin".into())])).await.unwrap(); assert_eq!(argv(&t), ["kitty"]);
});
t!(one_can_seek_in_null_as_on_linux, |t| { let n = t.fd(t.d, "/dev/null", R).await.unwrap(); assert_eq!(t.c(Req::Seek { fd: n, offset: 5, whence: Whence::Set }).await, Ok(Val::Num(0))); });
t!(writing_nothing_to_nobody_is_fine, |t| { let (r, w) = t.pipe().await; t.c(Req::Close { fd: r }).await.unwrap(); t.c(Req::Write { fd: w, data: vec![], at: None }).await.unwrap(); });
t!(devices_say_what_they_are, |t| { for p in ["/dev/null", "/dev/zero", "/dev/urandom", "/dev/tty"] { assert_eq!(t.c(Req::Stat { at: p.into() }).await.unwrap().stat().unwrap().kind, NodeKind::Device, "{p}"); } });
t!(paths_of_descriptors, |t| { let fd = t.fd(t.d, "/home/a", OpenFlags { directory: true, ..R }).await.unwrap(); assert_eq!(t.c(Req::PathOf { fd }).await, Ok(Val::Text("/home/a".into()))); let (r, _) = t.pipe().await; err!(t.c(Req::PathOf { fd: r }), ENOENT); });
t!(devices, |t| { let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); let f = t.fd(p, "/dev/zero", R).await.unwrap(); assert_eq!(t.p(p, Req::Read { fd: f, len: 3, at: None }).await.unwrap().data().unwrap(), [0; 3]); let f = t.fd(p, "/dev/urandom", R).await.unwrap(); assert_eq!(t.p(p, Req::Read { fd: f, len: 3, at: None }).await.unwrap().data().unwrap().len(), 3);
    let (r, w) = match t.p(p, Req::Pipe).await.unwrap() { Val::Fds(a, b) => (a, b), _ => panic!() }; let again = t.fd(p, &format!("/dev/fd/{r}"), R).await.unwrap(); t.p(p, Req::Write { fd: w, data: b"x".to_vec(), at: None }).await.unwrap(); assert_eq!(t.p(p, Req::Read { fd: again, len: 3, at: None }).await.unwrap().data().unwrap(), b"x"); t.p(p, Req::Stat { at: "/dev/fd/0".into() }).await.unwrap(); err!(t.fd(p, "/dev/fd/99", R), ENOENT); err!(t.fd(p, "/dev/tty", R), ENXIO); });
t!(spawning_passes_on_open_files_as_exec_does, |t| { t.file("/tmp/f", b"abcdef").await; let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); let (a, b, c) = (t.fd(p, "/tmp/f", R).await.unwrap(), t.fd(p, "/tmp/f", R).await.unwrap(), t.fd(p, "/tmp/f", R).await.unwrap()); t.p(p, Req::CloseOnExec { fd: b, to: Some(true) }).await.unwrap();
    let args = || SpawnArgs { argv: strs(&["/bin/cat"]), ..Default::default() }; let start = async |from, fds| t.p(p, Req::SpawnWith { args: args(), closed_from: from, fds }).await.map(|v| v.num().unwrap() as Pid); let open = async |q, fd| t.p(q, Req::FdInfo { fd }).await.is_ok();
    let q = start(None, vec![(9, Some(b)), (0, None)]).await.unwrap(); assert_eq!((open(q, 0).await, open(q, 1).await, open(q, a).await, open(q, b).await, open(q, c).await, open(q, 9).await), (false, true, true, false, true, true)); t.p(q, Req::Read { fd: 9, len: 2, at: None }).await.unwrap(); assert_eq!(t.p(p, Req::Read { fd: b, len: 2, at: None }).await.unwrap().data().unwrap(), b"cd", "one position for both");
    let q = start(Some(3), vec![(c, Some(c))]).await.unwrap(); assert_eq!((open(q, 2).await, open(q, a).await, open(q, b).await, open(q, c).await), (true, false, false, true)); err!(start(None, vec![(3, Some(77))]), EBADF); });
// Event loops rely on it: what does not fit is for later, and a short message goes whole or not at all.
t!(writing_to_a_full_pipe_without_waiting, |t| { let (r, w) = t.pipe().await; t.c(Req::SetFdFlags { fd: w, append: false, nonblock: true }).await.unwrap(); let write = async |n: usize| t.c(Req::Write { fd: w, data: vec![b'x'; n], at: None }).await.and_then(Val::num);
    assert_eq!(write(1 << 20).await.unwrap(), 64 << 10); err!(write(1), EAGAIN); assert_eq!(t.read(r, 100, None).await.unwrap().len(), 100); err!(write(101), EAGAIN); assert_eq!(write(60).await.unwrap(), 60); assert_eq!(write(5000).await.unwrap(), 40); });
t!(only_the_start_code_learns_the_folder_from_a_variable, |t| { let mut aware = WASM.to_vec(); aware.extend([0, 9, 7]); aware.extend(b"ure.cwd3"); t.file("/bin/aware", &aware).await;
    t.spawn(&["/bin/aware"], |s| { s.env = Some(vec![("URE_CWD".into(), "/stale".into())]); s.cwd = Some("/tmp".into()); }).await.unwrap(); assert_eq!(t.h.started.borrow()[0].env, [("URE_CWD".to_string(), "/tmp".to_string())]); });
// What `eventfd` gives: a counter that reads take and writes add to, which `poll` and `epoll` see.
t!(event_counters, |t| {
    let make = async |count, semaphore| t.c(Req::EventFd { count, semaphore }).await.unwrap().num().unwrap() as Fd;
    let num = |v: Vec<u8>| u64::from_le_bytes(v.try_into().unwrap());
    let add = async |fd, v: u64| t.c(Req::Write { fd, data: v.to_le_bytes().to_vec(), at: None }).await;
    let ready = async |fd| t.c(Req::Poll { subs: vec![(fd, Want::Read), (fd, Want::Write)], timeout_ms: Some(0.0) }).await.unwrap().ready().unwrap();
    let (f, s) = (make(3, false).await, make(2, true).await);
    assert_eq!(ready(f).await, [0, 1]);
    assert_eq!(num(t.read(f, 8, None).await.unwrap()), 3); err!(t.read(f, 4, None), EINVAL); assert_eq!(ready(f).await, [1], "writable only");
    t.c(Req::SetFdFlags { fd: f, append: false, nonblock: true }).await.unwrap(); err!(t.read(f, 8, None), EAGAIN); err!(t.read(f, 4, None), EINVAL);
    add(f, 5).await.unwrap(); add(f, 2).await.unwrap(); err!(add(f, u64::MAX), EINVAL); err!(t.c(Req::Write { fd: f, data: vec![1; 4], at: None }), EINVAL);
    assert_eq!(num(t.read(f, 16, None).await.unwrap()), 7);
    assert_eq!(num(t.read(s, 8, None).await.unwrap()), 1); assert_eq!(num(t.read(s, 8, None).await.unwrap()), 1);
    let mut r = Box::pin(t.read(s, 8, None)); assert!(blocked(&mut r).await); add(s, 4).await.unwrap(); assert_eq!(num(r.await.unwrap()), 1);
    let (a, b) = (t.c(Req::FdInfo { fd: f }).await.unwrap().fd_info().unwrap(), t.c(Req::FdInfo { fd: s }).await.unwrap().fd_info().unwrap());
    assert_eq!((a.kind, b.kind), (FdKind::Event, FdKind::Event)); assert_ne!(a.ino, b.ino, "each has its own number, so it can be told apart");
    err!(t.read(f, 8, Some(0)), ESPIPE);
});
