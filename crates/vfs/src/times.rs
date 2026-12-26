//! Times of files that the browser does not have: it dates a file by when it was written in place, and folders not at all.
//! Those that a program set (`touch -d`, `cp -p`, `tar`) are kept in the folder too, as links are (ADR 0041), and so is when a file was
//! written if the browser says otherwise: it dates a file by when it stored it, which is later. Ninja builds again what has another time.
use crate::{Inner, path::within, links::{Notes, escape, unescape}};
use std::{cell::RefCell, collections::HashMap};
use usi::Result;

/// Each line: the path, when it was changed, the time that the browser had for it then, and when it was read, if somebody set that.
/// All in milliseconds, with tabs between. A path alone: the browser's time is right again.
const FILE: &str = "/.ure/times";

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Time { pub ms: f64, /** It is true for as long as the browser has this time. */ pub basis: f64, pub read: Option<f64>, /** It is to be known after a restart. */ pub kept: bool }
#[derive(Default)]
pub(crate) struct Times { all: RefCell<HashMap<String, Time>>, notes: Notes }
fn line(path: &str, t: &Time) -> String { format!("{}\t{}\t{}{}\n", escape(path), t.ms, t.basis, t.read.map(|r| format!("\t{r}")).unwrap_or_default()) }

impl Times { pub(crate) fn get(&self, path: &str) -> Option<Time> { self.all.borrow().get(path).copied() } }
impl Inner {
    pub(crate) async fn load_times(&self) -> Result<()> {
        let Some(text) = self.load_notes(FILE, &self.times.notes).await? else { return Ok(()) };
        let mut all = self.times.all.borrow_mut();
        for l in text.lines() {
            let mut parts = l.split('\t');
            let at = parts.next().map(unescape).unwrap_or_default();
            if !at.starts_with('/') { continue; }
            let mut number = || parts.next().and_then(|n| n.parse::<f64>().ok()).filter(|n| n.is_finite());
            match (number(), number()) { (Some(ms), Some(basis)) => { all.insert(at, Time { ms, basis, read: number(), kept: true }); } _ => { all.remove(&at); } }
        }
        Ok(())
    }
    /// Must not be called by whoever holds `names`.
    pub(crate) async fn save_times(&self) -> Result<()> {
        self.save_notes(FILE, &self.times.notes, || self.times.all.borrow().values().filter(|t| t.kept).count(), || self.times.all.borrow().iter().filter(|(_, t)| t.kept).map(|(p, t)| line(p, t)).collect()).await
    }
    /// The same, and stores them, so that nothing is unsaved afterwards.
    pub(crate) async fn store_times(&self) -> Result<()> {
        self.save_times().await?;
        match self.node(FILE) { Some(n) => self.sync_node(&n).await, None => Ok(()) }
    }
    /// What is true instead of the browser's time.
    pub(crate) fn time(&self, path: &str, browsers: f64) -> Option<Time> { self.times.get(path).filter(|t| t.basis == browsers) }
    pub(crate) fn put_time(&self, path: &str, mut t: Time) {
        // What is in there are notes like these themselves.
        t.kept = (t.kept || t.basis != 0.0 && t.ms != t.basis) && !within(path, "/.ure");
        let was = self.times.all.borrow_mut().insert(path.into(), t);
        if t.kept { if was != Some(t) { self.times.notes.add(&line(path, &t)); } } else if was.is_some_and(|w| w.kept) { self.times.notes.add(&format!("{}\n", escape(path))); }
    }
    pub(crate) fn times_kept(&self, path: &str) -> bool { self.times.all.borrow().get(path).is_some_and(|t| t.kept) }
    pub(crate) fn drop_time(&self, path: &str) -> Option<Time> {
        let was = self.times.all.borrow_mut().remove(path);
        if was.is_some_and(|w| w.kept) { self.times.notes.add(&format!("{}\n", escape(path))); }
        was
    }
}
