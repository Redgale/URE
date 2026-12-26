//! What programs see while files are being stored must not depend on which answer of the browser comes first. Here the answers come
//! after random pauses, in thousands of orders. A failure names the number that brings its order back.
use std::{cell::{Cell, RefCell}, collections::HashMap, rc::Rc};
use usi::{NodeKind, OpenFlags, Result};
use vfs::{Backend, BackendStat, Blob, Clock, MemoryBackend, MemoryJournal, Options, Vfs};

#[derive(Clone)]
struct Dice(Rc<Cell<u64>>);
impl Dice {
    fn throw(&self, sides: u64) -> u64 { let mut x = self.0.get(); x ^= x << 13; x ^= x >> 7; x ^= x << 17; self.0.set(x); (x >> 20) % sides }
    async fn pause(&self) { for _ in 0..self.throw(6) * self.throw(4) { tokio::task::yield_now().await; } }
}
struct Ticking(Cell<f64>);
impl Clock for Ticking {
    fn now_ms(&self) -> f64 { self.0.set(self.0.get() + 1.0); self.0.get() }
    fn after(&self, _: f64, f: futures::future::LocalBoxFuture<'static, ()>) { tokio::task::spawn_local(async move { for _ in 0..30 { tokio::task::yield_now().await; } f.await }); }
}
struct Late(MemoryBackend, Dice);
#[async_trait::async_trait(?Send)]
impl Backend for Late {
    async fn stat(&self, p: &str) -> Result<BackendStat> { self.1.pause().await; let r = self.0.stat(p).await; self.1.pause().await; r }
    async fn list(&self, p: &str) -> Result<Vec<(String, NodeKind)>> { self.1.pause().await; let r = self.0.list(p).await; self.1.pause().await; r }
    async fn open(&self, p: &str) -> Result<(BackendStat, Rc<dyn Blob>)> { self.1.pause().await; let r = self.0.open(p).await; self.1.pause().await; r }
    async fn create_file(&self, p: &str) -> Result<BackendStat> { self.1.pause().await; let r = self.0.create_file(p).await; self.1.pause().await; r }
    async fn write(&self, p: &str, d: &[u8]) -> Result<BackendStat> { self.1.pause().await; let r = self.0.write(p, d).await; self.1.pause().await; r }
    async fn may_write(&self, _: &str) -> Result<()> { self.1.pause().await; Ok(()) }
    async fn mkdir(&self, p: &str) -> Result<()> { self.1.pause().await; self.0.mkdir(p).await }
    async fn remove(&self, p: &str) -> Result<()> { self.1.pause().await; let r = self.0.remove(p).await; self.1.pause().await; r }
    async fn move_file(&self, a: &str, b: &str) -> Result<bool> { self.1.pause().await; let r = self.0.move_file(a, b).await; self.1.pause().await; r }
}
const R: OpenFlags = OpenFlags { asks: false, read: true, write: false, append: false, nonblock: false, create: false, exclusive: false, truncate: false, directory: false, rights: (0, 0), mode: None };
const W: OpenFlags = OpenFlags { write: true, create: true, truncate: true, ..R };

/// BlueJ asks whether to read a file again when its time is another one than after BlueJ's own last write.
#[tokio::test(flavor = "current_thread")]
async fn only_writing_changes_the_time_of_a_file() { tokio::task::LocalSet::new().run_until(async {
    for seed in 1..400u64 {
        let dice = Dice(Rc::new(Cell::new(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15)))); let done = Rc::new(Cell::new(false)); let written: Rc<RefCell<HashMap<String, (u32, f64)>>> = Rc::default();
        let v = Rc::new(Vfs::new(Rc::new(Late(MemoryBackend::default(), dice.clone())), Rc::new(MemoryJournal::default()), Rc::new(Ticking(Cell::new(1.5e12))), Options { flush_delay_ms: 1.0, on_unsaved: None }));
        let others: Vec<_> = (0..4).map(|kind| { let (v, dice, done, written) = (v.clone(), dice.clone(), done.clone(), written.clone()); tokio::task::spawn_local(async move { while !done.get() {
            tokio::task::yield_now().await; dice.pause().await; let p = format!("/f{}", dice.throw(2));
            if kind == 0 { v.sync().await.unwrap(); continue; }
            // Only where nobody wrote from before the question until after the answer.
            let before = written.borrow().get(&p).copied(); let Some((n, ms)) = before else { continue };
            let (how, seen) = match kind { 1 => ("stat", match v.stat(&p).await { Ok(s) => s.mtime_ms, Err(_) => continue }), 2 => ("look", match v.look(&p).await { Ok(s) => s.mtime_ms, Err(_) => continue }), _ => { let Ok(f) = v.open(&p, R).await else { continue }; let a = v.stat_open(&f).mtime_ms; v.read(&f, 0, 99).await.ok(); let b = v.stat_open(&f).mtime_ms; v.release(f); if written.borrow().get(&p) == before.as_ref() { assert_eq!(a, b, "seed {seed}"); } ("open", a) } };
            if written.borrow().get(&p).is_some_and(|w| w.0 == n && w.1 == ms) { assert_eq!(seen, ms, "{how} of {p}, seed {seed}"); }
        } }) }).collect();
        for n in 1..12u32 {
            let p = format!("/f{}", dice.throw(2)); let old = written.borrow().get(&p).copied();
            if let Some((_, ms)) = old { assert_eq!(v.stat(&p).await.unwrap().mtime_ms, ms, "before writing {p} again, seed {seed}"); }
            written.borrow_mut().remove(&p);
            if old.is_some() { let f = v.open(&p, R).await.unwrap(); let text = v.read(&f, 0, 99).await.unwrap(); v.release(f); let f = v.open(&format!("{p}~"), W).await.unwrap(); v.write(&f, None, &text).await.unwrap(); v.release(f); }
            // In place, or as a new file under the same name.
            let way = dice.throw(3); if way == 1 && old.is_some() { v.unlink(&p).await.unwrap(); }
            let at = if way == 2 { format!("{p}.new") } else { p.clone() };
            let f = v.open(&at, W).await.unwrap(); v.write(&f, None, format!("text {n}").as_bytes()).await.unwrap(); v.release(f);
            if way == 2 { v.rename(&at, &p).await.unwrap(); }
            let ms = v.stat(&p).await.unwrap().mtime_ms; written.borrow_mut().insert(p.clone(), (n, ms));
            if old.is_some() { v.unlink(&format!("{p}~")).await.unwrap(); }
            for _ in 0..dice.throw(8) { dice.pause().await; }
        }
        done.set(true); for o in others { o.await.unwrap_or_else(|e| panic!("seed {seed}: {e}")); }
    }
}).await }
