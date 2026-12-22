//! The wisp protocols as a client: wisp 1 and 2 (<https://github.com/MercuryWorkshop/wisp-protocol>) and WispX, version 3
//! (<https://github.com/Redgale/WispX-Protocol>). Written from their descriptions. Bytes in, events and bytes out; it opens nothing itself.
use std::collections::{BTreeMap, VecDeque};

/// How much a server may send on a stream of WispX before the program reads.
pub const WINDOW: u32 = 1 << 20;
/// The largest message of WispX that this side takes.
const MESSAGE: u32 = 1 << 20;
/// The largest that this side sends, which every server takes.
const SENT: usize = 65536;
/// Wisp 1 and 2 count packets, so they should not be small, and some servers take no large ones.
const PACKET: usize = 16384;
/// Reasons for closing.
pub const VOLUNTARY: u8 = 2;
pub const PROTOCOL: u8 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Version { One, Two, X }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Tcp = 1, Udp = 2 }
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Streams can be used from now on; what was asked before is on its way.
    Ready(Version),
    /// The server has reached the other end. Only where `Client::confirms`.
    Opened(u32),
    Data(u32, Vec<u8>),
    /// Something that waited to be sent has been.
    Sent(u32),
    /// The other end sends no more, but still listens.
    End(u32),
    Closed(u32, u8),
    /// The connection to the server is of no more use.
    Down(u8),
}
#[derive(Default)]
struct Stream {
    udp: bool, opened: bool, /** What may be sent: bytes for WispX, else packets. */ credit: u64, queue: VecDeque<Vec<u8>>, /** The program sends no more. */ finished: bool, /** And the server knows. */ told: bool,
    /** The other end sends no more. */ ended: bool, /** What the server may still send. */ window: u32, /** What the program has read since the server was told. */ read: u32,
}
#[derive(Default)]
pub struct Client { version: Option<Version>, /** Version 2: introduced, and waiting for the server's word. */ greeted: bool, confirms: bool, down: bool, next: u32, first_credit: u64, streams: BTreeMap<u32, Stream>, out: Vec<Vec<u8>>, /** CONNECT packets for when the server speaks. */ early: Vec<(u32, Vec<u8>)> }

fn number(b: &[u8]) -> Option<u32> { Some(u32::from_le_bytes(b.get(..4)?.try_into().ok()?)) }

impl Client {
    pub fn new() -> Client { Client { next: 1, ..Client::default() } }
    /// The server says when a stream has reached its other end.
    pub fn confirms(&self) -> bool { self.confirms }
    /// How many bytes wait for the server to allow them.
    pub fn waiting(&self, id: u32) -> usize { self.streams.get(&id).map_or(0, |s| s.queue.iter().map(Vec::len).sum()) }
    /// What to send to the server now, each a message.
    pub fn outgoing(&mut self) -> Vec<Vec<u8>> { std::mem::take(&mut self.out) }

    pub fn open(&mut self, kind: Kind, host: &str, port: u16) -> u32 {
        let id = self.next;
        self.next += 1;
        self.streams.insert(id, Stream { udp: kind == Kind::Udp, credit: self.first_credit, window: WINDOW, ..Stream::default() });
        let body = [&[kind as u8][..], &port.to_le_bytes(), host.as_bytes()].concat();
        if self.version.is_some() { self.put(1, id, &body); } else { self.early.push((id, body)); }
        id
    }
    pub fn send(&mut self, id: u32, data: Vec<u8>) {
        let Some(s) = self.streams.get_mut(&id).filter(|s| !s.finished && !data.is_empty()) else { return };
        s.queue.push_back(data);
        self.flush(id);
    }
    /// The program sends no more. Before WispX nobody can be told, so the stream stays until either side closes it.
    pub fn finish(&mut self, id: u32) { if let Some(s) = self.streams.get_mut(&id) { s.finished = true; self.flush(id); } }
    /// A message without effect, for servers that send some of what they have only when they hear something. WispX needs none.
    pub fn nudge(&mut self) { if matches!(self.version, Some(Version::One | Version::Two)) { self.end(u32::MAX, VOLUNTARY); } }
    pub fn close(&mut self, id: u32) { if self.streams.remove(&id).is_some() { self.end(id, VOLUNTARY); } }
    /// The program has taken this much of what arrived.
    pub fn read(&mut self, id: u32, bytes: u32) {
        let Some(s) = self.streams.get_mut(&id).filter(|s| !s.udp && !s.ended && self.version == Some(Version::X)) else { return };
        s.read += bytes;
        if s.read >= WINDOW / 4 { let n = std::mem::take(&mut s.read); s.window += n; self.put(3, id, &n.to_le_bytes()); }
    }

