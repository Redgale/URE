//! Sockets between programs in URE. A connection is two pipes; a datagram goes whole to the queue of the socket of its port.
use crate::{Pipe, wait::Waiters};
use std::{cell::{Cell, RefCell}, collections::{BTreeMap, VecDeque}, rc::{Rc, Weak}};
use usi::{Code, Error, Result, Share};

/// As on Linux.
const BUFFER: usize = 212_992;
/// The ports for those who do not choose one, as on Linux.
const ANY_PORT: std::ops::Range<u16> = 32768..61000;

enum State { New, /** On its way, while the program does something else. */ Connecting, Listening { waiting: VecDeque<Rc<Socket>>, limit: usize }, Connected { from: Rc<Pipe>, to: Rc<Pipe> } }
/// By level and name.
pub type Options = std::collections::BTreeMap<(u32, u32), Vec<u8>>;
/// Options of sockets that the kernel knows: whether messages tell who sent them (SO_PASSCRED), and who is at the other end (SO_PEERCRED), as `struct ucred`.
const TELLS: (u32, u32) = (1, 16);
const PEER: (u32, u32) = (1, 17);
pub fn tells(o: &RefCell<Options>) -> bool { o.borrow().get(&TELLS).is_some_and(|v| v.iter().any(|b| *b != 0)) }
pub fn meets(o: &RefCell<Options>, who: usi::Pid) { o.borrow_mut().insert(PEER, [who, 1000, 1000].iter().flat_map(|n| n.to_le_bytes()).collect()); }
pub struct Socket { /** Who asks for a connection. */ pub by: Cell<usi::Pid>, /** Whether it keeps messages apart. */ pub packets: Cell<bool>, pub options: RefCell<Options>, pub share: Cell<Share>, pub only_six: Cell<bool>, state: RefCell<State>, unnamed: String, /** None: not bound. */ name: RefCell<Option<String>>, peer: RefCell<String>, /** Why a connection ended, until the program is told. */ pub failed: Rc<Cell<Option<Code>>>, /** The same of the other end, if that is in URE. */ theirs: RefCell<Option<Rc<Cell<Option<Code>>>>>, /** Closing it cuts the connection off. */ pub cuts: Cell<bool>, /** Connected without waiting, and the program has not asked again. */ news: Cell<bool>, /** Connections come and go while it listens. */ pub changed: Waiters, names: Weak<Names> }
/// Who has which name, by its `key`. Several may have one if all of them agree, or if their addresses do not meet.
struct Table<T> { all: RefCell<BTreeMap<String, Vec<(Reach, Weak<T>)>>>, turn: Cell<usize> }
impl<T> Default for Table<T> { fn default() -> Self { Table { all: RefCell::default(), turn: Cell::default() } } }
impl<T: Shares> Table<T> {
    fn at(&self, key: &str) -> Vec<(Reach, Rc<T>)> { self.all.borrow().get(key).map_or(vec![], |v| v.iter().filter_map(|(r, s)| Some((*r, s.upgrade()?))).collect()) }
    fn taken(&self, key: &str) -> bool { self.all.borrow().get(key).is_some_and(|v| v.iter().any(|(_, s)| s.strong_count() > 0)) }
    /// None: others have it, and do not share it.
    fn add(&self, key: String, name: &str, s: &Rc<T>) -> Option<()> {
        let reach = Reach::of(name, s.only_six());
        if self.at(&key).iter().filter(|(r, _)| r.meets(reach)).any(|(_, o)| o.share() == Share::Never || o.share() != s.share()) { return None; }
        self.all.borrow_mut().entry(key).or_default().push((reach, Rc::downgrade(s)));
        Some(())
    }
    /// Who gets what comes to it.
    fn choose(&self, key: &str, name: &str) -> Option<Rc<T>> {
        let to = Reach::to(name);
        let mut all = self.at(key);
        all.retain(|(r, _)| r.meets(to));
        // Whoever named the very address goes before those who take any.
        if all.iter().any(|(r, _)| *r == to) { all.retain(|(r, _)| *r == to); }
        let mut all: Vec<Rc<T>> = all.into_iter().map(|(_, s)| s).collect();
        if all.iter().any(|s| s.fit()) { all.retain(|s| s.fit()); }
        if all.len() < 2 || all[0].share() != Share::Turns { return all.pop(); }
        self.turn.set(self.turn.get().wrapping_add(1));
        Some(all.swap_remove(self.turn.get() % all.len()))
    }
    /// A file has another path now, and so have those in a folder.
    fn moved(&self, from: &str, to: &str) {
        let mut all = self.all.borrow_mut();
        all.remove(to);
        let below = format!("{from}/");
        let old: Vec<String> = all.keys().filter(|k| *k == from || k.starts_with(&below)).cloned().collect();
        for k in old { if let Some(v) = all.remove(&k) { all.insert(format!("{to}{}", &k[from.len()..]), v); } }
    }
    /// Forgets those that are gone.
    fn tidy(&self, key: &str) { let mut all = self.all.borrow_mut(); if let Some(v) = all.get_mut(key) { v.retain(|(_, s)| s.strong_count() > 0); if v.is_empty() { all.remove(key); } } }
}
/// The addresses at which a name is reached: for IPv4 and IPv6 none, one, or any (the address 0).
#[derive(Clone, Copy, PartialEq)]
struct Reach { four: Option<u32>, six: Option<u128> }
impl Reach {
    fn of(name: &str, only_six: bool) -> Reach {
        let host = name.rsplit_once(':').map_or("", |(h, _)| h);
        if let Ok(a) = host.parse::<std::net::Ipv4Addr>() { return Reach { four: Some(a.into()), six: None }; }
        match host.trim_matches(['[', ']']).parse::<std::net::Ipv6Addr>() {
            Ok(a) if let Some(a) = a.to_ipv4_mapped() => Reach { four: Some(a.into()), six: None },
            Ok(a) if !a.is_unspecified() => Reach { four: None, six: Some(a.into()) },
            // `[::]` takes both, unless it is for IPv6 alone.
            Ok(_) => Reach { four: (!only_six).then_some(0), six: Some(0) },
            // `localhost`, and paths, which are not told apart further.
            Err(_) => Reach { four: Some(0), six: Some(0) },
        }
    }
    /// The one address that a program means which connects: the address 0 is this computer.
    fn to(name: &str) -> Reach {
        if local(name) { return Reach::of(name, false); }
        let r = Reach::of(name, true);
        Reach { four: r.four.map(|a| if a == 0 { std::net::Ipv4Addr::LOCALHOST.into() } else { a }), six: r.six.map(|a| if a == 0 { 1 } else { a }) }
    }
    fn meets(self, other: Reach) -> bool {
        fn one<T: PartialEq + Default>(a: Option<T>, b: Option<T>) -> bool { matches!((a, b), (Some(a), Some(b)) if a == b || a == T::default() || b == T::default()) }
        one(self.four, other.four) || one(self.six, other.six)
    }
}
/// An internet address as a socket for IPv4 or IPv6 tells it.
fn seen(six: bool, name: &str) -> String {
    let mapped = name.strip_prefix("[::ffff:").and_then(|n| n.split_once("]:"));
    match name.rsplit_once(':') {
        Some((host, port)) if six && host.parse::<std::net::Ipv4Addr>().is_ok() => format!("[::ffff:{host}]:{port}"),
        Some(_) if !six && let Some((host, port)) = mapped => format!("{host}:{port}"),
        _ => name.into(),
    }
}
/// From where one speaks to `to` who has not said it: this computer, as an address of the same kind.
fn from_here(to: &str) -> &'static str { if to.starts_with("[::ffff:") { "[::ffff:127.0.0.1]" } else if to.starts_with('[') { "[::1]" } else { "127.0.0.1" } }
trait Shares { fn only_six(&self) -> bool; fn share(&self) -> Share; /** Whether it can take anything. */ fn fit(&self) -> bool; }
impl Shares for Socket { fn only_six(&self) -> bool { self.only_six.get() } fn share(&self) -> Share { self.share.get() } fn fit(&self) -> bool { matches!(&*self.state.borrow(), State::Listening { .. }) } }
impl Shares for Datagram { fn only_six(&self) -> bool { self.only_six.get() } fn share(&self) -> Share { self.share.get() } fn fit(&self) -> bool { true } }
/// Who listens where, or will. Internet addresses are known by their port.
#[derive(Default)]
pub struct Names { bound: Table<Socket>, datagrams: Table<Datagram>, next: Cell<u16> }

/// A path, or a name beside the file system, which starts with `@` here (Linux's abstract names).
pub fn local(name: &str) -> bool { name.starts_with(['/', '@']) }
/// `:port` for an internet address, and a path as it is.
fn key(name: &str) -> Result<String> {
    if local(name) { return Ok(name.into()); }
    let port = name.rsplit_once(':').and_then(|(_, p)| p.parse::<u16>().ok()).ok_or_else(|| Error::new(Code::EINVAL, name))?;
    Ok(format!(":{port}"))
}
impl Names {
    /// The file of a socket is gone: nobody finds it any more, and another may have the name.
    pub fn removed(&self, path: &str) { self.bound.all.borrow_mut().remove(path); self.datagrams.all.borrow_mut().remove(path); }
    pub fn moved(&self, from: &str, to: &str) { self.bound.moved(from, to); self.datagrams.moved(from, to); }
    fn free_port(&self, taken: impl Fn(&str) -> bool) -> Result<u16> {
        for _ in ANY_PORT { let p = self.next.get().clamp(ANY_PORT.start, ANY_PORT.end - 1); self.next.set(if p + 1 == ANY_PORT.end { 0 } else { p + 1 }); if !taken(&format!(":{p}")) { return Ok(p); } }
        Err(Code::EADDRINUSE.into())
    }
    fn find(&self, name: &str) -> Result<Rc<Socket>> {
        let missing = if name.starts_with('/') { Code::ENOENT } else { Code::ECONNREFUSED };
        self.bound.choose(&key(name)?, name).ok_or(Error::new(missing, name))
    }
}
impl Socket {
    pub fn new(names: &Rc<Names>, unnamed: String) -> Rc<Socket> { Rc::new(Socket { by: Cell::default(), packets: Cell::default(), options: RefCell::default(), share: Cell::default(), only_six: Cell::default(), state: RefCell::new(State::New), unnamed, name: RefCell::default(), peer: RefCell::default(), failed: Rc::default(), theirs: RefCell::default(), cuts: Cell::default(), news: Cell::default(), changed: Waiters::default(), names: Rc::downgrade(names) }) }
    pub fn pair(names: &Rc<Names>, packets: bool) -> (Rc<Socket>, Rc<Socket>) { let (a, b) = (Socket::new(names, String::new()), Socket::new(names, String::new())); a.packets.set(packets); a.join(&b); (a, b) }
    fn join(&self, other: &Socket) {
        let new = || if self.packets.get() { Pipe::of_messages(BUFFER) } else { Pipe::new(BUFFER) };
        let (x, y) = (new(), new());
        other.packets.set(self.packets.get());
        *self.state.borrow_mut() = State::Connected { from: x.clone(), to: y.clone() };
        *other.state.borrow_mut() = State::Connected { from: y, to: x };
        *self.theirs.borrow_mut() = Some(other.failed.clone());
        *other.theirs.borrow_mut() = Some(self.failed.clone());
    }
    pub fn bind(self: &Rc<Self>, name: &str) -> Result<()> {
        let names = self.names.upgrade().ok_or(Code::EINVAL)?;
        if self.name.borrow().is_some() { return Err(Error::new(Code::EINVAL, "the socket has a name already")); }
        let name = match name.strip_suffix(":0").filter(|_| !local(name)) { Some(host) => format!("{host}:{}", names.free_port(|k| names.bound.taken(k))?), None => name.into() };
        let key = key(&name)?;
        names.bound.add(key, &name, self).ok_or_else(|| Error::new(Code::EADDRINUSE, &*name))?;
        *self.name.borrow_mut() = Some(name);
        Ok(())
    }
    pub fn listen(self: &Rc<Self>, backlog: u32) -> Result<()> {
        if self.name.borrow().is_none() { self.bind("0.0.0.0:0")?; }
        let limit = backlog.clamp(1, 4096) as usize;
        match &mut *self.state.borrow_mut() { State::Connected { .. } | State::Connecting => return Err(Code::EINVAL.into()), State::Listening { limit: l, .. } => *l = limit, s => *s = State::Listening { waiting: VecDeque::new(), limit } }
        self.changed.wake();
        Ok(())
    }
    /// The listening socket of that name. None while its queue is full.
    fn offer(&self, to: &Rc<Socket>, at: &str, names: &Rc<Names>) -> Option<Result<()>> {
        let State::Listening { waiting, limit } = &mut *to.state.borrow_mut() else { return Some(Err(Code::ECONNREFUSED.into())) };
        if waiting.len() >= *limit { return None; }
        let other = Socket::new(names, to.unnamed.clone());
        let six = to.unnamed.starts_with('[');
        self.join(&other);
        *other.options.borrow_mut() = to.options.borrow().clone();
        if local(at) {
            if let Some(own) = to.options.borrow().get(&PEER) { self.options.borrow_mut().insert(PEER, own.clone()); }
            meets(&other.options, self.by.get());
            self.tell(); other.tell();
        }
        if !local(at) && let Ok((a, b)) = self.pipes() { a.unaware.set(true); b.unaware.set(true); }
        *other.name.borrow_mut() = Some(seen(six, at));
        *other.peer.borrow_mut() = seen(six, &self.name.borrow().clone().unwrap_or_default());
        *self.peer.borrow_mut() = at.into();
        waiting.push_back(other);
        Some(Ok(()))
    }
    /// If its program wants to know who writes, both ways note it.
    pub fn tell(&self) { if tells(&self.options) && let Ok((a, b)) = self.pipes() { a.tells.set(true); b.tells.set(true); } }
    fn connecting(&self) -> bool { matches!(&*self.state.borrow(), State::Connecting) }
    /// What a program hears that asks for a connection of a socket which was asked before. None: it can be connected now.
    pub async fn asked(&self, wait: bool) -> Option<Result<()>> {
        if self.connecting() && !wait { return Some(Err(Code::EALREADY.into())); }
        self.changed.until(|| (!self.connecting()).then_some(())).await;
        if self.news.take() { return Some(Ok(())); }
        if !matches!(&*self.state.borrow(), State::New) { return None; }
        self.failed.take().map(|why| Err(why.into()))
    }
    /// Goes on while the program does something else, until `done`.
    pub fn begin(&self) { *self.state.borrow_mut() = State::Connecting; }
    pub fn done(&self, r: Result<()>) {
        match r { Ok(()) => self.news.set(true), Err(e) => { *self.state.borrow_mut() = State::New; self.failed.set(Some(e.code)); } }
        self.changed.wake();
    }
    /// For reading and writing: once it is connected, or failed to.
    pub async fn stream(&self, wait: bool) -> Result<(Rc<Pipe>, Rc<Pipe>)> {
        if self.connecting() && !wait { return Err(Code::EAGAIN.into()); }
        self.changed.until(|| (!self.connecting()).then_some(())).await;
        self.pipes().map_err(|e| self.failed.take().map_or(e, Error::from))
    }
    /// Whether it can be connected.
    pub fn fresh(&self) -> Result<()> { match &*self.state.borrow() { State::New | State::Connecting => Ok(()), State::Connected { .. } => Err(Code::EISCONN.into()), State::Listening { .. } => Err(Code::EINVAL.into()) } }
    /// Connects it to the outside: what arrives, what leaves, and where to say why it failed.
    pub fn outside(self: &Rc<Self>, to: &str, own: &str) -> Result<(Rc<Pipe>, Rc<Pipe>, Rc<Cell<Option<Code>>>)> {
        self.fresh()?;
        if self.name.borrow().is_none() { self.bind(&if self.unnamed.starts_with('[') { format!("[::ffff:{own}]:0") } else { format!("{own}:0") })?; }
        let (from, out) = (Pipe::new(BUFFER), Pipe::new(BUFFER));
        *self.state.borrow_mut() = State::Connected { from: from.clone(), to: out.clone() };
        *self.peer.borrow_mut() = to.into();
        self.changed.wake();
        Ok((from, out, self.failed.clone()))
    }
    pub async fn connect(self: &Rc<Self>, name: &str, wait: bool) -> Result<()> {
        self.fresh()?;
        let names = self.names.upgrade().ok_or(Code::EINVAL)?;
        let to = names.find(name).map_err(|e| if local(name) && names.datagrams.taken(name) { Error::new(Code::EPROTOTYPE, name) } else { e })?;
        if to.packets.get() != self.packets.get() { return Err(Error::new(Code::EPROTOTYPE, name)); }
        let to = Rc::downgrade(&to);
        if !local(name) && self.name.borrow().is_none() { self.bind(&format!("{}:0", from_here(name)))?; }
        loop {
            // Waiting must not keep the other socket open.
            let Some(l) = to.upgrade() else { return Err(Error::new(Code::ECONNREFUSED, name)) };
            match self.offer(&l, name, &names) {
                Some(r) => { l.changed.wake(); return r; }
                None if !wait => return Err(Code::EAGAIN.into()),
                None => l.changed.until(|| (!matches!(&*l.state.borrow(), State::Listening { waiting, limit } if waiting.len() >= *limit)).then_some(())).await,
            }
        }
    }
    pub async fn accept(&self, wait: bool) -> Result<Rc<Socket>> {
        if !matches!(&*self.state.borrow(), State::Listening { .. }) { return Err(Error::new(Code::EINVAL, "the socket does not listen")); }
        let next = || match &mut *self.state.borrow_mut() { State::Listening { waiting, .. } => waiting.pop_front(), _ => None };
        if !wait && !self.readable() { return Err(Code::EAGAIN.into()); }
        let s = self.changed.until(next).await;
        if self.cuts.get() { s.cuts.set(true); }
        self.changed.wake();
        Ok(s)
    }
    pub fn name(&self, peer: bool) -> Result<String> {
        if !peer { return Ok(self.name.borrow().clone().unwrap_or_else(|| self.unnamed.clone())); }
        self.pipes().map(|_| self.peer.borrow().clone())
    }
    pub fn listens(&self) -> bool { matches!(&*self.state.borrow(), State::Listening { .. }) }
    /// Whether it is for programs of this computer alone.
    pub fn is_local(&self) -> bool { self.unnamed.is_empty() }
    /// What arrives, and what leaves.
    pub fn pipes(&self) -> Result<(Rc<Pipe>, Rc<Pipe>)> { match &*self.state.borrow() { State::Connected { from, to } => Ok((from.clone(), to.clone())), _ => Err(Code::ENOTCONN.into()) } }
    /// Whether the other end sends nothing more, and whether nothing goes either way. Over a network, one who has not written since then
    /// does not know that nobody would read it.
    pub fn ends(&self) -> (bool, bool) {
        let Ok((from, to)) = self.pipes() else { return (false, false) };
        let silent = from.writer_gone();
        (silent, silent && (to.writer_gone() || to.reader_gone() && !to.unaware.get()))
    }
    pub fn shutdown(&self, read: bool, write: bool) -> Result<()> {
        let (from, to) = self.pipes()?;
        if read { from.close_reader(); from.close_writer(); }
        if write { to.unaware.set(false); to.close_writer(); to.close_reader(); }
        Ok(())
    }
    pub fn readable(&self) -> bool { match &*self.state.borrow() { State::Listening { waiting, .. } => !waiting.is_empty(), State::Connected { from, .. } => from.readable(), State::New => true, State::Connecting => false } }
    pub fn writable(&self) -> bool { match &*self.state.borrow() { State::Connected { to, .. } => to.writable(), State::Connecting => false, _ => true } }
}
impl Drop for Socket {
    fn drop(&mut self) {
        match self.state.get_mut() {
            State::Connected { from, to } => {
                // As on Linux, the other end hears of it too if something had arrived that nobody read.
                if (self.cuts.get() || !from.is_empty()) && let Some(t) = self.theirs.get_mut() { t.set(Some(Code::ECONNRESET)); from.unaware.set(false); }
                from.close_reader(); to.close_writer();
            }
            State::Listening { waiting, .. } => waiting.iter().for_each(|s| s.cuts.set(true)),
            _ => {}
        }
        self.changed.wake();
        // An accepted connection has the name of the socket that listens, which keeps it.
        if let (Some(names), Some(Ok(k))) = (self.names.upgrade(), self.name.get_mut().as_deref().map(key)) { names.bound.tidy(&k); }
    }
}

/// Datagrams that wait to be read, at most.
const QUEUED: usize = 256;
/// The most that one datagram carries, as for UDP.
const LARGEST: usize = 65507;
/// From where, what, the descriptors that came with it, and who sent it (0: nobody asked).
type Letter = (String, Vec<u8>, Vec<Rc<crate::Desc>>, usi::Pid);
/// Names of sockets that have none, because they were made as a pair.
const PAIR: &str = "@\u{2}pair-";
fn unless_pair(name: String) -> String { if name.starts_with(PAIR) { String::new() } else { name } }
pub struct Datagram { pub options: RefCell<Options>, pub share: Cell<Share>, pub only_six: Cell<bool>, /** Nobody was where this one sent something. The next call says so. */ refused: Cell<bool>, queue: RefCell<VecDeque<Letter>>, unnamed: String, name: RefCell<Option<String>>, peer: RefCell<Option<String>>, /** What to do when it goes, if it has spoken to the outside. */ end: RefCell<Option<Box<dyn Fn()>>>, pub changed: Waiters, names: Weak<Names> }
impl Datagram {
    pub fn new(names: &Rc<Names>, unnamed: String) -> Rc<Datagram> { Rc::new(Datagram { options: RefCell::default(), share: Cell::default(), only_six: Cell::default(), refused: Cell::default(), queue: RefCell::default(), unnamed, name: RefCell::default(), peer: RefCell::default(), end: RefCell::default(), changed: Waiters::default(), names: Rc::downgrade(names) }) }
    pub fn bind(self: &Rc<Self>, name: &str) -> Result<()> {
        let names = self.names.upgrade().ok_or(Code::EINVAL)?;
        if self.name.borrow().is_some() { return Err(Error::new(Code::EINVAL, "the socket has a name already")); }
        let name = match name.strip_suffix(":0") { Some(host) => format!("{host}:{}", names.free_port(|k| names.datagrams.taken(k))?), None => name.into() };
        let key = key(&name)?;
        names.datagrams.add(key, &name, self).ok_or_else(|| Error::new(Code::EADDRINUSE, &*name))?;
        *self.name.borrow_mut() = Some(name);
        Ok(())
    }
    /// The name it is known by, which sending gives it if it has none.
    fn named(self: &Rc<Self>) -> Result<String> {
        // One for paths may go without a name.
        if self.name.borrow().is_none() && !self.unnamed.is_empty() { let any = if self.unnamed.starts_with('[') { "[::]:0" } else { "0.0.0.0:0" }; self.bind(any)?; }
        Ok(self.name.borrow().clone().unwrap_or_default())
    }
    /// Where it sends, and from where alone it hears; "" for anywhere again.
    pub fn connect(self: &Rc<Self>, name: &str) -> Result<()> {
        if name.is_empty() { *self.peer.borrow_mut() = None; return Ok(()); }
        let k = key(name)?;
        if local(name) && let Some(n) = self.names.upgrade() && !n.datagrams.taken(&k) { return Err(Error::new(if n.bound.taken(&k) { Code::EPROTOTYPE } else { Code::ECONNREFUSED }, name)); }
        self.named()?;
        *self.peer.borrow_mut() = Some(name.into());
        Ok(())
    }
    pub fn peer(&self) -> Option<String> { self.peer.borrow().clone() }
    pub fn at_end(&self, f: Box<dyn Fn()>) { *self.end.borrow_mut() = Some(f); }
    pub fn check(self: &Rc<Self>, data: &[u8]) -> Result<()> { if data.len() > LARGEST { return Err(Code::EMSGSIZE.into()); } self.named().map(drop) }
    /// One came from the outside.
    pub fn arrive(&self, from: &str, data: Vec<u8>) {
        if self.peer.borrow().as_deref().is_some_and(|p| p != from) || self.queue.borrow().len() >= QUEUED { return; }
        self.queue.borrow_mut().push_back((from.into(), data, vec![], 0));
        self.changed.wake();
    }
    pub fn pair(names: &Rc<Names>, number: u64) -> Result<(Rc<Datagram>, Rc<Datagram>)> {
        let (a, b) = (Datagram::new(names, String::new()), Datagram::new(names, String::new()));
        let (x, y) = (format!("{PAIR}{number}a"), format!("{PAIR}{number}b"));
        a.bind(&x)?; b.bind(&y)?; a.connect(&y)?; b.connect(&x)?;
        Ok((a, b))
    }
    pub fn send(self: &Rc<Self>, to: Option<&str>, data: &[u8], who: usi::Pid) -> Result<usize> { self.pass(to, data, &[], who) }
    pub fn pass(self: &Rc<Self>, to: Option<&str>, data: &[u8], fds: &[Rc<crate::Desc>], who: usi::Pid) -> Result<usize> {
        if self.refused() { return Err(Code::ECONNREFUSED.into()); }
        let to = match to { Some(t) => t.to_string(), None => self.peer.borrow().clone().ok_or(Code::EDESTADDRREQ)? };
        if data.len() > LARGEST { return Err(Code::EMSGSIZE.into()); }
        let names = self.names.upgrade().ok_or(Code::EINVAL)?;
        let k = key(&to)?;
        // As seen from the other end: this machine, not any of its addresses.
        let mut from = self.named()?;
        if let Some(port) = from.strip_prefix("0.0.0.0:").or(from.strip_prefix("[::]:")) { from = format!("{}:{port}", from_here(&to)); }
        let there = names.datagrams.choose(&k, &to);
        if let Some(d) = &there && !local(&to) { from = seen(d.unnamed.starts_with('['), &from); }
        if local(&to) {
            let Some(d) = there else { return Err(Error::new(if names.bound.taken(&k) { Code::EPROTOTYPE } else { Code::ECONNREFUSED }, to)) };
            if d.peer.borrow().as_deref().is_some_and(|p| p != from) { return Err(Code::EPERM.into()); }
            if d.queue.borrow().len() >= QUEUED { return Err(Code::EAGAIN.into()); }
            d.queue.borrow_mut().push_back((from, data.to_vec(), fds.to_vec(), if tells(&d.options) || tells(&self.options) { who } else { 0 }));
            d.changed.wake();
            return Ok(data.len());
        }
        // Who sends to one address only hears when nobody is there, on this computer.
        if there.is_none() && ["127.", "[::1]", "[::ffff:127."].iter().any(|h| to.starts_with(h)) && self.peer.borrow().as_deref() == Some(&*to) { self.refused.set(true); self.changed.wake(); }
        // A full queue, or one that hears only from elsewhere: lost, as on a network.
        if let Some(d) = there && d.peer.borrow().as_deref().is_none_or(|p| key(p).ok() == key(&from).ok()) && d.queue.borrow().len() < QUEUED {
            d.queue.borrow_mut().push_back((from, data.to_vec(), vec![], 0));
            d.changed.wake();
        }
        Ok(data.len())
    }
    pub async fn receive(&self, len: usize, peek: bool, wait: bool) -> Result<(Vec<u8>, String)> { self.receive_passed(len, peek, wait).await.map(|(from, data, ..)| (data, from)) }
    pub async fn receive_passed(&self, len: usize, peek: bool, wait: bool) -> Result<Letter> {
        if !wait && !self.readable() { return Err(Code::EAGAIN.into()); }
        let (from, mut data, fds, who) = self.changed.until(|| if self.refused() { Some(Err(Code::ECONNREFUSED)) } else if peek { self.queue.borrow().front().cloned().map(Ok) } else { self.queue.borrow_mut().pop_front().map(Ok) }).await?;
        if !peek { self.changed.wake(); }
        data.truncate(len);
        Ok((unless_pair(from), data, fds, who))
    }
    pub fn name(&self, peer: bool) -> Result<String> {
        if peer { return self.peer.borrow().clone().map(unless_pair).ok_or(Code::ENOTCONN.into()); }
        Ok(self.name.borrow().clone().map(unless_pair).unwrap_or_else(|| self.unnamed.clone()))
    }
    pub fn readable(&self) -> bool { self.refused.get() || !self.queue.borrow().is_empty() }
    pub fn refused(&self) -> bool { self.refused.take() }
    /// Waits until there is room where this one sends. Only names of this computer make anybody wait.
    pub async fn room(&self, to: Option<&str>) {
        let to = to.map(String::from).or_else(|| self.peer.borrow().clone()).and_then(|t| Some((key(&t).ok()?, t)));
        let Some(d) = to.and_then(|(k, name)| self.names.upgrade()?.datagrams.choose(&k, &name)) else { return };
        d.changed.until(|| (d.queue.borrow().len() < QUEUED).then_some(())).await;
    }
}
impl Drop for Datagram {
    fn drop(&mut self) {
        if let Some(f) = self.end.take() { f(); }
        if let (Some(names), Some(Ok(k))) = (self.names.upgrade(), self.name.get_mut().as_deref().map(key)) { names.datagrams.tidy(&k); }
    }
}
