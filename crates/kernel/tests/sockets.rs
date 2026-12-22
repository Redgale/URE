//! Connections between programs in URE.
mod common;
use common::*;
use usi::*;

impl T {
    /// A program that survives writing to nobody.
    async fn one(&self) -> Pid { let p = self.spawn(&["/bin/cat"], |_| ()).await.unwrap(); self.ask(p, Req::Signals { set: Some((0, Signal::Pipe.bit(), 0)) }).await.unwrap(); p }
    async fn ask(&self, p: Pid, r: Req) -> Result<Val> { self.k.call(p, r).await }
    async fn socket(&self, p: Pid) -> Fd { self.ask(p, Req::Socket { unnamed: "0.0.0.0:0".into() }).await.unwrap().num().unwrap() as Fd }
    async fn listening(&self, p: Pid, name: &str, backlog: u32) -> Fd { let fd = self.socket(p).await; self.ask(p, Req::Bind { fd, name: name.into() }).await.unwrap(); self.ask(p, Req::Listen { fd, backlog }).await.unwrap(); fd }
    async fn connect(&self, p: Pid, fd: Fd, name: &str) -> Result<()> { self.ask(p, Req::Connect { fd, name: name.into() }).await.map(|_| ()) }
    async fn accept(&self, p: Pid, fd: Fd) -> Result<Fd> { self.ask(p, Req::Accept { fd }).await.map(|v| v.num().unwrap() as Fd) }
    async fn name(&self, p: Pid, fd: Fd, peer: bool) -> Result<String> { self.ask(p, Req::SocketName { fd, peer }).await.map(|v| v.text().unwrap()) }
    async fn send(&self, p: Pid, fd: Fd, s: &str) -> Result<Val> { self.ask(p, Req::Write { fd, data: s.into(), at: None }).await }
    async fn recv(&self, p: Pid, fd: Fd) -> Result<String> { self.ask(p, Req::Read { fd, len: 100, at: None }).await.map(|v| String::from_utf8(v.data().unwrap()).unwrap()) }
    async fn ready(&self, p: Pid, fd: Fd, w: Want) -> bool { !self.ask(p, Req::Poll { subs: vec![(fd, w)], timeout_ms: Some(0.0) }).await.unwrap().ready().unwrap().is_empty() }
}

t!(a_pair_carries_data_both_ways, |t| { let p = t.one().await; let Val::Fds(a, b) = t.ask(p, Req::SocketPair).await.unwrap() else { panic!() };
    assert!(!t.ready(p, a, Want::Read).await && t.ready(p, a, Want::Write).await); t.send(p, a, "there").await.unwrap(); t.send(p, b, "back").await.unwrap(); assert!(t.ready(p, a, Want::Read).await);
    assert_eq!(t.ask(p, Req::Peek { fd: b, len: 2 }).await.unwrap().data().unwrap(), b"th"); assert_eq!((t.recv(p, b).await.unwrap().as_str(), t.recv(p, a).await.unwrap().as_str()), ("there", "back"));
    t.ask(p, Req::Shutdown { fd: a, read: false, write: true }).await.unwrap(); assert_eq!(t.recv(p, b).await.unwrap(), ""); t.send(p, b, "still").await.unwrap(); assert_eq!(t.recv(p, a).await.unwrap(), "still"); err!(t.send(p, a, "x"), EPIPE);
    assert_eq!(t.ask(p, Req::FdInfo { fd: a }).await.unwrap().fd_info().unwrap().kind, FdKind::Socket); });
