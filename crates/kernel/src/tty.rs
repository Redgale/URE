use crate::wait::Waiters;
use std::{cell::{Cell, RefCell}, collections::VecDeque, rc::Rc};
use unicode_width::UnicodeWidthChar;
use usi::{Pid, Result};

/// Output the screen has not confirmed yet before writers wait.
const OUTPUT_WINDOW: usize = 256 << 10;

/// Terminal line discipline: editing, echo, Ctrl-C and Ctrl-D in cooked mode; bytes untouched in raw mode.
pub struct Tty {
    raw: Cell<bool>, /** Echo is off. */ silent: Cell<bool>, hung_up: Cell<bool>, size: Cell<(u16, u16)>, foreground: RefCell<Vec<Pid>>,
    line: RefCell<String>, /** Start of a character whose remaining bytes have not arrived. */ partial: RefCell<Vec<u8>>,
    /// Input ready for readers. An empty entry is end of file.
    ready: RefCell<VecDeque<Vec<u8>>>,
    unconfirmed: Cell<usize>, interrupts: Cell<u64>, pub changed: Waiters,
    on_output: Box<dyn Fn(&[u8])>, on_interrupt: Box<dyn Fn(&[Pid])>,
}
impl Tty {
    pub fn new(size: (u16, u16), on_output: Box<dyn Fn(&[u8])>, on_interrupt: Box<dyn Fn(&[Pid])>) -> Rc<Tty> {
        Rc::new(Tty { raw: Cell::default(), silent: Cell::default(), hung_up: Cell::default(), size: Cell::new(size), foreground: RefCell::default(), line: RefCell::default(), partial: RefCell::default(), ready: RefCell::default(), unconfirmed: Cell::default(), interrupts: Cell::default(), changed: Waiters::default(), on_output, on_interrupt })
    }
    pub fn size(&self) -> (u16, u16) { self.size.get() }
    pub fn resize(&self, cols: u16, rows: u16) { self.size.set((cols, rows)); }
    /// Input that nobody has read yet stays readable in the new mode, so typing ahead works.
    pub fn set_raw(&self, raw: bool) {
        if self.raw.replace(raw) == raw { return; }
        if raw {
            self.ready.borrow_mut().retain(|b| !b.is_empty());
            let mut rest = self.take_line();
            rest.append(&mut self.partial.borrow_mut());
            if !rest.is_empty() { self.push(rest); }
        } else {
            let unread: Vec<u8> = self.ready.take().into_iter().flatten().collect();
            self.silent.set(true); self.input(&unread); self.silent.set(false);
        }
    }
    pub fn set_foreground(&self, pids: Vec<Pid>) { *self.foreground.borrow_mut() = pids; }
    /// How often Ctrl-C was pressed. A shell that is busy itself finds out this way.
    pub fn interrupts(&self) -> u64 { self.interrupts.get() }
    pub fn readable(&self) -> bool { self.hung_up.get() || !self.ready.borrow().is_empty() }
    pub fn writable(&self) -> bool { self.hung_up.get() || self.unconfirmed.get() < OUTPUT_WINDOW }
    pub fn hangup(&self) { self.hung_up.set(true); self.changed.wake(); }

    /// Bytes typed by the user.
    pub fn input(&self, bytes: &[u8]) {
        if self.raw.get() { self.push(bytes.to_vec()); return; }
        let mut pending = std::mem::take(&mut *self.partial.borrow_mut());
        pending.extend_from_slice(bytes);
        for chunk in pending.utf8_chunks() {
            chunk.valid().chars().for_each(|c| self.key(c));
            if chunk.invalid().len() < 4 && pending.ends_with(chunk.invalid()) && std::str::from_utf8(chunk.invalid()).is_err_and(|e| e.error_len().is_none()) { *self.partial.borrow_mut() = chunk.invalid().to_vec(); }
        }
    }
    fn push(&self, b: Vec<u8>) { self.ready.borrow_mut().push_back(b); self.changed.wake(); }
    fn take_line(&self) -> Vec<u8> { std::mem::take(&mut *self.line.borrow_mut()).into_bytes() }
    fn key(&self, c: char) {
        match c {
            '\r' | '\n' => { self.echo(b"\r\n"); self.line.borrow_mut().push('\n'); self.push(self.take_line()); }
            '\x7f' | '\x08' => self.erase(|l| l.pop().into_iter().collect()),
            '\x15' => self.erase(std::mem::take),
            '\x17' => self.erase(|l| { let keep = l.trim_end().rfind(' ').map_or(0, |i| i + 1); l.split_off(keep) }),
            '\x04' => self.push(self.take_line()),
            '\x03' => { self.echo(b"^C\r\n"); self.take_line(); self.ready.borrow_mut().clear(); self.interrupts.set(self.interrupts.get() + 1); let f = self.foreground.borrow().clone(); if f.is_empty() { self.push(vec![]); } (self.on_interrupt)(&f); }
            c => { self.line.borrow_mut().push(c); if c.is_control() && c != '\t' { self.echo(&[b'^', (c as u8) ^ 0x40]); } else { self.echo(c.encode_utf8(&mut [0; 4]).as_bytes()); } }
        }
    }
    fn erase(&self, f: impl FnOnce(&mut String) -> String) {
        let gone = f(&mut self.line.borrow_mut());
        for c in gone.chars().rev() { let w = c.width().unwrap_or(2); self.echo(format!("{0}{1}{0}", "\x08".repeat(w), " ".repeat(w)).as_bytes()); }
    }
    /// Waits for input. Empty means end of file.
    pub async fn read(&self, len: usize) -> Vec<u8> {
        self.changed.until(|| {
            let mut q = self.ready.borrow_mut();
            let Some(mut first) = q.pop_front() else { return self.hung_up.get().then(Vec::new) };
            // In raw mode a read also ends after a line, so a line editor never takes input meant for the program it starts.
            let end = if self.raw.get() { first.iter().position(|b| matches!(b, b'\r' | b'\n')).map_or(first.len(), |i| i + 1) } else { first.len() }.min(len);
            if first.len() > end { q.push_front(first.split_off(end)); }
            Some(first)
        }).await
    }

    fn echo(&self, b: &[u8]) { if !self.silent.get() { self.emit(b) } }
    fn emit(&self, b: &[u8]) { self.unconfirmed.set(self.unconfirmed.get() + b.len()); (self.on_output)(b); }
    /// The screen has drawn this many bytes.
    pub fn ack(&self, n: usize) { self.unconfirmed.set(self.unconfirmed.get().saturating_sub(n)); self.changed.wake(); }
    /// Writes program output. Waits while the screen is far behind, so a flood cannot exhaust memory.
    pub async fn write(&self, b: &[u8]) -> Result<()> {
        self.changed.until(|| self.writable().then_some(())).await;
        if self.hung_up.get() { return Err(usi::Code::EIO.into()); }
        if self.raw.get() || !b.contains(&b'\n') { self.emit(b); return Ok(()); }
        let mut out = Vec::with_capacity(b.len() + 64);
        for &c in b { if c == b'\n' { out.push(b'\r'); } out.push(c); }
        self.emit(&out);
        Ok(())
    }
}
