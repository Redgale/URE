use std::{cell::{Cell, RefCell}, rc::Rc, time::Duration};
use usi::{Code, Error, NodeKind, OpenFlags, Result};
use vfs::{Backend, BackendStat, Blob, Clock, JournalStore, MemoryBackend, MemoryJournal, NodeRef, Options, Vfs, path};

struct TokioClock;
impl Clock for TokioClock {
    fn now_ms(&self) -> f64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64() * 1000.0 }
    fn after(&self, ms: f64, f: futures::future::LocalBoxFuture<'static, ()>) { tokio::task::spawn_local(async move { tokio::time::sleep(Duration::from_secs_f64(ms / 1000.0)).await; f.await }); }
}
/// The memory backend plus the failures a real folder can produce.
#[derive(Default)]
struct Disk { mem: MemoryBackend, /** What the browser will not write. */ refused: RefCell<String>, /** Files being written now, and the most there were. */ writing: Cell<(u32, u32)>, /** Bytes and times that contents were read. */ reads: Rc<Cell<(u64, u32)>>, revoked: Cell<bool>, full: Cell<bool>, slow: Cell<bool>, /** The next `stat` finds what is there after the first of these milliseconds, and says so after the second; writing says that it is done after the third. */ late: Cell<(u64, u64, u64)>, no_move: Cell<bool>, moves: Cell<u32>, /** The next reading fails, as when a file changed after it was opened. */ stale: Rc<Cell<bool>>, /** What was seen a moment ago: nothing. */ outdated: Cell<bool>, writes: Cell<u32>, /** Questions asked; each is a slow round trip in a browser. */ asked: Cell<u32> }
async fn wait(ms: u64) { if ms > 0 { tokio::time::sleep(Duration::from_millis(ms)).await; } }
struct Counted(Rc<dyn Blob>, Rc<Cell<(u64, u32)>>, Rc<Cell<bool>>);
#[async_trait::async_trait(?Send)]
impl Blob for Counted { async fn read(&self, a: u64, b: u64) -> Result<Vec<u8>> { if self.2.take() { return Err(Code::EIO.into()); } let r = self.0.read(a, b).await?; let (n, times) = self.1.get(); self.1.set((n + r.len() as u64, times + 1)); Ok(r) } }
impl Disk {
    fn check(&self) -> Result<()> { if self.revoked.get() { Err(Error::new(Code::EACCES, "the browser no longer has permission")) } else { Ok(()) } }
    async fn text(&self, p: &str) -> String { String::from_utf8(self.mem.open(p).await.unwrap().1.read(0, 1 << 20).await.unwrap()).unwrap() }
}
#[async_trait::async_trait(?Send)]
impl Backend for Disk {
    async fn stat(&self, p: &str) -> Result<BackendStat> { self.check()?; self.asked.set(self.asked.get() + 1); let (a, b, c) = self.late.get(); self.late.set((0, 0, c)); wait(a).await; let r = self.mem.stat(p).await; wait(b).await; r }
    async fn list(&self, p: &str) -> Result<Vec<(String, NodeKind)>> { self.check()?; self.mem.list(p).await }
    async fn glance(&self, p: &str) -> Result<BackendStat> { if self.outdated.get() { return Err(Error::new(Code::ENOENT, p)); } self.stat(p).await }
    async fn glance_list(&self, p: &str) -> Result<Vec<(String, NodeKind)>> { if self.outdated.get() { return Ok(vec![]); } self.list(p).await }
    async fn open(&self, p: &str) -> Result<(BackendStat, Rc<dyn Blob>)> { self.check()?; self.asked.set(self.asked.get() + 1); let (s, b) = self.mem.open(p).await?; Ok((s, Rc::new(Counted(b, self.reads.clone(), self.stale.clone())))) }
    async fn create_file(&self, p: &str) -> Result<BackendStat> { self.check()?; self.asked.set(self.asked.get() + 1); self.mem.create_file(p).await }
    async fn write(&self, p: &str, d: &[u8]) -> Result<BackendStat> {
        self.check()?; if self.full.get() { return Err(Code::ENOSPC.into()); }
        if *self.refused.borrow() == p { return Err(Error::new(Code::EIO, p)); }
        let (n, most) = self.writing.get(); self.writing.set((n + 1, most.max(n + 1)));
        if self.slow.get() { tokio::time::sleep(Duration::from_millis(10)).await; }
        let (n, most) = self.writing.get(); self.writing.set((n - 1, most));
        // The notes about times are stored along with the files.
        if p != "/.ure/times" { self.writes.set(self.writes.get() + 1); } let r = self.mem.write(p, d).await; wait(self.late.get().2).await; r
    }
    fn changes(&self) -> Option<usi::Changes> { self.mem.changes() }
    async fn may_write(&self, p: &str) -> Result<()> { self.mem.may_write(p).await }
    async fn mkdir(&self, p: &str) -> Result<()> { self.check()?; self.mem.mkdir(p).await }
    async fn remove(&self, p: &str) -> Result<()> { self.check()?; self.asked.set(self.asked.get() + 1); self.mem.remove(p).await?; if self.slow.get() { tokio::time::sleep(Duration::from_millis(5)).await; } Ok(()) }
    async fn move_file(&self, a: &str, b: &str) -> Result<bool> { self.check()?; self.moves.set(self.moves.get() + 1); if self.no_move.get() { return Ok(false); } self.mem.move_file(a, b).await }
}

const R: OpenFlags = OpenFlags { asks: false, read: true, write: false, append: false, nonblock: false, create: false, exclusive: false, truncate: false, directory: false, rights: (0, 0), mode: None };
const W: OpenFlags = OpenFlags { write: true, create: true, ..R };
async fn put(v: &Vfs, p: &str, s: &str) { let f = v.open(p, OpenFlags { truncate: true, ..W }).await.unwrap(); v.write(&f, Some(0), s.as_bytes()).await.unwrap(); v.release(f); }
async fn read(v: &Vfs, f: &NodeRef) -> Vec<u8> { v.read(f, 0, 1 << 20).await.unwrap() }
async fn get(v: &Vfs, p: &str) -> String { let f = v.open(p, R).await.unwrap(); let r = String::from_utf8(read(v, &f).await).unwrap(); v.release(f); r }
async fn boot(d: &Rc<Disk>, j: &Rc<MemoryJournal>, delay: f64) -> (Vfs, vfs::RecoveryReport) {
    let v = Vfs::new(d.clone(), j.clone(), Rc::new(TokioClock), Options { flush_delay_ms: delay, on_unsaved: None }); let r = v.recover().await.unwrap(); (v, r)
}
const NEVER: f64 = 1e9;
macro_rules! t { ($(#[$m:meta])* $name:ident, |$d:ident, $j:ident| $body:block) => { $(#[$m])* #[tokio::test(flavor = "current_thread")] async fn $name() {
    tokio::task::LocalSet::new().run_until(async { let ($d, $j) = (Rc::new(Disk::default()), Rc::new(MemoryJournal::default())); $body }).await } } }
macro_rules! err { ($e:expr, $c:ident) => { assert_eq!($e.await.map(|_| ()).unwrap_err().code, Code::$c, "{}", stringify!($e)) } }