t!(programs_connect_by_port_and_by_path, |t| { let (server, client) = (t.one().await, t.one().await); let l = t.listening(server, "127.0.0.1:8000", 5).await; let c = t.socket(client).await;
    err!(t.recv(client, c), ENOTCONN); err!(t.connect(client, c, "127.0.0.1:8001"), ECONNREFUSED); assert!(!t.ready(server, l, Want::Read).await); t.connect(client, c, "127.0.0.1:8000").await.unwrap(); err!(t.connect(client, c, "127.0.0.1:8000"), EISCONN);
    assert!(t.ready(server, l, Want::Read).await); t.send(client, c, "before it is accepted").await.unwrap(); let s = t.accept(server, l).await.unwrap(); assert_eq!(t.recv(server, s).await.unwrap(), "before it is accepted");
    assert_eq!(t.name(client, c, true).await.unwrap(), "127.0.0.1:8000"); assert_eq!(t.name(server, s, true).await.unwrap(), t.name(client, c, false).await.unwrap()); assert_eq!(t.name(server, s, false).await.unwrap(), "127.0.0.1:8000");
    t.ask(client, Req::Close { fd: c }).await.unwrap(); assert_eq!(t.recv(server, s).await.unwrap(), ""); t.send(server, s, "a network would hear of it only now").await.unwrap(); err!(t.send(server, s, "x"), EPIPE);
    let u = t.listening(server, "/tmp/s", 1).await; let c = t.socket(client).await; t.connect(client, c, "/tmp/s").await.unwrap(); t.accept(server, u).await.unwrap(); err!(t.connect(client, t.socket(client).await, "/tmp/none"), ENOENT); });
t!(names_are_taken_and_freed, |t| { let (a, b) = (t.one().await, t.one().await); let l = t.listening(a, "0.0.0.0:80", 5).await; let s = t.socket(b).await; let bind = |name: &str| Req::Bind { fd: s, name: name.into() };
    err!(t.ask(b, bind("127.0.0.1:80")), EADDRINUSE); t.ask(a, Req::Close { fd: l }).await.unwrap(); t.ask(b, bind("127.0.0.1:80")).await.unwrap(); err!(t.ask(b, bind("127.0.0.1:81")), EINVAL);
    let (x, y) = (t.listening(a, "127.0.0.1:0", 5).await, t.listening(a, "127.0.0.1:0", 5).await); let (x, y) = (t.name(a, x, false).await.unwrap(), t.name(a, y, false).await.unwrap()); assert!(x != y && x.starts_with("127.0.0.1:") && !x.ends_with(":0"), "{x} {y}");
    t.k.call(a, Req::Exit { code: 0, error: None }).await.ok(); err!(t.connect(b, t.socket(b).await, &x), ECONNREFUSED); });
t!(waiting_connections, |t| { let p = t.one().await; let l = t.listening(p, "127.0.0.1:9", 1).await; let accepting = t.accept(p, l); let c = t.socket(p).await; let (s, _) = futures::join!(accepting, async { tokio::task::yield_now().await; t.connect(p, c, "127.0.0.1:9").await.unwrap(); }); s.unwrap();
    t.ask(p, Req::SetFdFlags { fd: l, append: false, nonblock: true }).await.unwrap(); err!(t.accept(p, l), EAGAIN); let (d, e) = (t.socket(p).await, t.socket(p).await); t.connect(p, d, "127.0.0.1:9").await.unwrap();
    let (r, s) = futures::join!(t.connect(p, e, "127.0.0.1:9"), async { tokio::task::yield_now().await; t.accept(p, l).await }); r.unwrap(); s.unwrap(); t.accept(p, l).await.unwrap();
    let f = t.socket(p).await; t.connect(p, f, "127.0.0.1:9").await.unwrap(); t.ask(p, Req::Close { fd: l }).await.unwrap(); err!(t.recv(p, f), ECONNRESET); });
t!(only_sockets_are_sockets, |t| { t.file("/tmp/f", b"").await; let p = t.one().await; let f = t.fd(p, "/tmp/f", R).await.unwrap(); err!(t.ask(p, Req::Listen { fd: f, backlog: 1 }), ENOTSOCK); let s = t.socket(p).await; err!(t.accept(p, s), EINVAL); err!(t.name(p, s, true), ENOTCONN); assert_eq!(t.name(p, s, false).await.unwrap(), "0.0.0.0:0"); });

