//! Connections to the outside, through a wisp server that the test plays (ADR 0033).
mod common;
use common::*;
use kernel::Network;
use usi::*;

fn packet(kind: u8, id: u32, body: &[u8]) -> Vec<u8> { [&[kind][..], &id.to_le_bytes(), body].concat() }
impl T {
    /// The server says this on the latest connection.
    async fn say(&self, m: Network) { let tell = self.h.links.borrow().last().unwrap().2.clone(); tell(m); self.settle().await; }
    async fn packet(&self, kind: u8, id: u32, body: &[u8]) { self.say(Network::Message(packet(kind, id, body))).await; }
    /// What programs do in the background has been done.
    async fn settle(&self) { for _ in 0..20 { tokio::time::sleep(std::time::Duration::from_millis(1)).await; } }
    /// Without the messages that only shake answers loose.
    fn asked(&self) -> Vec<Vec<u8>> { let mut m = self.sent(); m.retain(|m| *m != packet(4, u32::MAX, &[2])); m }
    fn sent(&self) -> Vec<Vec<u8>> { std::mem::take(&mut *self.h.sent.borrow_mut()) }
    async fn tcp(&self) -> Fd { self.c(Req::Socket { unnamed: "0.0.0.0:0".into() }).await.unwrap().num().unwrap() as Fd }
    /// A connection to 93.184.215.14:80 over wisp 1.
    async fn connected(&self) -> Fd {
        let s = self.tcp().await;
        let mut c = Box::pin(self.c(Req::Connect { fd: s, name: "93.184.215.14:80".into() }));
        assert!(blocked(&mut c).await, "it waits for the server");
        self.packet(3, 0, &100u32.to_le_bytes()).await;
        c.await.unwrap();
        assert_eq!(self.sent(), [packet(1, 1, b"\x01\x50\x0093.184.215.14")]);
        s
    }
    async fn write(&self, fd: Fd, b: &[u8]) -> Result<u64> { self.c(Req::Write { fd, data: b.to_vec(), at: None }).await?.num() }
}

