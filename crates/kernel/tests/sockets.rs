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
    let f = t.socket(p).await; t.connect(p, f, "127.0.0.1:9").await.unwrap(); t.ask(p, Req::Close { fd: l }).await.unwrap(); assert_eq!(t.recv(p, f).await.unwrap(), "", "nobody will accept it"); });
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