impl T {
    async fn datagram(&self, p: Pid) -> Fd { self.ask(p, Req::Datagram { unnamed: "0.0.0.0:0".into() }).await.unwrap().num().unwrap() as Fd }
    async fn send_to(&self, p: Pid, fd: Fd, to: &str, s: &str) -> Result<Val> { self.ask(p, Req::SendTo { fd, to: Some(to.into()), data: s.into() }).await }
    async fn receive(&self, p: Pid, fd: Fd, len: u32, peek: bool) -> Result<(String, String)> {
        self.ask(p, Req::ReceiveFrom { fd, len, peek }).await.map(|v| match v { Val::Received { data, from } => (String::from_utf8(data).unwrap(), from), v => panic!("{v:?}") })
    }
}
t!(datagrams_go_to_the_port_they_name, |t| { let (a, b) = (t.one().await, t.one().await); let x = t.datagram(a).await; t.ask(a, Req::Bind { fd: x, name: "127.0.0.1:4444".into() }).await.unwrap();
    // Ports of datagrams and of connections are apart, as on Linux.
    t.listening(b, "127.0.0.1:4444", 1).await; let y = t.datagram(b).await; err!(t.ask(b, Req::Bind { fd: y, name: "0.0.0.0:4444".into() }), EADDRINUSE);
    assert_eq!(t.ask(a, Req::FdInfo { fd: x }).await.unwrap().fd_info().unwrap().kind, FdKind::Datagram); assert!(!t.ready(a, x, Want::Read).await && t.ready(a, x, Want::Write).await);
    // Nobody is there: it is lost, as on a network.
    assert_eq!(t.send_to(b, y, "127.0.0.1:4445", "lost").await.unwrap().num().unwrap(), 4);
    // Sending gives a name, and each datagram stays whole and apart.
    t.send_to(b, y, "127.0.0.1:4444", "first").await.unwrap(); t.send_to(b, y, "localhost:4444", "second").await.unwrap(); let me = t.name(b, y, false).await.unwrap(); assert!(me.starts_with("0.0.0.0:") && !me.ends_with(":0"), "{me}");
    assert!(t.ready(a, x, Want::Read).await); let from = me.replace("0.0.0.0", "127.0.0.1");
    assert_eq!(t.receive(a, x, 100, true).await.unwrap(), ("first".into(), from.clone())); assert_eq!(t.receive(a, x, 3, false).await.unwrap(), ("fir".into(), from.clone()), "the rest of it is gone");
    assert_eq!(t.recv(a, x).await.unwrap(), "second"); assert!(!t.ready(a, x, Want::Read).await);
    // One connected hears only from where it is connected, and writes go there.
    let z = t.datagram(b).await; t.connect(a, x, &from).await.unwrap(); assert_eq!(t.name(a, x, true).await.unwrap(), from); t.send_to(b, z, "127.0.0.1:4444", "stranger").await.unwrap(); t.send(a, x, "back").await.unwrap();
    assert_eq!(t.receive(b, y, 100, false).await.unwrap(), ("back".into(), "127.0.0.1:4444".into())); t.send_to(b, y, "127.0.0.1:4444", "friend").await.unwrap(); assert_eq!(t.recv(a, x).await.unwrap(), "friend");
    // Waiting, and not waiting.
    let mut waiting = Box::pin(t.receive(a, x, 100, false)); assert!(blocked(&mut waiting).await); t.send_to(b, y, "127.0.0.1:4444", "at last").await.unwrap(); assert_eq!(waiting.await.unwrap().0, "at last");
    t.ask(a, Req::SetFdFlags { fd: x, append: false, nonblock: true }).await.unwrap(); err!(t.receive(a, x, 100, false), EAGAIN);
    // What only connections do, and only datagrams.
    err!(t.ask(a, Req::Listen { fd: x, backlog: 1 }), ENOTSUP); err!(t.accept(a, x), ENOTSUP); let s = t.socket(b).await; err!(t.send_to(b, s, "127.0.0.1:4444", "x"), ENOTCONN);
    // Closing frees the port.
    t.ask(a, Req::Close { fd: x }).await.unwrap(); let w = t.datagram(b).await; t.ask(b, Req::Bind { fd: w, name: "127.0.0.1:4444".into() }).await.unwrap(); });

