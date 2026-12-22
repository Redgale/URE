//! A client against what servers of each version send.
use wisp::{Client, Event, Kind, Version};

fn packet(kind: u8, id: u32, body: &[u8]) -> Vec<u8> { [&[kind][..], &id.to_le_bytes(), body].concat() }
fn frame(kind: u8, id: u32, body: &[u8]) -> Vec<u8> { [&[kind][..], &id.to_le_bytes(), &(body.len() as u32).to_le_bytes(), body].concat() }
fn hello(window: u32) -> Vec<u8> { frame(5, 0, &[&[3, 0][..], &65536u32.to_le_bytes(), &window.to_le_bytes()].concat()) }
fn one(credit: u32) -> Client { let mut c = Client::new(); assert_eq!(c.receive(&packet(3, 0, &credit.to_le_bytes())), [Event::Ready(Version::One)]); c }

#[test] fn version_1_opens_sends_and_closes() {
    let mut c = Client::new();
    // What is asked before the server speaks waits for it.
    let id = c.open(Kind::Tcp, "example.com", 443);
    c.send(id, b"hi".to_vec());
    assert!(c.outgoing().is_empty());
    assert_eq!(c.receive(&packet(3, 0, &128u32.to_le_bytes())), [Event::Ready(Version::One)]);
    assert_eq!(c.outgoing(), [packet(1, id, b"\x01\xbb\x01example.com"), packet(2, id, b"hi")]);
    assert_eq!(c.receive(&packet(2, id, b"there")), [Event::Data(id, b"there".to_vec())]);
    assert_eq!(c.receive(&packet(4, id, &[0x44])), [Event::Closed(id, 0x44)]);
    // Neither side knows the stream any more.
    assert_eq!(c.receive(&packet(2, id, b"late")), []);
    c.send(id, b"x".to_vec());
    assert!(c.outgoing().is_empty());
    let next = c.open(Kind::Udp, "1.1.1.1", 53);
    assert_ne!(next, id);
    c.close(next);
    assert_eq!(c.outgoing(), [packet(1, next, b"\x02\x35\x001.1.1.1"), packet(4, next, &[2])]);
}
#[test] fn version_1_counts_packets() {
    let mut c = one(2);
    let id = c.open(Kind::Tcp, "a", 1);
    for b in [b"1", b"2", b"3"] { c.send(id, b.to_vec()); }
    assert_eq!(c.outgoing().len(), 3, "CONNECT and two packets");
    assert_eq!(c.waiting(id), 1);
    assert_eq!(c.receive(&packet(3, id, &2u32.to_le_bytes())), [Event::Sent(id)]);
    assert_eq!((c.outgoing(), c.waiting(id)), (vec![packet(2, id, b"3")], 0));
    // Closing lets what waits go first.
    for b in [b"4", b"5"] { c.send(id, b.to_vec()); }
    c.finish(id);
    assert_eq!(c.outgoing(), [packet(2, id, b"4")]);
    c.receive(&packet(3, id, &2u32.to_le_bytes()));
    assert_eq!(c.outgoing(), [packet(2, id, b"5")], "version 1 cannot end one direction, so the stream stays open for the answer");
    // Datagrams are not counted.
    let u = c.open(Kind::Udp, "a", 1);
    for _ in 0..5 { c.send(u, b"d".to_vec()); }
    assert_eq!(c.outgoing().len(), 6);
}
#[test] fn version_2_introduces_itself_and_waits() {
    let mut c = Client::new();
    let id = c.open(Kind::Tcp, "a", 80);
    // Version 2.0 with UDP, a greeting, and confirmations.
    let info = packet(5, 0, &[&[2, 0][..], &[1, 0, 0, 0, 0], &[4, 2, 0, 0, 0], b"hi", &[5, 0, 0, 0, 0]].concat());
    assert_eq!(c.receive(&info), []);
    assert_eq!(c.outgoing(), [packet(5, 0, &[2, 0, 1, 0, 0, 0, 0, 5, 0, 0, 0, 0])]);
    assert_eq!(c.receive(&packet(3, 0, &9u32.to_le_bytes())), [Event::Ready(Version::Two)]);
    assert_eq!(c.outgoing(), [packet(1, id, b"\x01\x50\0a")]);
    assert!(c.confirms());
    assert_eq!(c.receive(&packet(3, id, &9u32.to_le_bytes())), [Event::Opened(id)]);
    assert_eq!(c.receive(&packet(3, id, &9u32.to_le_bytes())), []);
    // Everything ends with the connection.
    assert_eq!(c.receive(&packet(4, 0, &[0xc2])), [Event::Down(0xc2)]);
}
#[test] fn wispx_puts_many_frames_in_a_message() {
    let mut c = Client::new();
    let (a, b) = (c.open(Kind::Tcp, "a", 1), c.open(Kind::Tcp, "b", 2));
    c.send(a, b"early".to_vec());
    assert_eq!(c.receive(&hello(65536)), [Event::Ready(Version::X)]);
    let out = c.outgoing();
    assert_eq!(out.len(), 1);
    let own = [&[3u8, 0][..], &(1u32 << 20).to_le_bytes(), &wisp::WINDOW.to_le_bytes(), &[1, 0, 0, 0, 0]].concat();
    assert_eq!(out[0], [frame(5, 0, &own), frame(1, a, b"\x01\x01\0a"), frame(1, b, b"\x01\x02\0b"), frame(2, a, b"early")].concat());
    let both = [frame(2, a, b"one"), frame(0x77, a, b"unknown"), frame(2, b, b"two"), frame(6, a, b"")].concat();
    assert_eq!(c.receive(&both), [Event::Data(a, b"one".to_vec()), Event::Data(b, b"two".to_vec()), Event::End(a)]);
    // The other direction goes on until it ends too.
    c.send(a, b"more".to_vec()); c.finish(a);
    assert_eq!(c.outgoing(), [[frame(2, a, b"more"), frame(6, a, b"")].concat()]);
    c.send(a, b"never".to_vec());
    assert!(c.outgoing().is_empty());
    // A message that its frames do not fill is an error.
    assert_eq!(c.receive(&frame(2, b, b"cut")[..10]), [Event::Down(5)]);
}
#[test] fn wispx_counts_bytes_both_ways() {
    let mut c = Client::new();
    c.receive(&hello(65536));
    let id = c.open(Kind::Tcp, "a", 1);
    c.send(id, vec![7; 100_000]);
    let sent: usize = c.outgoing().iter().map(|m| { assert!(m.len() <= 65536); m.iter().filter(|b| **b == 7).count() }).sum();
    assert_eq!((sent, c.waiting(id)), (65536, 100_000 - 65536));
    assert_eq!(c.receive(&frame(3, id, &40_000u32.to_le_bytes())), [Event::Sent(id)]);
    assert_eq!(c.waiting(id), 0);
    c.outgoing();
    // Credit returns when the program has read, a quarter of the window at a time.
    c.receive(&frame(2, id, &vec![1; 50_000]));
    c.read(id, 10);
    assert!(c.outgoing().is_empty());
    c.read(id, wisp::WINDOW / 4);
    assert_eq!(c.outgoing(), [frame(3, id, &(wisp::WINDOW / 4 + 10).to_le_bytes())]);
}
#[test] fn more_than_was_allowed_closes_the_stream() {
    let mut c = Client::new();
    c.receive(&hello(65536));
    let id = c.open(Kind::Tcp, "a", 1);
    c.outgoing();
    let mut got = vec![];
    for _ in 0..=wisp::WINDOW / 65536 { got = c.receive(&frame(2, id, &vec![0; 65536])); }
    assert_eq!(got, [Event::Closed(id, 5)]);
    assert_eq!(c.outgoing(), [frame(4, id, &[5])]);
}
#[test] fn nonsense_does_no_harm() {
    for bad in [&[][..], &[2], &[3, 0, 0, 0, 0], &[9, 9, 9, 9, 9, 9], &[5, 0, 0, 0, 0, 2]] { assert_eq!(Client::new().receive(bad), [Event::Down(5)], "{bad:?}"); }
    let mut c = one(1);
    assert_eq!(c.receive(&[2, 1]), [Event::Down(5)]);
    let mut c = one(1);
    assert_eq!(c.receive(&packet(3, 77, &1u32.to_le_bytes())), []);
}
