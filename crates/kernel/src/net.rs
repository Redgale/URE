//! Connections to the outside, through a wisp server (ADR 0033). To programs they are the sockets they know: two pipes, or a queue of datagrams.
use crate::{Kernel, Pipe, Proc, socket::{Datagram, Socket}, wait::Waiters};
use futures::FutureExt;
use std::{cell::{Cell, RefCell}, collections::{BTreeMap, HashMap, VecDeque}, future::poll_fn, net::{Ipv4Addr, SocketAddr}, rc::{Rc, Weak}, task::Poll};
use usi::{Code, Error, OpenFlags, Result};
use wisp::{Client, Event, Kind};

/// What the browser tells about the connection to the server.
pub enum Network { Message(Vec<u8>), /** Closed, or never opened. */ Closed }
/// The connection to the server. Dropping it closes it.
pub trait Link { fn send(&self, message: &[u8]); }

/// Used until the user chooses another, by the choice of URE's user.
pub const SERVER: &str = "wss://anura.pro/";
/// The user's choice, as `Choice` reads it.
pub const CHOICE: &str = "/etc/wisp.conf";
/// Which server, and whether at all. In the file: the address or `off`, and a line `secret …` where the server wants one. While the network is off, comments remember both.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice { pub on: bool, pub server: String, /** The last part of the path, which lets in who knows it. Often empty. */ pub secret: String }
impl Choice {
    pub fn read(text: &str) -> Choice {
        let secret = |l: &str| l.strip_prefix("secret").filter(|r| r.starts_with(char::is_whitespace)).map(|r| r.trim().to_string());
        let (notes, said): (Vec<&str>, Vec<&str>) = text.lines().map(str::trim).filter(|l| !l.is_empty()).partition(|l| l.starts_with('#'));
        let notes: Vec<&str> = notes.iter().map(|l| l.trim_start_matches(['#', ' '])).collect();
        let first = said.iter().find(|l| secret(l).is_none());
        let on = first != Some(&"off");
        let server = if on { first } else { notes.iter().find(|l| l.starts_with("wss://") || l.starts_with("ws://")) };
        let word = said.iter().chain(notes.iter().filter(|_| !on)).find_map(|l| secret(l));
        Choice { on, server: server.map_or(SERVER, |s| s).into(), secret: word.unwrap_or_default() }
    }
    pub fn text(&self) -> String {
        let (off, note) = if self.on { ("", "") } else { ("off\n", "# ") };
        let secret = if self.secret.is_empty() { String::new() } else { format!("{note}secret {}\n", self.secret) };
        format!("{off}{note}{}\n{secret}", self.server)
    }
    /// Where to connect, unless the network is off.
    pub fn url(&self) -> Option<String> {
        let secret = self.secret.trim_matches('/').replace('?', "%3F").replace('#', "%23");
        if !self.on || secret.is_empty() { return self.on.then(|| self.server.clone()); }
        let (path, rest) = self.server.split_at(self.server.find(['?', '#']).unwrap_or(self.server.len()));
        Some(format!("{}/{secret}/{rest}", path.trim_end_matches('/')))
    }
}
/// This computer's address in the network that the server gives it.
pub const ADDRESS: Ipv4Addr = Ipv4Addr::new(10, 0, 2, 15);
/// How much a program may write ahead of what the server allows.
const AHEAD: usize = 256 << 10;
/// How long the other end may still take what a program wrote before it closed. Before WispX, a server that hears of the end may forget the rest.
const LINGER_MS: f64 = 2000.0;

/// After a datagram went or came, the server hears something at these distances, in ms. Some of wisp 1, wss://anura.pro among them,
/// send an answer to a datagram only when the next message comes.
const NUDGES: [f64; 7] = [30.0, 40.0, 80.0, 160.0, 320.0, 640.0, 1280.0];