#[test] fn paths() {
    assert_eq!(path::normalize("/a//b/./c/../d/").unwrap(), "/a/b/d"); assert_eq!(path::normalize("/../../x").unwrap(), "/x");
    assert_eq!(path::resolve("/home/user", "../a").unwrap(), "/home/a"); assert_eq!(path::resolve("/home", "/b").unwrap(), "/b"); assert!(path::normalize("/a\0").is_err());
    assert!(path::within("/a/b", "/a") && path::within("/a", "/a") && path::within("/a", "/") && !path::within("/ab", "/a"));
    assert_eq!(path::beneath("/", "a/../../b").unwrap(), "/b");
    assert_eq!(path::beneath("/d", "a/../b").unwrap(), "/d/b"); for p in ["..", "a/../../d", "/a", "a/../../d/b"] { assert_eq!(path::beneath("/d", p).unwrap_err().code, Code::ENOTCAPABLE, "{p}"); }
}
t!(create_read_list_stat_before_any_flush, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; v.mkdir("/d").await.unwrap(); put(&v, "/d/a", "hello").await;
    assert_eq!(get(&v, "/d/a").await, "hello"); let l = v.readdir("/d").await.unwrap(); assert_eq!((l.len(), l[0].name.as_str(), l[0].kind), (1, "a", NodeKind::File));
    let s = v.stat("/d/a").await.unwrap(); assert_eq!((s.size, s.ino), (5, l[0].ino)); assert_eq!(v.stat("/d").await.unwrap().kind, NodeKind::Dir); });
t!(sparse_writes_and_truncate, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; let f = v.open("/a", W).await.unwrap(); v.write(&f, Some(3), b"xy").await.unwrap(); v.write(&f, Some(0), b"Z").await.unwrap();
    assert_eq!(read(&v, &f).await, b"Z\0\0xy"); v.truncate(&f, 1).await.unwrap(); v.truncate(&f, 3).await.unwrap(); assert_eq!(read(&v, &f).await, b"Z\0\0"); v.write(&f, None, b"!").await.unwrap(); assert_eq!(read(&v, &f).await, b"Z\0\0!"); });
t!(posix_errors, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; v.mkdir("/d").await.unwrap(); put(&v, "/f", "1").await; put(&v, "/d/x", "1").await;
    err!(v.open("/no", R), ENOENT); err!(v.open("/no/f", W), ENOENT); err!(v.open("/f", OpenFlags { exclusive: true, ..W }), EEXIST); err!(v.open("/d", W), EISDIR); err!(v.stat("/f/x"), ENOTDIR); err!(v.readdir("/f"), ENOTDIR);
    err!(v.mkdir("/d"), EEXIST); err!(v.mkdir("/f"), EEXIST); err!(v.rmdir("/d"), ENOTEMPTY); err!(v.rmdir("/f"), ENOTDIR); err!(v.unlink("/d"), EISDIR); err!(v.unlink("/no"), ENOENT); err!(v.rmdir("/"), EBUSY);
    err!(v.rename("/d", "/d/in"), EINVAL); err!(v.rename("/f", "/d"), EISDIR); err!(v.rename("/d", "/f"), ENOTDIR); });
t!(moving_keeps_the_time, |_d, j| { for no_move in [false, true] { let d = Rc::new(Disk::default()); d.no_move.set(no_move); let (v, _) = boot(&d, &j, NEVER).await;
    d.mem.write("/a", b"x").await.unwrap(); let was = v.stat("/a").await.unwrap().mtime_ms; tokio::time::sleep(Duration::from_millis(20)).await;
    v.rename("/a", "/b").await.unwrap(); assert_eq!(v.stat("/b").await.unwrap().mtime_ms, was);
    v.set_times("/b", Some(5000.0), None).await.unwrap(); v.rename("/b", "/c").await.unwrap(); assert_eq!(v.stat("/c").await.unwrap().mtime_ms, 5000.0);
} });
t!(rename_unsaved_replace_and_trees, |d, j| { for no_move in [false, true] { let d = Rc::new(Disk::default()); d.no_move.set(no_move); let (v, _) = boot(&d, &j, NEVER).await;
    put(&v, "/a", "new").await; put(&v, "/b", "old").await; v.rename("/a", "/b").await.unwrap(); assert_eq!(get(&v, "/b").await, "new"); err!(v.stat("/a"), ENOENT); v.rename("/b", "/b").await.unwrap(); assert_eq!(get(&v, "/b").await, "new");
    v.mkdir("/t").await.unwrap(); v.mkdir("/t/s").await.unwrap(); put(&v, "/t/s/f", "deep").await; v.sync().await.unwrap(); v.rename("/t", "/u").await.unwrap(); assert_eq!(get(&v, "/u/s/f").await, "deep"); err!(v.stat("/t"), ENOENT); } let _ = d; });
t!(unlinked_file_stays_usable_and_dead, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; let f = v.open("/a", W).await.unwrap(); v.write(&f, Some(0), b"x").await.unwrap(); v.unlink("/a").await.unwrap(); v.write(&f, None, b"y").await.unwrap();
    assert_eq!(read(&v, &f).await, b"xy"); v.release(f); v.sync().await.unwrap(); err!(v.stat("/a"), ENOENT); });
t!(open_file_follows_rename, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; let f = v.open("/a", W).await.unwrap(); v.write(&f, None, b"1").await.unwrap(); v.rename("/a", "/b").await.unwrap(); v.write(&f, None, b"2").await.unwrap(); v.release(f); v.sync().await.unwrap(); assert_eq!(d.text("/b").await, "12"); });
t!(sync_commits_and_clears_journal, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; put(&v, "/a", "data").await; assert_eq!(d.text("/a").await, ""); assert_eq!(v.unsaved().files, 1); v.sync().await.unwrap();
    assert_eq!(d.text("/a").await, "data"); assert_eq!((v.unsaved().files, v.unsaved().blocked, j.len()), (0, None, 0)); });
t!(crash_before_flush_loses_nothing, |d, j| { let (a, _) = boot(&d, &j, NEVER).await; put(&a, "/a", "one").await; a.sync().await.unwrap(); put(&a, "/a", "two!").await; put(&a, "/b", "bee").await; a.rename("/b", "/c").await.unwrap();
    let (_, r) = boot(&d, &j, NEVER).await; assert_eq!(r.restored, ["/a", "/c"]); assert!(r.conflicts.is_empty()); assert_eq!((d.text("/a").await.as_str(), d.text("/c").await.as_str()), ("two!", "bee")); err!(d.stat("/b"), ENOENT); });
t!(damaged_record_stops_replay_safely, |d, j| { let (a, _) = boot(&d, &j, NEVER).await; put(&a, "/z", "first").await; let n = j.len(); put(&a, "/y", "second").await; j.corrupt(n); boot(&d, &j, NEVER).await; assert_eq!(d.text("/z").await, "first"); });
t!(commit_then_crash_is_not_a_conflict, |d, j| { let (a, _) = boot(&d, &j, NEVER).await; put(&a, "/a", "v1").await; j.keep.set(true); a.sync().await.unwrap(); j.drop_last(); j.keep.set(false); let (_, r) = boot(&d, &j, NEVER).await; assert!(r.conflicts.is_empty(), "{r:?}"); assert_eq!(d.text("/a").await, "v1"); });
t!(external_edit_across_crash_keeps_both, |d, j| { let (a, _) = boot(&d, &j, NEVER).await; put(&a, "/a", "base").await; a.sync().await.unwrap(); put(&a, "/a", "mine").await; d.mem.write("/a", b"theirs").await.unwrap();
    let (b, r) = boot(&d, &j, NEVER).await; assert_eq!(r.conflicts.len(), 1); assert_eq!(d.text("/a").await, "theirs"); assert_eq!(get(&b, &r.conflicts[0].1).await, "mine"); });
