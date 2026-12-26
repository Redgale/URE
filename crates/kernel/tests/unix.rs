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

t!(an_orphan_belongs_to_the_first_process_and_names_can_be_changed, |t| {
    let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); let c = t.fork(p).await.unwrap(); let parent = |pid| t.k.processes().iter().find(|i| i.pid == pid).unwrap().ppid; assert_eq!(parent(c), p);
    let name = |pid, to: Option<&str>| t.k.call(pid, Req::Comm { to: to.map(String::from), argv: None }); assert_eq!(name(c, None).await, Ok(Val::Text("cat".into()))); assert_eq!(name(c, Some("somebody with a long name")).await, Ok(Val::Text("somebody with a ".chars().take(15).collect()))); assert_eq!(name(p, None).await, Ok(Val::Text("cat".into())));
    t.p(c, Req::Comm { to: None, argv: Some(strs(&["I am somebody"])) }).await.unwrap(); assert_eq!(t.k.processes().iter().find(|i| i.pid == c).unwrap().argv, ["I am somebody"]);
    t.p(p, Req::Exit { code: 0, error: None }).await.unwrap(); assert_eq!(parent(c), t.d); assert_eq!(name(c, None).await, Ok(Val::Text("somebody with a".into())));
    let stat = format!("/proc/{c}/stat"); t.fd(t.d, &stat, R).await.unwrap(); t.p(c, Req::Exit { code: 0, error: None }).await.unwrap(); err!(t.fd(t.d, &stat, R), ENOENT);
});
t!(fork_copies_the_process_and_shares_its_open_files, |t| { t.file("/tmp/f", b"abcdef").await; let p = t.spawn(&["/bin/cat", "x"], |_| ()).await.unwrap(); let f = t.fd(p, "/tmp/f", R).await.unwrap(); t.p(p, Req::Read { fd: f, len: 2, at: None }).await.unwrap();
    let c = t.fork(p).await.unwrap(); let i = t.h.started.borrow()[1].clone(); assert_eq!((i.pid, i.fork, i.argv), (c, Some(77), strs(&["/bin/cat", "x"]))); assert_eq!(*t.h.images.borrow(), ["memory"]);
    assert_eq!(t.p(c, Req::Read { fd: f, len: 2, at: None }).await.unwrap().data().unwrap(), b"cd"); assert_eq!(t.p(p, Req::Read { fd: f, len: 2, at: None }).await.unwrap().data().unwrap(), b"ef", "one position for both"); t.p(c, Req::Close { fd: f }).await.unwrap(); t.p(p, Req::FdInfo { fd: f }).await.unwrap();
    t.p(c, Req::Exit { code: 5, error: None }).await.unwrap(); t.p(p, Req::WaitFor { who: Who::Any, block: false, stopped: false, continued: false, peek: true }).await.unwrap().change().unwrap().expect("a look"); assert_eq!(t.wait(p, Who::Any, true).await.unwrap(), Some((c, T::exited(5)))); assert_eq!(t.wait(p, Who::Any, true).await.unwrap_err().code, Code::ECHILD, "waited for once"); err!(t.k.call(p, Req::Fork { stack: 0 }), EINVAL); });
t!(a_program_begins_with_what_it_would_ask_first, |t| { let mut aware = WASM.to_vec(); aware.extend([0, 9, 7]); aware.extend(b"ure.cwd2"); t.file("/bin/aware", &aware).await; t.c(Req::Mkdir { at: "/w".into() }).await.unwrap();
    let begun = || t.h.started.borrow().last().unwrap().begin.clone(); let p = t.spawn(&["/bin/aware"], |a| a.cwd = Some("/w".into())).await.unwrap();
    let is = async |b: usi::Begin, cwd: &str| { let cwd = At { dir: Some(PREOPENS), path: cwd.into() }; let Ok(Val::Looked { found, since }) = t.p(p, Req::Look { at: cwd.clone(), follow: true }).await else { panic!() }; assert_eq!(b.cwd, Some((cwd, found.unwrap(), since.unwrap()))); for fd in 0..9 { assert_eq!(b.fds.contains(&fd), t.p(p, Req::FdInfo { fd }).await.is_ok(), "{fd}"); } assert!(b.fds.contains(&PREOPENS)); };
    is(begun(), "w").await; t.p(p, Req::Pipe).await.unwrap(); t.p(p, Req::Signals { set: Some((1 << 16, 1 << 12, 1 << 14)) }).await.unwrap();
    t.exec(p, &["/bin/aware"]).await.unwrap(); let b = begun(); assert_eq!(b.signals, (0, 1 << 12, 1 << 14), "handlers go with the program that had them"); is(b, "tmp").await; });
