//! The built-in programs in one file, shown together with the folder (ADR 0062).
use kernel::{builtin::{self, Index, Plan}, packed::{Packed, Pieces, Source, Stored}};
use pkg::{Installed, Manifest};
use std::{cell::RefCell, collections::BTreeSet, future::Future, rc::Rc, time::Duration};
use usi::{Code, NodeKind, Result};
use vfs::{Backend, Blob, MemoryBackend};

/// The contents, of which the first `.1` bytes have arrived.
struct Bytes(Vec<u8>, std::cell::Cell<usize>);
#[async_trait::async_trait(?Send)]
impl Source for Bytes {
    fn ready(&self, _: u64, end: u64) -> bool { end as usize <= self.1.get() }
    async fn read(&self, start: u64, end: u64) -> Result<Vec<u8>> { while !self.ready(start, end) { tokio::time::sleep(Duration::from_millis(1)).await; } Ok(self.0[start as usize..end as usize].to_vec()) }
}
type Files<'a> = &'a [(&'a str, &'a str)];
fn set(version: &str, packages: &[(&str, Files)]) -> (Index, Vec<u8>) {
    let (mut i, data) = builtin::pack(packages.iter().map(|(n, files)| (Manifest { name: n.to_string(), version: version.into(), ..Manifest::default() }, files.iter().map(|(p, c)| (p.to_string(), c.as_bytes().to_vec())).collect())).collect(), &|p| if p.starts_with("/usr/bin/") { 0 } else { 1 }).unwrap();
    i.mtime_ms = 5000.0; (i, data)
}
fn source(data: &[u8]) -> Rc<Bytes> { Rc::new(Bytes(data.to_vec(), data.len().into())) }
struct T { b: Packed }
impl T {
    /// A folder as it is when URE starts in it, with these programs in the page.
    async fn start(real: &Rc<MemoryBackend>, (index, data): &(Index, Vec<u8>)) -> T {
        let b = Packed::new(real.clone());
        if let Some((i, removed)) = builtin::present(&**real).await.unwrap() { b.show(&i, Rc::new(Stored::new(real.clone(), &i)), removed); }
        if !builtin::is_current(&**real, &index.id).await { put(real, index, data, &b).await; }
        T { b }
    }
    async fn text(&self, p: &str) -> Option<String> { text(&self.b, p).await }
    async fn names(&self, p: &str) -> Vec<String> { let mut l: Vec<_> = self.b.list(p).await.unwrap().into_iter().map(|e| e.0).collect(); l.sort(); l }
    async fn code<X>(&self, r: impl Future<Output = Result<X>>) -> Code { r.await.err().unwrap().code }
}
/// What the setup does, in one go.
async fn put(real: &Rc<MemoryBackend>, index: &Index, data: &[u8], b: &Packed) {
    let p: Plan = builtin::plan(real.clone(), index).await.unwrap();
    b.show(index, source(data), p.removed.clone()); b.busy(&p.busy());
    p.carry_out(&**real, &|f| b.here(f)).await.unwrap();
    builtin::store(&**real, index, &*source(data), &|_| {}).await.unwrap();
    builtin::finish(&**real, index, &p).await.unwrap(); b.settled(true);
}
async fn text(b: &dyn Backend, p: &str) -> Option<String> { let (s, f) = b.open(p).await.ok()?; Some(String::from_utf8(f.read(0, s.size).await.unwrap()).unwrap()) }
async fn record(t: &T, n: &str) -> Installed { serde_json::from_str(&t.text(&format!("/var/packages/{n}.json")).await.unwrap()).unwrap() }
async fn waits<F: Future + Unpin>(f: &mut F) -> bool { tokio::time::timeout(Duration::from_millis(5), f).await.is_err() }
fn folder() -> Rc<MemoryBackend> { Rc::default() }
fn one() -> (Index, Vec<u8>) { set("1", &[("cc", &[("/usr/bin/cc", "c1"), ("/usr/lib/cc/a.h", "a"), ("/usr/lib/cc/b.h", "")]), ("js", &[("/usr/bin/js", "j1")])]) }