// ---- What event loops wait with ----
impl T {
    async fn new_fd(&self, p: Pid, r: Req) -> Fd { self.ask(p, r).await.unwrap().num().unwrap() as Fd }
    async fn events(&self, p: Pid, fd: Fd, ms: Option<f64>) -> Vec<(u32, u64)> { self.ask(p, Req::EpollWait { fd, most: 8, timeout_ms: ms }).await.unwrap().events().unwrap() }
    async fn watch(&self, p: Pid, fd: Fd, of: Fd, change: EpollChange) -> Result<()> { self.ask(p, Req::EpollControl { fd, of, change }).await.map(|_| ()) }
}
t!(epoll_tells_levels_edges_and_ends, |t| { let p = t.one().await; let e = t.new_fd(p, Req::Epoll).await; let Val::Fds(r, w) = t.ask(p, Req::Pipe).await.unwrap() else { panic!() }; let (add, modify) = (|events, data| EpollChange::Add(Interest { events, data }), |events, data| EpollChange::Modify(Interest { events, data }));
    t.watch(p, e, r, add(epoll::IN, 7)).await.unwrap(); for (of, change, code) in [(r, add(epoll::IN, 7), Code::EEXIST), (w, EpollChange::Remove, Code::ENOENT), (e, add(epoll::IN, 0), Code::EINVAL)] { assert_eq!(t.watch(p, e, of, change).await.unwrap_err().code, code); }
    assert_eq!(t.events(p, e, Some(1.0)).await, []); let mut wait = Box::pin(t.events(p, e, None)); assert!(blocked(&mut wait).await); t.send(p, w, "a").await.unwrap(); assert_eq!(wait.await, [(epoll::IN, 7)]); assert_eq!(t.events(p, e, None).await, [(epoll::IN, 7)], "still there"); assert!(t.ready(p, e, Want::Read).await);
    t.watch(p, e, r, modify(epoll::IN | epoll::EDGE, 8)).await.unwrap(); assert_eq!(t.events(p, e, None).await, [(epoll::IN, 8)]); assert_eq!(t.events(p, e, Some(0.0)).await, [], "told once"); t.send(p, w, "b").await.unwrap(); assert_eq!(t.events(p, e, None).await, [(epoll::IN, 8)], "more came");
    t.watch(p, e, r, modify(epoll::IN | epoll::ONESHOT, 9)).await.unwrap(); assert_eq!(t.events(p, e, None).await, [(epoll::IN, 9)]); t.send(p, w, "c").await.unwrap(); assert_eq!(t.events(p, e, Some(0.0)).await, [], "off"); t.watch(p, e, r, modify(epoll::IN, 9)).await.unwrap();
    let outer = t.new_fd(p, Req::Epoll).await; t.watch(p, outer, e, add(epoll::IN, 1)).await.unwrap(); assert_eq!(t.events(p, outer, None).await, [(epoll::IN, 1)], "one in another"); assert_eq!(t.watch(p, e, outer, add(epoll::IN, 1)).await.unwrap_err().code, Code::ELOOP);
    t.recv(p, r).await.unwrap(); t.ask(p, Req::Close { fd: w }).await.unwrap(); assert_eq!(t.events(p, e, None).await, [(epoll::HUP, 9)]); t.ask(p, Req::Close { fd: r }).await.unwrap(); assert_eq!(t.events(p, e, Some(0.0)).await, [], "closed files are forgotten"); });
