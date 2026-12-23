//! `/dev/clipboard`: text that programs and the desktop copy and paste (ADR 0045). A file, so that every language and the shell can use it.
use crate::{Host, Kernel, wait::Waiters};
use std::{cell::{Cell, RefCell}, rc::Rc};
use usi::{Code, OpenFlags, Result};

pub const PATH: &str = "/dev/clipboard";
/// More than anybody pastes, and little enough to keep.
const MOST: usize = 16 << 20;

pub struct Clipboard { text: RefCell<Rc<Vec<u8>>>, /** Counts texts; 0 is before the first. */ nth: Cell<u64>, changed: Waiters, host: Rc<dyn Host> }
impl Clipboard {
    pub fn new(host: Rc<dyn Host>) -> Rc<Clipboard> { Rc::new(Clipboard { text: RefCell::default(), nth: Cell::default(), changed: Waiters::default(), host }) }
    fn put(&self, text: Vec<u8>) { *self.text.borrow_mut() = Rc::new(text); self.nth.set(self.nth.get() + 1); self.changed.wake(); }
    pub fn open(self: &Rc<Self>, desktop: bool, f: &OpenFlags) -> Clip {
        Clip { of: self.clone(), desktop, append: f.append, seen: Cell::default(), shows: RefCell::default(), written: RefCell::new((f.write && f.truncate).then(Vec::new)) }
    }
}
/// The clipboard, opened. What is written is on it when the last descriptor closes, so nobody pastes half of it.
pub struct Clip { of: Rc<Clipboard>, desktop: bool, append: bool, /** The text that this one read last, and one more than its number. */ seen: Cell<u64>, shows: RefCell<Rc<Vec<u8>>>, written: RefCell<Option<Vec<u8>>> }
impl Clip {
    /// From the start, it is what the clipboard has now; after that, the rest of the same text.
    pub fn read(&self, at: u64, len: usize) -> Vec<u8> {
        if at == 0 { self.seen.set(self.of.nth.get() + 1); *self.shows.borrow_mut() = self.of.text.borrow().clone(); }
        let text = self.shows.borrow();
        let from = (at.min(text.len() as u64)) as usize;
        text[from..from.saturating_add(len).min(text.len())].to_vec()
    }
    pub fn write(&self, data: &[u8]) -> Result<()> {
        if data.is_empty() { return Ok(()); }
        let mut w = self.written.borrow_mut();
        let w = w.get_or_insert_with(|| if self.append { self.of.text.borrow().to_vec() } else { vec![] });
        if w.len() + data.len() > MOST { return Err(Code::ENOSPC.into()); }
        w.extend(data);
        Ok(())
    }
    /// Whether there is a text that this one has not read.
    pub fn readable(&self) -> bool { self.seen.get() != self.of.nth.get() + 1 }
    pub fn changed(&self) -> &Waiters { &self.of.changed }
}
impl Kernel {
    /// The user copied this in the page or outside URE.
    pub fn copied_outside(&self, text: String) { self.clipboard.put(text.into_bytes()); }
}
impl Drop for Clip {
    fn drop(&mut self) {
        let Some(text) = self.written.take() else { return };
        // The page knows what it gave.
        if !self.desktop { self.of.host.copied(String::from_utf8_lossy(&text).into_owned()); }
        self.of.put(text);
    }
}