t!(external_edit_while_running_keeps_both, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; put(&v, "/a", "base").await; v.sync().await.unwrap(); put(&v, "/a", "mine").await; d.mem.write("/a", b"theirs").await.unwrap(); v.sync().await.unwrap(); assert_eq!(d.text("/a").await, "mine");
    let l = v.readdir("/.ure/recovered").await.unwrap(); assert_eq!(l.len(), 1); assert_eq!(get(&v, &format!("/.ure/recovered/{}", l[0].name)).await, "theirs"); });
t!(external_edit_of_clean_file_is_seen, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; put(&v, "/a", "base").await; v.sync().await.unwrap(); d.mem.write("/a", b"changed").await.unwrap(); assert_eq!(get(&v, "/a").await, "changed"); });
t!(one_refused_file_does_not_keep_the_others_from_being_saved, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; d.refused.replace("/f7".into());
    for i in 0..300 { put(&v, &format!("/f{i}"), "x").await; } put(&v, "/large", &"y".repeat(1 << 20)).await;
    err!(v.sync(), EIO); let u = v.unsaved(); assert_eq!(u.files, 1); assert!(u.blocked.unwrap().contains("/f7")); assert_eq!(d.text("/f299").await, "x"); assert_eq!(d.text("/large").await.len(), 1 << 20); assert_eq!(get(&v, "/f7").await, "x");
    d.refused.take(); v.sync().await.unwrap(); assert_eq!(d.text("/f7").await, "x"); assert_eq!(v.unsaved().files, 0); });
t!(a_file_refused_for_good_does_not_make_the_journal_grow, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; d.refused.replace("/no".into()); put(&v, "/no", "mine").await;
    let big = "z".repeat(9 << 20); for i in 0..20 { put(&v, "/big", &format!("{i}{big}")).await; v.sync().await.unwrap_err(); }
    assert!(j.bytes() < 80 << 20, "{}", j.bytes()); drop(v);
    let (v, r) = boot(&d, &j, NEVER).await; assert_eq!(r.restored, ["/no"]); assert_eq!(get(&v, "/no").await, "mine"); assert!(get(&v, "/big").await.starts_with("19z")); });
t!(revoked_permission_keeps_data, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; put(&v, "/a", "keep").await; d.revoked.set(true); err!(v.sync(), EACCES); assert_eq!(v.unsaved().files, 1); assert!(v.unsaved().blocked.unwrap().contains("permission"));
    d.revoked.set(false); v.sync().await.unwrap(); assert_eq!(d.text("/a").await, "keep"); assert_eq!(v.unsaved().blocked, None); });
t!(full_disk_keeps_data, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; put(&v, "/a", "keep").await; d.full.set(true); err!(v.sync(), ENOSPC); d.full.set(false); v.sync().await.unwrap(); assert_eq!(d.text("/a").await, "keep"); });
t!(close_schedules_a_save, |d, j| { let (v, _) = boot(&d, &j, 5.0).await; put(&v, "/a", "auto").await; tokio::time::sleep(Duration::from_millis(60)).await; assert_eq!(d.text("/a").await, "auto"); assert_eq!(d.writes.get(), 1); });
t!(write_during_commit_is_kept, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; d.slow.set(true); let f = v.open("/a", W).await.unwrap(); v.write(&f, None, b"1").await.unwrap();
    let (a, b) = futures::join!(v.sync(), async { tokio::time::sleep(Duration::from_millis(3)).await; v.write(&f, None, b"2").await }); a.unwrap(); b.unwrap(); assert_eq!(v.unsaved().files, 1); v.sync().await.unwrap(); assert_eq!(d.text("/a").await, "12"); });
t!(flush_racing_with_unlink_or_rename_does_not_resurrect, |d, j| { let _ = &d; for op in ["unlink", "rename"] { let d = Rc::new(Disk::default()); d.slow.set(true); let (v, _) = boot(&d, &j, NEVER).await; put(&v, "/a", "x").await;
    let (a, b) = futures::join!(async { if op == "unlink" { v.unlink("/a").await } else { v.rename("/a", "/b").await } }, async { tokio::time::sleep(Duration::from_millis(2)).await; v.sync().await }); a.unwrap(); b.unwrap(); v.sync().await.unwrap();
    let l: Vec<_> = d.list("/").await.unwrap().into_iter().map(|e| e.0).filter(|n| n != ".ure").collect(); assert_eq!(l, if op == "unlink" { vec![] } else { vec!["b".to_string()] }, "{op}"); } });
t!(saving_later_does_not_make_a_file_newer, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; put(&v, "/a.o", "x").await; let was = v.stat("/a.o").await.unwrap().mtime_ms; tokio::time::sleep(Duration::from_millis(20)).await; v.sync().await.unwrap(); assert_eq!(v.stat("/a.o").await.unwrap().mtime_ms, was); });
// An editor that asks for its file's time while the file is being saved would take a later one for a change by somebody else.
t!(a_file_saved_while_someone_asks_for_its_time_is_not_newer, |d, j| { for late in [(20, 0, 60), (0, 60, 0)] { let (v, _) = boot(&d, &j, NEVER).await; put(&v, "/a", "x").await; v.sync().await.unwrap(); let old = v.stat("/a").await.unwrap().mtime_ms;
    d.late.set(late); let (seen, new) = futures::join!(async { v.stat("/a").await.unwrap().mtime_ms }, async { tokio::time::sleep(Duration::from_millis(5)).await; put(&v, "/a", "y").await; let new = v.stat("/a").await.unwrap().mtime_ms; v.sync().await.unwrap(); new });
    d.late.set((0, 0, 0)); assert!(seen == old || seen == new, "{late:?}: {seen}, neither {old} nor {new}"); assert_eq!(v.stat("/a").await.unwrap().mtime_ms, new); } });
t!(emptying_an_empty_file_makes_it_newer, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; let empty = OpenFlags { truncate: true, ..W }; let now = async || { let f = v.open("/stamp", empty).await.unwrap(); v.release(f); tokio::time::sleep(Duration::from_millis(20)).await; v.stat("/stamp").await.unwrap().mtime_ms };
    let first = now().await; let second = now().await; assert!(second >= first + 15.0, "{first} {second}"); v.sync().await.unwrap(); assert_eq!(v.stat("/stamp").await.unwrap().mtime_ms, second);
    let third = now().await; assert!(third >= second + 15.0, "{second} {third}"); let f = v.open("/stamp", W).await.unwrap(); v.release(f); assert_eq!(v.stat("/stamp").await.unwrap().mtime_ms, third, "opened, but not emptied"); });
