//! Sockets between programs in URE. A connection is two pipes; a datagram goes whole to the queue of the socket of its port.
use crate::{Pipe, wait::Waiters};
use std::{cell::{Cell, RefCell}, collections::{BTreeMap, VecDeque}, rc::{Rc, Weak}};
use usi::{Code, Error, Result};

const BUFFER: usize = 64 << 10;
/// The ports for those who do not choose one, as on Linux.
const ANY_PORT: std::ops::Range<u16> = 32768..61000;

enum State { New, /** On its way, while the program does something else. */ Connecting, Listening { waiting: VecDeque<Rc<Socket>>, limit: usize }, Connected { from: Rc<Pipe>, to: Rc<Pipe> } }
pub struct Socket { state: RefCell<State>, unnamed: String, /** None: not bound. */ name: RefCell<Option<String>>, peer: RefCell<String>, /** Why a connection to the outside ended, until the program is told. */ pub failed: Rc<Cell<Option<Code>>>, /** Connected without waiting, and the program has not asked again. */ news: Cell<bool>, /** Connections come and go while it listens. */ pub changed: Waiters, names: Weak<Names> }
/// Who listens where, or will. Internet addresses are known by their port.
#[derive(Default)]
pub struct Names { bound: RefCell<BTreeMap<String, Weak<Socket>>>, datagrams: RefCell<BTreeMap<String, Weak<Datagram>>>, next: Cell<u16> }

/// A path, or a name beside the file system, which starts with `@` here (Linux's abstract names).
fn local(name: &str) -> bool { name.starts_with(['/', '@']) }
/// `:port` for an internet address, and a path as it is.
fn key(name: &str) -> Result<String> {
    if local(name) { return Ok(name.into()); }
    let port = name.rsplit_once(':').and_then(|(_, p)| p.parse::<u16>().ok()).ok_or_else(|| Error::new(Code::EINVAL, name))?;
    Ok(format!(":{port}"))
}
impl Names {
    fn taken(&self, key: &str) -> bool { self.bound.borrow().get(key).is_some_and(|s| s.strong_count() > 0) }
    fn datagram_taken(&self, key: &str) -> bool { self.datagrams.borrow().get(key).is_some_and(|s| s.strong_count() > 0) }
    fn free_port(&self, taken: impl Fn(&str) -> bool) -> Result<u16> {
        for _ in ANY_PORT { let p = self.next.get().clamp(ANY_PORT.start, ANY_PORT.end - 1); self.next.set(if p + 1 == ANY_PORT.end { 0 } else { p + 1 }); if !taken(&format!(":{p}")) { return Ok(p); } }
        Err(Code::EADDRINUSE.into())
    }
    fn find(&self, name: &str) -> Result<Rc<Socket>> {
        let missing = if name.starts_with('/') { Code::ENOENT } else { Code::ECONNREFUSED };
        self.bound.borrow().get(&key(name)?).and_then(Weak::upgrade).ok_or(Error::new(missing, name))
    }
}
impl Socket {
    pub fn new(names: &Rc<Names>, unnamed: String) -> Rc<Socket> { Rc::new(Socket { state: RefCell::new(State::New), unnamed, name: RefCell::default(), peer: RefCell::default(), failed: Rc::default(), news: Cell::default(), changed: Waiters::default(), names: Rc::downgrade(names) }) }
    pub fn pair(names: &Rc<Names>) -> (Rc<Socket>, Rc<Socket>) { let (a, b) = (Socket::new(names, String::new()), Socket::new(names, String::new())); a.join(&b); (a, b) }
    fn join(&self, other: &Socket) {
        let (x, y) = (Pipe::new(BUFFER), Pipe::new(BUFFER));
        *self.state.borrow_mut() = State::Connected { from: x.clone(), to: y.clone() };
        *other.state.borrow_mut() = State::Connected { from: y, to: x };
    }
    pub fn bind(self: &Rc<Self>, name: &str) -> Result<()> {
        let names = self.names.upgrade().ok_or(Code::EINVAL)?;
        if self.name.borrow().is_some() { return Err(Error::new(Code::EINVAL, "the socket has a name already")); }
        let name = match name.strip_suffix(":0").filter(|_| !local(name)) { Some(host) => format!("{host}:{}", names.free_port(|k| names.taken(k))?), None => name.into() };
        let key = key(&name)?;
        if names.taken(&key) { return Err(Error::new(Code::EADDRINUSE, name)); }
        names.bound.borrow_mut().insert(key, Rc::downgrade(self));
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
        let other = Socket::new(names, self.unnamed.clone());
        self.join(&other);
        if !local(at) && let Ok((a, b)) = self.pipes() { a.unaware.set(true); b.unaware.set(true); }
        *other.name.borrow_mut() = Some(at.into());
        *other.peer.borrow_mut() = self.name.borrow().clone().unwrap_or_default();
        *self.peer.borrow_mut() = at.into();
        waiting.push_back(other);
        Some(Ok(()))
    }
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
        let to = Rc::downgrade(&names.find(name)?);
        if !local(name) && self.name.borrow().is_none() { self.bind(if self.unnamed.starts_with('[') { "[::1]:0" } else { "127.0.0.1:0" })?; }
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
        self.changed.wake();
        Ok(s)
    }
    pub fn name(&self, peer: bool) -> Result<String> {
        if !peer { return Ok(self.name.borrow().clone().unwrap_or_else(|| self.unnamed.clone())); }
        self.pipes().map(|_| self.peer.borrow().clone())
    }
    /// What arrives, and what leaves.
    pub fn pipes(&self) -> Result<(Rc<Pipe>, Rc<Pipe>)> { match &*self.state.borrow() { State::Connected { from, to } => Ok((from.clone(), to.clone())), _ => Err(Code::ENOTCONN.into()) } }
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
        if let State::Connected { from, to } = self.state.get_mut() { from.close_reader(); to.close_writer(); }
        self.changed.wake();
        // An accepted connection has the name of the socket that listens, which keeps it.
        if let (Some(names), Some(Ok(k))) = (self.names.upgrade(), self.name.get_mut().as_deref().map(key)) && !names.taken(&k) { names.bound.borrow_mut().remove(&k); }
    }
}