t!(exec_replaces_the_program_and_keeps_the_process, |t| { let mut aware = WASM.to_vec(); aware.extend([0, 9, 7]); aware.extend(b"ure.cwd2"); t.file("/bin/aware", &aware).await; t.file("/bin/script", b"#!/bin/aware -x\n").await; t.file("/bin/text", b"echo hi\n").await;
    let p = t.spawn(&["/bin/aware"], |_| ()).await.unwrap(); let (a, b) = match t.p(p, Req::Pipe).await.unwrap() { Val::Fds(a, b) => (a, b), _ => panic!() }; assert_eq!((a, b), (3, 4), "the directory is out of the way"); assert_eq!(t.p(p, Req::FdInfo { fd: PREOPENS }).await.unwrap().fd_info().unwrap().preopen.unwrap(), "/");
    t.p(p, Req::CloseOnExec { fd: b, to: Some(true) }).await.unwrap(); assert_eq!(t.p(p, Req::CloseOnExec { fd: b, to: None }).await, Ok(Val::Num(1))); t.handle(p, bit(Signal::Usr1), bit(Signal::Int), 0).await;
    for (what, code) in [("/bin/none", Code::ENOENT), ("/bin/text", Code::ENOEXEC), ("/tmp", Code::EACCES)] { assert_eq!(t.exec(p, &[what]).await.unwrap_err().code, code); } assert!(t.h.stopped.borrow().is_empty());
    t.exec(p, &["/bin/script", "a"]).await.unwrap(); let i = t.h.started.borrow()[1].clone(); assert_eq!((i.pid, i.argv, i.fork), (p, strs(&["/bin/aware", "-x", "/bin/script", "a"]), None)); assert!(i.env.contains(&("A".into(), "1".into())) && i.env.contains(&("PWD".into(), "/tmp".into()))); assert_eq!(*t.h.stopped.borrow(), [p], "the old worker");
    t.p(p, Req::FdInfo { fd: a }).await.unwrap(); err!(t.p(p, Req::FdInfo { fd: b }), EBADF); assert_eq!(t.p(p, Req::Signals { set: None }).await, Ok(Val::Num(bit(Signal::Int)))); t.kill(p, Signal::Usr1).await; assert_eq!(t.c(Req::Wait { pid: p }).await.unwrap().status().unwrap().signal, Some(Signal::Usr1), "handlers are gone"); });