t!(set_time_survives_commit, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; put(&v, "/a", "x").await; v.set_times("/a", Some(5000.0), None).await.unwrap(); assert_eq!(v.stat("/a").await.unwrap().mtime_ms, 5000.0); v.sync().await.unwrap(); assert_eq!(v.stat("/a").await.unwrap().mtime_ms, 5000.0); put(&v, "/a", "y").await; assert_ne!(v.stat("/a").await.unwrap().mtime_ms, 5000.0); });
t!(parts_of_large_files_are_read_once, |d, j| { let big: Vec<u8> = (0..40usize << 20).map(|i| (i / 777) as u8).collect(); d.mem.write("/big", &big).await.unwrap(); let (v, _) = boot(&d, &j, NEVER).await;
    // As Java reads classes from its library: here and there, a little each time, and again when it is started again.
    let places: Vec<usize> = (0..400).map(|i| (i * 7919 * 1021) % (4 << 20) + (i % 4) * (9 << 20)).collect(); let mut first = 0;
    for round in 0..3 { let f = v.open("/big", R).await.unwrap(); for &at in &places { assert_eq!(v.read(&f, at as u64, 3000).await.unwrap(), big[at..at + 3000]); } v.release(f);
        let (bytes, times) = d.reads.get(); if round == 0 { first = times; assert!(times <= 70 && bytes <= 20 << 20, "{bytes} bytes in {times} times"); } else { assert_eq!(times, first, "round {round}"); } }
    // Changed by somebody else: nothing old is left.
    let other = vec![9u8; 30 << 20]; tokio::time::sleep(Duration::from_millis(5)).await; d.mem.write("/big", &other).await.unwrap(); let f = v.open("/big", R).await.unwrap(); assert_eq!(v.read(&f, places[0] as u64, 3000).await.unwrap(), other[..3000]); v.release(f);
    // All of a very large file goes through, a megabyte or so at a time, and little of it stays.
    let huge = vec![5u8; 150 << 20]; d.mem.write("/huge", &huge).await.unwrap(); d.reads.set((0, 0)); let f = v.open("/huge", R).await.unwrap(); let mut at = 0; while at < huge.len() { let r = v.read(&f, at as u64, 65536).await.unwrap(); assert!(r.iter().all(|b| *b == 5)); at += r.len(); }
    let (bytes, times) = d.reads.get(); assert!(bytes == 150 << 20 && times <= 160, "{bytes} bytes in {times} times"); assert!(v.cached() <= 80 << 20, "{}", v.cached()); v.release(f); });
t!(large_files_are_read_in_windows, |d, j| { let big: Vec<u8> = (0..9usize << 20).map(|i| (i / 1000) as u8).collect(); d.mem.write("/big", &big).await.unwrap(); let (v, _) = boot(&d, &j, NEVER).await; let f = v.open("/big", R).await.unwrap();
    for at in [0usize, 10, (1 << 20) - 5, 5 << 20, (9 << 20) - 3] { assert_eq!(v.read(&f, at as u64, 100).await.unwrap(), big[at..(at + 100).min(big.len())]); } });
t!(opening_asks_storage_once, |d, j| { d.mem.write("/a", b"hi").await.unwrap(); let (v, _) = boot(&d, &j, NEVER).await; d.asked.set(0);
    let f = v.open("/a", R).await.unwrap(); assert_eq!(v.stat_open(&f).size, 2); assert_eq!(read(&v, &f).await, b"hi"); assert_eq!(d.asked.get(), 1); });
// Programs believe what they saw while these numbers stay. The browser is late now and then, and must not take its share away meanwhile.
t!(numbers_of_changes_never_go_back, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; put(&v, "/a", "x").await; d.mem.others.set(usi::Changes { names: 3, contents: 5 });
    let before = v.changes(); assert_eq!(v.lasting(), Some(before)); d.mem.unwatched.set(true); assert_eq!((v.changes(), v.lasting()), (before, None)); for _ in 0..12 { put(&v, "/a", "y").await; assert_ne!(v.changes().contents, before.contents); }
    d.mem.unwatched.set(false); assert!(v.changes().contents > before.contents); });
t!(an_open_file_reports_the_time_a_program_set, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; put(&v, "/a", "x").await; v.sync().await.unwrap(); let f = v.open("/a", R).await.unwrap();
    v.set_times("/a", Some(5000.0), None).await.unwrap(); assert_eq!(v.stat_open(&f).mtime_ms, 5000.0); assert_eq!(v.stat_open(&f), v.stat("/a").await.unwrap()); });
// Browsers do not say when a folder changed. ZIP files, for one, cannot hold the year 1970.
t!(folders_have_times, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; let time = async |p: &str| v.stat(p).await.unwrap().mtime_ms;
    d.mem.mkdir("/old").await.unwrap(); d.mem.write("/old/f", b"x").await.unwrap(); let unknown = time("/old").await; assert!(unknown > 315_532_800_000.0 && unknown < 320_000_000_000.0, "1980, like a disk without times: {unknown}");
    let start = TokioClock.now_ms() - 1.0; v.mkdir("/new").await.unwrap(); let made = time("/new").await; assert!(made >= start); assert!(time("/").await >= start);
    v.set_times("/new", Some(5000.0), None).await.unwrap(); assert_eq!(time("/new").await, 5000.0);
    put(&v, "/new/a", "x").await; let t = time("/new").await; assert!(t >= start, "a new file changes its folder"); tokio::time::sleep(Duration::from_millis(3)).await; put(&v, "/new/a", "y").await; assert_eq!(time("/new").await, t, "writing to it does not");
    v.set_times("/new", Some(5000.0), None).await.unwrap(); v.rename("/new/a", "/old/b").await.unwrap(); assert!(time("/new").await >= start && time("/old").await >= start);
    v.set_times("/old", Some(5000.0), None).await.unwrap(); v.unlink("/old/b").await.unwrap(); assert!(time("/old").await >= start);
    v.mkdir("/new/s").await.unwrap(); v.set_times("/new/s", Some(6000.0), None).await.unwrap(); v.set_times("/new", Some(5000.0), None).await.unwrap(); v.rename("/new", "/moved").await.unwrap(); assert_eq!((time("/moved").await, time("/moved/s").await), (5000.0, 6000.0));
    v.rmdir("/moved/s").await.unwrap(); assert!(time("/moved").await >= start); v.mkdir("/moved/s").await.unwrap(); assert!(time("/moved/s").await >= start, "nothing is left of the old one"); });