#[derive(Default)]
struct Stream { arrived: RefCell<VecDeque<Vec<u8>>>, opened: Cell<bool>, /** Nothing more arrives. */ end: Cell<bool>, /** Over, and why if not by a plain end. */ closed: Cell<Option<Option<Code>>>, changed: Waiters, /** Where datagrams go, and from where they come. */ datagram: Option<(Weak<Datagram>, String)> }
impl Stream { fn close(&self, why: Option<Code>) { if self.closed.get().is_none() { self.closed.set(Some(why)); } self.changed.wake(); } }
#[derive(Clone, Copy, PartialEq)]
enum State { Closed, Opening, Ready }
pub struct Net {
    me: Weak<Net>, host: Rc<dyn crate::Host>, client: RefCell<Client>, link: RefCell<Option<Box<dyn Link>>>, state: Cell<State>, /** Counts connections, so that nobody hears an old one. */ turn: Cell<u32>, url: RefCell<String>,
    /** The server takes no offers. */ plain: Cell<bool>, streams: RefCell<BTreeMap<u32, Rc<Stream>>>, datagrams: RefCell<HashMap<(usize, String), u32>>, changed: Waiters,
    /** Which of NUDGES is next, while there are some. */ nudge: Cell<Option<usize>>,
}
/// A stream that nobody has taken over yet, and that goes if nobody does.
struct Fresh<'a>(&'a Net, u32, Rc<Stream>, bool);
impl Drop for Fresh<'_> { fn drop(&mut self) { if !self.3 { self.0.close(self.1); } } }

fn code(why: u8) -> Option<Code> {
    match why { wisp::VOLUNTARY => None, 0x41 | 0x42 => Some(Code::EHOSTUNREACH), 0x43 | 0x47 => Some(Code::ETIMEDOUT), 0x44 => Some(Code::ECONNREFUSED), 0x48 => Some(Code::EACCES), _ => Some(Code::ECONNRESET) }
}
/// The way to an address: None where it is this computer.
pub(super) fn outside(name: &str) -> Result<Option<(String, u16)>> {
    let Ok(a) = name.parse::<SocketAddr>() else { return Ok(None) };
    match a.ip().to_canonical() {
        std::net::IpAddr::V4(ip) if ip.is_loopback() || ip.is_unspecified() || ip == ADDRESS => Ok(None),
        std::net::IpAddr::V4(ip) => Ok(Some((ip.to_string(), a.port()))),
        std::net::IpAddr::V6(ip) if ip.is_loopback() || ip.is_unspecified() => Ok(None),
        std::net::IpAddr::V6(_) => Err(Error::new(Code::ENETUNREACH, name)),
    }
}