// `vfork`: the child has no memory or worker of its own until it starts a program. Its parent makes its calls for it.
t!(a_child_can_borrow_its_parents_memory, |t| { t.file("/tmp/f", b"abc").await; let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); let f = t.fd(p, "/tmp/f", R).await.unwrap(); t.handle(p, 0, bit(Signal::Int), 0).await;
    let borrow = async || t.p(p, Req::Borrow).await.unwrap().num().unwrap() as Pid; let on = async |c: Pid, r: Req| t.p(p, Req::As { child: c, req: Box::new(r) }).await;
    let c = borrow().await; assert_ne!(c, p); assert_eq!(on(c, Req::Getpid).await, Ok(Val::Num(c as u64))); assert_eq!(t.p(p, Req::ProcLink { pid: c, name: "exe".into() }).await, t.p(p, Req::ProcLink { pid: p, name: "exe".into() }).await); assert_eq!(on(c, Req::Signals { set: None }).await, Ok(Val::Num(bit(Signal::Int)))); assert_eq!(t.h.started.borrow().len(), 1, "no worker");
    on(c, Req::Close { fd: f }).await.unwrap(); on(c, Req::Chdir { path: "/tmp".into() }).await.unwrap(); t.p(p, Req::FdInfo { fd: f }).await.unwrap(); assert_ne!(t.p(p, Req::Getcwd).await, Ok(Val::Text("/tmp".into())), "the parent keeps its own");
    let exec = |path: &str| Req::Exec { path: path.into(), argv: strs(&[path, "a"]), env: vec![], cwd: "/tmp".into() }; assert_eq!(on(c, exec("/bin/none")).await.unwrap_err().code, Code::ENOENT); on(c, exec("/bin/cat")).await.unwrap();
    { let s = t.h.started.borrow(); assert_eq!((s.len(), s[1].pid, s[1].argv.clone()), (2, c, strs(&["/bin/cat", "a"]))); } assert!(t.h.stopped.borrow().is_empty(), "the parent goes on"); assert_eq!(on(c, Req::Getpid).await.unwrap_err().code, Code::ESRCH, "it speaks for itself now"); t.p(c, Req::Getpid).await.unwrap();
    let c = borrow().await; on(c, Req::Exit { code: 7, error: None }).await.unwrap(); assert_eq!(t.wait(p, Who::Pid(c), true).await.unwrap(), Some((c, T::exited(7)))); assert_eq!(on(c, Req::Getpid).await.unwrap_err().code, Code::ESRCH);
    let other = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); assert_eq!(on(other, Req::Getpid).await.unwrap_err().code, Code::ESRCH, "nobody else's"); assert_eq!(on(p, Req::Getpid).await.unwrap_err().code, Code::ESRCH);
    let c = borrow().await; let mut r = Box::pin(on(c, Req::Read { fd: 0, len: 1, at: None })); assert!(blocked(&mut r).await); t.kill(c, Signal::Kill).await; r.await.unwrap_err(); assert_eq!(t.wait(p, Who::Pid(c), true).await.unwrap(), Some((c, T::ended_by(Signal::Kill))));
    let c = borrow().await; t.kill(p, Signal::Kill).await; assert_eq!(t.c(Req::Ps).await.unwrap().procs().unwrap().iter().find(|q| q.pid == c).unwrap().status.as_ref().unwrap().signal, Some(Signal::Kill), "it has nothing to run on without its parent"); });
t!(exec_to_a_program_that_expects_its_directories_first, |t| { let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); let d = t.p(p, Req::DupAbove { fd: 0, least: 20, cloexec: false }).await.unwrap().num().unwrap() as Fd; assert_eq!(d, 20); t.exec(p, &["/bin/cat"]).await.unwrap(); assert!(t.p(p, Req::FdInfo { fd: 3 }).await.unwrap().fd_info().unwrap().preopen.is_some()); t.p(p, Req::FdInfo { fd: 20 }).await.unwrap(); });
t!(signals_can_be_waited_for_and_say_who_sent_them, |t| { let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); let usr = Signal::Usr1; t.handle(p, 0, 0, bit(usr)).await; let wait = async |ms| t.p(p, Req::WaitSignal { set: bit(usr), ms }).await;
    assert_eq!(wait(Some(5.0)).await.unwrap_err().code, Code::EAGAIN); t.p(p, Req::Kill { pid: p, signal: usr }).await.unwrap(); assert_eq!(t.p(p, Req::SignalsPending).await, Ok(Val::Num(bit(usr)))); assert_eq!(t.p(p, Req::SignalSender { signal: usr }).await, Ok(Val::Num(p as u64)));
    assert_eq!(wait(None).await, Ok(Val::Num(usr.number() as u64))); assert_eq!(t.p(p, Req::SignalsPending).await, Ok(Val::Num(0)), "taken"); let mut w = Box::pin(wait(None)); assert!(blocked(&mut w).await); t.kill(p, usr).await; assert_eq!(w.await, Ok(Val::Num(usr.number() as u64)));
    t.handle(p, bit(Signal::Usr2), 0, bit(usr)).await; let mut w = Box::pin(wait(None)); assert!(blocked(&mut w).await); t.kill(p, Signal::Usr2).await; assert_eq!(w.await.unwrap_err().code, Code::EINTR);
    assert_eq!(t.taken(p).await, bit(Signal::Usr2)); t.handle(p, 0, 0, bit(Signal::Alrm)).await; t.p(p, Req::Kill { pid: p, signal: Signal::Alrm }).await.unwrap(); t.p(p, Req::Alarm { ms: Some(1.0) }).await.unwrap(); tokio::time::sleep(std::time::Duration::from_millis(20)).await; assert_eq!(t.p(p, Req::SignalSender { signal: Signal::Alrm }).await, Ok(Val::Num(p as u64)), "the first one counts while it waits"); });
