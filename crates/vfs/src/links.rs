//! Symbolic links (ADR 0037). Browsers have none, so URE keeps them itself: all in memory, and in one file of the folder, to which
//! each change adds a line. Where something real appears in the place of a link, the link is gone.
use crate::{Inner, NO_TIME_MS, err, ignore, path::{basename, dirname, join}};
use futures::lock::Mutex;
use std::{cell::{Cell, RefCell}, collections::BTreeMap, ops::Bound};
use usi::{Code, NodeKind, OpenFlags, Result, Stat};

/// Each line: the path, where the link leads, and since when (in milliseconds), with tabs between. A path alone: it is gone.
/// For a named pipe: the path, nothing, the time, and its mode in octal.
const FILE: &str = "/.ure/links";
/// As on Linux.
const MOST: usize = 40;
/// When the file has this many lines more than twice what it needs, it is written anew.
const SPARE_LINES: usize = 1000;

#[derive(Clone)]
struct Link { to: String, mtime_ms: f64, /** The mode, if this is a named pipe: those are kept here too. */ pipe: Option<u16> }
impl Link { fn kind(&self) -> NodeKind { if self.pipe.is_some() { NodeKind::Pipe } else { NodeKind::Link } } }
#[derive(Default)]
pub(crate) struct Links { all: RefCell<BTreeMap<String, Link>>, notes: Notes }
/// A file to which each change adds a line.
#[derive(Default)]
pub(crate) struct Notes { /** Lines that the file does not have yet. */ news: RefCell<String>, lines: Cell<usize>, saving: Mutex<()> }
impl Notes { pub(crate) fn add(&self, line: &str) { self.news.borrow_mut().push_str(line); } }

