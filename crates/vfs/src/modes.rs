//! Modes of files and folders (`chmod`). Browsers have none, so URE keeps those that somebody set, as it keeps links (ADR 0041).
//! What has none is as usual: 644 for a file, 755 for a folder.
use crate::{Inner, links::{Notes, escape, unescape}, err};
use std::{cell::{Cell, RefCell}, collections::BTreeMap, ops::Bound};
use usi::{Code, NodeKind, OpenFlags, Result};

/// Each line: the path, and the mode with the kind of file in octal, with a tab between. A path alone: it is as usual again.
const FILE: &str = "/.ure/modes";
const DIR: u32 = 0o40000;
const REGULAR: u32 = 0o100000;

#[derive(Default)]
pub(crate) struct Modes { all: RefCell<BTreeMap<String, u32>>, notes: Notes, /** Folders that do not let everyone through. */ closed: Cell<usize> }
fn closes(mode: u32) -> bool { mode & DIR != 0 && mode & 0o100 == 0 }
fn usual(dir: bool) -> u16 { if dir { 0o755 } else { 0o644 } }

impl Inner {
    pub(crate) async fn load_modes(&self) -> Result<()> {
        let Some(text) = self.load_notes(FILE, &self.modes.notes).await? else { return Ok(()) };
        for l in text.lines() {
            let (at, mode) = l.split_once('\t').map_or((l, None), |(at, m)| (at, u32::from_str_radix(m, 8).ok()));
            let at = unescape(at);
            if !at.starts_with('/') { continue; }
            match mode { Some(m) => { self.modes.all.borrow_mut().insert(at, m); } None => { self.modes.all.borrow_mut().remove(&at); } }
        }
        self.modes.closed.set(self.modes.all.borrow().values().filter(|m| closes(**m)).count());
        Ok(())
    }
    /// Must not be called by whoever holds `names`.
    pub(crate) async fn save_modes(&self) -> Result<()> {
        self.save_notes(FILE, &self.modes.notes, || self.modes.all.borrow().len(), || self.modes.all.borrow().iter().map(|(at, m)| format!("{}\t{m:o}\n", escape(at))).collect()).await
    }
    /// The mode that somebody set.
    pub fn mode(&self, path: &str) -> Option<u16> { let path = &*self.real(path); self.pipe_mode(path).or_else(|| self.modes.all.borrow().get(path).map(|m| (m & 0o7777) as u16)) }
    fn put_mode(&self, path: &str, mode: u32) {
        self.modes.notes.add(&format!("{}\t{mode:o}\n", escape(path)));
        let was = self.modes.all.borrow_mut().insert(path.into(), mode);
        self.modes.closed.set(self.modes.closed.get() + closes(mode) as usize - was.is_some_and(closes) as usize);
    }
    pub(crate) fn drop_mode(&self, path: &str) -> Option<u32> {
        let was = self.modes.all.borrow_mut().remove(path)?;
        self.modes.notes.add(&format!("{}\n", escape(path)));
        self.modes.closed.set(self.modes.closed.get() - closes(was) as usize);
        Some(was)
    }
    /// Something new is at `path`.
    pub(crate) fn born(&self, path: &str, mode: Option<u16>, dir: bool) {
        match mode.filter(|m| *m != usual(dir)) { Some(m) => self.put_mode(path, m as u32 | if dir { DIR } else { REGULAR }), None => { self.drop_mode(path); } }
    }
    pub(crate) fn move_mode(&self, from: &str, to: &str) { let was = self.drop_mode(from); match was { Some(m) => self.put_mode(to, m), None => { self.drop_mode(to); } } }
    /// A folder is new or gone: so is what was below one of its name before.
    pub(crate) fn forget_modes(&self, dir: &str) {
        let start = format!("{dir}/");
        let all: Vec<String> = self.modes.all.borrow().range::<str, _>((Bound::Included(start.as_str()), Bound::Unbounded)).map(|(p, _)| p).take_while(|p| p.starts_with(&start)).cloned().collect();
        for p in all { self.drop_mode(&p); }
    }
    pub async fn set_mode(&self, path: &str, mode: u16) -> Result<()> {
        let _change = self.change();
        let (path, mode) = (&*self.real(path), mode & 0o7777);
        if self.set_pipe_mode(path, mode) { return self.save_notes_of_links().await; }
        let dir = match self.stat(path).await?.kind { NodeKind::Dir => true, NodeKind::File => false, _ => return err(Code::ENOTSUP, path) };
        // Files without a mode count as programs when they look like one. So of a program this has to be kept.
        if mode != usual(dir) || !dir && self.is_program(path).await { self.put_mode(path, mode as u32 | if dir { DIR } else { REGULAR }); } else { self.drop_mode(path); }
        self.save_modes().await
    }
    /// Whether it begins like a program or a script.
    pub async fn is_program(&self, path: &str) -> bool {
        let Ok(n) = self.open(path, OpenFlags { read: true, ..OpenFlags::default() }).await else { return false };
        let head = self.read(&n, 0, 4).await;
        self.release(n);
        head.is_ok_and(|h| h.starts_with(b"#!") || h == b"\0asm")
    }
    /// Whether all folders above a path let their owner through.
    pub fn reachable(&self, path: &str) -> bool {
        if self.modes.closed.get() == 0 { return true; }
        let all = self.modes.all.borrow();
        let mut p = path;
        while p != "/" { p = crate::path::dirname(p); if all.get(p).is_some_and(|m| closes(*m)) { return false; } }
        true
    }
}