t!(signals_end_interrupt_or_are_ignored, |t| { let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); t.handle(p, bit(Signal::Usr1), bit(Signal::Term), 0).await; t.kill(p, Signal::Term).await; t.kill(p, Signal::Chld).await; assert_eq!(t.taken(p).await, 0);
    let mut r = Box::pin(t.p(p, Req::Read { fd: 0, len: 9, at: None })); assert!(blocked(&mut r).await); t.kill(p, Signal::Usr1).await; assert_eq!(r.await.unwrap_err().code, Code::EINTR); assert_eq!(t.taken(p).await, bit(Signal::Usr1)); assert_eq!(t.taken(p).await, 0);
    t.handle(p, 0, 0, bit(Signal::Usr2)).await; t.kill(p, Signal::Usr2).await; t.p(p, Req::Getcwd).await.unwrap(); t.p(p, Req::Signals { set: Some((0, 0, 0)) }).await.ok(); assert_eq!(t.c(Req::Wait { pid: p }).await.unwrap().status().unwrap().signal, Some(Signal::Usr2), "blocked until now"); });
t!(what_was_written_before_a_signal_is_counted, |t| { let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); t.handle(p, bit(Signal::Alrm), 0, 0).await; let mut w = Box::pin(t.p(p, Req::Write { fd: 1, data: vec![0; 100 << 10], at: None })); assert!(blocked(&mut w).await); t.kill(p, Signal::Alrm).await; assert_eq!(w.await, Ok(Val::Num(64 << 10))); });
t!(broken_pipes_are_only_an_error_for_those_who_ask, |t| { let (r, w) = t.pipe().await; let p = t.spawn(&["/bin/cat"], |s| s.stdio = Some([r, w, w])).await.unwrap(); t.c(Req::Close { fd: r }).await.unwrap(); t.p(p, Req::Close { fd: 0 }).await.unwrap(); t.handle(p, 0, bit(Signal::Pipe), 0).await; err!(t.p(p, Req::Write { fd: 1, data: b"x".to_vec(), at: None }), EPIPE); t.p(p, Req::Getcwd).await.unwrap(); });
t!(alarms, |t| { let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); t.handle(p, bit(Signal::Alrm), 0, 0).await; t.p(p, Req::Alarm { ms: Some(5.0) }).await.unwrap(); t.p(p, Req::Alarm { ms: Some(20.0) }).await.unwrap(); err!(t.p(p, Req::Read { fd: 0, len: 1, at: None }), EINTR); assert_eq!(t.taken(p).await, bit(Signal::Alrm));
    t.p(p, Req::Alarm { ms: Some(5.0) }).await.unwrap(); t.p(p, Req::Alarm { ms: None }).await.unwrap(); tokio::time::sleep(Duration::from_millis(15)).await; assert_eq!(t.taken(p).await, 0); });