t!(epoll_gives_everyone_a_turn, |t| { let p = t.one().await; let e = t.new_fd(p, Req::Epoll).await; for i in 0..3 { let fd = t.new_fd(p, Req::EventFd { count: 1, semaphore: false }).await; t.watch(p, e, fd, EpollChange::Add(Interest { events: epoll::IN, data: i })).await.unwrap(); }
    let mut seen = vec![]; for _ in 0..3 { seen.push(t.ask(p, Req::EpollWait { fd: e, most: 1, timeout_ms: None }).await.unwrap().events().unwrap()[0].1); } seen.sort(); assert_eq!(seen, [0, 1, 2]); });
t!(timers_are_read_like_files, |t| { let p = t.one().await; let fd = t.new_fd(p, Req::Timer { since_start: true }).await; let set = async |ms, absolute, interval_ms| t.ask(p, Req::TimerSet { fd, to: Some(TimerSetting { ms, absolute, interval_ms }) }).await.unwrap(); let read = async || u64::from_le_bytes(t.ask(p, Req::Read { fd, len: 8, at: None }).await.unwrap().data().unwrap().try_into().unwrap());
    let mut r = Box::pin(read()); assert!(blocked(&mut r).await); set(20.0, false, 0.0).await; assert_eq!(r.await, 1); assert!(!t.ready(p, fd, Want::Read).await, "once"); set(1.0, false, 5.0).await; tokio::time::sleep(std::time::Duration::from_millis(30)).await; assert!(read().await >= 5); assert_eq!(read().await, 1, "and again");
    set(0.0, false, 0.0).await; assert_eq!(t.ask(p, Req::TimerSet { fd, to: None }).await, Ok(Val::Span(0.0, 0.0))); assert!(!t.ready(p, fd, Want::Read).await); set(0.001, true, 0.0).await; assert!(t.ready(p, fd, Want::Read).await, "long ago"); assert_eq!(t.ask(p, Req::Read { fd, len: 4, at: None }).await.unwrap_err().code, Code::EINVAL); });
t!(signals_are_read_like_files, |t| { let p = t.one().await; t.ask(p, Req::Signals { set: Some((0, 0, Signal::Usr1.bit())) }).await.unwrap(); let fd = t.new_fd(p, Req::SignalFd { fd: None, set: Signal::Usr1.bit() }).await; assert!(!t.ready(p, fd, Want::Read).await); let read = t.ask(p, Req::Read { fd, len: 256, at: None }); let mut read = Box::pin(read); assert!(blocked(&mut read).await);
    t.ask(p, Req::Kill { pid: p, signal: Signal::Usr1 }).await.unwrap(); let b = read.await.unwrap().data().unwrap(); assert_eq!((b.len(), b[0], b[12]), (128, 10, p as u8)); assert_eq!(t.ask(p, Req::SignalsPending).await, Ok(Val::Num(0))); });