    fn end(&mut self, id: u32, why: u8) {
        if self.version.is_some() { self.put(4, id, &[why]); } else { self.early.retain(|(i, _)| *i != id); }
    }
    /// A packet of its own, or for WispX a frame at the end of the last message that has room.
    fn put(&mut self, kind: u8, id: u32, body: &[u8]) {
        if self.version != Some(Version::X) { self.out.push([&[kind][..], &id.to_le_bytes(), body].concat()); return; }
        let size = 9 + body.len();
        if self.out.last().is_none_or(|m| m.len() + size > SENT) { self.out.push(Vec::with_capacity(size)); }
        if let Some(m) = self.out.last_mut() { m.push(kind); m.extend(id.to_le_bytes()); m.extend((body.len() as u32).to_le_bytes()); m.extend(body); }
    }
    /// Sends as much as the server allows. True if something went that had waited.
    fn flush(&mut self, id: u32) -> bool {
        let (x, mut sent) = (self.version == Some(Version::X), false);
        if self.version.is_none() { return false; }
        while let Some(s) = self.streams.get_mut(&id) {
            let Some(first) = s.queue.front_mut() else { break };
            let most = if s.udp { first.len() } else if s.credit == 0 { break } else if x { (SENT - 9).min(s.credit as usize) } else { PACKET };
            let part = if first.len() > most { let rest = first.split_off(most); std::mem::replace(first, rest) } else { s.queue.pop_front().unwrap_or_default() };
            if !s.udp { s.credit -= if x { part.len() as u64 } else { 1 }; }
            self.put(2, id, &part);
            sent = true;
        }
        if x && let Some(s) = self.streams.get_mut(&id).filter(|s| s.finished && !s.told && !s.udp && s.queue.is_empty()) {
            s.told = true;
            let over = s.ended;
            self.put(6, id, &[]);
            if over { self.streams.remove(&id); }
        }
        sent
    }
    fn failed(&mut self, why: u8) -> Vec<Event> { self.down = true; self.streams.clear(); self.out.clear(); vec![Event::Down(why)] }
    fn ready(&mut self, v: Version, credit: u32) -> Event {
        (self.version, self.first_credit) = (Some(v), credit as u64);
        for s in self.streams.values_mut() { s.credit = credit as u64; }
        for (id, body) in std::mem::take(&mut self.early) { self.put(1, id, &body); }
        for id in self.streams.keys().copied().collect::<Vec<_>>() { self.flush(id); }
        Event::Ready(v)
    }

    /// Takes a message of the server.
    pub fn receive(&mut self, message: &[u8]) -> Vec<Event> {
        if self.down { return vec![]; }
        self.take(message).unwrap_or_else(|| self.failed(PROTOCOL))
    }
    /// None where the message breaks the protocol.
    fn take(&mut self, m: &[u8]) -> Option<Vec<Event>> {
        let (kind, id) = (*m.first()?, number(m.get(1..)?)?);
        match self.version {
            // The 3 of WispX's version is where wisp 2 has a 2, four bytes later.
            None if kind == 5 && id == 0 && m.get(9) == Some(&3) => self.hello(m),
            None if kind == 5 && id == 0 && m.get(5) == Some(&2) && !self.greeted => self.info(m.get(7..)?),
            None if kind == 3 && id == 0 => { let v = if self.greeted { Version::Two } else { Version::One }; let credit = number(&m[5..])?; Some(vec![self.ready(v, credit)]) }
            None if kind == 4 && id == 0 => { let why = *m.get(5)?; Some(self.failed(why)) }
            None => None,
            Some(Version::X) => {
                let (mut rest, mut events) = (m, vec![]);
                while !rest.is_empty() {
                    let (kind, id, len) = (rest[0], number(rest.get(1..)?)?, number(rest.get(5..)?)? as usize);
                    let body = rest.get(9..9usize.checked_add(len)?)?;
                    self.frame(kind, id, body, &mut events)?;
                    if self.down { break; }
                    rest = &rest[9 + len..];
                }
                Some(events)
            }
            Some(_) => { let mut events = vec![]; self.frame(kind, id, &m[5..], &mut events)?; Some(events) }
        }
    }
    fn hello(&mut self, m: &[u8]) -> Option<Vec<Event>> {
        let body = m.get(9..)?;
        if number(&m[5..])? as usize != body.len() { return None; }
        let window = number(body.get(6..)?)?;
        // This side's own comes first, and names UDP.
        self.version = Some(Version::X);
        self.put(5, 0, &[&[3, 0][..], &MESSAGE.to_le_bytes(), &WINDOW.to_le_bytes(), &[1, 0, 0, 0, 0]].concat());
        Some(vec![self.ready(Version::X, window)])
    }
    fn info(&mut self, mut extensions: &[u8]) -> Option<Vec<Event>> {
        while !extensions.is_empty() {
            let len = number(extensions.get(1..)?)? as usize;
            self.confirms |= extensions[0] == 5;
            extensions = extensions.get(5usize.checked_add(len)?..)?;
        }
        self.greeted = true;
        let own: &[u8] = if self.confirms { &[2, 0, 1, 0, 0, 0, 0, 5, 0, 0, 0, 0] } else { &[2, 0, 1, 0, 0, 0, 0] };
        self.put(5, 0, own);
        Some(vec![])
    }
    fn frame(&mut self, kind: u8, id: u32, body: &[u8], events: &mut Vec<Event>) -> Option<()> {
        if kind == 4 && id == 0 { let why = body.first().copied().unwrap_or(1); events.extend(self.failed(why)); return Some(()); }
        let x = self.version == Some(Version::X);
        let Some(s) = self.streams.get_mut(&id) else { return Some(()) };
        match kind {
            2 if s.ended => {}
            2 if x && !s.udp && body.len() > s.window as usize => { self.streams.remove(&id); self.end(id, PROTOCOL); events.push(Event::Closed(id, PROTOCOL)); }
            2 => {
                if x && !s.udp { s.window -= body.len() as u32; }
                if !body.is_empty() || s.udp { events.push(Event::Data(id, body.to_vec())); }
            }
            3 => {
                let n = number(body)? as u64;
                // WispX adds; before, the number is what the server has room for.
                s.credit = if x { s.credit.saturating_add(n) } else { n };
                if self.confirms && !s.opened { s.opened = true; events.push(Event::Opened(id)); }
                if self.flush(id) { events.push(Event::Sent(id)); }
            }
            4 => { let why = body.first().copied().unwrap_or(1); self.streams.remove(&id); events.push(Event::Closed(id, why)); }
            6 if x && !s.ended => { s.ended = true; let over = s.told; if over { self.streams.remove(&id); } events.push(Event::End(id)); }
            _ => {}
        }
        Some(())
    }
}
