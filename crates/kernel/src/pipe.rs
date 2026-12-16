use crate::wait::Waiters;
use std::{cell::{Cell, RefCell}, collections::VecDeque, rc::Rc};
use usi::{Code, Result};

/// One-way byte stream with a bounded buffer. Each end closes when its last descriptor goes away.
pub struct Pipe { buf: RefCell<VecDeque<u8>>, capacity: usize, writer: Cell<bool>, reader: Cell<bool>, pub changed: Waiters }
impl Pipe {
    pub fn new(capacity: usize) -> Rc<Pipe> { Rc::new(Pipe { buf: RefCell::default(), capacity, writer: Cell::new(true), reader: Cell::new(true), changed: Waiters::default() }) }
    pub fn close_writer(&self) { self.writer.set(false); self.changed.wake(); }
    pub fn close_reader(&self) { self.reader.set(false); self.changed.wake(); }
    pub fn readable(&self) -> bool { !self.buf.borrow().is_empty() || !self.writer.get() }
    pub fn writable(&self) -> bool { self.buf.borrow().len() < self.capacity || !self.reader.get() }
    pub fn len(&self) -> usize { self.buf.borrow().len() }
    pub fn is_empty(&self) -> bool { self.len() == 0 }
    /// Waits for data. Empty means end of stream.
    pub async fn read(&self, len: usize) -> Vec<u8> {
        self.changed.until(|| self.readable().then_some(())).await;
        let out: Vec<u8> = { let mut b = self.buf.borrow_mut(); let n = len.min(b.len()); b.drain(..n).collect() };
        self.changed.wake();
        out
    }
    pub async fn write(&self, mut data: &[u8]) -> Result<()> {
        while !data.is_empty() {
            self.changed.until(|| self.writable().then_some(())).await;
            if !self.reader.get() { return Err(Code::EPIPE.into()); }
            let mut b = self.buf.borrow_mut();
            let n = data.len().min(self.capacity - b.len());
            b.extend(&data[..n]); data = &data[n..];
            drop(b);
            self.changed.wake();
        }
        if self.reader.get() { Ok(()) } else { Err(Code::EPIPE.into()) }
    }
}