/// Notes the order in which the journal and the folder are asked to keep or drop something.
struct Noted<T>(T, Rc<RefCell<Vec<&'static str>>>);
#[async_trait::async_trait(?Send)]
impl JournalStore for Noted<MemoryJournal> {
    fn append(&self, r: Vec<u8>) { self.0.append(r); } async fn settle(&self) { self.1.borrow_mut().push("settle"); } async fn load(&self) -> Result<Vec<Vec<u8>>> { self.0.load().await } fn reset(&self) { self.0.reset(); }
}
#[async_trait::async_trait(?Send)]
impl Backend for Noted<Disk> {
    async fn may_write(&self, p: &str) -> Result<()> { self.0.may_write(p).await }
    async fn stat(&self, p: &str) -> Result<BackendStat> { self.0.stat(p).await } async fn list(&self, p: &str) -> Result<Vec<(String, NodeKind)>> { self.0.list(p).await } async fn open(&self, p: &str) -> Result<(BackendStat, Rc<dyn Blob>)> { self.0.open(p).await }
    async fn create_file(&self, p: &str) -> Result<BackendStat> { self.0.create_file(p).await } async fn write(&self, p: &str, d: &[u8]) -> Result<BackendStat> { self.1.borrow_mut().push("write"); self.0.write(p, d).await } async fn mkdir(&self, p: &str) -> Result<()> { self.0.mkdir(p).await }
    async fn remove(&self, p: &str) -> Result<()> { self.1.borrow_mut().push("remove"); self.0.remove(p).await } async fn move_file(&self, _: &str, _: &str) -> Result<bool> { Ok(false) }
}
#[tokio::test(flavor = "current_thread")]
async fn renaming_a_file_that_cannot_be_moved_saves_it_later() { tokio::task::LocalSet::new().run_until(async {
    let notes = Rc::new(RefCell::new(vec![])); let d = Rc::new(Noted(Disk::default(), notes.clone())); let j = Rc::new(Noted(MemoryJournal::default(), notes.clone())); let v = Vfs::new(d.clone(), j, Rc::new(TokioClock), Options { flush_delay_ms: NEVER, on_unsaved: None });
    put(&v, "/a.tmp", "new").await; v.rename("/a.tmp", "/a.py").await.unwrap(); assert_eq!(notes.take(), ["remove"], "nothing of it was on disk yet, so there is nothing to wait for"); assert_eq!(get(&v, "/a.py").await, "new");
    v.sync().await.unwrap(); notes.take(); /* It was written a moment ago, so its program may still be at work on it. */ let time = v.stat("/a.py").await.unwrap().mtime_ms; v.rename("/a.py", "/b.py").await.unwrap(); assert_eq!(notes.take(), ["settle", "remove"], "the journal has it before the old place is gone"); assert_eq!(get(&v, "/b.py").await, "new"); assert_eq!(v.stat("/b.py").await.unwrap().mtime_ms, time); err!(v.stat("/a.py"), ENOENT);
    d.0.mem.write("/safe.py", b"old").await.unwrap(); notes.take(); v.rename("/safe.py", "/moved.py").await.unwrap(); assert_eq!(notes.take(), ["write", "remove"], "what the folder already had, it has at every moment"); assert_eq!(d.0.text("/moved.py").await, "old");
    let f = v.open("/b.py", OpenFlags { create: false, ..W }).await.unwrap(); v.rename("/b.py", "/c.py").await.unwrap(); v.write(&f, Some(0), b"N").await.unwrap(); v.release(f); v.sync().await.unwrap(); assert_eq!(get(&v, "/c.py").await, "New"); let (s, b) = d.0.mem.open("/c.py").await.unwrap(); assert_eq!(b.read(0, s.size).await.unwrap(), b"New");
}).await }
// Each question is a round trip to the browser.
t!(creating_and_renaming_ask_little, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; v.mkdir("/d").await.unwrap(); d.asked.set(0); let f = v.open("/d/a.tmp", W).await.unwrap(); assert_eq!(d.asked.get(), 2, "is it there, and create it"); v.write(&f, None, b"x").await.unwrap(); v.release(f); assert_eq!(d.asked.get(), 2);
    v.rename("/d/a.tmp", "/d/a").await.unwrap(); assert_eq!(d.asked.get(), 4, "create the new one and remove the old one"); assert_eq!(get(&v, "/d/a").await, "x"); err!(v.rename("/d/a", "/d"), EISDIR); assert_eq!(get(&v, "/d/a").await, "x"); err!(v.rename("/d/a", "/no/a"), ENOENT); });
// Programs that look around may get an answer that is a moment old. Whether something is replaced or removed is never decided by one.
t!(a_new_file_that_must_be_new_asks_as_little, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; v.stat("/n").await.ok(); d.outdated.set(true); d.asked.set(0); let new = OpenFlags { exclusive: true, ..W };
    let f = v.open("/n", new).await.unwrap(); v.write(&f, None, b"x").await.unwrap(); v.release(f); assert_eq!(d.asked.get(), 1, "only to create it"); err!(v.open("/n", new), EEXIST);
    // Somebody else made it since anyone looked.
    d.mem.write("/m", b"theirs").await.unwrap(); err!(v.open("/m", new), EEXIST); d.mem.mkdir("/dir").await.unwrap(); err!(v.open("/dir", new), EEXIST); assert_eq!(d.text("/m").await, "theirs"); });
t!(decisions_need_a_fresh_look, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; v.mkdir("/d").await.unwrap(); for f in ["/f", "/g", "/d/x"] { d.mem.write(f, b"1").await.unwrap(); } d.outdated.set(true);
    err!(v.look("/f"), ENOENT); assert!(v.look_in("/d").await.unwrap().is_empty()); assert_eq!(v.stat("/f").await.unwrap().size, 1); assert_eq!(v.readdir("/d").await.unwrap().len(), 1);
    err!(v.open("/f", OpenFlags { exclusive: true, ..W }), EEXIST); assert_eq!(get(&v, "/f").await, "1"); err!(v.mkdir("/d"), EEXIST); err!(v.rmdir("/d"), ENOTEMPTY); err!(v.rename("/f", "/d"), EISDIR); v.mkdir("/e").await.unwrap(); err!(v.rename("/e", "/d"), ENOTEMPTY);
    v.unlink("/g").await.unwrap(); d.outdated.set(false); err!(v.look("/g"), ENOENT); let f = v.open("/f", OpenFlags { create: false, ..W }).await.unwrap(); v.write(&f, Some(0), b"2").await.unwrap(); assert_eq!(v.look("/f").await.unwrap().ino, f.ino); });
t!(a_folder_moves_several_files_at_once, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; v.mkdirp("/d/sub").await.unwrap(); for n in 0..40 { d.mem.write(&format!("/d/{}{n}", if n % 2 == 0 { "" } else { "sub/" }), n.to_string().as_bytes()).await.unwrap(); }
    d.no_move.set(true); d.slow.set(true); let t = std::time::Instant::now(); v.rename("/d", "/e").await.unwrap(); let took = t.elapsed().as_millis(); assert!(took < 300, "one after another they take 600 ms, this took {took}");
    for n in 0..40 { assert_eq!(d.text(&format!("/e/{}{n}", if n % 2 == 0 { "" } else { "sub/" })).await, n.to_string()); } err!(v.stat("/d"), ENOENT); });
t!(saving_waits_while_files_are_being_made_but_not_forever, |d, j| { let (v, _) = boot(&d, &j, 40.0).await; let nap = |ms| tokio::time::sleep(Duration::from_millis(ms));
    for n in 0..10 { put(&v, &format!("/{n}"), "x").await; nap(15).await; } assert_eq!(d.writes.get(), 0, "150 ms of work"); nap(200).await; assert_eq!(d.writes.get(), 10);
    for n in 0..60 { put(&v, &format!("/more{n}"), "x").await; nap(15).await; } assert!(d.writes.get() > 20, "900 ms of work: {}", d.writes.get()); });