pub(crate) fn escape(s: &str) -> String { s.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n") }
pub(crate) fn unescape(s: &str) -> String {
    let (mut out, mut c) = (String::with_capacity(s.len()), s.chars());
    while let Some(x) = c.next() { out.push(if x != '\\' { x } else { match c.next() { Some('t') => '\t', Some('n') => '\n', Some(x) => x, None => '\\' } }); }
    out
}
fn line(at: &str, l: &Link) -> String { format!("{}\t{}\t{}{}\n", escape(at), escape(&l.to), l.mtime_ms as i64, l.pipe.map(|m| format!("\t{m:o}")).unwrap_or_default()) }

impl Inner {
    /// The text of such a file, if there is one.
    pub(crate) async fn load_notes(&self, file: &str, notes: &Notes) -> Result<Option<String>> {
        let bytes = match self.backend.open(file).await { Ok((s, b)) => b.read(0, s.size).await?, Err(e) if matches!(e.code, Code::ENOENT | Code::ENOTDIR) => return Ok(None), Err(e) => return Err(e) };
        let text = usi::text_of(&bytes);
        notes.lines.set(text.lines().count());
        Ok(Some(text))
    }
    /// Must not be called by whoever holds `names`. `needed`: how many lines `all` has.
    pub(crate) async fn save_notes(&self, file: &str, notes: &Notes, needed: impl Fn() -> usize, all: impl Fn() -> String) -> Result<()> {
        if notes.news.borrow().is_empty() { return Ok(()); }
        let _one = notes.saving.lock().await;
        if notes.news.borrow().is_empty() { return Ok(()); }
        ignore(self.backend.mkdir("/.ure").await, Code::EEXIST)?;
        let node = self.open(file, OpenFlags { read: true, write: true, create: true, ..OpenFlags::default() }).await?;
        let news = notes.news.take();
        let lines = notes.lines.get() + news.lines().count();
        let needed = needed();
        let r = if lines > needed * 2 + SPARE_LINES {
            let text = all();
            notes.lines.set(needed);
            match self.truncate(&node, 0).await { Ok(()) => self.write(&node, Some(0), &usi::bytes_of(&text)).await, Err(e) => Err(e) }
        } else {
            notes.lines.set(lines);
            self.write(&node, None, &usi::bytes_of(&news)).await
        };
        self.release(node);
        if r.is_err() { notes.news.borrow_mut().insert_str(0, &news); }
        r.map(|_| ())
    }
    pub(crate) async fn load_links(&self) -> Result<()> {
        let Some(text) = self.load_notes(FILE, &self.links.notes).await? else { return Ok(()) };
        let mut all = self.links.all.borrow_mut();
        for l in text.lines() {
            let mut parts = l.split('\t');
            let Some(at) = parts.next().map(unescape).filter(|p| p.starts_with('/')) else { continue };
            match parts.next() {
                Some(to) => { all.insert(at, Link { to: unescape(to), mtime_ms: parts.next().and_then(|t| t.parse().ok()).unwrap_or(NO_TIME_MS), pipe: parts.next().and_then(|m| u16::from_str_radix(m, 8).ok()) }); }
                None => { all.remove(&at); }
            }
        }
        Ok(())
    }
    pub(crate) async fn save_notes_of_links(&self) -> Result<()> {
        self.save_notes(FILE, &self.links.notes, || self.links.all.borrow().len(), || self.links.all.borrow().iter().map(|(at, l)| line(at, l)).collect()).await
    }
    /// Links, named pipes and modes. Must not be called by whoever holds `names`.
    pub async fn save_links(&self) -> Result<()> { self.save_notes_of_links().await?; self.save_modes().await }

    // ---- Named pipes ----

    /// The number and mode of a named pipe.
    pub fn pipe(&self, path: &str) -> Option<(u64, u16)> { self.pipe_mode(path).map(|m| (self.ino(path), m)) }
    pub(crate) fn pipe_mode(&self, path: &str) -> Option<u16> { self.links.all.borrow().get(path).and_then(|l| l.pipe) }
    pub(crate) fn set_pipe_mode(&self, path: &str, mode: u16) -> bool {
        let Some(l) = self.links.all.borrow_mut().get_mut(path).filter(|l| l.pipe.is_some()).map(|l| { l.pipe = Some(mode); line(path, l) }) else { return false };
        self.links.notes.add(&l);
        true
    }
    pub async fn make_pipe(&self, at: &str, mode: u16) -> Result<()> { self.put(at, Link { to: String::new(), mtime_ms: self.clock.now_ms().floor(), pipe: Some(mode & 0o7777) }).await }

    pub(crate) fn is_link(&self, path: &str) -> bool { self.links.all.borrow().contains_key(path) }
    /// Where a link leads, in its own words.
    pub fn link(&self, path: &str) -> Option<String> { self.links.all.borrow().get(path).filter(|l| l.pipe.is_none()).map(|l| l.to.clone()) }
    /// The place that an absolute path means, step by step as on Linux: `..` after a link is the folder above the one it leads to.
    /// `last`: also when the last name is a link. `alias` may put another folder in the place of one.
    pub fn follow(&self, path: &str, last: bool, alias: impl Fn(String) -> String) -> Result<String> {
        if path.contains('\0') { return err(Code::EINVAL, "path contains a NUL"); }
        fn steps(p: &str) -> impl Iterator<Item = String> + '_ { p.split('/').rev().filter(|s| !matches!(*s, "" | ".")).map(String::from) }
        let (mut todo, mut at, mut followed): (Vec<String>, _, _) = (steps(path).collect(), String::from("/"), 0);
        while let Some(step) = todo.pop() {
            if step == ".." { at = dirname(&at).into(); continue; }
            at = alias(join(&at, &step));
            if todo.is_empty() && !last { break; }
            if let Some(l) = self.links.all.borrow().get(&at) {
                if l.pipe.is_some() { if todo.is_empty() { break; } return err(Code::ENOTDIR, path); }
                followed += 1;
                if followed > MOST { return err(Code::ELOOP, path); }
                todo.extend(steps(&l.to));
                at = if l.to.starts_with('/') { "/".into() } else { dirname(&at).into() };
            }
        }
        Ok(at)
    }
    /// Makes a link at `at` that leads to `to`, whatever is there.
    pub async fn symlink(&self, to: &str, at: &str) -> Result<()> {
        if to.is_empty() { return err(Code::ENOENT, at); }
        self.put(at, Link { to: to.into(), mtime_ms: self.clock.now_ms().floor(), pipe: None }).await
    }
    async fn put(&self, at: &str, l: Link) -> Result<()> {
        let _change = self.change();
        {
            let _g = self.names.lock().await;
            if at == "/" { return err(Code::EEXIST, at); }
            self.folder_of(at).await?;
            match self.stat(at).await { Ok(_) => return err(Code::EEXIST, at), Err(e) if e.code == Code::ENOENT => {} Err(e) => return Err(e) }
            self.put_link(at, l);
        }
        self.save_links().await
    }
    async fn folder_of(&self, path: &str) -> Result<()> { if self.backend.stat(dirname(path)).await?.kind == NodeKind::Dir { Ok(()) } else { err(Code::ENOTDIR, path) } }
    fn note(&self, line: &str) { self.links.notes.add(line); }
    fn put_link(&self, at: &str, l: Link) { self.note(&line(at, &l)); self.links.all.borrow_mut().insert(at.into(), l); self.changed(dirname(at)); }
    /// Whether there was one.
    pub(crate) fn drop_link(&self, at: &str) -> bool {
        if self.links.all.borrow_mut().remove(at).is_none() { return false; }
        self.note(&format!("{}\n", escape(at)));
        self.inos.borrow_mut().remove(at); self.changed(dirname(at));
        true
    }
    pub(crate) fn stat_link(&self, at: &str) -> Option<Stat> {
        let l = self.links.all.borrow().get(at).cloned()?;
        Some(Stat { kind: l.kind(), size: usi::bytes_of(&l.to).len() as u64, mtime_ms: l.mtime_ms, ino: self.ino(at), mode: Some(l.pipe.unwrap_or(0o777)) })
    }
    pub(crate) fn set_link_time(&self, at: &str, mtime_ms: f64) -> bool {
        let Some(l) = self.links.all.borrow_mut().get_mut(at).map(|l| { l.mtime_ms = mtime_ms; line(at, l) }) else { return false };
        self.note(&l);
        true
    }
    fn links_below(&self, dir: &str) -> Vec<String> {
        let start = if dir == "/" { String::from("/") } else { format!("{dir}/") };
        self.links.all.borrow().range::<str, _>((Bound::Included(start.as_str()), Bound::Unbounded)).map(|(p, _)| p).take_while(|p| p.starts_with(&start)).cloned().collect()
    }
    pub(crate) fn has_links(&self, dir: &str) -> bool { self.links_below(dir).iter().any(|p| dirname(p) == dir) }
    /// A folder is new or gone: links that were below one of its name before are not in it.
    pub(crate) fn forget_links(&self, dir: &str) { for p in self.links_below(dir) { self.drop_link(&p); } }
    pub(crate) fn move_links(&self, from: &str, to: &str) {
        for p in self.links_below(from) { let l = self.links.all.borrow().get(&p).cloned(); if let Some(l) = l { let new = format!("{to}{}", &p[from.len()..]); self.move_ino(&p, &new); self.drop_link(&p); self.put_link(&new, l); } }
    }
    /// Adds the links of a folder to what the browser says is in it.
    pub(crate) async fn list_links(&self, dir: &str, names: &mut Vec<(String, NodeKind)>) {
        let links: Vec<String> = self.links_below(dir).into_iter().filter(|p| dirname(p) == dir).collect();
        if links.is_empty() { return; }
        let real: std::collections::HashSet<String> = names.iter().map(|n| n.0.clone()).collect();
        for p in links { if real.contains(basename(&p)) { self.drop_link(&p); } else { let kind = self.links.all.borrow().get(&p).map_or(NodeKind::Link, Link::kind); names.push((basename(&p).into(), kind)); } }
        // If this fails, it is tried again with the next change.
        self.save_links().await.ok();
    }
    pub(crate) async fn rename_link(&self, from: &str, to: &str) -> Result<()> {
        if from == to { return Ok(()); }
        if to == "/" { return err(Code::EBUSY, to); }
        self.folder_of(to).await?;
        match self.stat(to).await { Ok(s) if s.kind == NodeKind::Dir => return err(Code::EISDIR, to), Ok(s) if matches!(s.kind, NodeKind::Link | NodeKind::Pipe) => { self.drop_link(to); } Ok(_) => self.unlink_held(to).await?, Err(e) if e.code == Code::ENOENT => {} Err(e) => return Err(e) }
        let l = self.links.all.borrow().get(from).cloned();
        if let Some(l) = l { self.move_ino(from, to); self.drop_link(from); self.put_link(to, l); }
        Ok(())
    }
}
