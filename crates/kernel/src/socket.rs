//! Stream sockets between programs in URE. A connection is two pipes.
use crate::{Pipe, wait::Waiters};
use std::{cell::{Cell, RefCell}, collections::{BTreeMap, VecDeque}, rc::{Rc, Weak}};
use usi::{Code, Error, Result};

const BUFFER: usize = 64 << 10;
/// The ports for those who do not choose one, as on Linux.
const ANY_PORT: std::ops::Range<u16> = 32768..61000;

enum State { New, Listening { waiting: VecDeque<Rc<Socket>>, limit: usize }, Connected { from: Rc<Pipe>, to: Rc<Pipe> } }
pub struct Socket { state: RefCell<State>, unnamed: String, /** None: not bound. */ name: RefCell<Option<String>>, peer: RefCell<String>, /** Connections come and go while it listens. */ pub changed: Waiters, names: Weak<Names> }
/// Who listens where, or will. Internet addresses are known by their port.
#[derive(Default)]
pub struct Names { bound: RefCell<BTreeMap<String, Weak<Socket>>>, next: Cell<u16> }

/// `:port` for an internet address, and a path as it is.
fn key(name: &str) -> Result<String> {
    if name.starts_with('/') { return Ok(name.into()); }
    let port = name.rsplit_once(':').and_then(|(_, p)| p.parse::<u16>().ok()).ok_or_else(|| Error::new(Code::EINVAL, name))?;
    Ok(format!(":{port}"))
}
impl Names {
    fn taken(&self, key: &str) -> bool { self.bound.borrow().get(key).is_some_and(|s| s.strong_count() > 0) }
    fn free_port(&self) -> Result<u16> {
        for _ in ANY_PORT { let p = self.next.get().clamp(ANY_PORT.start, ANY_PORT.end - 1); self.next.set(if p + 1 == ANY_PORT.end { 0 } else { p + 1 }); if !self.taken(&format!(":{p}")) { return Ok(p); } }
        Err(Code::EADDRINUSE.into())
    }
    fn find(&self, name: &str) -> Result<Rc<Socket>> {
        let missing = if name.starts_with('/') { Code::ENOENT } else { Code::ECONNREFUSED };
        self.bound.borrow().get(&key(name)?).and_then(Weak::upgrade).ok_or(Error::new(missing, name))
    }
}
impl Socket {
    pub fn new(names: &Rc<Names>, unnamed: String) -> Rc<Socket> { Rc::new(Socket { state: RefCell::new(State::New), unnamed, name: RefCell::default(), peer: RefCell::default(), changed: Waiters::default(), names: Rc::downgrade(names) }) }
    pub fn pair(names: &Rc<Names>) -> (Rc<Socket>, Rc<Socket>) { let (a, b) = (Socket::new(names, String::new()), Socket::new(names, String::new())); a.join(&b); (a, b) }
    fn join(&self, other: &Socket) {
        let (x, y) = (Pipe::new(BUFFER), Pipe::new(BUFFER));
        *self.state.borrow_mut() = State::Connected { from: x.clone(), to: y.clone() };
        *other.state.borrow_mut() = State::Connected { from: y, to: x };
    }
    pub fn bind(self: &Rc<Self>, name: &str) -> Result<()> {
        let names = self.names.upgrade().ok_or(Code::EINVAL)?;
        if self.name.borrow().is_some() { return Err(Error::new(Code::EINVAL, "the socket has a name already")); }
        let name = match name.strip_suffix(":0") { Some(host) => format!("{host}:{}", names.free_port()?), None => name.into() };
        let key = key(&name)?;
        if names.taken(&key) { return Err(Error::new(Code::EADDRINUSE, name)); }
        names.bound.borrow_mut().insert(key, Rc::downgrade(self));
        *self.name.borrow_mut() = Some(name);
        Ok(())
    }
    pub fn listen(self: &Rc<Self>, backlog: u32) -> Result<()> {
        if self.name.borrow().is_none() { self.bind("0.0.0.0:0")?; }
        let limit = backlog.clamp(1, 4096) as usize;
        match &mut *self.state.borrow_mut() { State::Connected { .. } => return Err(Code::EINVAL.into()), State::Listening { limit: l, .. } => *l = limit, s => *s = State::Listening { waiting: VecDeque::new(), limit } }
        self.changed.wake();
        Ok(())
    }
    /// The listening socket of that name. None while its queue is full.
    fn offer(&self, to: &Rc<Socket>, at: &str, names: &Rc<Names>) -> Option<Result<()>> {
        let State::Listening { waiting, limit } = &mut *to.state.borrow_mut() else { return Some(Err(Code::ECONNREFUSED.into())) };
        if waiting.len() >= *limit { return None; }
        let other = Socket::new(names, self.unnamed.clone());
        self.join(&other);
        if !at.starts_with('/') && let Ok((a, b)) = self.pipes() { a.unaware.set(true); b.unaware.set(true); }
        *other.name.borrow_mut() = Some(at.into());
        *other.peer.borrow_mut() = self.name.borrow().clone().unwrap_or_default();
        *self.peer.borrow_mut() = at.into();
        waiting.push_back(other);
        Some(Ok(()))
    }
    pub async fn connect(self: &Rc<Self>, name: &str, wait: bool) -> Result<()> {
        match &*self.state.borrow() { State::New => {} State::Connected { .. } => return Err(Code::EISCONN.into()), State::Listening { .. } => return Err(Code::EINVAL.into()) }
        let names = self.names.upgrade().ok_or(Code::EINVAL)?;
        let to = Rc::downgrade(&names.find(name)?);
        if !name.starts_with('/') && self.name.borrow().is_none() { self.bind(if self.unnamed.starts_with('[') { "[::1]:0" } else { "127.0.0.1:0" })?; }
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
    pub fn readable(&self) -> bool { match &*self.state.borrow() { State::Listening { waiting, .. } => !waiting.is_empty(), State::Connected { from, .. } => from.readable(), State::New => true } }
    pub fn writable(&self) -> bool { match &*self.state.borrow() { State::Connected { to, .. } => to.writable(), _ => true } }
}
impl Drop for Socket {
    fn drop(&mut self) {
        if let State::Connected { from, to } = self.state.get_mut() { from.close_reader(); to.close_writer(); }
        self.changed.wake();
        // An accepted connection has the name of the socket that listens, which keeps it.
        if let (Some(names), Some(Ok(k))) = (self.names.upgrade(), self.name.get_mut().as_deref().map(key)) && !names.taken(&k) { names.bound.borrow_mut().remove(&k); }
    }
}