// What a program removes right after it made it is never written, and the removal does not wait behind that.
t!(removing_postpones_saving_as_writing_does, |d, j| { let (v, _) = boot(&d, &j, 40.0).await; let nap = |ms| tokio::time::sleep(Duration::from_millis(ms));
    for n in 0..12 { put(&v, &format!("/{n}"), "x").await; } for n in 0..11 { v.unlink(&format!("/{n}")).await.unwrap(); nap(15).await; } assert_eq!(d.writes.get(), 0, "165 ms of removing"); nap(200).await; assert_eq!(d.writes.get(), 1); });
t!(what_is_unsaved_is_told_now_and_then, |d, j| { let told = Rc::new(RefCell::new(vec![])); let t = told.clone();
    let v = Vfs::new(d.clone(), j.clone(), Rc::new(TokioClock), Options { flush_delay_ms: NEVER, on_unsaved: Some(Box::new(move |u| t.borrow_mut().push(u.files))) }); v.recover().await.unwrap(); told.borrow_mut().clear();
    for n in 0..500 { put(&v, &format!("/{n}"), "x").await; } tokio::time::sleep(Duration::from_millis(250)).await;
    let told = told.borrow(); assert_eq!(told.last(), Some(&500), "how it ended"); assert!(told.len() < 60, "told {} times", told.len()); });
t!(many_small_files_are_saved_at_once_and_few_large_ones, |d, j| { let (v, _) = boot(&d, &j, 20.0).await; d.slow.set(true);
    for n in 0..200 { put(&v, &format!("/{n}"), "small").await; } tokio::time::sleep(Duration::from_millis(30)).await; v.sync().await.unwrap(); assert_eq!(d.writing.replace((0, 0)), (0, 64)); assert_eq!(d.text("/199").await, "small");
    let large = "x".repeat(300 << 10); for n in 0..20 { put(&v, &format!("/{n}"), &large).await; } v.sync().await.unwrap(); assert_eq!(d.writing.get(), (0, 8)); assert_eq!(d.text("/19").await.len(), 300 << 10); });
t!(what_a_program_just_made_gets_its_name_without_the_browser_moving_it, |d, j| { let (v, _) = boot(&d, &j, NEVER).await;
    put(&v, "/a", "new").await; v.sync().await.unwrap(); d.moves.set(0); v.rename("/a", "/b").await.unwrap(); assert_eq!((d.moves.get(), get(&v, "/b").await.as_str()), (0, "new")); err!(v.stat("/a"), ENOENT);
    v.sync().await.unwrap(); assert_eq!(d.text("/b").await, "new");
    d.mem.write("/c", b"was here").await.unwrap(); v.rename("/c", "/d").await.unwrap(); assert_eq!((d.moves.get(), get(&v, "/d").await.as_str()), (1, "was here")); });
t!(a_file_that_changed_between_opening_and_reading_is_read_as_it_is_now, |d, j| { let (v, _) = boot(&d, &j, NEVER).await;
    d.mem.write("/a", b"old").await.unwrap(); let f = v.open("/a", R).await.unwrap(); d.mem.write("/a", b"newer").await.unwrap(); d.stale.set(true);
    assert_eq!(read(&v, &f).await, b"newer"); v.release(f); });

// ---- Symbolic links (ADR 0037) ----

fn plain(p: String) -> String { p }
t!(links_lead_where_they_say, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; v.mkdirp("/a/b").await.unwrap(); put(&v, "/a/b/f", "x").await;
    v.symlink("b/f", "/a/l").await.unwrap(); v.symlink("/a/b", "/dir").await.unwrap(); v.symlink("nowhere", "/a/dead").await.unwrap(); v.symlink("self", "/self").await.unwrap();
    let go = |p: &str, last| v.follow(p, last, plain);
    assert_eq!(go("/a/l", true).unwrap(), "/a/b/f"); assert_eq!(go("/a/l", false).unwrap(), "/a/l"); assert_eq!(go("/dir/f", false).unwrap(), "/a/b/f"); assert_eq!(go("/dir/../l", true).unwrap(), "/a/b/f", "above a folder is above the real one");
    assert_eq!(go("/a/dead", true).unwrap(), "/a/nowhere"); assert_eq!(go("/self", true).unwrap_err().code, Code::ELOOP); assert_eq!(go("/dir", false).unwrap(), "/dir");
    assert_eq!(v.link("/a/l").as_deref(), Some("b/f")); assert_eq!(v.link("/a/b/f"), None);
    let s = v.stat("/a/l").await.unwrap(); assert_eq!((s.kind, s.size), (NodeKind::Link, 3)); assert!((s.mtime_ms - TokioClock.now_ms()).abs() < 5000.0);
    let l = v.readdir("/a").await.unwrap(); assert_eq!(l.iter().map(|e| (e.name.as_str(), e.kind)).collect::<Vec<_>>(), [("b", NodeKind::Dir), ("dead", NodeKind::Link), ("l", NodeKind::Link)]); assert_eq!(l[2].ino, s.ino); });
t!(links_are_names_like_others, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; v.mkdirp("/d/e").await.unwrap(); put(&v, "/f", "f").await; v.symlink("/f", "/l").await.unwrap();
    err!(v.symlink("x", "/l"), EEXIST); err!(v.symlink("x", "/f"), EEXIST); err!(v.symlink("x", "/d"), EEXIST); err!(v.symlink("x", "/no/l"), ENOENT); err!(v.symlink("x", "/f/l"), ENOTDIR); err!(v.symlink("", "/m"), ENOENT); err!(v.mkdir("/l"), EEXIST); err!(v.rmdir("/l"), ENOTDIR);
    err!(v.open("/l", OpenFlags { exclusive: true, ..W }), EEXIST); err!(v.open("/l", R), ELOOP);
    v.symlink("x", "/d/e/l").await.unwrap(); err!(v.rmdir("/d/e"), ENOTEMPTY); v.rename("/d", "/g").await.unwrap(); assert_eq!(v.link("/g/e/l").as_deref(), Some("x")); assert_eq!(v.link("/d/e/l"), None);
    v.rename("/l", "/g/l").await.unwrap(); assert_eq!((v.link("/l"), v.link("/g/l").as_deref()), (None, Some("/f"))); err!(v.stat("/l"), ENOENT); err!(v.rename("/g/l", "/g/e"), EISDIR); err!(v.rename("/g/e", "/g/l"), ENOTDIR);
    put(&v, "/n", "new").await; v.rename("/n", "/g/l").await.unwrap(); assert_eq!(v.link("/g/l"), None); assert_eq!(get(&v, "/g/l").await, "new"); assert_eq!(get(&v, "/f").await, "f", "what it led to stays as it is");
    v.symlink("y", "/o").await.unwrap(); v.rename("/o", "/f").await.unwrap(); assert_eq!(v.link("/f").as_deref(), Some("y")); err!(d.mem.stat("/f"), ENOENT);
    v.set_times("/f", Some(5000.0), None).await.unwrap(); assert_eq!(v.stat("/f").await.unwrap().mtime_ms, 5000.0);
    v.unlink("/f").await.unwrap(); err!(v.stat("/f"), ENOENT); err!(v.unlink("/f"), ENOENT); v.unlink("/g/e/l").await.unwrap(); v.rmdir("/g/e").await.unwrap(); });