t!(writing_quietly_sends_no_signal, |t| { let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap(); let Val::Fds(a, b) = t.ask(p, Req::SocketPair).await.unwrap() else { panic!() }; t.ask(p, Req::Close { fd: b }).await.unwrap(); assert_eq!(t.ask(p, Req::WriteQuietly { fd: a, data: b"x".to_vec() }).await.unwrap_err().code, Code::EPIPE); t.ask(p, Req::Getpid).await.unwrap(); });
t!(names_can_stand_beside_the_file_system, |t| { let p = t.one().await; let l = t.listening(p, "@some:0", 1).await; assert_eq!(t.name(p, l, false).await.unwrap(), "@some:0"); let c = t.socket(p).await; t.connect(p, c, "@some:0").await.unwrap(); let d = t.socket(p).await; assert_eq!(t.connect(p, d, "@other").await.unwrap_err().code, Code::ECONNREFUSED); });
t!(one_waiting_request_can_be_interrupted, |t| { let p = t.one().await; let Val::Fds(r, w) = t.ask(p, Req::Pipe).await.unwrap() else { panic!() }; let keyed = |key, req| t.ask(p, Req::Keyed { key, req: Box::new(req) }); let read = || Req::Read { fd: r, len: 9, at: None };
    let (mut a, mut b) = (Box::pin(keyed(1, read())), Box::pin(keyed(2, Req::Poll { subs: vec![], timeout_ms: None }))); assert!(blocked(&mut a).await && blocked(&mut b).await); t.ask(p, Req::Interrupt { key: 2 }).await.unwrap(); assert_eq!(b.await.unwrap_err().code, Code::EINTR); assert!(blocked(&mut a).await, "only that one");
    t.ask(p, Req::Interrupt { key: 1 }).await.unwrap(); assert_eq!(a.await.unwrap_err().code, Code::EINTR); t.ask(p, Req::Interrupt { key: 1 }).await.unwrap(); t.send(p, w, "x").await.unwrap(); assert_eq!(keyed(1, read()).await.unwrap().data().unwrap(), b"x", "one that is over changes nothing"); });
// As Linux 7 answers, which was asked with the same steps.
t!(a_connection_is_made_while_the_program_goes_on, |t| { let p = t.one().await; let quick = async || { let s = t.socket(p).await; t.ask(p, Req::SetFdFlags { fd: s, append: false, nonblock: true }).await.unwrap(); s };
    let why = async |s: Fd| t.ask(p, Req::SocketError { fd: s }).await.unwrap().num().unwrap();
    let l = t.listening(p, "127.0.0.1:9", 1).await; let c = quick().await; err!(t.connect(p, c, "127.0.0.1:9"), EINPROGRESS); assert!(t.ready(p, c, Want::Write).await); assert!(!t.ready(p, c, Want::Read).await); assert_eq!(why(c).await, 0);
    t.connect(p, c, "127.0.0.1:9").await.unwrap(); err!(t.connect(p, c, "127.0.0.1:9"), EISCONN); assert_eq!(t.name(p, c, true).await.unwrap(), "127.0.0.1:9");
    // The queue is full: it goes on once there is room.
    let d = quick().await; err!(t.connect(p, d, "127.0.0.1:9"), EINPROGRESS); err!(t.connect(p, d, "127.0.0.1:9"), EALREADY); assert!(!t.ready(p, d, Want::Write).await && !t.ready(p, d, Want::Read).await);
    err!(t.name(p, d, true), ENOTCONN); err!(t.recv(p, d), EAGAIN); err!(t.ask(p, Req::Write { fd: d, data: vec![1], at: None }), EAGAIN); err!(t.ask(p, Req::Listen { fd: d, backlog: 1 }), EINVAL);
    t.accept(p, l).await.unwrap(); tokio::time::sleep(std::time::Duration::from_millis(5)).await; assert!(t.ready(p, d, Want::Write).await); t.accept(p, l).await.unwrap();
    // Nobody listens.
    let e = quick().await; err!(t.connect(p, e, "127.0.0.1:10"), EINPROGRESS); assert!(t.ready(p, e, Want::Write).await && t.ready(p, e, Want::Read).await); assert_eq!((why(e).await, why(e).await), (Code::ECONNREFUSED as u64, 0));
    let f = quick().await; err!(t.connect(p, f, "127.0.0.1:10"), EINPROGRESS); err!(t.connect(p, f, "127.0.0.1:9"), ECONNREFUSED); err!(t.connect(p, f, "127.0.0.1:9"), EINPROGRESS); t.accept(p, l).await.unwrap();
    let g = quick().await; err!(t.connect(p, g, "127.0.0.1:10"), EINPROGRESS); err!(t.recv(p, g), ECONNREFUSED); assert_eq!(why(g).await, 0);
    // Paths are found or not at once.
    let h = quick().await; err!(t.connect(p, h, "/tmp/nobody"), ENOENT); let u = t.listening(p, "/tmp/s", 1).await; let i = quick().await; t.connect(p, i, "/tmp/s").await.unwrap(); t.accept(p, u).await.unwrap(); });