t!(alarms_of_computing_time_stand_still_while_the_process_waits, |t| {
    let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); t.handle(p, bit(Signal::Prof) | bit(Signal::Alrm), 0, 0).await; let set = |ms| t.p(p, Req::CpuAlarm { signal: Signal::Prof, ms });
    // It computes while no call of its own waits.
    set(Some(30.0)).await.unwrap(); t.p(p, Req::Alarm { ms: Some(80.0) }).await.unwrap(); err!(t.p(p, Req::Read { fd: 0, len: 1, at: None }), EINTR); assert_eq!(t.taken(p).await, bit(Signal::Alrm), "waiting is not computing");
    assert!(matches!(set(Some(20.0)).await, Ok(Val::Num(1..=30)))); tokio::time::sleep(Duration::from_millis(60)).await; assert_eq!(t.taken(p).await, bit(Signal::Prof)); assert_eq!(set(None).await, Ok(Val::Num(0)));
    set(Some(10.0)).await.unwrap(); set(None).await.unwrap(); tokio::time::sleep(Duration::from_millis(30)).await; assert_eq!(t.taken(p).await, 0); err!(t.p(p, Req::CpuAlarm { signal: Signal::Term, ms: None }), EINVAL);
});
t!(a_program_with_threads_computes_unless_all_of_them_wait, |t| {
    let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); let rest = |ms| tokio::time::sleep(Duration::from_millis(ms)); let used = async || t.p(p, Req::Times).await.unwrap().span().unwrap().0;
    // One of its threads waits for another, and listens for signals meanwhile. That one computes.
    let mut listens = Box::pin(t.p(p, Req::Keyed { key: 1, req: Box::new(Req::AwaitSignal) })); assert!(futures::poll!(&mut listens).is_pending());
    let a = used().await; rest(40).await; let b = used().await; assert!(b - a >= 35.0, "{}", b - a);
    // Now that one waits as well, for time to pass.
    t.p(p, Req::Idle(true)).await.unwrap(); let b = used().await; rest(40).await; assert_eq!(used().await, b); t.p(p, Req::Idle(false)).await.unwrap(); rest(20).await; assert!(used().await - b >= 15.0);
    t.handle(p, bit(Signal::Usr1), 0, 0).await; t.kill(p, Signal::Usr1).await; assert_eq!(listens.await.unwrap_err().code, Code::EINTR);
});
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
    let fd = t.fd(p, "/proc/self/stat", R).await.unwrap(); let stat = String::from_utf8(t.p(p, Req::Read { fd, len: 999, at: None }).await.unwrap().data().unwrap()).unwrap(); assert_eq!(stat.split(' ').collect::<Vec<_>>()[4..8], [&*p.to_string(), &p.to_string(), "34816", &p.to_string()], "the terminal and who has it");
    let cooked = t.p(p, Req::TtyMode { fd: 0, to: None }).await.unwrap().tty_mode().unwrap(); assert_eq!(cooked, TtyMode::COOKED); t.p(p, Req::TtyMode { fd: 0, to: Some(TtyMode { echo: false, ..cooked }) }).await.unwrap(); term.tty.input(b"secret\r"); assert_eq!(read().await, b"secret\n"); assert_eq!(*out.borrow(), b"\r\n"[..0]);
    t.handle(p, bit(Signal::Int), 0, 0).await; t.p(p, Req::TtyMode { fd: 0, to: Some(TtyMode { echo: false, canonical: false, cr_to_nl: false, ..cooked }) }).await.unwrap(); term.tty.input(b"a"); assert_eq!(read().await, b"a"); term.tty.input(b"\r"); assert_eq!(read().await, b"\r"); term.tty.input(b"\x03"); assert_eq!(t.taken(p).await, bit(Signal::Int), "keys still make signals"); });