t!(links_are_kept_with_the_folder, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; v.mkdir("/d").await.unwrap(); v.symlink("a\tb\n\\c", "/d/odd\n").await.unwrap(); v.symlink("1", "/d/gone").await.unwrap(); v.unlink("/d/gone").await.unwrap(); v.symlink("t", "/crash").await.unwrap(); drop(v);
    let (v, r) = boot(&d, &j, NEVER).await; assert!(r.conflicts.is_empty()); assert_eq!(v.link("/crash").as_deref(), Some("t"), "from the journal"); v.sync().await.unwrap(); drop(v);
    let (v, _) = boot(&d, &Rc::new(MemoryJournal::default()), NEVER).await; assert_eq!(v.link("/d/odd\n").as_deref(), Some("a\tb\n\\c")); assert_eq!(v.link("/d/gone"), None); assert_eq!(v.readdir("/d").await.unwrap().len(), 1);
    // By another program, outside URE: a file in the place of a link, and another folder in the place of the one that had links.
    d.mem.write("/d/odd\n", b"real").await.unwrap(); assert_eq!(v.readdir("/d").await.unwrap()[0].kind, NodeKind::File); assert_eq!(v.link("/d/odd\n"), None); assert_eq!(get(&v, "/d/odd\n").await, "real");
    v.mkdir("/x").await.unwrap(); v.symlink("1", "/x/l").await.unwrap(); d.mem.remove("/x").await.unwrap(); v.mkdir("/x").await.unwrap(); assert!(v.readdir("/x").await.unwrap().is_empty());
    // The list does not grow for ever.
    for _ in 0..2000 { v.symlink("some/where", "/x/l").await.unwrap(); v.unlink("/x/l").await.unwrap(); } v.sync().await.unwrap(); assert!(d.text("/.ure/links").await.len() < 20_000); });
t!(closing_a_file_does_not_look_at_all_others, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; for i in 0..4000 { d.mem.write(&format!("/f{i}"), &[7; 32]).await.unwrap(); let f = v.open(&format!("/f{i}"), R).await.unwrap(); v.read(&f, 0, 9).await.unwrap(); v.release(f); }
    assert_eq!(v.cached(), 4000 * 32); let t = std::time::Instant::now(); for _ in 0..4000 { let f = v.open("/f1", R).await.unwrap(); v.release(f); } let t = t.elapsed(); assert!(t < Duration::from_millis(300), "{t:?}"); });
t!(what_is_kept_of_closed_files_has_a_limit, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; let big = vec![7; 1 << 20]; for i in 0..150 { d.mem.write(&format!("/f{i}"), &big).await.unwrap(); let f = v.open(&format!("/f{i}"), R).await.unwrap(); v.read(&f, 0, 9).await.unwrap(); v.release(f); assert!(v.cached() <= 66 << 20, "{}", v.cached()); }
    assert!(v.cached() >= 16 << 20, "{}", v.cached()); });