t!(a_program_talks_to_the_outside, |t| {
    assert!(t.h.links.borrow().is_empty(), "nothing is opened before a program asks");
    let s = t.connected().await;
    assert_eq!((t.h.links.borrow()[0].0.as_str(), t.h.links.borrow()[0].1.clone()), ("wss://anura.pro/", strs(&["wispx"])));
    t.write(s, b"GET").await.unwrap(); t.settle().await;
    assert_eq!(t.sent(), [packet(2, 1, b"GET")]);
    t.packet(2, 1, b"200 ").await; t.packet(2, 1, b"OK").await;
    assert_eq!(t.read(s, 100, None).await.unwrap(), b"200 OK");
    assert_eq!(t.c(Req::SocketName { fd: s, peer: true }).await.unwrap().text().unwrap(), "93.184.215.14:80");
    assert!(t.c(Req::SocketName { fd: s, peer: false }).await.unwrap().text().unwrap().starts_with("10.0.2.15:"));
    // What came before the end is still read.
    t.packet(2, 1, b"bye").await; t.packet(4, 1, &[2]).await;
    assert_eq!(t.read(s, 100, None).await.unwrap(), b"bye");
    assert_eq!(t.read(s, 100, None).await.unwrap(), b"");
    // A second program uses the same connection.
    let b = t.tcp().await;
    t.c(Req::Connect { fd: b, name: "[::ffff:1.2.3.4]:443".into() }).await.unwrap();
    assert_eq!((t.sent(), t.h.links.borrow().len()), (vec![packet(1, 2, b"\x01\xbb\x011.2.3.4")], 1));
    // Closing it tells the server, once what was written has gone.
    t.write(b, b"last").await.unwrap(); t.c(Req::Close { fd: b }).await.unwrap(); t.settle().await;
    assert_eq!(t.sent(), [packet(2, 2, b"last")]);
    tokio::time::sleep(std::time::Duration::from_millis(2100)).await;
    assert_eq!(t.sent(), [packet(4, 2, &[2])]);
});
t!(much_that_arrives_waits_for_the_program, |t| {
    let s = t.connected().await;
    for i in 0..40u8 { t.packet(2, 1, &[i; 16384]).await; }
    t.packet(4, 1, &[2]).await;
    let mut all = vec![];
    loop { let b = t.read(s, 1 << 20, None).await.unwrap(); if b.is_empty() { break; } all.extend(b); t.settle().await; }
    assert_eq!(all.len(), 40 * 16384);
    assert!(all.chunks(16384).enumerate().all(|(i, c)| c.iter().all(|b| *b == i as u8)));
});
t!(failures_reach_the_program, |t| {
    for (why, code) in [(0x44, Code::ECONNREFUSED), (0x42, Code::EHOSTUNREACH), (0x43, Code::ETIMEDOUT), (3, Code::ECONNRESET)] {
        let s = t.tcp().await;
        let mut c = Box::pin(t.c(Req::Connect { fd: s, name: "9.9.9.9:1".into() }));
        if t.h.links.borrow().is_empty() { assert!(blocked(&mut c).await); t.packet(3, 0, &9u32.to_le_bytes()).await; }
        c.await.unwrap();
        let id = u32::from_le_bytes(t.sent().last().unwrap()[1..5].try_into().unwrap());
        t.packet(4, id, &[why]).await;
        assert_eq!(t.read(s, 1, None).await.unwrap_err().code, code);
        assert_eq!(t.read(s, 1, None).await.unwrap(), b"", "it is told once");
        err!(t.write(s, b"x"), EPIPE);
    }
    // The connection to the server breaks: every stream does, and the next program gets a new one.
    let s = t.tcp().await;
    t.c(Req::Connect { fd: s, name: "9.9.9.9:1".into() }).await.unwrap();
    t.say(Network::Closed).await;
    err!(t.read(s, 1, None), ECONNRESET);
    let s = t.tcp().await;
    let mut c = Box::pin(t.c(Req::Connect { fd: s, name: "9.9.9.9:1".into() }));
    assert!(blocked(&mut c).await);
    assert_eq!(t.h.links.borrow().len(), 2);
    // No server there, with and without the offer.
    t.say(Network::Closed).await;
    assert_eq!((t.h.links.borrow().len(), t.h.links.borrow()[2].1.len()), (3, 0));
    t.say(Network::Closed).await;
    assert_eq!(c.await.unwrap_err().code, Code::ENETUNREACH);
});
t!(a_server_that_refuses_the_offer_is_asked_without_it, |t| {
    let s = t.tcp().await;
    let mut c = Box::pin(t.c(Req::Connect { fd: s, name: "9.9.9.9:1".into() }));
    assert!(blocked(&mut c).await);
    t.say(Network::Closed).await;
    t.packet(3, 0, &9u32.to_le_bytes()).await;
    c.await.unwrap();
    // The next time it is not offered.
    t.say(Network::Closed).await;
    let s = t.tcp().await;
    let mut c = Box::pin(t.c(Req::Connect { fd: s, name: "9.9.9.9:1".into() }));
    assert!(blocked(&mut c).await);
    assert_eq!((t.h.links.borrow().len(), t.h.links.borrow()[2].1.len()), (3, 0));
});
t!(datagrams_go_out_and_come_back, |t| {
    let d = t.c(Req::Datagram { unnamed: "0.0.0.0:0".into() }).await.unwrap().num().unwrap() as Fd;
    let mut c = Box::pin(t.c(Req::SendTo { fd: d, to: Some("1.1.1.1:53".into()), data: b"who".to_vec() }));
    assert!(blocked(&mut c).await); t.packet(3, 0, &9u32.to_le_bytes()).await; c.await.unwrap();
    t.c(Req::SendTo { fd: d, to: Some("1.1.1.1:53".into()), data: b"what".to_vec() }).await.unwrap();
    assert_eq!(t.asked(), [packet(1, 1, b"\x02\x35\x001.1.1.1"), packet(2, 1, b"who"), packet(2, 1, b"what")]);
    t.packet(2, 1, b"me").await;
    assert_eq!(t.c(Req::ReceiveFrom { fd: d, len: 100, peek: false }).await.unwrap(), Val::Received { data: b"me".to_vec(), from: "1.1.1.1:53".into() });
    // Connected, it needs no address.
    let e = t.c(Req::Datagram { unnamed: "0.0.0.0:0".into() }).await.unwrap().num().unwrap() as Fd;
    t.c(Req::Connect { fd: e, name: "8.8.8.8:53".into() }).await.unwrap();
    t.write(e, b"x").await.unwrap();
    assert_eq!(t.asked(), [packet(1, 2, b"\x02\x35\x008.8.8.8"), packet(2, 2, b"x")]);
    t.c(Req::Close { fd: e }).await.unwrap();
    assert_eq!(t.asked(), [packet(4, 2, &[2])]);
});
t!(the_server_is_the_users_choice, |t| {
    t.c(Req::Mkdir { at: "/etc".into() }).await.unwrap();
    t.file("/etc/wisp.conf", b"# mine\nws://localhost:4000/\n").await;
    let s = t.tcp().await;
    let mut c = Box::pin(t.c(Req::Connect { fd: s, name: "9.9.9.9:1".into() }));
    assert!(blocked(&mut c).await);
    assert_eq!(t.h.links.borrow()[0].0, "ws://localhost:4000/");
    drop(c);
    // A new choice counts from the next connection on, and ends the old one.
    t.file("/etc/wisp.conf", b"off\n").await;
    let s = t.tcp().await;
    err!(t.c(Req::Connect { fd: s, name: "9.9.9.9:1".into() }), ENETUNREACH);
    assert_eq!(t.h.links.borrow().len(), 1);
});
t!(what_stays_inside, |t| {
    // This computer's own addresses never leave it, and there is no way out for IPv6.
    for a in ["127.0.0.1:9", "127.8.8.8:9", "[::1]:9", "0.0.0.0:9", "10.0.2.15:9", "[::ffff:127.0.0.1]:9"] { let s = t.tcp().await; err!(t.c(Req::Connect { fd: s, name: a.into() }), ECONNREFUSED); }
    let s = t.tcp().await;
    err!(t.c(Req::Connect { fd: s, name: "[2606:4700::1111]:443".into() }), ENETUNREACH);
    // A confined program has no network.
    let c = t.spawn(&["/bin/cat"], |a| a.grants = Some(vec![Grant::rw("/tmp"), Grant { path: "/usr".into(), access: Access::ReadOnly }])).await.unwrap();
    let s = t.k.call(c, Req::Socket { unnamed: "0.0.0.0:0".into() }).await.unwrap().num().unwrap() as Fd;
    err!(t.k.call(c, Req::Connect { fd: s, name: "9.9.9.9:1".into() }), EACCES);
    assert!(t.h.links.borrow().is_empty());
});
t!(answers_that_the_server_holds_back_are_shaken_loose, |t| {
    // Servers of wisp 1, wss://anura.pro among them, send an answer to a datagram only when the next message comes.
    let d = t.c(Req::Datagram { unnamed: "0.0.0.0:0".into() }).await.unwrap().num().unwrap() as Fd;
    let mut c = Box::pin(t.c(Req::SendTo { fd: d, to: Some("1.1.1.1:53".into()), data: b"q".to_vec() }));
    assert!(blocked(&mut c).await); t.packet(3, 0, &9u32.to_le_bytes()).await; c.await.unwrap();
    assert_eq!(t.sent(), [packet(1, 1, b"\x02\x35\x001.1.1.1"), packet(2, 1, b"q")]);
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    // The end of a stream that never was: nothing happens but that a message comes.
    assert_eq!(t.sent(), vec![packet(4, u32::MAX, &[2]); 2]);
    // When nothing comes for long, it stops.
    tokio::time::sleep(std::time::Duration::from_millis(2700)).await;
    let n = t.sent().len(); assert!((3..10).contains(&n), "{n}");
    tokio::time::sleep(std::time::Duration::from_millis(1000)).await;
    assert!(t.sent().is_empty());
});
t!(a_program_that_does_not_wait_learns_later_whether_it_is_connected, |t| {
    let quick = async || { let s = t.tcp().await; t.c(Req::SetFdFlags { fd: s, append: false, nonblock: true }).await.unwrap(); s };
    let ready = async |fd: Fd, w: Want| !t.c(Req::Poll { subs: vec![(fd, w)], timeout_ms: Some(0.0) }).await.unwrap().ready().unwrap().is_empty();
    let to = |fd: Fd| t.c(Req::Connect { fd, name: "9.9.9.9:1".into() });
    let s = quick().await;
    err!(to(s), EINPROGRESS); err!(to(s), EALREADY); assert!(!ready(s, Want::Write).await);
    // It is closed before anything came of it; another goes on.
    let gone = quick().await; err!(to(gone), EINPROGRESS); t.settle().await; t.c(Req::Close { fd: gone }).await.unwrap();
    let mut wait = Box::pin(t.c(Req::Poll { subs: vec![(s, Want::Write)], timeout_ms: None }));
    assert!(blocked(&mut wait).await);
    t.packet(3, 0, &9u32.to_le_bytes()).await;
    wait.await.unwrap();
    assert_eq!(t.c(Req::SocketError { fd: s }).await.unwrap().num().unwrap(), 0);
    to(s).await.unwrap(); err!(to(s), EISCONN);
    t.write(s, b"hello").await.unwrap(); t.settle().await;
    assert!(t.asked().iter().any(|m| m[0] == 2 && m.ends_with(b"hello")));
    // No way to the server any more.
    t.say(Network::Closed).await;
    let s = quick().await; err!(to(s), EINPROGRESS); t.settle().await;
    t.say(Network::Closed).await; t.say(Network::Closed).await;
    assert!(ready(s, Want::Write).await);
    assert_eq!(t.c(Req::SocketError { fd: s }).await.unwrap().num().unwrap(), Code::ENETUNREACH as u64);
});
