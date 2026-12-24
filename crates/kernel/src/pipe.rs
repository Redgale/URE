use crate::{Desc, wait::Waiters};
use std::{cell::{Cell, RefCell}, collections::VecDeque, rc::Rc};
use usi::{Code, Pid, Result};

/// The first `n` bytes, not one by one.
fn copied(b: &VecDeque<u8>, n: usize) -> Vec<u8> {
    let (x, y) = b.as_slices();
    let mut out = Vec::with_capacity(n);
    out.extend_from_slice(&x[..n.min(x.len())]); out.extend_from_slice(&y[..n - out.len()]);
    out
}
/// What a message counts for beside its bytes, about as on Linux.
const AROUND: usize = 512;
/// One-way byte stream with a bounded buffer. Each end closes when its last descriptor goes away.
pub struct Pipe { /** Whether somebody wants to know who writes. */ pub tells: Cell<bool>, /** Who wrote which bytes. */ writers_of: RefCell<VecDeque<(u64, u64, Pid)>>, /** The lengths of the messages in it, if it keeps them apart. */ messages: Option<RefCell<VecDeque<usize>>>, /** How often something came for readers, and for writers. */ filled: Cell<u64>, drained: Cell<u64>, buf: RefCell<VecDeque<u8>>, capacity: usize, /** How many have each end open, and how many ever had. */ writers: Cell<u32>, readers: Cell<u32>, wrote: Cell<u32>, did_read: Cell<u32>, /** Its number and mode, if it has a name. */ pub named: Option<(u64, u16)>, /** The next write to nobody seems to succeed, as on a network, which hears of it only by the answer. */ pub unaware: Cell<bool>, pub changed: Waiters, /** How many bytes have been taken out. */ out: Cell<u64>, /** Descriptors that travel with bytes, and with which: from, to. */ passed: RefCell<VecDeque<(u64, u64, Vec<Rc<Desc>>)>> }
impl Pipe {
    pub fn new(capacity: usize) -> Rc<Pipe> { Pipe::made(capacity, None) }
    /// One that keeps messages apart.
    pub fn of_messages(capacity: usize) -> Rc<Pipe> { Pipe::made(capacity, Some(RefCell::default())) }
    fn made(capacity: usize, messages: Option<RefCell<VecDeque<usize>>>) -> Rc<Pipe> { Rc::new(Pipe { tells: Cell::default(), writers_of: RefCell::default(), messages, buf: RefCell::default(), capacity, writers: Cell::new(1), readers: Cell::new(1), wrote: Cell::new(1), did_read: Cell::new(1), named: None, unaware: Cell::default(), filled: Cell::default(), drained: Cell::default(), changed: Waiters::default(), out: Cell::default(), passed: RefCell::default() }) }
    /// One with a name (`mkfifo`), which nobody has open yet.
    pub fn with_name(capacity: usize, ino: u64, mode: u16) -> Rc<Pipe> {
        let none = || Cell::new(0);
        Rc::new(Pipe { tells: Cell::default(), writers_of: RefCell::default(), messages: None, buf: RefCell::default(), capacity, writers: none(), readers: none(), wrote: none(), did_read: none(), named: Some((ino, mode)), unaware: Cell::default(), filled: Cell::default(), drained: Cell::default(), changed: Waiters::default(), out: Cell::default(), passed: RefCell::default() })
    }
    pub fn open_writer(&self) { self.writers.set(self.writers.get() + 1); self.wrote.set(self.wrote.get().wrapping_add(1)); self.news(true, true); }
    pub fn open_reader(&self) { self.readers.set(self.readers.get() + 1); self.did_read.set(self.did_read.get().wrapping_add(1)); self.news(true, true); }
    fn news(&self, readers: bool, writers: bool) { self.filled.set(self.filled.get() + readers as u64); self.drained.set(self.drained.get() + writers as u64); self.changed.wake(); }
    /// How often there was something new for those who read, or write.
    pub fn count(&self, reading: bool, writing: bool) -> u64 { (if reading { self.filled.get() } else { 0 }) + if writing { self.drained.get() } else { 0 } }
    /// Whoever opens one end waits until somebody has the other one, or had it meanwhile.
    pub async fn meet(&self, writing: bool) {
        let (now, ever) = if writing { (&self.readers, &self.did_read) } else { (&self.writers, &self.wrote) };
        let before = ever.get();
        self.changed.until(|| (now.get() > 0 || ever.get() != before).then_some(())).await;
    }
    pub fn close_writer(&self) { self.writers.set(self.writers.get().saturating_sub(1)); self.news(true, true); }
    pub fn close_reader(&self) {
        self.readers.set(self.readers.get().saturating_sub(1));
        if self.reader_gone() { let never = self.passed.take(); drop(never); }
        self.news(true, true);
    }
    pub fn readable(&self) -> bool { !self.is_empty() || self.writers.get() == 0 }
    pub fn writable(&self) -> bool { self.reader_gone() || match &self.messages { None => self.len() < self.capacity, Some(m) => (self.len() + m.borrow().len() * AROUND) * 4 <= self.capacity } }
    /// Not before there was one.
    pub fn writer_gone(&self) -> bool { self.writers.get() == 0 && self.wrote.get() != 0 }
    pub fn reader_gone(&self) -> bool { self.readers.get() == 0 }
    pub fn len(&self) -> usize { self.buf.borrow().len() }
    pub fn is_empty(&self) -> bool { self.messages.as_ref().map_or(self.len(), |m| m.borrow().len()) == 0 }
    /// The length of the first message, or of everything.
    fn first(&self) -> usize { match &self.messages { Some(m) => m.borrow().front().copied().unwrap_or(0), None => self.len() } }
    /// Whether this message fits now, or ever would.
    fn fits(&self, n: usize) -> Result<bool> {
        let Some(m) = &self.messages else { return Ok(true) };
        if n + AROUND > self.capacity { return Err(Code::EMSGSIZE.into()); }
        Ok(self.len() + n + (m.borrow().len() + 1) * AROUND <= self.capacity)
    }
    /// Waits for data. Empty means end of stream.
    pub async fn read(&self, len: usize) -> Vec<u8> { self.take(len, |b| len.min(b.len())).await }
    /// Like `read`, but leaves the data.
    pub async fn peek(&self, len: usize) -> Vec<u8> { self.changed.until(|| self.readable().then_some(())).await; copied(&self.buf.borrow(), len.min(self.first())) }
    /// Waits for a whole line, the end, or `len` bytes.
    pub async fn read_line(&self, len: usize) -> Vec<u8> {
        let mut out = vec![];
        while out.len() < len && out.last() != Some(&b'\n') {
            let b = self.take(len, |b| b.iter().position(|c| *c == b'\n').map_or(b.len(), |i| i + 1).min(len - out.len())).await;
            if b.is_empty() { break; }
            out.extend(b);
        }
        out
    }
    async fn take(&self, most: usize, count: impl Fn(&VecDeque<u8>) -> usize) -> Vec<u8> {
        self.changed.until(|| self.readable().then_some(())).await;
        // Of a message, what nobody asked for is lost.
        let whole = self.messages.as_ref().map(|m| m.borrow_mut().pop_front().unwrap_or(0));
        let mut out = { let mut b = self.buf.borrow_mut(); let n = whole.unwrap_or(count(&b)); let out = copied(&b, n); b.drain(..n); out };
        // Descriptors that nobody asked for are closed.
        while let Some(unwanted) = self.next_passed(out.len()) { drop(unwanted); }
        self.out.set(self.out.get() + out.len() as u64);
        while self.writers_of.borrow().front().is_some_and(|w| w.1 <= self.out.get()) { self.writers_of.borrow_mut().pop_front(); }
        if whole.is_some() { out.truncate(most); }
        self.news(false, true);
        out
    }
    /// The last `n` bytes are from `who`.
    fn signed(&self, n: usize, who: Pid) {
        if !self.tells.get() || n == 0 { return; }
        let end = self.out.get() + self.len() as u64;
        let mut all = self.writers_of.borrow_mut();
        match all.back_mut() { Some(l) if l.2 == who && l.1 == end - n as u64 => l.1 = end, _ => all.push_back((end - n as u64, end, who)) }
    }
    /// Who wrote the next bytes (0: nobody knows), and how many of them.
    fn writer(&self) -> (Pid, usize) {
        let at = self.out.get();
        match self.writers_of.borrow().front() { Some((from, to, who)) if *from <= at => (*who, (to - at) as usize), Some((from, ..)) => (0, (from - at) as usize), None => (0, usize::MAX) }
    }
    /// Descriptors that come with one of the next `n` bytes.
    fn next_passed(&self, n: usize) -> Option<Vec<Rc<Desc>>> {
        let mut all = self.passed.borrow_mut();
        if all.front()?.0 >= self.out.get() + n as u64 { return None; }
        all.pop_front().map(|p| p.2)
    }
    /// Reads, and takes the descriptors that came with the bytes: those of one `pass`, behind whose bytes it ends.
    /// With `tell` it also ends where another program's bytes begin. Says who wrote them.
    pub(crate) async fn read_passed(&self, len: usize, tell: bool) -> (Vec<u8>, Vec<Rc<Desc>>, Pid) {
        self.changed.until(|| self.readable().then_some(())).await;
        let mut n = if self.messages.is_some() { self.first() } else { len.min(self.len()) };
        if let Some((from, to, _)) = self.passed.borrow().front() && *from < self.out.get() + n as u64 { n = n.min((to - self.out.get()) as usize); }
        let (who, of) = self.writer();
        if tell && self.messages.is_none() { n = n.min(of); }
        let fds = self.next_passed(n).unwrap_or_default();
        (self.take(len, |_| n).await, fds, who)
    }
    /// Like `write_now`, with descriptors.
    pub(crate) fn pass_now(&self, data: &[u8], fds: &[Rc<Desc>], who: Pid) -> Result<usize> {
        let from = self.out.get() + self.len() as u64;
        let gone = self.reader_gone();
        let n = self.write_now(data, who)?;
        if n > 0 && !gone && !fds.is_empty() { self.passed.borrow_mut().push_back((from, from + n as u64, fds.to_vec())); }
        Ok(n)
    }
    /// How much `write_now` takes.
    pub fn space(&self) -> usize { self.capacity - self.len() }
    /// Until `write_now` takes something of so many bytes.
    pub async fn room(&self, n: usize) { self.changed.until(|| (self.reader_gone() || self.messages.is_some() && self.fits(n).unwrap_or(true) || self.messages.is_none() && self.capacity - self.len() >= n.clamp(1, 4096)).then_some(())).await; }
    /// Writes what fits now. Up to 4,096 bytes are never divided.
    pub fn write_now(&self, data: &[u8], who: Pid) -> Result<usize> {
        if data.is_empty() && self.messages.is_none() { return Ok(0); }
        if self.reader_gone() { return if self.unaware.take() { Ok(data.len()) } else { Err(Code::EPIPE.into()) }; }
        if let Some(m) = &self.messages {
            if !self.fits(data.len())? { return Err(Code::EAGAIN.into()); }
            m.borrow_mut().push_back(data.len()); self.buf.borrow_mut().extend(data);
            self.signed(data.len(), who);
            self.news(true, false);
            return Ok(data.len());
        }
        let mut b = self.buf.borrow_mut();
        let n = data.len().min(self.capacity - b.len());
        if n == 0 || n < data.len() && data.len() <= 4096 { return Err(Code::EAGAIN.into()); }
        b.extend(&data[..n]);
        drop(b);
        self.signed(n, who);
        self.news(true, false);
        Ok(n)
    }
    pub async fn write(&self, data: &[u8]) -> Result<()> { self.write_counting(data, &Cell::default(), 0).await }
    /// `done` tells how much was written, also when this is abandoned half-way.
    pub async fn write_counting(&self, mut data: &[u8], done: &Cell<usize>, who: Pid) -> Result<()> {
        if self.messages.is_some() { loop { match self.write_now(data, who) { Err(e) if e.code == Code::EAGAIN => self.room(data.len()).await, r => { done.set(r?); return Ok(()); } } } }
        while !data.is_empty() {
            self.changed.until(|| self.writable().then_some(())).await;
            if self.reader_gone() { if self.unaware.take() { done.set(done.get() + data.len()); return Ok(()); } return Err(Code::EPIPE.into()); }
            let mut b = self.buf.borrow_mut();
            let n = data.len().min(self.capacity - b.len());
            b.extend(&data[..n]); data = &data[n..]; done.set(done.get() + n);
            drop(b);
            self.signed(n, who);
            self.news(true, false);
        }
        Ok(())
    }
}
