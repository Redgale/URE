use crate::wait::Waiters;
use std::{cell::{Cell, RefCell}, collections::VecDeque, rc::Rc};
use usi::{Code, Result};

/// One-way byte stream with a bounded buffer. Each end closes when its last descriptor goes away.
pub struct Pipe { buf: RefCell<VecDeque<u8>>, capacity: usize, writer: Cell<bool>, reader: Cell<bool>, /** The next write to nobody seems to succeed, as on a network, which hears of it only by the answer. */ pub unaware: Cell<bool>, pub changed: Waiters }
impl Pipe {
    pub fn new(capacity: usize) -> Rc<Pipe> { Rc::new(Pipe { buf: RefCell::default(), capacity, writer: Cell::new(true), reader: Cell::new(true), unaware: Cell::default(), changed: Waiters::default() }) }
    pub fn close_writer(&self) { self.writer.set(false); self.changed.wake(); }
    pub fn close_reader(&self) { self.reader.set(false); self.changed.wake(); }
    pub fn readable(&self) -> bool { !self.buf.borrow().is_empty() || !self.writer.get() }
    pub fn writable(&self) -> bool { self.buf.borrow().len() < self.capacity || !self.reader.get() }
    pub fn writer_gone(&self) -> bool { !self.writer.get() }
    pub fn reader_gone(&self) -> bool { !self.reader.get() }
    pub fn len(&self) -> usize { self.buf.borrow().len() }
    pub fn is_empty(&self) -> bool { self.len() == 0 }
    /// Waits for data. Empty means end of stream.
    pub async fn read(&self, len: usize) -> Vec<u8> { self.take(|b| len.min(b.len())).await }
    /// Like `read`, but leaves the data.
    pub async fn peek(&self, len: usize) -> Vec<u8> { self.changed.until(|| self.readable().then_some(())).await; self.buf.borrow().iter().take(len).copied().collect() }
    /// Waits for a whole line, the end, or `len` bytes.
    pub async fn read_line(&self, len: usize) -> Vec<u8> {
        let mut out = vec![];
        while out.len() < len && out.last() != Some(&b'\n') {
            let b = self.take(|b| b.iter().position(|c| *c == b'\n').map_or(b.len(), |i| i + 1).min(len - out.len())).await;
            if b.is_empty() { break; }
            out.extend(b);
        }
        out
    }
    async fn take(&self, count: impl Fn(&VecDeque<u8>) -> usize) -> Vec<u8> {
        self.changed.until(|| self.readable().then_some(())).await;
        let out: Vec<u8> = { let mut b = self.buf.borrow_mut(); let n = count(&b); b.drain(..n).collect() };
        self.changed.wake();
        out
    }
    /// Writes what fits now. Up to 4,096 bytes are never divided.
    pub fn write_now(&self, data: &[u8]) -> Result<usize> {
        if data.is_empty() { return Ok(0); }
        if self.reader_gone() { return if self.unaware.take() { Ok(data.len()) } else { Err(Code::EPIPE.into()) }; }
        let mut b = self.buf.borrow_mut();
        let n = data.len().min(self.capacity - b.len());
        if n == 0 || n < data.len() && data.len() <= 4096 { return Err(Code::EAGAIN.into()); }
        b.extend(&data[..n]);
        drop(b);
        self.changed.wake();
        Ok(n)
    }
    pub async fn write(&self, data: &[u8]) -> Result<()> { self.write_counting(data, &Cell::default()).await }
    /// `done` tells how much was written, also when this is abandoned half-way.
    pub async fn write_counting(&self, mut data: &[u8], done: &Cell<usize>) -> Result<()> {
        while !data.is_empty() {
            self.changed.until(|| self.writable().then_some(())).await;
            if self.reader_gone() { if self.unaware.take() { done.set(done.get() + data.len()); return Ok(()); } return Err(Code::EPIPE.into()); }
            let mut b = self.buf.borrow_mut();
            let n = data.len().min(self.capacity - b.len());
            b.extend(&data[..n]); data = &data[n..]; done.set(done.get() + n);
            drop(b);
            self.changed.wake();
        }
        Ok(())
    }
}
