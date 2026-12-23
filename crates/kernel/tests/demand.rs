//! Servers that start when the first program asks for them.
mod common;
use common::*;
use usi::*;

const DISPLAY: &str = "/tmp/.X11-unix/X0";
t!(the_display_server_starts_with_the_first_program_that_wants_it, |t| {
    let a = t.spawn(&["/bin/cat"], |_| {}).await.unwrap(); let b = t.spawn(&["/bin/cat"], |_| {}).await.unwrap();
    let socket = async |pid| t.k.call(pid, Req::Socket { unnamed: "".into() }).await.unwrap().num().unwrap() as Fd;
    let (one, two) = (socket(a).await, socket(b).await);
    let connect = |pid, fd, name: &str| t.k.call(pid, Req::Connect { fd, name: name.into() });
    // Without the server it is as on a computer that has none.
    err!(connect(a, one, DISPLAY), ENOENT);
    t.file("/usr/bin/Xure", WASM).await; t.h.started.borrow_mut().clear();
    let (mut first, mut second) = (Box::pin(connect(a, one, DISPLAY)), Box::pin(connect(b, two, "@/tmp/.X11-unix/X0")));
    assert!(blocked(&mut first).await && blocked(&mut second).await);
    let started: Vec<_> = t.h.started.borrow().iter().map(|i| (i.pid, i.argv.clone())).collect();
    assert_eq!(started.len(), 1, "{started:?}"); assert_eq!(started[0].1[..2], strs(&["/usr/bin/Xure", ":0"]));
    let server = started[0].0;
    t.c(Req::Mkdir { at: "/tmp/.X11-unix".into() }).await.unwrap();
    for name in ["@/tmp/.X11-unix/X0", DISPLAY] {
        let l = socket(server).await; t.k.call(server, Req::Bind { fd: l, name: name.into() }).await.unwrap(); t.k.call(server, Req::Listen { fd: l, backlog: 5 }).await.unwrap();
    }
    first.await.unwrap(); second.await.unwrap();
    // It is nobody's child: it outlives the program that wanted it.
    t.c(Req::Kill { pid: a, signal: Signal::Kill }).await.unwrap();
    assert!(!t.h.stopped.borrow().contains(&server));
});
t!(a_server_that_does_not_start_is_not_waited_for, |t| {
    t.file("/usr/bin/Xure", WASM).await;
    let a = t.spawn(&["/bin/cat"], |_| {}).await.unwrap(); let fd = t.k.call(a, Req::Socket { unnamed: "".into() }).await.unwrap().num().unwrap() as Fd;
    let mut c = Box::pin(t.k.call(a, Req::Connect { fd, name: DISPLAY.into() })); assert!(blocked(&mut c).await);
    let server = t.h.started.borrow().last().unwrap().pid;
    t.c(Req::Kill { pid: server, signal: Signal::Kill }).await.unwrap();
    assert_eq!(c.await.unwrap_err().code, Code::ENOENT);
});
