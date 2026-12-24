//! Symbolic links (ADR 0037). Browsers have none, so URE keeps them itself: all in memory, and in one file of the folder, to which
//! each change adds a line. Where something real appears in the place of a link, the link is gone.
use crate::{Inner, NO_TIME_MS, err, ignore, path::{basename, dirname, join}};
use futures::lock::Mutex;
use std::{cell::{Cell, RefCell}, borrow::Cow, collections::{BTreeMap, HashMap}, ops::Bound};
use usi::{Code, NodeKind, OpenFlags, Result, Stat};

/// Each line: the path, where the link leads, and since when (in milliseconds), with tabs between. A path alone: it is gone.
/// For others the fourth column says what it is: `p640` a named pipe and `s640` a socket with their modes in octal, `=` another name of
/// the file at the second.
const FILE: &str = "/.ure/links";
/// As on Linux.
const MOST: usize = 40;
/// When the file has this many lines more than twice what it needs, it is written anew.
const SPARE_LINES: usize = 1000;

#[derive(Clone)]
struct Link { to: String, mtime_ms: f64, what: What }
/// What browsers do not have either is kept here too, with its mode.
#[derive(Clone, Copy, PartialEq)]
enum What { Link, Pipe(u16), Socket(u16), /** Another name of a file: a hard link. */ Name }
impl What {
    fn mode(self) -> Option<u16> { match self { What::Pipe(m) | What::Socket(m) => Some(m), _ => None } }
    fn kind(self) -> NodeKind { match self { What::Link => NodeKind::Link, What::Pipe(_) => NodeKind::Pipe, What::Socket(_) => NodeKind::Socket, What::Name => NodeKind::File } }
    fn text(self) -> String { match self { What::Link => String::new(), What::Pipe(m) => format!("\tp{m:o}"), What::Socket(m) => format!("\ts{m:o}"), What::Name => "\t=".into() } }
    fn of(s: &str) -> What {
        let mode = |m: &str| u16::from_str_radix(m, 8).unwrap_or(0o644);
        match s.split_at_checked(1) { Some(("p", m)) => What::Pipe(mode(m)), Some(("s", m)) => What::Socket(mode(m)), Some(("=", _)) => What::Name, _ => What::Link }
    }
}
#[derive(Default)]
pub(crate) struct Links { all: RefCell<BTreeMap<String, Link>>, /** The other names of files, by the name that the folder has. */ names: RefCell<HashMap<String, Vec<String>>>, notes: Notes }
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
fn line(at: &str, l: &Link) -> String { format!("{}\t{}\t{}{}\n", escape(at), escape(&l.to), l.mtime_ms as i64, l.what.text()) }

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
                Some(to) => { all.insert(at, Link { to: unescape(to), mtime_ms: parts.next().and_then(|t| t.parse().ok()).unwrap_or(NO_TIME_MS), what: parts.next().map_or(What::Link, What::of) }); }
                None => { all.remove(&at); }
            }
        }
        let mut names = self.links.names.borrow_mut();
        names.clear();
        for (at, l) in all.iter().filter(|(_, l)| l.what == What::Name) { names.entry(l.to.clone()).or_default().push(at.clone()); }
        Ok(())
    }
    pub(crate) async fn save_notes_of_links(&self) -> Result<()> {
        self.save_notes(FILE, &self.links.notes, || self.links.all.borrow().len(), || self.links.all.borrow().iter().map(|(at, l)| line(at, l)).collect()).await
    }
    /// Links, named pipes and modes. Must not be called by whoever holds `names`.
    pub async fn save_links(&self) -> Result<()> { self.save_notes_of_links().await?; self.save_modes().await }

    // ---- Named pipes and sockets ----

    /// The number and mode of a named pipe.
    pub fn pipe(&self, path: &str) -> Option<(u64, u16)> { match self.what(path)? { What::Pipe(m) => Some((self.ino(path), m)), _ => None } }
    pub fn is_socket(&self, path: &str) -> bool { matches!(self.what(path), Some(What::Socket(_))) }
    fn what(&self, path: &str) -> Option<What> { self.links.all.borrow().get(path).map(|l| l.what) }
    pub(crate) fn pipe_mode(&self, path: &str) -> Option<u16> { self.what(path)?.mode() }
    pub(crate) fn set_pipe_mode(&self, path: &str, mode: u16) -> bool {
        let Some(l) = self.links.all.borrow_mut().get_mut(path).filter(|l| l.what.mode().is_some()).map(|l| { l.what = if let What::Pipe(_) = l.what { What::Pipe(mode) } else { What::Socket(mode) }; line(path, l) }) else { return false };
        self.links.notes.add(&l);
        true
    }
    pub async fn make_pipe(&self, at: &str, mode: u16) -> Result<()> { self.put(at, Link { to: String::new(), mtime_ms: self.clock.now_ms().floor(), what: What::Pipe(mode & 0o7777) }).await }
    pub async fn make_socket(&self, at: &str, mode: u16) -> Result<()> { self.put(at, Link { to: String::new(), mtime_ms: self.clock.now_ms().floor(), what: What::Socket(mode & 0o7777) }).await }

    // ---- Files with several names ----

    /// The name that the folder has for the file at `path`.
    pub(crate) fn real<'a>(&self, path: &'a str) -> Cow<'a, str> {
        if self.links.names.borrow().is_empty() { return path.into(); }
        match self.links.all.borrow().get(path) { Some(l) if l.what == What::Name => l.to.clone().into(), _ => path.into() }
    }
    /// How many names the file has that the folder knows by this one.
    pub(crate) fn count_names(&self, real: &str) -> u32 { 1 + self.links.names.borrow().get(real).map_or(0, Vec::len) as u32 }
    /// Gives the file at `from` another name.
    pub async fn name(&self, from: &str, at: &str) -> Result<()> {
        let real = self.real(from).into_owned();
        match self.what(&real) {
            // Links to links only look the same.
            Some(What::Link) => { let l = self.links.all.borrow().get(&real).cloned(); return match l { Some(l) => self.put(at, l).await, None => err(Code::ENOENT, from) }; }
            Some(_) => return err(Code::EPERM, from),
            None => {}
        }
        if self.stat(&real).await?.kind != NodeKind::File { return err(Code::EPERM, from); }
        self.put(at, Link { to: real, mtime_ms: 0.0, what: What::Name }).await
    }
    /// The file at `from` is at `to` now: its other names lead there.
    pub(crate) fn renamed(&self, from: &str, to: &str) {
        let Some(names) = self.links.names.borrow_mut().remove(from) else { return };
        for at in &names { if let Some(l) = self.links.all.borrow_mut().get_mut(at) { l.to = to.into(); self.links.notes.add(&line(at, l)); } }
        self.links.names.borrow_mut().insert(to.into(), names);
    }
    /// When the file at `path` has other names, moves it to one of them, so that the name can go. By whoever holds `names`.
    pub(crate) async fn keep_for_others(&self, path: &str) -> Result<bool> {
        let Some(next) = self.links.names.borrow().get(path).and_then(|n| n.first().cloned()) else { return Ok(false) };
        self.drop_link(&next);
        self.move_file(path, &next).await?;
        self.changed(dirname(path));
        Ok(true)
    }

    pub(crate) fn is_link(&self, path: &str) -> bool { self.links.all.borrow().contains_key(path) }
    /// Where a link leads, in its own words.
    pub fn link(&self, path: &str) -> Option<String> { self.links.all.borrow().get(path).filter(|l| l.what == What::Link).map(|l| l.to.clone()) }
    /// The place that an absolute path means, step by step as on Linux: `..` after a link is the folder above the one it leads to.
    /// `last`: also when the last name is a link. `alias` may put another folder in the place of one.
    pub fn follow(&self, path: &str, last: bool, alias: impl Fn(String) -> String) -> Result<String> { self.follow_to(path, last, alias).map(|f| f.0) }
    /// The same, and whether a link says with a slash at its end that a folder must be there.
    pub fn follow_to(&self, path: &str, last: bool, alias: impl Fn(String) -> String) -> Result<(String, bool)> {
        if path.contains('\0') { return err(Code::EINVAL, "path contains a NUL"); }
        // As on Linux.
        if path.len() > 255 && path.split('/').any(|s| s.len() > 255) { return err(Code::ENAMETOOLONG, path); }
        fn steps(p: &str) -> impl Iterator<Item = String> + '_ { p.split('/').rev().filter(|s| !matches!(*s, "" | ".")).map(String::from) }
        let (mut todo, mut at, mut followed): (Vec<String>, _, _) = (steps(path).collect(), String::from("/"), 0);
        let mut folder = false;
        while let Some(step) = todo.pop() {
            if step == ".." { at = dirname(&at).into(); continue; }
            at = alias(join(&at, &step));
            if todo.is_empty() && !last { break; }
            if let Some(l) = self.links.all.borrow().get(&at) {
                if l.what != What::Link { if todo.is_empty() { break; } return err(Code::ENOTDIR, path); }
                followed += 1;
                if followed > MOST { return err(Code::ELOOP, path); }
                folder |= todo.is_empty() && (l.to.ends_with('/') || l.to.ends_with("/."));
                todo.extend(steps(&l.to));
                at = if l.to.starts_with('/') { "/".into() } else { dirname(&at).into() };
            }
        }
        Ok((at, folder))
    }
    /// Makes a link at `at` that leads to `to`, whatever is there.
    pub async fn symlink(&self, to: &str, at: &str) -> Result<()> {
        if to.is_empty() { return err(Code::ENOENT, at); }
        self.put(at, Link { to: to.into(), mtime_ms: self.clock.now_ms().floor(), what: What::Link }).await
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
    fn put_link(&self, at: &str, l: Link) { self.note(&line(at, &l)); if l.what == What::Name { self.links.names.borrow_mut().entry(l.to.clone()).or_default().push(at.into()); } self.links.all.borrow_mut().insert(at.into(), l); self.changed(dirname(at)); }
    /// Whether there was one.
    pub(crate) fn drop_link(&self, at: &str) -> bool {
        let Some(l) = self.links.all.borrow_mut().remove(at) else { return false };
        if l.what == What::Name && let Some(n) = self.links.names.borrow_mut().get_mut(&l.to) { n.retain(|n| n != at); }
        if l.what == What::Name { self.links.names.borrow_mut().retain(|_, n| !n.is_empty()); }
        self.note(&format!("{}\n", escape(at)));
        self.inos.borrow_mut().remove(at); self.changed(dirname(at));
        true
    }
    pub(crate) fn stat_link(&self, at: &str) -> Option<Stat> {
        let l = self.links.all.borrow().get(at).cloned()?;
        Some(Stat { kind: l.what.kind(), size: usi::bytes_of(&l.to).len() as u64, mtime_ms: l.mtime_ms, atime_ms: l.mtime_ms, ino: self.ino(at), mode: Some(l.what.mode().unwrap_or(0o777)), links: 1 })
    }
    pub(crate) fn set_link_time(&self, at: &str, mtime_ms: Option<f64>) -> bool {
        let Some(l) = self.links.all.borrow_mut().get_mut(at).map(|l| { l.mtime_ms = mtime_ms.unwrap_or(l.mtime_ms); line(at, l) }) else { return false };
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
        for p in links { if real.contains(basename(&p)) { self.drop_link(&p); } else { let kind = self.links.all.borrow().get(&p).map_or(NodeKind::Link, |l| l.what.kind()); names.push((basename(&p).into(), kind)); } }
        // If this fails, it is tried again with the next change.
        self.save_links().await.ok();
    }
    pub(crate) async fn rename_link(&self, from: &str, to: &str) -> Result<()> {
        if from == to { return Ok(()); }
        if to == "/" { return err(Code::EBUSY, to); }
        self.folder_of(to).await?;
        if self.what(from) == Some(What::Name) && self.real(from) == self.real(to) { return Ok(()); }
        match self.stat(to).await { Ok(s) if s.kind == NodeKind::Dir => return err(Code::EISDIR, to), Ok(_) if self.is_link(to) => { self.drop_link(to); } Ok(_) => self.unlink_held(to).await?, Err(e) if e.code == Code::ENOENT => {} Err(e) => return Err(e) }
        let l = self.links.all.borrow().get(from).cloned();
        if let Some(l) = l { self.move_ino(from, to); self.drop_link(from); self.put_link(to, l); }
        Ok(())
    }
}