impl Net {
    pub(super) fn new(host: Rc<dyn crate::Host>) -> Rc<Net> {
        Rc::new_cyclic(|me| Net { me: me.clone(), host, client: RefCell::new(Client::new()), link: RefCell::default(), state: Cell::new(State::Closed), turn: Cell::default(), url: RefCell::default(), plain: Cell::default(), streams: RefCell::default(), datagrams: RefCell::default(), changed: Waiters::default(), nudge: Cell::default() })
    }
    fn dial(&self) -> Result<()> {
        self.state.set(State::Opening);
        self.turn.set(self.turn.get() + 1);
        let (me, turn, url) = (self.me.clone(), self.turn.get(), self.url.borrow().clone());
        let tell = move |n| if let Some(net) = me.upgrade().filter(|n| n.turn.get() == turn) { net.hear(n) };
        let link = self.host.link(&url, if self.plain.get() { &[] } else { &["wispx"] }, Rc::new(tell));
        match link { Ok(l) => { let old = self.link.replace(Some(l)); drop(old); Ok(()) } Err(e) => { self.over(Code::ENETUNREACH); Err(e) } }
    }
    /// Everything on this connection has ended.
    fn over(&self, why: Code) {
        self.turn.set(self.turn.get() + 1);
        self.state.set(State::Closed);
        let link = self.link.take();
        drop(link);
        *self.client.borrow_mut() = Client::new();
        self.datagrams.borrow_mut().clear();
        for s in std::mem::take(&mut *self.streams.borrow_mut()).into_values() { s.close(Some(why)); }
        self.changed.wake();
    }
    fn hear(&self, n: Network) {
        match n {
            Network::Message(m) => {
                let events = self.client.borrow_mut().receive(&m);
                self.pump();
                for e in events { self.event(e); }
            }
            // It may have been the offer. What programs asked for waits in the client meanwhile.
            Network::Closed if self.state.get() == State::Opening && !self.plain.replace(true) => { self.dial().ok(); }
            Network::Closed => { if self.state.get() == State::Opening { self.plain.set(false); } self.over(if self.state.get() == State::Opening { Code::ENETUNREACH } else { Code::ECONNRESET }) }
        }
    }
    fn event(&self, e: Event) {
        let of = |id| self.streams.borrow().get(&id).cloned();
        match e {
            Event::Ready(_) => { self.state.set(State::Ready); self.changed.wake(); }
            Event::Opened(id) => if let Some(s) = of(id) { s.opened.set(true); s.changed.wake(); },
            Event::Data(id, data) => if let Some(s) = of(id) {
                match &s.datagram { Some((d, from)) => {
                    if self.nudge.get().is_some() { self.nudge.set(Some(0)); }
                    if let Some(d) = d.upgrade() { d.arrive(from, data); }
                } None => { s.arrived.borrow_mut().push_back(data); s.changed.wake(); } }
            },
            Event::Sent(id) => if let Some(s) = of(id) { s.changed.wake(); },
            Event::End(id) => if let Some(s) = of(id) { s.end.set(true); s.changed.wake(); },
            Event::Closed(id, why) => {
                let s = self.streams.borrow_mut().remove(&id);
                if let Some(s) = s { if s.datagram.is_some() { self.datagrams.borrow_mut().retain(|_, i| *i != id); } s.close(code(why)); }
            }
            Event::Down(_) => self.over(if self.state.get() == State::Ready { Code::ECONNRESET } else { Code::ENETUNREACH }),
        }
    }
    /// Sends what the client has to say. Before the server has spoken, that is nothing.
    fn pump(&self) {
        let out = self.client.borrow_mut().outgoing();
        if let Some(l) = &*self.link.borrow() { for m in out { l.send(&m); } }
    }
    /// While datagrams may be on their way, until it has been quiet for a while.
    fn nudges(&self, clock: &Rc<dyn vfs::Clock>) {
        if self.nudge.replace(Some(0)).is_some() { return; }
        let (net, timer) = (self.me.clone(), clock.clone());
        clock.after(NUDGES[0], async move { nudge(net, timer).await }.boxed_local());
    }
    fn close(&self, id: u32) {
        if let Some(s) = self.streams.borrow_mut().remove(&id) { s.close(None); }
        self.client.borrow_mut().close(id);
        self.pump();
    }
    /// A new stream, once the server is there. `wait`: also until the other end is, if the server tells.
    async fn open(&self, server: &str, kind: Kind, (host, port): (String, u16), datagram: Option<(Weak<Datagram>, String)>, wait: bool) -> Result<Fresh<'_>> {
        if *self.url.borrow() != server { if self.state.get() != State::Closed { self.over(Code::ECONNRESET); } self.plain.set(false); *self.url.borrow_mut() = server.into(); }
        if self.state.get() == State::Closed { self.dial()?; }
        let s = Rc::new(Stream { datagram, ..Stream::default() });
        let id = self.client.borrow_mut().open(kind, &host, port);
        self.streams.borrow_mut().insert(id, s.clone());
        self.pump();
        let fresh = Fresh(self, id, s, false);
        if wait {
            self.changed.until(|| (self.state.get() == State::Ready || fresh.2.closed.get().is_some()).then_some(())).await;
            if self.client.borrow().confirms() { fresh.2.changed.until(|| (fresh.2.opened.get() || fresh.2.closed.get().is_some()).then_some(())).await; }
            if let Some(why) = fresh.2.closed.get() { return Err(why.unwrap_or(Code::ECONNREFUSED).into()); }
        }
        Ok(fresh)
    }
    async fn connect(self: Rc<Self>, server: &str, s: &Weak<Socket>, name: &str, to: (String, u16), clock: Rc<dyn vfs::Clock>) -> Result<()> {
        let mut fresh = self.open(server, Kind::Tcp, to, None, true).await?;
        // The program may have closed it meanwhile.
        let (from, to, failed) = s.upgrade().ok_or(Code::ECANCELED)?.outside(name, &ADDRESS.to_string())?;
        fresh.3 = true;
        clock.after(0.0, self.clone().outward(fresh.1, fresh.2.clone(), to.clone()).boxed_local());
        clock.after(0.0, self.clone().inward(fresh.1, fresh.2.clone(), from, to, failed, clock.clone()).boxed_local());
        Ok(())
    }
    /// Carries what the program writes to the server.
    async fn outward(self: Rc<Self>, id: u32, s: Rc<Stream>, to: Rc<Pipe>) {
        loop {
            to.changed.until(|| (to.readable() || to.reader_gone()).then_some(())).await;
            if to.reader_gone() || s.closed.get().is_some() { return; }
            let data = to.read(usi::MAX_IO).await;
            if data.is_empty() { break; }
            self.client.borrow_mut().send(id, data);
            self.pump();
            s.changed.until(|| (self.client.borrow().waiting(id) < AHEAD || s.closed.get().is_some()).then_some(())).await;
        }
        self.client.borrow_mut().finish(id);
        self.pump();
    }
    /// Carries what arrives to the program, as fast as it reads.
    async fn inward(self: Rc<Self>, id: u32, s: Rc<Stream>, from: Rc<Pipe>, to: Rc<Pipe>, failed: Rc<Cell<Option<Code>>>, clock: Rc<dyn vfs::Clock>) {
        loop {
            let next = poll_fn(|cx| {
                if from.reader_gone() { return Poll::Ready(None); }
                if let Some(d) = s.arrived.borrow_mut().pop_front() { return Poll::Ready(Some(d)); }
                if s.end.get() || s.closed.get().is_some() { return Poll::Ready(None); }
                s.changed.add(cx.waker()); from.changed.add(cx.waker());
                Poll::Pending
            }).await;
            let Some(data) = next else { break };
            if from.write(&data).await.is_err() { break; }
            self.client.borrow_mut().read(id, data.len() as u32);
            self.pump();
        }
        if from.reader_gone() {
            // The program has closed it, or listens no more while it goes on writing.
            to.changed.until(|| (to.writer_gone() && to.is_empty() || s.closed.get().is_some()).then_some(())).await;
            let late = Rc::new((Cell::new(false), s.clone()));
            let l = late.clone();
            clock.after(LINGER_MS, async move { l.0.set(true); l.1.changed.wake(); }.boxed_local());
            s.changed.until(|| (late.0.get() || s.closed.get().is_some()).then_some(())).await;
            self.close(id);
            return;
        }
        if s.closed.get().is_none() { from.close_writer(); s.changed.until(|| s.closed.get().is_some().then_some(())).await; }
        if let Some(Some(why)) = s.closed.get() && !from.writer_gone() { failed.set(Some(why)); }
        from.close_writer();
        to.close_reader();
    }
}