/// Datagrams that wait to be read, at most.
const QUEUED: usize = 256;
/// The most that one datagram carries, as for UDP.
const LARGEST: usize = 65507;
pub struct Datagram { queue: RefCell<VecDeque<(String, Vec<u8>)>>, unnamed: String, name: RefCell<Option<String>>, peer: RefCell<Option<String>>, /** What to do when it goes, if it has spoken to the outside. */ end: RefCell<Option<Box<dyn Fn()>>>, pub changed: Waiters, names: Weak<Names> }
impl Datagram {
    pub fn new(names: &Rc<Names>, unnamed: String) -> Rc<Datagram> { Rc::new(Datagram { queue: RefCell::default(), unnamed, name: RefCell::default(), peer: RefCell::default(), end: RefCell::default(), changed: Waiters::default(), names: Rc::downgrade(names) }) }
    pub fn bind(self: &Rc<Self>, name: &str) -> Result<()> {
        let names = self.names.upgrade().ok_or(Code::EINVAL)?;
        if self.name.borrow().is_some() { return Err(Error::new(Code::EINVAL, "the socket has a name already")); }
        let name = match name.strip_suffix(":0") { Some(host) => format!("{host}:{}", names.free_port(|k| names.datagram_taken(k))?), None => name.into() };
        let key = key(&name)?;
        if names.datagram_taken(&key) { return Err(Error::new(Code::EADDRINUSE, name)); }
        names.datagrams.borrow_mut().insert(key, Rc::downgrade(self));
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
        if local(name) && !self.names.upgrade().is_some_and(|n| n.datagram_taken(&k)) { return Err(Error::new(Code::ECONNREFUSED, name)); }
        self.named()?;
        *self.peer.borrow_mut() = Some(name.into());
        Ok(())
    }
    pub fn at_end(&self, f: Box<dyn Fn()>) { *self.end.borrow_mut() = Some(f); }
    pub fn check(self: &Rc<Self>, data: &[u8]) -> Result<()> { if data.len() > LARGEST { return Err(Code::EMSGSIZE.into()); } self.named().map(drop) }
    /// One came from the outside.
    pub fn arrive(&self, from: &str, data: Vec<u8>) {
        if self.peer.borrow().as_deref().is_some_and(|p| p != from) || self.queue.borrow().len() >= QUEUED { return; }
        self.queue.borrow_mut().push_back((from.into(), data));
        self.changed.wake();
    }
    pub fn send(self: &Rc<Self>, to: Option<&str>, data: &[u8]) -> Result<usize> {
        let to = match to { Some(t) => t.to_string(), None => self.peer.borrow().clone().ok_or(Code::EDESTADDRREQ)? };
        if data.len() > LARGEST { return Err(Code::EMSGSIZE.into()); }
        let names = self.names.upgrade().ok_or(Code::EINVAL)?;
        let k = key(&to)?;
        // As seen from the other end: this machine, not any of its addresses.
        let from = self.named()?.replacen("0.0.0.0:", "127.0.0.1:", 1).replacen("[::]:", "[::1]:", 1);
        let there = names.datagrams.borrow().get(&k).and_then(Weak::upgrade);
        if local(&to) {
            let Some(d) = there else { return Err(Error::new(Code::ECONNREFUSED, to)) };
            if d.peer.borrow().as_deref().is_some_and(|p| p != from) { return Err(Code::EPERM.into()); }
            if d.queue.borrow().len() >= QUEUED { return Err(Code::EAGAIN.into()); }
            d.queue.borrow_mut().push_back((from, data.to_vec()));
            d.changed.wake();
            return Ok(data.len());
        }
        // Nobody there, a full queue, or one that hears only from elsewhere: lost, as on a network.
        if let Some(d) = there && d.peer.borrow().as_deref().is_none_or(|p| key(p).ok() == key(&from).ok()) && d.queue.borrow().len() < QUEUED {
            d.queue.borrow_mut().push_back((from, data.to_vec()));
            d.changed.wake();
        }
        Ok(data.len())
    }
    pub async fn receive(&self, len: usize, peek: bool, wait: bool) -> Result<(Vec<u8>, String)> {
        if !wait && !self.readable() { return Err(Code::EAGAIN.into()); }
        let (from, mut data) = self.changed.until(|| if peek { self.queue.borrow().front().cloned() } else { self.queue.borrow_mut().pop_front() }).await;
        if !peek { self.changed.wake(); }
        data.truncate(len);
        Ok((data, from))
    }
    pub fn name(&self, peer: bool) -> Result<String> {
        if peer { return self.peer.borrow().clone().ok_or(Code::ENOTCONN.into()); }
        Ok(self.name.borrow().clone().unwrap_or_else(|| self.unnamed.clone()))
    }
    pub fn readable(&self) -> bool { !self.queue.borrow().is_empty() }
    /// Waits until there is room where this one sends. Only names of this computer make anybody wait.
    pub async fn room(&self, to: Option<&str>) {
        let to = to.map(String::from).or_else(|| self.peer.borrow().clone()).and_then(|t| key(&t).ok());
        let Some(d) = to.and_then(|k| self.names.upgrade()?.datagrams.borrow().get(&k).and_then(Weak::upgrade)) else { return };
        d.changed.until(|| (d.queue.borrow().len() < QUEUED).then_some(())).await;
    }
}
impl Drop for Datagram {
    fn drop(&mut self) {
        if let Some(f) = self.end.take() { f(); }
        if let (Some(names), Some(Ok(k))) = (self.names.upgrade(), self.name.get_mut().as_deref().map(key)) && !names.datagram_taken(&k) { names.datagrams.borrow_mut().remove(&k); }
    }
}