t!(what_looks_like_a_program_may_be_started, |d, j| {
    let (v, _) = boot(&d, &j, NEVER).await; let mode = async |v: &Vfs, p: &str| v.stat(p).await.unwrap().mode;
    v.mkdirp("/usr/bin").await.unwrap(); put(&v, "/usr/bin/x", "x").await; assert_eq!(mode(&v, "/usr/bin/x").await, Some(0o755), "in a folder of programs");
    put(&v, "/run", "#!/bin/sh").await; put(&v, "/Makefile", "all:").await; put(&v, "/a.out", "\0asm").await; put(&v, "/data.txt", "#!/bin/sh").await;
    for again in [false, true] {
        if again { v.sync().await.unwrap(); }
        assert_eq!((mode(&v, "/run").await, mode(&v, "/Makefile").await, mode(&v, "/a.out").await, mode(&v, "/data.txt").await), (Some(0o755), None, Some(0o755), None), "{again}");
    }
    // A script that a program writes is an ordinary file, also after a restart.
    let n = v.open("/own", OpenFlags { write: true, create: true, mode: Some(0o644), ..R }).await.unwrap(); v.write(&n, Some(0), b"#!/bin/sh").await.unwrap(); assert_eq!(mode(&v, "/own").await.unwrap_or(0o644), 0o644);
    v.release(n); assert_eq!(mode(&v, "/own").await, Some(0o644)); v.rename("/own", "/mine").await.unwrap();
    v.sync().await.unwrap(); let (v, _) = boot(&d, &j, NEVER).await; assert_eq!((mode(&v, "/mine").await, mode(&v, "/run").await), (Some(0o644), Some(0o755)));
    v.set_mode("/mine", 0o755).await.unwrap(); v.set_mode("/usr/bin/x", 0o644).await.unwrap(); assert_eq!((mode(&v, "/mine").await, mode(&v, "/usr/bin/x").await), (Some(0o755), Some(0o644)));
});
t!(modes_and_named_pipes_are_kept, |d, j| {
    let (v, _) = boot(&d, &j, NEVER).await; v.mkdirp("/d/e").await.unwrap(); put(&v, "/d/e/f", "f").await; put(&v, "/s", "#!/bin/sh").await; let mode = async |v: &Vfs, p: &str| v.stat(p).await.unwrap().mode;
    assert_eq!((mode(&v, "/d").await, mode(&v, "/s").await), (None, Some(0o755))); v.set_mode("/d/e/f", 0o600).await.unwrap(); v.set_mode("/d/e", 0o700).await.unwrap(); v.set_mode("/s", 0o644).await.unwrap(); v.make_pipe("/d/p", 0o640).await.unwrap();
    assert_eq!(mode(&v, "/s").await, Some(0o644), "or it would count as a program"); v.set_mode("/d", 0o755).await.unwrap(); assert_eq!(mode(&v, "/d").await, None, "as usual"); err!(v.set_mode("/none", 0o600), ENOENT); err!(v.make_pipe("/s", 0o600), EEXIST);
    v.rename("/d", "/g").await.unwrap(); assert_eq!((mode(&v, "/g/e").await, mode(&v, "/g/e/f").await, v.pipe("/g/p").map(|p| p.1), v.link("/g/p")), (Some(0o700), Some(0o600), Some(0o640), None)); assert_eq!(v.follow("/g/p/x", true, |p| p).unwrap_err().code, Code::ENOTDIR);
    v.sync().await.unwrap(); let (v, _) = boot(&d, &j, NEVER).await; assert_eq!((mode(&v, "/g/e").await, mode(&v, "/g/e/f").await, mode(&v, "/s").await, v.pipe("/g/p").map(|p| p.1)), (Some(0o700), Some(0o600), Some(0o644), Some(0o640)));
    assert!(v.reachable("/g/e/f")); v.set_mode("/g/e", 0o600).await.unwrap(); assert!(!v.reachable("/g/e/f") && v.reachable("/g/e")); v.unlink("/g/e/f").await.unwrap(); put(&v, "/g/e/f", "new").await; assert_eq!(mode(&v, "/g/e/f").await, None); v.unlink("/g/e/f").await.unwrap(); v.rmdir("/g/e").await.unwrap(); v.mkdir("/g/e").await.unwrap(); assert_eq!((mode(&v, "/g/e").await, v.reachable("/g/e/f")), (None, true)); v.unlink("/g/p").await.unwrap(); err!(v.stat("/g/p"), ENOENT);
});
t!(files_may_have_several_names, |d, j| {
    let (v, _) = boot(&d, &j, NEVER).await; v.mkdirp("/d").await.unwrap(); put(&v, "/a", "one").await; v.name("/a", "/b").await.unwrap(); v.name("/b", "/d/c").await.unwrap(); let names = async |v: &Vfs, p: &str| v.stat(p).await.unwrap().links;
    assert_eq!((names(&v, "/a").await, get(&v, "/d/c").await, v.stat("/a").await.unwrap().ino), (3, "one".into(), v.stat("/d/c").await.unwrap().ino)); err!(v.name("/a", "/b"), EEXIST); err!(v.name("/d", "/x"), EPERM); err!(v.name("/no", "/x"), ENOENT); assert!(v.link("/b").is_none());
    let l = v.readdir("/").await.unwrap(); let l: Vec<_> = l.iter().filter(|e| !e.name.starts_with('.')).map(|e| (&*e.name, e.kind)).collect(); assert_eq!(l, [("a", NodeKind::File), ("b", NodeKind::File), ("d", NodeKind::Dir)]);
    v.set_mode("/b", 0o600).await.unwrap(); v.sync().await.unwrap(); let (v, _) = boot(&d, &j, NEVER).await; assert_eq!((names(&v, "/b").await, v.mode("/a")), (3, Some(0o600)), "after a restart");
    let f = v.open("/a", W).await.unwrap(); v.write(&f, Some(0), b"ONE").await.unwrap(); v.unlink("/a").await.unwrap(); err!(v.stat("/a"), ENOENT); assert_eq!((get(&v, "/b").await, get(&v, "/d/c").await, names(&v, "/b").await, v.stat_open(&f).links), ("ONE".into(), "ONE".into(), 2, 2));
    v.rename("/d", "/e").await.unwrap(); assert_eq!(get(&v, "/e/c").await, "ONE"); v.rename("/b", "/e/b").await.unwrap(); v.rename("/e", "/g").await.unwrap(); assert_eq!((get(&v, "/g/b").await, get(&v, "/g/c").await), ("ONE".into(), "ONE".into()), "both moved with their folder");
    v.rename("/g/b", "/g/c").await.unwrap(); assert_eq!(names(&v, "/g/b").await, 2, "two names of one file"); put(&v, "/n", "new").await; v.rename("/n", "/g/b").await.unwrap(); assert_eq!((get(&v, "/g/b").await, get(&v, "/g/c").await), ("new".into(), "ONE".into()));
    v.sync().await.unwrap(); let (v, _) = boot(&d, &j, NEVER).await; assert_eq!((get(&v, "/g/b").await, get(&v, "/g/c").await, names(&v, "/g/c").await, v.mode("/g/c")), ("new".into(), "ONE".into(), 1, Some(0o600))); v.unlink("/g/c").await.unwrap(); v.unlink("/g/b").await.unwrap(); v.rmdir("/g").await.unwrap();
});
t!(sockets_and_long_names, |d, j| {
    let (v, _) = boot(&d, &j, NEVER).await; v.make_socket("/s", 0o750).await.unwrap(); v.sync().await.unwrap(); let (v, _) = boot(&d, &j, NEVER).await; let s = v.stat("/s").await.unwrap(); assert_eq!((s.kind, s.mode, v.pipe("/s"), v.is_socket("/s")), (NodeKind::Socket, Some(0o750), None, true));
    let to = |p: &str| v.follow(p, true, |p| p).map(drop).map_err(|e| e.code); assert_eq!(to(&format!("/{}", "n".repeat(255))), Ok(())); assert_eq!(to(&format!("/{}/x", "n".repeat(256))), Err(Code::ENAMETOOLONG));
});
t!(times_that_programs_set_are_kept, |d, j| {
    let (v, _) = boot(&d, &j, NEVER).await; v.mkdir("/d").await.unwrap(); for p in ["/a", "/d/b", "/c", "/w"] { put(&v, p, "x").await; } let times = async |v: &Vfs, p: &str| { let s = v.stat(p).await.unwrap(); (s.mtime_ms, s.atime_ms) };
    v.set_times("/a", Some(-5000.5), Some(7000.0)).await.unwrap(); v.sync().await.unwrap(); let (b, d1) = (times(&v, "/d/b").await.1, times(&v, "/d").await.1); v.set_times("/d/b", Some(1e9), None).await.unwrap(); v.set_times("/d", Some(2e9), None).await.unwrap(); let was = times(&v, "/c").await.0; v.set_times("/c", None, Some(3e9)).await.unwrap(); v.set_times("/w", Some(5.0), None).await.unwrap(); v.sync().await.unwrap(); put(&v, "/w", "y").await; v.sync().await.unwrap(); let w = times(&v, "/w").await; assert!(w.0 > 5.0);
    let (v, _) = boot(&d, &j, NEVER).await; assert_eq!((times(&v, "/a").await, times(&v, "/d/b").await, times(&v, "/d").await, times(&v, "/c").await), ((-5000.5, 7000.0), (1e9, b), (2e9, d1), (was, 3e9))); assert!(times(&v, "/w").await.0 > 5.0, "written since");
    v.rename("/d", "/e").await.unwrap(); v.sync().await.unwrap(); let (v, _) = boot(&d, &j, NEVER).await; assert_eq!((times(&v, "/e/b").await, times(&v, "/e").await), ((1e9, b), (2e9, d1))); v.unlink("/a").await.unwrap(); put(&v, "/a", "z").await; assert!(times(&v, "/a").await.0 > 7000.0);
});

// Ninja remembers the time of each file that it built, and builds again what has another one.
t!(a_file_is_as_old_as_before_after_a_restart, |d, j| {
    let (v, _) = boot(&d, &j, NEVER).await; put(&v, "/a", "x").await; let was = v.stat("/a").await.unwrap().mtime_ms; v.sync().await.unwrap(); assert_eq!(v.stat("/a").await.unwrap().mtime_ms, was); v.sync().await.unwrap(); v.sync().await.unwrap();
    assert!(!d.text("/.ure/times").await.contains("/.ure"), "only of the user's files"); let (v, _) = boot(&d, &j, NEVER).await; assert_eq!(v.stat("/a").await.unwrap().mtime_ms, was);
    v.rename("/a", "/b").await.unwrap(); v.sync().await.unwrap(); let (v, _) = boot(&d, &j, NEVER).await; assert_eq!(v.stat("/b").await.unwrap().mtime_ms, was); v.rename("/b", "/a").await.unwrap();
    d.mem.write("/a", b"by another program").await.unwrap(); assert_ne!(v.stat("/a").await.unwrap().mtime_ms, was);
});
t!(helpers_below_libexec_are_programs, |d, j| { let (v, _) = boot(&d, &j, NEVER).await; v.mkdirp("/usr/libexec/git-core").await.unwrap(); v.mkdirp("/usr/lib/x").await.unwrap();
    for (p, mode) in [("/usr/libexec/git-core/git-submodule", Some(0o755)), ("/usr/lib/x/script", Some(0o644))] { let f = v.open(p, OpenFlags { mode: Some(0o644), ..W }).await.unwrap(); v.write(&f, None, b"#!/bin/sh\n").await.unwrap(); v.release(f); assert_eq!(v.stat(p).await.unwrap().mode, mode, "{p}"); } });