#[tokio::test] async fn a_folder_shows_the_programs_without_a_file_for_each() {
    let real = folder(); let t = T::start(&real, &one()).await;
    assert_eq!((t.text("/usr/bin/cc").await.unwrap(), t.text("/usr/lib/cc/b.h").await.unwrap()), ("c1".into(), "".into()));
    let s = t.b.stat("/usr/bin/cc").await.unwrap(); assert_eq!((s.kind, s.size, s.mtime_ms), (NodeKind::File, 2, 5000.0)); assert_eq!(t.b.glance("/usr/lib").await.unwrap().kind, NodeKind::Dir);
    assert_eq!((t.names("/usr").await, t.names("/usr/bin").await), (vec!["bin".to_string(), "lib".into()], vec!["cc".into(), "js".into()])); assert!(t.names("/").await.contains(&"usr".to_string()));
    assert!(real.stat("/usr").await.is_err(), "nothing of them is in the folder"); let r = record(&t, "cc").await; assert!(r.complete && r.previous.is_empty()); assert_eq!(r.manifest.files["/usr/bin/cc"], pkg::hash(b"c1"));
    let b = &t.b; assert_eq!(t.code(b.stat("/usr/bin/no")).await, Code::ENOENT); assert_eq!(t.code(b.stat("/usr/bin/cc/x")).await, Code::ENOTDIR); assert_eq!(t.code(b.open("/usr/bin")).await, Code::EISDIR); assert_eq!(t.code(b.list("/usr/bin/cc")).await, Code::ENOTDIR);
    // At the next start there is nothing to do.
    assert!(builtin::is_current(&*real, &one().0.id).await); let t = T::start(&real, &one()).await; assert_eq!(t.text("/usr/bin/js").await.unwrap(), "j1");
}
#[tokio::test] async fn what_is_changed_or_new_is_in_the_folder() {
    let real = folder(); let t = T::start(&real, &one()).await; let b = &t.b;
    b.write("/usr/bin/cc", b"mine").await.unwrap(); b.write("/usr/bin/new", b"n").await.unwrap(); b.mkdir("/usr/lib/cc/more").await.unwrap(); b.mkdir("/usr/own").await.unwrap();
    assert_eq!((t.text("/usr/bin/cc").await.unwrap(), text(&*real, "/usr/bin/cc").await.unwrap(), text(&*real, "/usr/bin/new").await.unwrap()), ("mine".into(), "mine".into(), "n".into()));
    assert_eq!((t.names("/usr/bin").await, t.names("/usr/lib/cc").await, t.names("/usr").await), (["cc", "js", "new"].map(String::from).into(), ["a.h", "b.h", "more"].map(String::from).into(), ["bin", "lib", "own"].map(String::from).into()));
    assert_eq!(t.code(b.mkdir("/usr/bin")).await, Code::EEXIST); assert_eq!(t.code(b.mkdir("/usr/bin/js")).await, Code::EEXIST); assert_eq!(t.code(b.write("/usr/nope/x", b"")).await, Code::ENOENT); assert_eq!(t.code(b.write("/usr/lib", b"")).await, Code::EISDIR);
    assert_eq!(b.create_file("/usr/bin/js").await.unwrap().size, 2, "an existing file is left alone"); assert_eq!(b.create_file("/usr/lib/cc/c.h").await.unwrap().size, 0);
    let t = T::start(&real, &one()).await; assert_eq!((t.text("/usr/bin/cc").await.unwrap(), t.text("/usr/bin/js").await.unwrap()), ("mine".into(), "j1".into()));
}
#[tokio::test] async fn what_is_removed_stays_removed() {
    let real = folder(); let t = T::start(&real, &one()).await; let b = &t.b;
    assert_eq!(t.code(b.remove("/usr/lib/cc")).await, Code::ENOTEMPTY); b.remove("/usr/lib/cc/a.h").await.unwrap(); assert_eq!(t.code(b.stat("/usr/lib/cc/a.h")).await, Code::ENOENT); assert_eq!(t.names("/usr/lib/cc").await, ["b.h"]);
    b.write("/usr/bin/cc", b"mine").await.unwrap(); b.remove("/usr/bin/cc").await.unwrap(); assert_eq!(t.text("/usr/bin/cc").await, None, "the one below does not come through"); assert_eq!(t.code(b.remove("/usr/bin/cc")).await, Code::ENOENT);
    b.remove("/usr/lib/cc/b.h").await.unwrap(); assert_eq!(b.stat("/usr/lib/cc").await.unwrap().kind, NodeKind::Dir, "an empty folder is one"); b.remove("/usr/lib/cc").await.unwrap(); assert_eq!(t.names("/usr/lib").await.len(), 0);
    b.save().await.unwrap(); let t = T::start(&real, &one()).await; let b = &t.b; assert_eq!((t.text("/usr/bin/cc").await, t.names("/usr/lib").await.len(), t.names("/usr/bin").await), (None, 0, vec!["js".into()]));
    // A new folder of the old name is empty, and a new file of an old name is a new one.
    b.mkdir("/usr/lib/cc").await.unwrap(); assert_eq!(t.names("/usr/lib/cc").await.len(), 0); b.write("/usr/bin/cc", b"again").await.unwrap(); assert_eq!(t.text("/usr/bin/cc").await.unwrap(), "again");
}
#[tokio::test] async fn moving() {
    let real = folder(); let t = T::start(&real, &one()).await; let b = &t.b; b.mkdir("/home").await.unwrap(); b.write("/home/f", b"f").await.unwrap();
    // Only what is in the folder can be moved without copying.
    assert!(!b.move_file("/usr/bin/cc", "/home/cc").await.unwrap()); assert_eq!(t.text("/usr/bin/cc").await.unwrap(), "c1");
    assert!(b.move_file("/home/f", "/usr/lib/cc/f").await.unwrap()); assert_eq!(t.text("/usr/lib/cc/f").await.unwrap(), "f"); assert!(b.move_file("/usr/lib/cc/f", "/usr/bin/cc").await.unwrap()); assert_eq!(t.text("/usr/bin/cc").await.unwrap(), "f");
    assert!(b.move_file("/usr/bin/cc", "/home/f").await.unwrap()); assert_eq!((t.text("/usr/bin/cc").await, t.text("/home/f").await.unwrap()), (None, "f".into()));
}
#[tokio::test] async fn upgrades_and_respects_what_the_user_removed_or_changed() {
    let real = folder(); for d in ["/usr", "/usr/bin"] { real.mkdir(d).await.unwrap(); } real.write("/usr/bin/make", b"my own").await.unwrap();
    let t = T::start(&real, &set("1", &[("cc", &[("/usr/bin/cc", "c1"), ("/usr/bin/old", "o"), ("/usr/bin/old2", "o"), ("/usr/bin/edited", "e1"), ("/usr/bin/gone", "g")]), ("js", &[("/usr/bin/js", "j1")]), ("make", &[("/usr/bin/make", "m1")])])).await;
    assert_eq!((t.text("/usr/bin/make.yours").await.unwrap(), t.text("/usr/bin/make").await.unwrap()), ("my own".into(), "m1".into()), "a file that was there before is kept");
    for p in ["/usr/bin/js", "/var/packages/js.json", "/usr/bin/gone"] { t.b.remove(p).await.unwrap(); } t.b.write("/usr/bin/edited", b"mine").await.unwrap(); t.b.write("/usr/bin/old2", b"mine too").await.unwrap(); t.b.save().await.unwrap();
    let s = set("2", &[("cc", &[("/usr/bin/cc", "c2"), ("/usr/bin/edited", "e2"), ("/usr/bin/gone", "g")]), ("js", &[("/usr/bin/js", "j2")]), ("make", &[("/usr/bin/make", "m1")]), ("new", &[("/usr/bin/new", "n")])]);
    let t = T::start(&real, &s).await;
    assert_eq!((t.text("/usr/bin/cc").await.unwrap(), t.text("/usr/bin/js").await, t.text("/var/packages/js.json").await, t.text("/usr/bin/new").await.unwrap(), t.text("/usr/bin/gone").await.unwrap()), ("c2".into(), None, None, "n".into(), "g".into()));
    assert_eq!((t.text("/usr/bin/edited").await.unwrap(), t.text("/usr/bin/edited.yours").await.unwrap()), ("e2".into(), "mine".into())); assert_eq!((t.text("/usr/bin/old").await, t.text("/usr/bin/old2").await.unwrap()), (None, "mine too".into())); assert_eq!(record(&t, "cc").await.manifest.version, "2");
    assert_eq!(real.list("/.ure/programs").await.unwrap().len(), 3, "the old one takes no room");
    // Asked for again, the removed one comes back.
    real.remove(builtin::STATE).await.unwrap(); let t = T::start(&real, &s).await; assert_eq!(t.text("/usr/bin/js").await.unwrap(), "j2");
}
/// Until December 2026, each was a file of the folder.
#[tokio::test] async fn takes_over_a_folder_with_plain_files() {
    let real = folder(); for d in ["/usr", "/usr/bin", "/usr/lib", "/usr/lib/cc", "/usr/old", "/var", "/var/packages", "/var/state"] { real.mkdir(d).await.unwrap(); }
    let (i, _) = set("0", &[("cc", &[("/usr/bin/cc", "c1"), ("/usr/lib/cc/a.h", "0"), ("/usr/bin/edited", "e"), ("/usr/old/x", "x")])]);
    for (p, c) in [("/usr/bin/cc", "c1"), ("/usr/lib/cc/a.h", "0"), ("/usr/bin/js", "of the user"), ("/usr/bin/other", "o"), ("/usr/old/x", "x")] { real.write(p, c.as_bytes()).await.unwrap(); }
    let r = Installed { manifest: serde_json::from_str(&i.packages[0].0).unwrap(), complete: true, previous: Default::default() }; real.write("/var/packages/cc.json", &serde_json::to_vec(&r).unwrap()).await.unwrap(); real.write(builtin::STATE, br#"{"id":"old","names":["cc"]}"#).await.unwrap();
    let t = T::start(&real, &one()).await; assert_eq!((t.text("/usr/bin/cc").await.unwrap(), t.text("/usr/lib/cc/a.h").await.unwrap(), t.text("/usr/bin/js").await.unwrap(), t.text("/usr/bin/js.yours").await.unwrap()), ("c1".into(), "a".into(), "j1".into(), "of the user".into()));
    let mut l: Vec<_> = real.list("/usr/bin").await.unwrap().into_iter().map(|e| e.0).collect(); l.sort(); assert_eq!(l, ["js.yours", "other"], "only what is the user's is left"); assert!(real.stat("/usr/lib/cc").await.is_err() && real.stat("/usr/old").await.is_err(), "no empty folders are left"); assert_eq!(record(&t, "cc").await.manifest.version, "1");
}
/// pkg-config was a part of the package autotools before URE had it itself.
#[tokio::test] async fn takes_over_files_of_installed_packages() {
    let real = folder(); let t = T::start(&real, &one()).await; for (p, c) in [("/usr/bin/auto", "a"), ("/usr/bin/conf", "c1"), ("/usr/bin/edited", "mine")] { t.b.write(p, c.as_bytes()).await.unwrap(); }
    let files = [("/usr/bin/auto", "a"), ("/usr/bin/conf", "c1"), ("/usr/bin/edited", "e1")].map(|(p, c)| (p.to_string(), pkg::hash(c.as_bytes()))).into();
    kernel::root::mkdirp(&t.b, "/var/packages").await.unwrap(); t.b.write("/var/packages/auto.json", &serde_json::to_vec(&Installed { manifest: Manifest { name: "auto".into(), files, ..Manifest::default() }, complete: true, previous: Default::default() }).unwrap()).await.unwrap();
    let t = T::start(&real, &set("2", &[("conf", &[("/usr/bin/conf", "c2"), ("/usr/bin/edited", "e2")])])).await;
    assert_eq!(record(&t, "auto").await.manifest.files.keys().collect::<Vec<_>>(), ["/usr/bin/auto"], "no file belongs to two packages");
    assert_eq!((t.text("/usr/bin/conf").await.unwrap(), t.text("/usr/bin/conf.yours").await, t.text("/usr/bin/edited").await.unwrap(), t.text("/usr/bin/edited.yours").await.unwrap()), ("c2".into(), None, "e2".into(), "mine".into()));
}
#[tokio::test] async fn continues_after_an_interruption() {
    let real = folder(); for d in ["/usr", "/usr/bin"] { real.mkdir(d).await.unwrap(); } real.write("/usr/bin/cc", b"mine").await.unwrap(); let (i, data) = one();
    // It ended after the files, before the programs were in the folder.
    let p = builtin::plan(real.clone(), &i).await.unwrap(); p.carry_out(&*real, &|_| {}).await.unwrap(); assert!(!builtin::is_current(&*real, &i.id).await);
    let t = T::start(&real, &(i.clone(), data)).await; assert_eq!((t.text("/usr/bin/cc").await.unwrap(), t.text("/usr/bin/cc.yours").await.unwrap(), t.text("/usr/bin/cc.yours.yours").await), ("c1".into(), "mine".into(), None));
    // Without the file, or with a half of it, everything starts again.
    real.remove(&builtin::piece_file(&i.id, 0)).await.unwrap(); assert!(!builtin::is_current(&*real, &i.id).await); assert!(builtin::present(&*real).await.unwrap().is_none());
}
#[tokio::test] async fn programs_wait_for_what_is_still_arriving() {
    let real = folder(); let (i, data) = one(); let b = Packed::new(real.clone()); let s = source(&data); s.1.set(2); b.show(&i, s.clone(), BTreeSet::new());
    assert!(!b.on_its_way("/usr/bin/cc") && b.on_its_way("/usr/bin/js") && !b.on_its_way("/usr/bin") && !b.on_its_way("/usr/bin/no")); assert_eq!(text(&b, "/usr/bin/cc").await.unwrap(), "c1");
    // Folders show already what they will contain, and what is known of a file does not wait.
    assert_eq!(b.stat("/usr/bin/js").await.unwrap().size, 2); let mut f = Box::pin(text(&b, "/usr/bin/js")); assert!(waits(&mut f).await); s.1.set(data.len()); assert_eq!(f.await.unwrap(), "j1");
    // A file of the folder that is about to give way is not to be seen.
    real.mkdir("/usr").await.unwrap(); real.mkdir("/usr/bin").await.unwrap(); real.write("/usr/bin/cc", b"old").await.unwrap(); b.busy(&["/usr/bin/cc".to_string()].into()); let mut f = Box::pin(text(&b, "/usr/bin/cc")); let mut w = Box::pin(b.write("/usr/bin/cc", b"x")); assert!(waits(&mut f).await && waits(&mut w).await); drop(w);
    real.remove("/usr/bin/cc").await.unwrap(); b.here("/usr/bin/cc"); assert_eq!(f.await.unwrap(), "c1");
}
#[tokio::test] async fn tells_when_there_is_something_to_save() {
    let real = folder(); let t = T::start(&real, &one()).await; let told = Rc::new(RefCell::new(0)); { let told = told.clone(); t.b.on_change(Box::new(move || *told.borrow_mut() += 1)); }
    t.b.write("/usr/bin/x", b"").await.unwrap(); assert_eq!(*told.borrow(), 0); t.b.remove("/usr/bin/cc").await.unwrap(); t.b.remove("/usr/bin/js").await.unwrap(); assert_eq!(*told.borrow(), 1, "once until it is saved"); t.b.save().await.unwrap(); t.b.remove("/usr/lib/cc/a.h").await.unwrap(); assert_eq!(*told.borrow(), 2);
}
/// The programs menu waits for all shortcuts, and then comes what is needed first.
#[tokio::test] async fn what_is_needed_first_comes_first() {
    let (i, data) = set("1", &[("b", &[("/usr/include/b.h", "b"), ("/usr/bin/z.wasm", "z"), ("/usr/share/applications/b.desktop", "d")]), ("a", &[("/usr/bin/a", "a"), ("/usr/share/applications/a.desktop", "e")])]);
    assert_eq!(data, b"edazb"); assert_eq!(i.size(), 5);
}
struct Piece(&'static [u8]);
#[async_trait::async_trait(?Send)]
impl Blob for Piece { async fn read(&self, a: u64, b: u64) -> Result<Vec<u8>> { Ok(self.0[a as usize..b as usize].to_vec()) } }
#[tokio::test] async fn pieces_arrive_in_any_order() {
    let p = Pieces::new(vec![3, 3, 2]); p.put(1, Rc::new(Piece(b"def"))); assert!(p.ready(3, 6) && !p.ready(2, 4) && !p.ready(5, 7) && p.ready(4, 4)); assert_eq!(p.read(4, 6).await.unwrap(), b"ef");
    let mut all = Box::pin(p.read(1, 8)); assert!(waits(&mut all).await); p.put(2, Rc::new(Piece(b"gh"))); assert!(waits(&mut all).await); p.put(0, Rc::new(Piece(b"abc"))); assert_eq!(all.await.unwrap(), b"bcdefgh");
    let p = Pieces::new(vec![3, 3]); let mut r = Box::pin(p.read(0, 4)); assert!(waits(&mut r).await); p.over(); assert_eq!(r.await.unwrap_err().code, Code::EIO);
}
#[tokio::test] async fn what_is_removed_during_the_setup_is_saved_after_it() {
    let real = folder(); let (i, data) = one(); let b = Packed::new(real.clone()); let p = builtin::plan(real.clone(), &i).await.unwrap(); b.show(&i, source(&data), p.removed.clone()); b.busy(&p.busy());
    b.remove("/usr/bin/cc").await.unwrap(); b.save().await.unwrap(); builtin::store(&*real, &i, &*source(&data), &|_| {}).await.unwrap(); builtin::finish(&*real, &i, &p).await.unwrap();
    // URE may end before the kernel hears that the setup is through.
    let set = (i, data); assert_eq!(T::start(&real, &set).await.text("/usr/bin/cc").await, None);
    b.remove("/usr/bin/js").await.unwrap(); b.settled(true); b.save().await.unwrap(); let t = T::start(&real, &set).await; assert_eq!((t.text("/usr/bin/cc").await, t.text("/usr/bin/js").await), (None, None));
    real.remove(builtin::STATE).await.unwrap(); assert_eq!(T::start(&real, &set).await.text("/usr/bin/cc").await.unwrap(), "c1", "asked for again");
}
#[tokio::test] async fn what_is_removed_during_a_setup_that_is_cut_short_stays_removed() {
    let real = folder(); let set = one(); let b = Packed::new(real.clone()); let p = builtin::plan(real.clone(), &set.0).await.unwrap(); b.show(&set.0, source(&set.1), p.removed.clone()); b.busy(&p.busy());
    b.remove("/usr/bin/cc").await.unwrap(); b.save().await.unwrap(); assert_eq!(T::start(&real, &set).await.text("/usr/bin/cc").await, None); assert_eq!(T::start(&real, &set).await.text("/usr/bin/cc").await, None);
}
#[tokio::test] async fn contents_are_stored_in_pieces_and_storing_continues() {
    let real = folder(); let (mut i, data) = one(); i.piece = 2; let n = data.len().div_ceil(2); assert!(n > 2); let at = |k: usize| builtin::piece_file(&i.id, k as u64);
    kernel::root::mkdirp(&*real, at(0).strip_suffix("/0").unwrap()).await.unwrap();
    // The first is whole, of the second only a part was written.
    real.write(&at(0), b"ab").await.unwrap(); real.write(&at(1), b"x").await.unwrap(); assert!(!builtin::stored(&*real, &i).await);
    let told = std::cell::Cell::new(0); builtin::store(&*real, &i, &*source(&data), &|n| told.set(told.get() + n)).await.unwrap();
    assert_eq!(told.get(), data.len() as u64); assert!(builtin::stored(&*real, &i).await);
    let s = Stored::new(real.clone(), &i); let all = s.read(0, data.len() as u64).await.unwrap(); assert_eq!((&all[..2], &all[2..]), (&b"ab"[..], &data[2..])); assert_eq!(s.read(3, 5).await.unwrap(), &data[3..5]);
    // Those of an older version go.
    let old = "/.ure/programs/0ld/0"; kernel::root::mkdirp(&*real, "/.ure/programs/0ld").await.unwrap(); real.write(old, b"o").await.unwrap(); let p = builtin::plan(real.clone(), &i).await.unwrap(); builtin::finish(&*real, &i, &p).await.unwrap();
    assert!(real.stat("/.ure/programs/0ld").await.is_err() && builtin::is_current(&*real, &i.id).await);
    real.write(&at(1), b"x").await.unwrap(); assert_eq!(Stored::new(real.clone(), &i).read(0, 4).await.unwrap_err().code, Code::EIO);
}
