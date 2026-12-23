use crate::BackendStat;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::{cell::{Cell, RefCell}, collections::BTreeMap};
use usi::Result;

/// Append-only record storage that survives a tab crash.
#[async_trait(?Send)]
pub trait JournalStore {
    /// Queues a record. Records become durable in order.
    fn append(&self, record: Vec<u8>);
    /// Waits until everything queued so far is durable.
    async fn settle(&self);
    async fn load(&self) -> Result<Vec<Vec<u8>>>;
    fn reset(&self);
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Base { mtime_ms: f64, size: u64 }
impl Base {
    pub fn none() -> Base { Base { mtime_ms: -1.0, size: 0 } }
    pub fn of(s: &BackendStat) -> Base { Base { mtime_ms: s.mtime_ms, size: s.size } }
    /// Whether the folder had anything of the file worth keeping.
    pub fn holds_data(&self) -> bool { self.size > 0 }
    pub fn matches(&self, s: &BackendStat) -> bool { *self == Base::of(s) }
}
#[derive(Serialize, Deserialize)]
pub enum Rec {
    Begin { id: u64, path: String, base: Base },
    Write { id: u64, at: u64, #[serde(with = "serde_bytes")] data: Vec<u8> },
    Truncate { id: u64, size: u64 },
    /// A commit of contents with this checksum is about to start.
    Prepare { id: u64, crc: u32, size: u64 },
    /// Committed, deleted or superseded: nothing left to restore.
    End { id: u64 },
}
impl Rec {
    pub fn encode(&self) -> Vec<u8> { let mut b = vec![0; 4]; b.extend(usi::encode(self)); let c = crc32(&[&b[4..]]); b[..4].copy_from_slice(&c.to_le_bytes()); b }
    fn decode(b: &[u8]) -> Option<Rec> { let (c, body) = b.split_first_chunk::<4>()?; if crc32(&[body]) != u32::from_le_bytes(*c) { return None; } usi::decode(body).ok() }
}
pub enum Op { Write(u64, Vec<u8>), Truncate(u64) }
impl Op {
    /// Applying a full sequence twice gives the same result as once, so replay over a finished commit is harmless.
    pub fn apply(&self, d: &mut Vec<u8>) {
        match self { Op::Truncate(n) => d.resize(*n as usize, 0), Op::Write(at, b) => { let (s, e) = (*at as usize, *at as usize + b.len()); if d.len() < e { d.resize(e, 0); } d[s..e].copy_from_slice(b); } }
    }
}
pub struct Pending { pub path: String, pub base: Base, pub prepared: Vec<(u32, u64)>, pub ops: Vec<Op> }

/// Files whose changes never reached storage. Stops at the first damaged record.
pub fn pending(records: Vec<Vec<u8>>) -> Vec<Pending> {
    let mut files = BTreeMap::<u64, Pending>::new();
    for r in records {
        match Rec::decode(&r) {
            None => break,
            Some(Rec::Begin { id, path, base }) => { files.insert(id, Pending { path, base, prepared: vec![], ops: vec![] }); }
            Some(Rec::End { id }) => { files.remove(&id); }
            Some(Rec::Write { id, at, data }) => if let Some(f) = files.get_mut(&id) { f.ops.push(Op::Write(at, data)) },
            Some(Rec::Truncate { id, size }) => if let Some(f) = files.get_mut(&id) { f.ops.push(Op::Truncate(size)) },
            Some(Rec::Prepare { id, crc, size }) => if let Some(f) = files.get_mut(&id) { f.prepared.push((crc, size)) },
        }
    }
    files.into_values().collect()
}

const fn table() -> [u32; 256] { let mut t = [0u32; 256]; let mut n = 0; while n < 256 { let mut c = n as u32; let mut k = 0; while k < 8 { c = if c & 1 == 1 { 0xedb88320 ^ (c >> 1) } else { c >> 1 }; k += 1; } t[n] = c; n += 1; } t }
static TABLE: [u32; 256] = table();
pub fn crc32(parts: &[&[u8]]) -> u32 { !parts.iter().flat_map(|p| p.iter()).fold(!0, |c, b| TABLE[((c ^ *b as u32) & 255) as usize] ^ (c >> 8)) }

/// Journal kept in memory, for tests and for the temporary (no folder) mode.
#[derive(Default)]
pub struct MemoryJournal { records: RefCell<Vec<Vec<u8>>>, /** Test hook: ignore resets, as if the tab died before one. */ pub keep: Cell<bool> }
impl MemoryJournal {
    pub fn len(&self) -> usize { self.records.borrow().len() }
    pub fn bytes(&self) -> usize { self.records.borrow().iter().map(Vec::len).sum() }
    pub fn is_empty(&self) -> bool { self.len() == 0 }
    pub fn corrupt(&self, i: usize) { if let Some(b) = self.records.borrow_mut()[i].last_mut() { *b ^= 0xff; } }
    pub fn drop_last(&self) { self.records.borrow_mut().pop(); }
}
#[async_trait(?Send)]
impl JournalStore for MemoryJournal {
    fn append(&self, r: Vec<u8>) { self.records.borrow_mut().push(r); }
    async fn settle(&self) {}
    async fn load(&self) -> Result<Vec<Vec<u8>>> { Ok(self.records.borrow().clone()) }
    fn reset(&self) { if !self.keep.get() { self.records.borrow_mut().clear(); } }
}