t!(a_pseudo_terminal_joins_two_programs, |t| {
    let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); let ask = |p, fd, ask| t.p(p, Req::Tty { fd, ask }); let read = async |p, fd| t.p(p, Req::Read { fd, len: 99, at: None }).await.and_then(Val::data); let write = async |p, fd, b: &[u8]| t.p(p, Req::Write { fd, data: b.to_vec(), at: None }).await.map(|_| ());
    let rw = OpenFlags { read: true, write: true, ..R }; let m = t.fd(p, "/dev/ptmx", rw).await.unwrap(); let n = ask(p, m, TtyAsk::Number).await.unwrap().num().unwrap(); let name = format!("/dev/pts/{n}");
    err!(t.fd(p, &name, rw), EIO); ask(p, m, TtyAsk::Locked(Some(false))).await.unwrap(); let c = t.fork(p).await.unwrap(); t.p(c, Req::Close { fd: m }).await.unwrap(); let s = t.fd(c, &name, rw).await.unwrap();
    err!(ask(c, s, TtyAsk::Take), EPERM); t.p(c, Req::Session { pid: 0, new: true }).await.unwrap(); ask(c, s, TtyAsk::Take).await.unwrap(); assert_eq!(ask(p, m, TtyAsk::Session).await, Ok(Val::Num(c as u64)));
    write(p, m, b"ab\x7fc\n").await.unwrap(); assert_eq!(read(c, s).await.unwrap(), b"ac\n"); assert_eq!(read(p, m).await.unwrap(), b"ab\x08 \x08c\r\n");
    t.handle(c, bit(Signal::Winch) | bit(Signal::Int) | bit(Signal::Hup), 0, 0).await; ask(p, m, TtyAsk::Resize { cols: 9, rows: 8 }).await.unwrap(); write(p, m, b"\x03").await.unwrap(); assert_eq!(t.taken(c).await, bit(Signal::Winch) | bit(Signal::Int));
    // Somebody of another launch does not find it.
    let q = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); err!(t.fd(q, &name, rw), ENOENT);
    t.p(p, Req::Close { fd: m }).await.unwrap(); assert_eq!(t.taken(c).await, bit(Signal::Hup)); assert_eq!(read(c, s).await.unwrap(), b""); err!(write(c, s, b"x"), EIO); err!(t.fd(c, &name, rw), ENOENT);
});
t!(limits_are_passed_on, |t| {
    let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); let limit = async |p, what, to| t.p(p, Req::Limit { pid: 0, what, to }).await;
    assert_eq!(limit(p, 7, None).await, Ok(Val::Limits(1024, 4096))); assert_eq!(limit(p, 7, Some((20, 64))).await, Ok(Val::Limits(20, 64))); assert_eq!(limit(p, 1, Some((5, 9))).await, Ok(Val::Limits(5, 9)));
    err!(limit(p, 7, Some((20, 65))), EPERM); err!(limit(p, 7, Some((9, 8))), EINVAL); err!(limit(p, 16, None), EINVAL);
    let c = t.fork(p).await.unwrap(); assert_eq!((limit(c, 7, None).await, limit(c, 1, None).await), (Ok(Val::Limits(20, 64)), Ok(Val::Limits(5, 9)))); err!(t.p(c, Req::DupAbove { fd: 0, least: 20, cloexec: false }), EINVAL); assert_eq!(limit(c, 7, Some((64, 64))).await, Ok(Val::Limits(64, 64)));
    // Those of another process.
    let of = async |pid, to| t.p(p, Req::Limit { pid, what: 1, to }).await; assert_eq!(of(c, Some((3, 9))).await, Ok(Val::Limits(3, 9))); assert_eq!((limit(c, 1, None).await, limit(p, 1, None).await), (Ok(Val::Limits(3, 9)), Ok(Val::Limits(5, 9)))); err!(of(999, None), ESRCH);
    assert_eq!(limit(c, 6, Some((1, 1))).await, Ok(Val::Limits(1, 1))); err!(t.fork(c), EAGAIN);
});
t!(scheduling_policies_are_kept_and_passed_on, |t| {
    const RESET: u32 = 0x4000_0000;
    let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); let ask = async |p, pid, to| t.p(p, Req::Policy { pid, to }).await;
    assert_eq!(ask(p, 0, None).await, Ok(Val::Num(0))); assert_eq!(ask(p, 0, Some((3, 0))).await, Ok(Val::Num(3)));
    for wrong in [(3, 1), (1, 0), (1, 100), (4, 0), (99, 0)] { err!(ask(p, 0, Some(wrong)), EINVAL); } err!(ask(p, 0, Some((1, 5))), EPERM); err!(ask(p, 999, None), ESRCH);
    let c = t.fork(p).await.unwrap(); assert_eq!(ask(c, 0, None).await, Ok(Val::Num(3))); assert_eq!(ask(p, c, Some((0, 0))).await, Ok(Val::Num(0)));
    // What children do not get cannot be taken back, nor can being idle.
    assert_eq!(ask(p, 0, Some((3 | RESET, 0))).await, Ok(Val::Num((3 | RESET) as u64))); let c = t.fork(p).await.unwrap(); assert_eq!(ask(c, 0, None).await, Ok(Val::Num(3))); err!(ask(p, 0, Some((3, 0))), EPERM);
    ask(c, 0, Some((5, 0))).await.unwrap(); err!(ask(c, 0, Some((0, 0))), EPERM);
});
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
    let q = start(None, vec![(29, Some(b)), (0, None)]).await.unwrap(); assert_eq!((open(q, 0).await, open(q, 1).await, open(q, a).await, open(q, b).await, open(q, c).await, open(q, 29).await), (false, true, true, false, true, true)); t.p(q, Req::Read { fd: 29, len: 2, at: None }).await.unwrap(); assert_eq!(t.p(p, Req::Read { fd: b, len: 2, at: None }).await.unwrap().data().unwrap(), b"cd", "one position for both");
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
t!(modes_are_obeyed, |t| {
    let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); t.file("/tmp/f", b"abc").await; let chmod = async |path: &str, mode| t.p(p, Req::Chmod { at: path.into(), mode }).await; const W: OpenFlags = OpenFlags { read: false, write: true, create: true, ..R };
    chmod("/tmp/f", 0o400).await.unwrap(); err!(t.fd(p, "/tmp/f", W), EACCES); t.fd(p, "/tmp/f", R).await.unwrap(); err!(t.p(p, Req::TruncateAt { at: "/tmp/f".into(), size: 0 }), EACCES); t.fd(t.d, "/tmp/f", W).await.expect("the desktop may do everything");
    chmod("/tmp", 0o500).await.unwrap(); err!(t.p(p, Req::Unlink { at: "/tmp/f".into() }), EACCES); err!(t.p(p, Req::Unlink { at: "/tmp/g".into() }), ENOENT); err!(t.fd(p, "/tmp/g", W), EACCES); err!(t.p(p, Req::Mkdir { at: "/tmp/f".into() }), EEXIST);
    chmod("/tmp", 0o600).await.unwrap(); err!(t.p(p, Req::Stat { at: "/tmp/f".into() }), EACCES); chmod("/tmp", 0o755).await.unwrap(); t.p(p, Req::Unlink { at: "/tmp/f".into() }).await.unwrap(); t.fd(p, "/tmp/f", W).await.expect("a new file has a mode of its own");
    assert_eq!(t.p(p, Req::Umask { to: Some(0o077) }).await, Ok(Val::Num(0o022))); let c = t.fork(p).await.unwrap(); assert_eq!(t.p(c, Req::Umask { to: None }).await, Ok(Val::Num(0o077))); t.fd(c, "/tmp/h", OpenFlags { mode: Some(0o666), ..W }).await.unwrap(); assert_eq!(t.p(c, Req::Stat { at: "/tmp/h".into() }).await.unwrap().stat().unwrap().mode, Some(0o600));
    t.file("/bin/own", WASM).await; chmod("/bin/own", 0o644).await.unwrap(); err!(t.exec(p, &["/bin/own"]), EACCES); chmod("/bin/own", 0o755).await.unwrap(); t.exec(p, &["/bin/own"]).await.unwrap();
});
t!(named_pipes_join_two_programs, |t| {
    let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); let q = t.fork(p).await.unwrap(); t.p(p, Req::MakePipe { at: "/tmp/p".into(), mode: 0o666 }).await.unwrap(); const W: OpenFlags = OpenFlags { read: false, write: true, ..R };
    err!(t.fd(p, "/tmp/p", OpenFlags { nonblock: true, ..W }), ENXIO); err!(t.fd(t.d, "/tmp/p", R), ENOTSUP);
    let (r, w) = futures::join!(t.fd(p, "/tmp/p", R), t.fd(q, "/tmp/p", W)); let (r, w) = (r.unwrap(), w.unwrap()); let read = async || t.p(p, Req::Read { fd: r, len: 9, at: None }).await.unwrap().data().unwrap();
    t.p(q, Req::Write { fd: w, data: b"hi".to_vec(), at: None }).await.unwrap(); assert_eq!(read().await, b"hi"); let i = t.p(p, Req::FdInfo { fd: r }).await.unwrap().fd_info().unwrap(); assert_eq!((i.kind, i.mode), (FdKind::Pipe, Some(0o644)));
    t.p(q, Req::Close { fd: w }).await.unwrap(); assert_eq!(read().await, b""); assert_eq!(t.p(p, Req::Readdir { fd: t.fd(p, "/tmp", OpenFlags { directory: true, ..R }).await.unwrap() }).await.unwrap().entries().unwrap()[0].kind, NodeKind::Pipe);
});
t!(files_grow_only_to_the_limit, |t| {
    t.file("/bin/cat2", WASM).await; let p = t.spawn(&["/bin/cat2"], |_| ()).await.unwrap(); let f = t.fd(p, "/tmp/f", OpenFlags { write: true, create: true, ..R }).await.unwrap(); t.p(p, Req::Limit { pid: 0, what: 1, to: Some((10, 20)) }).await.unwrap(); t.p(p, Req::Signals { set: Some((bit(Signal::Xfsz), 0, 0)) }).await.unwrap();
    let write = async |n, at| t.p(p, Req::Write { fd: f, data: vec![b'x'; n], at }).await; assert_eq!(write(8, None).await, Ok(Val::Num(8))); assert_eq!(write(8, None).await, Ok(Val::Num(2))); err!(write(1, None), EFBIG); assert_eq!(write(1, Some(3)).await, Ok(Val::Num(1)));
    err!(t.p(p, Req::Truncate { fd: f, size: 11 }), EFBIG); t.p(p, Req::Truncate { fd: f, size: 10 }).await.unwrap(); assert_eq!(t.p(p, Req::Stat { at: "/tmp/f".into() }).await.unwrap().stat().unwrap().size, 10);
});
t!(other_names_of_files, |t| {
    let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); t.file("/tmp/f", b"abc").await; let name = async |from: &str, to: &str, follow| t.p(p, Req::Name { from: from.into(), to: to.into(), follow }).await;
    name("/tmp/f", "/tmp/g", false).await.unwrap(); err!(name("/tmp/f", "/tmp/g", false), EEXIST); err!(name("/tmp", "/tmp/h", false), EPERM); err!(name("/dev/null", "/tmp/h", false), EXDEV); err!(name("/tmp/f", "/proc/h", false), ENOENT); err!(name("/tmp/f", "/tmp/h/", false), ENOENT);
    let f = t.fd(p, "/tmp/g", R).await.unwrap(); let links = async || t.p(p, Req::FdInfo { fd: f }).await.unwrap().fd_info().unwrap().links; assert_eq!(links().await, 2); name(&format!("/dev/fd/{f}"), "/tmp/h", true).await.unwrap(); assert_eq!(links().await, 3);
    for n in ["f", "g", "h"] { t.p(p, Req::Unlink { at: format!("/tmp/{n}").as_str().into() }).await.unwrap(); } assert_eq!(links().await, 0); assert_eq!(t.p(p, Req::Read { fd: f, len: 9, at: None }).await.unwrap().data().unwrap(), b"abc"); err!(name(&format!("/dev/fd/{f}"), "/tmp/h", true), ENOENT);
    t.p(p, Req::MakeSocket { at: "/tmp/s".into(), mode: 0o777 }).await.unwrap(); err!(t.fd(p, "/tmp/s", R), ENXIO); assert_eq!(t.p(p, Req::Stat { at: "/tmp/s".into() }).await.unwrap().stat().unwrap().kind, NodeKind::Socket);
});
