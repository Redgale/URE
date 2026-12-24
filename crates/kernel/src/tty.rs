use crate::wait::Waiters;
use std::{cell::{Cell, RefCell}, collections::VecDeque, rc::Rc};
use unicode_width::UnicodeWidthChar;
use usi::{Pid, Result, Signal, TtyMode};

/// Output the screen has not confirmed yet before writers wait.
const OUTPUT_WINDOW: usize = 256 << 10;

/// Sends a signal to a process group. False when that changed nothing.
pub type ToGroup = Box<dyn Fn(&Tty, Pid, Signal) -> bool>;

/// Terminal line discipline: editing, echo, Ctrl-C and Ctrl-D in cooked mode; bytes untouched in raw mode.
pub struct Tty {
    /** Who may open it, which nobody but its user can anyway. */ pub rights: Cell<u16>,
    mode: Cell<TtyMode>, /** What was typed ahead is being read again. */ silent: Cell<bool>, hung_up: Cell<bool>, size: Cell<(u16, u16)>, foreground: RefCell<Vec<Pid>>, /** The process group in the foreground, or 0. */ group: Cell<Pid>, to_group: RefCell<Option<ToGroup>>,
    line: RefCell<String>, /** Start of a character whose remaining bytes have not arrived. */ partial: RefCell<Vec<u8>>,
    /// Input ready for readers. An empty entry is end of file.
    ready: RefCell<VecDeque<Vec<u8>>>,
    unconfirmed: Cell<usize>, interrupts: Cell<u64>, pub changed: Waiters,
    on_output: Box<dyn Fn(&[u8])>, on_interrupt: Box<dyn Fn(&[Pid])>,
    /// Its name is `/dev/pts/` and this.
    pub number: Cell<u32>,
    /// The launch that may open it by its name, and the session that it belongs to, or 0.
    pub owner: Cell<Pid>, pub session: Cell<Pid>,
    /// Of a pseudo-terminal: what was printed and nobody has read yet. A program reads it, instead of a screen.
    printed: Option<RefCell<VecDeque<u8>>>,
    /// Descriptors for this end, and whether there ever was one. Nobody may open it while it is `locked`.
    users: Cell<u32>, used: Cell<bool>, pub locked: Cell<bool>,
}
impl Tty {
    pub fn new(size: (u16, u16), on_output: Box<dyn Fn(&[u8])>, on_interrupt: Box<dyn Fn(&[Pid])>) -> Rc<Tty> {
        Rc::new(Tty { rights: Cell::new(0o620), mode: Cell::new(TtyMode::COOKED), number: Cell::default(), owner: Cell::default(), session: Cell::default(), printed: None, users: Cell::default(), used: Cell::default(), locked: Cell::default(), silent: Cell::default(), hung_up: Cell::default(), size: Cell::new(size), foreground: RefCell::default(), group: Cell::default(), to_group: RefCell::default(), line: RefCell::default(), partial: RefCell::default(), ready: RefCell::default(), unconfirmed: Cell::default(), interrupts: Cell::default(), changed: Waiters::default(), on_output, on_interrupt })
    }
    /// One whose screen is a program.
    pub fn pseudo() -> Tty {
        let mut t = Rc::into_inner(Tty::new((0, 0), Box::new(|_| {}), Box::new(|_| {}))).expect("a new one");
        t.printed = Some(RefCell::default()); t.locked.set(true);
        t
    }
    pub fn is_pseudo(&self) -> bool { self.printed.is_some() }
    pub(crate) fn opened(&self) { self.users.set(self.users.get() + 1); self.used.set(true); self.changed.wake(); }
    pub(crate) fn closed(&self) { self.users.set(self.users.get() - 1); self.changed.wake(); }
    /// All programs have closed their end.
    pub fn deserted(&self) -> bool { self.used.get() && self.users.get() == 0 }
    pub fn is_hung_up(&self) -> bool { self.hung_up.get() }
    /// For the program that is the screen: what was printed. None while there is nothing, an error when nobody can print any more.
    pub fn take_printed(&self, len: usize) -> Option<Result<Vec<u8>>> {
        let mut b = self.printed.as_ref()?.borrow_mut();
        if b.is_empty() { return self.deserted().then(|| Err(usi::Code::EIO.into())); }
        let n = b.len().min(len);
        let part = b.drain(..n).collect();
        drop(b);
        self.ack(n);
        Some(Ok(part))
    }
    pub fn has_printed(&self) -> bool { self.printed.as_ref().is_some_and(|b| !b.borrow().is_empty()) }
    /// Whether the screen may type more. Not when nobody reads for long.
    pub fn takes_keys(&self) -> bool { self.ready.borrow().iter().map(Vec::len).sum::<usize>() < OUTPUT_WINDOW }
    /// How much can be read, on this end or on that of the screen.
    pub fn waiting(&self, screen: bool) -> usize {
        if screen { return self.printed.as_ref().map_or(0, |b| b.borrow().len()); }
        let q = self.ready.borrow();
        if self.mode.get().canonical { q.front().map_or(0, Vec::len) } else { q.iter().map(Vec::len).sum() }
    }
    pub fn flush(&self, typed: bool, printed: bool) {
        if typed { self.ready.borrow_mut().clear(); self.take_line(); self.partial.borrow_mut().clear(); }
        if printed && let Some(b) = &self.printed { let n = b.borrow_mut().drain(..).count(); self.ack(n); }
        self.changed.wake();
    }
    /// The screen has gone. Whoever is in front, and the leader of the session, hear of it.
    pub(crate) fn screen_gone(&self) {
        self.hangup();
        let (front, leader) = (self.group.get(), self.session.replace(0));
        for g in [leader, front].into_iter().filter(|g| *g != 0).take(if front == leader { 1 } else { 2 }) { if let Some(f) = self.to_group.borrow().as_ref() { f(self, g, Signal::Hup); f(self, g, Signal::Cont); } }
    }
    pub fn size(&self) -> (u16, u16) { self.size.get() }
    pub fn resize(&self, cols: u16, rows: u16) { if self.size.replace((cols, rows)) != (cols, rows) { self.signal(Signal::Winch); } }
    pub(crate) fn on_signal(&self, f: ToGroup) { *self.to_group.borrow_mut() = Some(f); }
    pub fn group(&self) -> Pid { self.group.get() }
    pub fn set_group(&self, g: Pid) { self.group.set(g); self.changed.wake(); }
    fn signal(&self, s: Signal) -> bool { let g = self.group.get(); g != 0 && self.to_group.borrow().as_ref().is_some_and(|f| f(self, g, s)) }
    pub fn mode(&self) -> TtyMode { self.mode.get() }
    pub fn set_raw(&self, raw: bool) { self.set_mode(if raw { TtyMode::RAW } else { TtyMode::COOKED }); }
    /// Input that nobody has read yet stays readable in the new mode, so typing ahead works.
    pub fn set_mode(&self, to: TtyMode) {
        let was = self.mode.replace(to);
        if was.canonical == to.canonical { return; }
        if was.canonical {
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
        let mode = self.mode.get();
        if !mode.canonical {
            let mut out = Vec::with_capacity(bytes.len());
            for &b in bytes {
                if let Some(s) = key_signal(&mode, b).filter(|_| mode.signals) { out.clear(); self.ready.borrow_mut().clear(); self.interrupt(b, s); continue; }
                out.push(if b == b'\r' && mode.cr_to_nl { b'\n' } else { b });
            }
            if out.is_empty() { return; }
            if mode.echo { if out.contains(&b'\n') { self.echo(String::from_utf8_lossy(&out).replace('\n', "\r\n").as_bytes()); } else { self.echo(&out); } }
            self.push(out);
            return;
        }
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
        let mode = self.mode.get();
        let is = |key: usize, c: char| mode.keys[key] != 0 && mode.keys[key] as u32 == c as u32;
        match c {
            '\r' | '\n' => { self.echo(b"\r\n"); self.line.borrow_mut().push('\n'); self.push(self.take_line()); }
            c if is(ERASE, c) || c == '\x08' && mode.keys[ERASE] == 127 => self.erase(|l| l.pop().into_iter().collect()),
            c if is(KILL, c) => self.erase(std::mem::take),
            c if is(WORD, c) => self.erase(|l| { let keep = l.trim_end().rfind(' ').map_or(0, |i| i + 1); l.split_off(keep) }),
            c if is(END, c) => self.push(self.take_line()),
            c if mode.signals && c.is_ascii() && key_signal(&mode, c as u8).is_some() => {
                let s = key_signal(&mode, c as u8).unwrap_or(Signal::Int);
                self.take_line(); self.ready.borrow_mut().clear();
                self.interrupt(c as u8, s);
            }
            c => { self.line.borrow_mut().push(c); if c.is_control() && c != '\t' { self.echo(&[b'^', (c as u8) ^ 0x40]); } else { self.echo(c.encode_utf8(&mut [0; 4]).as_bytes()); } }
        }
    }
    /// Ctrl-C and its relatives. A shell names the programs to interrupt, or puts a group in the foreground.
    fn interrupt(&self, key: u8, s: Signal) {
        if self.mode.get().echo { self.echo(&[b'^', key ^ 0x40]); if s == Signal::Int && self.mode.get().canonical && !self.is_pseudo() { self.echo(b"\r\n"); } }
        let named = self.foreground.borrow().clone();
        if s == Signal::Int {
            self.interrupts.set(self.interrupts.get() + 1);
            (self.on_interrupt)(&named);
        }
        // With nobody to interrupt, at least a waiting reader gets to look again.
        if named.is_empty() && !self.signal(s) && s == Signal::Int && self.mode.get().canonical && !self.is_pseudo() { self.push(vec![]); }
    }
    fn erase(&self, f: impl FnOnce(&mut String) -> String) {
        let gone = f(&mut self.line.borrow_mut());
        for c in gone.chars().rev() { let w = c.width().unwrap_or(2); self.echo(format!("{0}{1}{0}", "\x08".repeat(w), " ".repeat(w)).as_bytes()); }
    }
    /// Waits for input. Empty means end of file.
    pub async fn read(&self, len: usize) -> Vec<u8> { self.changed.until(|| self.try_read(len)).await }
    pub fn try_read(&self, len: usize) -> Option<Vec<u8>> {
        let mut q = self.ready.borrow_mut();
        let Some(mut first) = q.pop_front() else { return self.hung_up.get().then(Vec::new) };
        // A program at the other end hears of everything at once, as on Linux.
        let whole = self.is_pseudo() && !self.mode.get().canonical;
        while whole && first.len() < len && let Some(more) = q.pop_front() { first.extend(more); }
        // In raw mode a read also ends after a line, so a line editor never takes input meant for the program it starts.
        let end = if whole || self.mode.get().canonical { first.len() } else { first.iter().position(|b| matches!(b, b'\r' | b'\n')).map_or(first.len(), |i| i + 1) }.min(len);
        if first.len() > end { q.push_front(first.split_off(end)); }
        Some(first)
    }

    fn echo(&self, b: &[u8]) { if !self.silent.get() && self.mode.get().echo { self.emit(b) } }
    fn emit(&self, b: &[u8]) {
        self.unconfirmed.set(self.unconfirmed.get() + b.len());
        if let Some(p) = &self.printed { p.borrow_mut().extend(b); self.changed.wake(); } else { (self.on_output)(b); }
    }
    /// The screen has drawn this many bytes.
    pub fn ack(&self, n: usize) { self.unconfirmed.set(self.unconfirmed.get().saturating_sub(n)); self.changed.wake(); }
    /// Writes program output. Waits while the screen is far behind, so a flood cannot exhaust memory.
    pub async fn write(&self, b: &[u8]) -> Result<()> {
        self.changed.until(|| self.writable().then_some(())).await;
        if self.hung_up.get() { return Err(usi::Code::EIO.into()); }
        if !self.mode.get().nl_to_crnl || !b.contains(&b'\n') { self.emit(b); return Ok(()); }
        let mut out = Vec::with_capacity(b.len() + 64);
        for &c in b { if c == b'\n' { out.push(b'\r'); } out.push(c); }
        self.emit(&out);
        Ok(())
    }
}
/// The places of keys in `TtyMode::keys`.
const ERASE: usize = 2;
const KILL: usize = 3;
const END: usize = 4;
const WORD: usize = 14;
fn key_signal(m: &TtyMode, b: u8) -> Option<Signal> { [(0, Signal::Int), (1, Signal::Quit), (10, Signal::Tstp)].into_iter().find(|(k, _)| b != 0 && m.keys[*k] == b).map(|(_, s)| s) }