t!(datagrams_go_by_path_too, |t| { let new = async || t.c(Req::Datagram { unnamed: String::new() }).await.unwrap().num().unwrap() as Fd; let (a, b, c) = (new().await, new().await, new().await);
    t.c(Req::Bind { fd: a, name: "/tmp/a".into() }).await.unwrap(); err!(t.c(Req::Bind { fd: b, name: "/tmp/a".into() }), EADDRINUSE);
    let to = |fd, to: &str, data: &[u8]| t.c(Req::SendTo { fd, to: Some(to.into()), data: data.to_vec() }); to(b, "/tmp/a", b"one").await.unwrap(); t.c(Req::Bind { fd: c, name: "@c".into() }).await.unwrap(); to(c, "/tmp/a", b"two").await.unwrap();
    let got = async |fd| match t.c(Req::ReceiveFrom { fd, len: 99, peek: false }).await.unwrap() { Val::Received { data, from } => (data, from), v => panic!("{v:?}") };
    assert_eq!(got(a).await, (b"one".to_vec(), String::new())); assert_eq!(got(a).await, (b"two".to_vec(), "@c".into())); err!(to(a, "/tmp/none", b"x"), ECONNREFUSED); err!(t.c(Req::Connect { fd: b, name: "/tmp/none".into() }), ECONNREFUSED);
    // Nothing is lost: who sends waits for room.
    t.c(Req::Connect { fd: b, name: "/tmp/a".into() }).await.unwrap(); let send = |i: u32| t.c(Req::Write { fd: b, data: i.to_le_bytes().to_vec(), at: None }); let mut n = 0u32; while !blocked(&mut Box::pin(send(n))).await { n += 1; assert!(n < 5000); }
    let mut next = Box::pin(send(n)); assert!(blocked(&mut next).await); assert_eq!(got(a).await.0, 0u32.to_le_bytes()); next.await.unwrap(); for i in 1..=n { assert_eq!(got(a).await.0, i.to_le_bytes()); }
    t.c(Req::SetFdFlags { fd: b, append: false, nonblock: true }).await.unwrap(); for i in 0..n { send(i).await.unwrap(); } err!(send(n), EAGAIN); });
t!(descriptors_travel_with_the_bytes_that_they_were_sent_with, |t| { let (p, q) = (t.one().await, t.one().await); let Val::Fds(a, b) = t.ask(p, Req::SocketPair).await.unwrap() else { panic!() }; let Val::Fds(r, w) = t.ask(p, Req::Pipe).await.unwrap() else { panic!() };
    let pass = |data: &str, fds: &[Fd]| t.ask(p, Req::Pass { fd: a, to: None, data: data.into(), fds: fds.to_vec(), quiet: false }); let take = async |len, most| match t.ask(p, Req::ReceiveWith { fd: b, len, most, cloexec: true }).await.unwrap() { Val::Passed { data, fds, lost, .. } => (String::from_utf8(data).unwrap(), fds, lost), v => panic!("{v:?}") };
    err!(pass("x", &[99]), EBADF); err!(t.ask(p, Req::Pass { fd: r, to: None, data: vec![1], fds: vec![], quiet: false }), ENOTSOCK); t.send(p, a, "before ").await.unwrap(); pass("with", &[w]).await.unwrap(); pass("more", &[w, w]).await.unwrap(); t.ask(p, Req::Close { fd: w }).await.unwrap();
    let (data, fds, lost) = take(99, 9).await; assert_eq!((data.as_str(), fds.len(), lost), ("before with", 1, false)); t.send(p, fds[0], "through it").await.unwrap(); assert_eq!(t.recv(p, r).await.unwrap(), "through it"); t.ask(p, Req::Close { fd: fds[0] }).await.unwrap();
    // The last ones go unread, and with them the pipe's last writer.
    assert_eq!(t.recv(p, b).await.unwrap(), "more"); assert_eq!(t.recv(p, r).await.unwrap(), ""); let _ = q; });