async fn nudge(net: Weak<Net>, clock: Rc<dyn vfs::Clock>) {
    let Some(n) = net.upgrade() else { return };
    n.client.borrow_mut().nudge();
    n.pump();
    let next = n.nudge.get().map(|i| i + 1).filter(|i| *i < NUDGES.len() && !n.datagrams.borrow().is_empty());
    n.nudge.set(next);
    if let Some(i) = next { let timer = clock.clone(); clock.after(NUDGES[i], async move { nudge(net, timer).await }.boxed_local()); }
}

impl Kernel {
    /// The server that the user has chosen, for a program that may use it.
    async fn server(&self, p: &Proc, to: &str) -> Result<String> {
        // Who sees only a part of the files is confined, also here.
        if !p.allowed("/", false) { return Err(Error::new(Code::EACCES, to)); }
        let text = match self.vfs.open(CHOICE, OpenFlags { read: true, ..OpenFlags::default() }).await { Ok(n) => { let b = self.vfs.read(&n, 0, 4096).await; self.vfs.release(n); b? } Err(_) => vec![] };
        let text = String::from_utf8_lossy(&text).into_owned();
        Choice::read(&text).url().ok_or_else(|| Error::new(Code::ENETUNREACH, format!("the network is off ({CHOICE})")))
    }
    pub(super) async fn connect(&self, p: &Proc, s: &Rc<Socket>, name: &str, wait: bool) -> Result<()> {
        if let Some(r) = s.asked(wait).await { return r; }
        s.fresh()?;
        let Some(to) = outside(name)? else {
            // As on Linux, only a connection by path is there at once.
            if name.starts_with(['/', '@']) { return self.connect_here(p, s, name, wait).await; }
            if wait { return s.connect(name, wait).await; }
            match s.connect(name, false).await {
                Err(e) if e.code == Code::EAGAIN => { let name = name.to_string(); self.goes_on(s, move |s| async move { s.upgrade().ok_or(Code::ECANCELED)?.connect(&name, true).await }) }
                r => s.done(r),
            }
            return Err(Code::EINPROGRESS.into());
        };
        let server = self.server(p, name).await?;
        let (net, clock, name) = (self.net.clone(), self.clock.clone(), name.to_string());
        if wait { return net.connect(&server, &Rc::downgrade(s), &name, to, clock).await; }
        self.goes_on(s, move |s| async move { net.connect(&server, &s, &name, to, clock).await });
        Err(Code::EINPROGRESS.into())
    }
    /// Connects a socket while its program does something else.
    fn goes_on<F: Future<Output = Result<()>> + 'static>(&self, s: &Rc<Socket>, f: impl FnOnce(Weak<Socket>) -> F) {
        s.begin();
        let (s, done) = (Rc::downgrade(s), f(Rc::downgrade(s)));
        self.clock.after(0.0, async move { let r = done.await; if let Some(s) = s.upgrade() { s.done(r); } }.boxed_local());
    }
    pub(super) async fn send_datagram(&self, p: &Proc, d: &Rc<Datagram>, to: Option<&str>, data: &[u8], wait: bool) -> Result<usize> {
        let name = match to { Some(t) => t.to_string(), None => d.name(true).map_err(|_| Code::EDESTADDRREQ)? };
        let Some(place) = outside(&name)? else { loop { match d.send(to, data, p.pid) { Err(e) if e.code == Code::EAGAIN && wait => d.room(to).await, r => return r } } };
        d.check(data)?;
        let key = (Rc::as_ptr(d) as usize, name.clone());
        let known = self.net.datagrams.borrow().get(&key).copied();
        let id = match known {
            Some(id) => id,
            None => {
                let server = self.server(p, &name).await?;
                let mut fresh = self.net.open(&server, Kind::Udp, place, Some((Rc::downgrade(d), name)), wait).await?;
                fresh.3 = true;
                let (net, own) = (self.net.me.clone(), key.0);
                d.at_end(Box::new(move || if let Some(net) = net.upgrade() {
                    let mut ids = vec![];
                    net.datagrams.borrow_mut().retain(|k, id| { if k.0 == own { ids.push(*id); } k.0 != own });
                    for id in ids { net.close(id); }
                }));
                self.net.datagrams.borrow_mut().insert(key, fresh.1);
                fresh.1
            }
        };
        self.net.client.borrow_mut().send(id, data.to_vec());
        self.net.pump();
        self.net.nudges(&self.clock);
        Ok(data.len())
    }
}