t!(addresses_that_do_not_meet_share_a_port, |t| { let p = t.one().await; let bound = async |name: &str| { let fd = t.socket(p).await; t.ask(p, Req::Bind { fd, name: name.into() }).await.map(|_| fd) }; let to = async |name: &str| { let fd = t.socket(p).await; t.ask(p, Req::Connect { fd, name: name.into() }).await.map(drop) };
    let four = t.listening(p, "127.0.0.1:80", 5).await; err!(to("[::1]:80"), ECONNREFUSED); err!(to("127.0.0.2:80"), ECONNREFUSED); err!(bound("[::]:80"), EADDRINUSE); err!(bound("0.0.0.0:80"), EADDRINUSE); err!(bound("[::ffff:127.0.0.1]:80"), EADDRINUSE);
    let six = bound("[::1]:80").await.unwrap(); t.ask(p, Req::Listen { fd: six, backlog: 5 }).await.unwrap(); bound("127.0.0.2:80").await.unwrap(); to("[::1]:80").await.unwrap(); t.accept(p, six).await.unwrap(); to("0.0.0.0:80").await.unwrap(); t.accept(p, four).await.unwrap(); });
t!(a_connection_can_be_cut_off, |t| { let p = t.one().await; let l = t.listening(p, "127.0.0.1:81", 5).await; let ends = async || { let a = t.socket(p).await; t.ask(p, Req::Connect { fd: a, name: "127.0.0.1:81".into() }).await.unwrap(); (a, t.accept(p, l).await.unwrap()) }; let read = async |fd| t.ask(p, Req::Read { fd, len: 9, at: None }).await; let write = async |fd| t.ask(p, Req::WriteQuietly { fd, data: b"x".to_vec() }).await; let close = async |fd| { t.ask(p, Req::Close { fd }).await.unwrap(); };
    let (a, b) = ends().await; write(b).await.unwrap(); t.ask(p, Req::Cuts { fd: b, on: true }).await.unwrap(); close(b).await; assert_eq!(t.ask(p, Req::Poll { subs: vec![(a, Want::Read)], timeout_ms: Some(1.0) }).await, Ok(Val::Ready(vec![usi::FAILED | usi::SILENT | usi::CUT])));
    assert_eq!(read(a).await, Ok(Val::Data(b"x".to_vec())), "what had arrived is still there"); err!(read(a), ECONNRESET); assert_eq!(read(a).await, Ok(Val::Data(vec![])), "it is told once"); err!(write(a), EPIPE);
    let (a, b) = ends().await; write(a).await.unwrap(); close(b).await; err!(write(a), ECONNRESET); err!(write(a), EPIPE);
    let (a, b) = ends().await; close(b).await; assert_eq!(read(a).await, Ok(Val::Data(vec![])), "an ordinary end"); });
t!(priorities_only_get_worse, |t| { let (p, q) = (t.one().await, t.one().await); let ask = async |who, to| t.ask(p, Req::Priority { which: 0, who, to }).await; assert_eq!(ask(0, None).await, Ok(Val::Num(20))); assert_eq!(ask(0, Some(5)).await, Ok(Val::Num(15))); err!(ask(p, Some(4)), EACCES); assert_eq!(ask(q, None).await, Ok(Val::Num(20)), "another process has its own"); assert_eq!(ask(p, Some(99)).await, Ok(Val::Num(1))); err!(ask(9999, None), ESRCH); err!(t.ask(p, Req::Priority { which: 9, who: 0, to: None }), EINVAL); });
