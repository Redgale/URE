use kernel::builtin::{self, Arriving, Step};
use pkg::{Installed, Manifest};
use std::{cell::{Cell, RefCell}, collections::BTreeMap, future::Future, rc::Rc, time::Duration};
use usi::{Code, NodeKind};
use vfs::{Backend, MemoryBackend};

async fn text(b: &dyn Backend, p: &str) -> Option<String> { let (s, f) = b.open(p).await.ok()?; Some(String::from_utf8(f.read(0, s.size).await.unwrap()).unwrap()) }
fn set(version: &str, packages: &[(&str, &[(&str, &str)])]) -> Vec<u8> {
    builtin::pack(packages.iter().map(|(n, files)| (Manifest { name: n.to_string(), version: version.into(), ..Manifest::default() }, files.iter().map(|(p, c)| (p.to_string(), c.as_bytes().to_vec())).collect())).collect(), &|p| if p.starts_with("/usr/bin/") { 0 } else { 1 }).unwrap()
}
async fn current(b: &dyn Backend, s: &[u8]) -> bool { text(b, builtin::STATE).await.is_some_and(|t| builtin::is_current(t.as_bytes(), &builtin::id(s))) }
async fn place(b: &dyn Backend, s: &[u8]) { builtin::place(b, s, &|_| false, &|_| {}).await.unwrap() }
async fn record(b: &dyn Backend, n: &str) -> Installed { serde_json::from_str(&text(b, &format!("/var/packages/{n}.json")).await.unwrap()).unwrap() }

#[tokio::test] async fn puts_packages_in_place_once_and_pkg_knows_them() {
    let (b, s) = (MemoryBackend::default(), set("1", &[("cc", &[("/usr/bin/cc", "c"), ("/usr/lib/a/b/x.h", "")]), ("js", &[("/usr/bin/js", "j")])]));
    assert!(!current(&b, &s).await);
    let (seen, last) = (Cell::new(0), Cell::new((0, 1))); builtin::place(&b, &s[..], &|_| false, &|x| { let Step::Progress(d, t) = x else { return }; assert!(d >= last.get().0); last.set((d, t)); seen.set(seen.get() + 1); }).await.unwrap(); assert!(seen.get() >= 3); assert_eq!(last.get().0, last.get().1);
    assert_eq!((text(&b, "/usr/bin/cc").await.unwrap(), text(&b, "/usr/lib/a/b/x.h").await.unwrap()), ("c".into(), "".into()));
    let r = record(&b, "cc").await; assert!(r.complete && r.previous.is_empty()); assert_eq!(r.manifest.files["/usr/bin/js".replace("js", "cc").as_str()], pkg::hash(b"c"));
    assert!(current(&b, &s).await);
}
#[tokio::test] async fn upgrades_and_respects_what_the_user_removed_or_changed() {
    let b = MemoryBackend::default(); b.mkdir("/usr").await.unwrap(); b.mkdir("/usr/bin").await.unwrap(); b.write("/usr/bin/make", b"my own").await.unwrap();
    place(&b, &set("1", &[("cc", &[("/usr/bin/cc", "c1"), ("/usr/bin/old", "o"), ("/usr/bin/old2", "o"), ("/usr/bin/edited", "e1")]), ("js", &[("/usr/bin/js", "j1")]), ("make", &[("/usr/bin/make", "m1")])])).await;
    assert_eq!(text(&b, "/usr/bin/make.yours").await.unwrap(), "my own", "a file that was there before is kept");
    b.remove("/usr/bin/js").await.unwrap(); b.remove("/var/packages/js.json").await.unwrap(); b.write("/usr/bin/edited", b"mine").await.unwrap(); b.write("/usr/bin/old2", b"mine too").await.unwrap();
    let s = set("2", &[("cc", &[("/usr/bin/cc", "c2"), ("/usr/bin/edited", "e2")]), ("js", &[("/usr/bin/js", "j2")]), ("make", &[("/usr/bin/make", "m1")]), ("new", &[("/usr/bin/new", "n")])]);
    assert!(!current(&b, &s).await); place(&b, &s).await;
    assert_eq!(text(&b, "/usr/bin/cc").await.unwrap(), "c2"); assert_eq!(text(&b, "/usr/bin/js").await, None); assert_eq!(text(&b, "/usr/bin/new").await.unwrap(), "n");
    assert_eq!((text(&b, "/usr/bin/edited").await.unwrap(), text(&b, "/usr/bin/edited.yours").await.unwrap()), ("e2".into(), "mine".into()));
    assert_eq!((text(&b, "/usr/bin/old").await, text(&b, "/usr/bin/old2").await.unwrap()), (None, "mine too".into())); assert_eq!(record(&b, "cc").await.manifest.version, "2");
    // Asked for again, the removed one comes back.
    b.remove(builtin::STATE).await.unwrap(); assert!(!current(&b, &s).await); place(&b, &s).await; assert_eq!(text(&b, "/usr/bin/js").await.unwrap(), "j2");
    b.write("/usr/bin/cc", b"broken").await.unwrap(); b.remove(builtin::STATE).await.unwrap(); place(&b, &s).await; assert_eq!((text(&b, "/usr/bin/cc").await.unwrap(), text(&b, "/usr/bin/cc.yours").await.unwrap()), ("c2".into(), "broken".into()));
}
/// pkg-config was a part of the package autotools before URE had it itself.
#[tokio::test] async fn takes_over_files_of_installed_packages() {
    let b = MemoryBackend::default();
    place(&b, &set("1", &[("auto", &[("/usr/bin/auto", "a"), ("/usr/bin/conf", "c1"), ("/usr/share/same", "s"), ("/usr/bin/edited", "e1")])])).await;
    b.write("/usr/bin/edited", b"mine").await.unwrap();
    let s = set("2", &[("conf", &[("/usr/bin/conf", "c2"), ("/usr/share/same", "s"), ("/usr/bin/edited", "e2")])]); place(&b, &s).await;
    let (auto, conf) = (record(&b, "auto").await, record(&b, "conf").await);
    assert_eq!(auto.manifest.files.keys().collect::<Vec<_>>(), ["/usr/bin/auto"], "no file belongs to two packages"); assert!(auto.complete && auto.previous.is_empty() && conf.complete && conf.previous.is_empty()); assert_eq!(conf.manifest.files.len(), 3);
    assert_eq!((text(&b, "/usr/bin/conf").await.unwrap(), text(&b, "/usr/bin/conf.yours").await), ("c2".into(), None), "nobody changed it");
    assert_eq!((text(&b, "/usr/bin/edited").await.unwrap(), text(&b, "/usr/bin/edited.yours").await.unwrap()), ("e2".into(), "mine".into()));
}
#[tokio::test] async fn files_move_between_packages_that_come_together() {
    for order in [["a", "b"], ["b", "a"]] {
        let b = MemoryBackend::default(); let files = |v: &str| -> Vec<u8> {
            let (old, new): (&[(&str, &str)], &[(&str, &str)]) = if v == "1" { (&[("/usr/a", "a"), ("/usr/same", "s"), ("/usr/other", "o1")], &[("/usr/b", "b")]) } else { (&[("/usr/a", "a2")], &[("/usr/b", "b"), ("/usr/same", "s"), ("/usr/other", "o2")]) };
            set(v, &order.map(|n| (n, if n == "a" { old } else { new })))
        };
        place(&b, &files("1")).await; place(&b, &files("2")).await;
        assert_eq!((text(&b, "/usr/same").await, text(&b, "/usr/other").await, text(&b, "/usr/other.yours").await), (Some("s".into()), Some("o2".into()), None), "{order:?}");
        let (one, two) = (record(&b, "a").await, record(&b, "b").await); assert_eq!((one.manifest.version.as_str(), one.manifest.files.len(), two.manifest.files.len()), ("2", 1, 3), "{order:?}"); assert!(one.complete && two.complete);
    }
}
#[tokio::test] async fn continues_after_an_interruption_and_refuses_damage() {
    let (b, s) = (MemoryBackend::default(), set("1", &[("cc", &[("/usr/bin/a", "1234"), ("/usr/bin/b", "5678")])]));
    builtin::place(&b, &s[..s.len() - 2], &|_| false, &|_| {}).await.unwrap_err(); assert!(!record(&b, "cc").await.complete); assert!(!current(&b, &s).await);
    place(&b, &s).await; assert!(record(&b, "cc").await.complete); assert_eq!(text(&b, "/usr/bin/b").await.unwrap(), "5678"); assert_eq!(text(&b, "/usr/bin/a.yours").await, None);
    let _: BTreeMap<String, String> = record(&b, "cc").await.previous;
}
// A program that is large, and of a kind that sorts last, would otherwise come after thousands of headers.
#[tokio::test] async fn what_programs_need_first_comes_first() {
    let (b, s) = (MemoryBackend::default(), set("1", &[("cc", &[("/usr/include/b.h", "b"), ("/usr/bin/z.wasm", "z"), ("/usr/bin/a", "a"), ("/usr/share/applications/cc.desktop", "d"), ("/usr/include/a.h", "a")])]));
    let seen = RefCell::new(vec![]); builtin::place(&b, &s[..], &|_| false, &|x| if let Step::Here(p) = x { seen.borrow_mut().push(p) }).await.unwrap();
    assert_eq!(seen.into_inner()[..5], ["/usr/share/applications/cc.desktop", "/usr/bin/a", "/usr/bin/z.wasm", "/usr/include/a.h", "/usr/include/b.h"]);
}
#[tokio::test] async fn what_can_wait_comes_last() {
    let (b, s) = (MemoryBackend::default(), set("1", &[("zones", &[("/z/a", "a"), ("/z/mine", "m"), ("/z/z", "z")]), ("cc", &[("/usr/bin/cc", "c")])]));
    let seen = RefCell::new(vec![]); let last = Cell::new((0, 1));
    builtin::place(&b, &s[..], &|p| p.starts_with("/z/") && p != "/z/mine", &|x| match x { Step::Here(p) => seen.borrow_mut().push(p), Step::Progress(d, t) => last.set((d, t)), _ => {} }).await.unwrap();
    let mut seen = seen.into_inner(); seen[3..5].sort();
    assert_eq!(seen, ["/z/mine", "/usr/bin/cc", "/var/packages/cc.json", "/z/a", "/z/z", "/var/packages/zones.json", "/var/state/builtin.json"]);
    assert_eq!(last.get().0, last.get().1); assert!(record(&b, "zones").await.complete && current(&b, &s).await); assert_eq!(text(&b, "/z/z").await.unwrap(), "z");
}
async fn waits<F: Future + Unpin>(f: &mut F) -> bool { tokio::time::timeout(Duration::from_millis(5), f).await.is_err() }
#[tokio::test] async fn tells_what_is_coming_and_what_has_arrived() {
    let b = MemoryBackend::default();
    place(&b, &set("1", &[("cc", &[("/usr/bin/cc", "c")]), ("js", &[("/usr/bin/js", "j")]), ("sh", &[("/usr/bin/sh", "s")])])).await;
    // One is unchanged, one the user removed, one is new.
    b.remove("/usr/bin/js").await.unwrap(); b.remove("/var/packages/js.json").await.unwrap();
    let s = set("1", &[("cc", &[("/usr/bin/cc", "c")]), ("js", &[("/usr/bin/js", "j")]), ("sh", &[("/usr/bin/sh", "s"), ("/usr/bin/sh2", "s")])]);
    let seen = RefCell::new(vec![]);
    builtin::place(&b, &s[..], &|_| false, &|x| if !matches!(x, Step::Progress(..)) { seen.borrow_mut().push(match x { Step::Coming(l) => format!("coming {}", l.join(" ")), Step::Here(p) => p, Step::Progress(..) => unreachable!() }) }).await.unwrap();
    let mut seen = seen.into_inner();
    assert_eq!(seen.remove(0), "coming /usr/bin/sh /usr/bin/sh2 /var/packages/sh.json /var/state/builtin.json");
    seen.sort(); assert_eq!(seen, ["/usr/bin/sh", "/usr/bin/sh2", "/var/packages/sh.json", "/var/state/builtin.json"]);
}
#[tokio::test] async fn programs_wait_for_a_file_that_is_still_arriving() {
    let real = Rc::new(MemoryBackend::default()); for d in ["/usr", "/usr/bin", "/tmp"] { real.mkdir(d).await.unwrap(); }
    real.write("/usr/bin/old", b"o").await.unwrap(); real.write("/usr/bin/cc", b"last version").await.unwrap();
    let b = Arriving::new(real.clone());
    b.coming(["/usr/bin/cc", "/usr/bin/make", "/usr/lib/python/a.py"].map(String::from).into());
    assert!(b.on_its_way("/usr/bin/cc") && !b.on_its_way("/usr/bin") && !b.on_its_way("/usr/bin/ls"));
    // What is there already, and what is not coming, answers at once.
    assert_eq!(text(&b, "/usr/bin/old").await.unwrap(), "o"); assert_eq!(b.stat("/usr/bin/nope").await.unwrap_err().code, Code::ENOENT); b.write("/tmp/x", b"x").await.unwrap();
    // Folders show what they will contain.
    let mut l = b.list("/usr/bin").await.unwrap(); l.sort_by(|a, b| a.0.cmp(&b.0)); assert_eq!(l, ["cc", "make", "old"].map(|n| (n.to_string(), NodeKind::File)));
    let mut l = b.glance_list("/usr").await.unwrap(); l.sort_by(|a, b| a.0.cmp(&b.0)); assert_eq!(l, ["bin", "lib"].map(|n| (n.to_string(), NodeKind::Dir)));
    assert_eq!(b.list("/usr/lib").await.unwrap(), [("python".to_string(), NodeKind::Dir)]); assert_eq!(b.list("/usr/nope").await.unwrap_err().code, Code::ENOENT);
    assert_eq!((b.stat("/usr/lib/python").await.unwrap().kind, b.glance("/usr/lib").await.unwrap().kind), (NodeKind::Dir, NodeKind::Dir));
    assert_eq!(b.mkdir("/usr/lib").await.unwrap_err().code, Code::EEXIST);
    // A file waits until it is whole, also where an older one is.
    let mut c = Box::pin(text(&b, "/usr/bin/cc")); assert!(waits(&mut c).await);
    let mut m = Box::pin(b.glance("/usr/bin/make")); assert!(waits(&mut m).await);
    real.write("/usr/bin/cc", b"new").await.unwrap(); b.here("/usr/bin/cc"); assert_eq!(c.await.unwrap(), "new"); assert!(waits(&mut m).await);
    // Nobody changes what is still arriving, also not a folder around it.
    let mut r = Box::pin(b.remove("/usr/lib/python")); let mut w = Box::pin(b.write("/usr/bin/make", b"mine")); let mut v = Box::pin(b.move_file("/usr/lib", "/tmp/lib")); assert!(waits(&mut r).await && waits(&mut w).await && waits(&mut v).await);
    drop((r, w, v));
    // A new file beside them does not wait.
    b.write("/usr/lib/python/mine.py", b"1").await.unwrap(); assert_eq!(text(&*real, "/usr/lib/python/mine.py").await.unwrap(), "1");
    // If they never arrive, they are not there.
    b.settled(); assert_eq!(m.await.unwrap_err().code, Code::ENOENT); assert_eq!(b.list("/usr/bin").await.unwrap().len(), 2);
}
/// Who opens the menu waits for all shortcuts, so they come before what else a package has.
#[tokio::test] async fn shortcuts_of_programs_come_first() {
    let s = set("1", &[("a", &[("/usr/bin/a", "x"), ("/usr/lib/a.css", "x"), ("/usr/share/applications/a.desktop", "x"), ("/usr/lib/b", "x")])]);
    let b = MemoryBackend::default(); let order = RefCell::new(vec![]);
    builtin::place(&b, &s[..], &|_| false, &|step| if let builtin::Step::Here(p) = step { order.borrow_mut().push(p); }).await.unwrap();
    assert_eq!(order.borrow()[0], "/usr/share/applications/a.desktop");
}

/// Notes which files are opened.
struct Opened(MemoryBackend, RefCell<Vec<String>>);
#[async_trait::async_trait(?Send)]
impl Backend for Opened {
    async fn may_write(&self, p: &str) -> usi::Result<()> { self.0.may_write(p).await }
    async fn stat(&self, p: &str) -> usi::Result<vfs::BackendStat> { self.0.stat(p).await }
    async fn list(&self, p: &str) -> usi::Result<Vec<(String, NodeKind)>> { self.0.list(p).await }
    async fn open(&self, p: &str) -> usi::Result<(vfs::BackendStat, Rc<dyn vfs::Blob>)> { self.1.borrow_mut().push(p.into()); self.0.open(p).await }
    async fn create_file(&self, p: &str) -> usi::Result<vfs::BackendStat> { self.0.create_file(p).await }
    async fn write(&self, p: &str, d: &[u8]) -> usi::Result<vfs::BackendStat> { self.0.write(p, d).await }
    async fn mkdir(&self, p: &str) -> usi::Result<()> { self.0.mkdir(p).await }
    async fn remove(&self, p: &str) -> usi::Result<()> { self.0.remove(p).await }
    async fn move_file(&self, a: &str, b: &str) -> usi::Result<bool> { self.0.move_file(a, b).await }
}
/// A browser takes a while for each file it is asked about, also for those that are not there.
#[tokio::test] async fn looks_only_at_files_that_are_there() {
    let b = Opened(MemoryBackend::default(), RefCell::default()); for d in ["/usr", "/usr/bin"] { b.mkdir(d).await.unwrap(); } b.write("/usr/bin/make", b"my own").await.unwrap();
    place(&b, &set("1", &[("cc", &[("/usr/bin/cc", "c"), ("/usr/bin/make", "m"), ("/usr/lib/x.h", "x")])])).await;
    assert_eq!(b.1.borrow().iter().filter(|p| p.starts_with("/usr/")).cloned().collect::<Vec<_>>(), ["/usr/bin/make"]);
    assert_eq!((text(&b, "/usr/bin/make").await.unwrap(), text(&b, "/usr/bin/make.yours").await.unwrap(), text(&b, "/usr/lib/x.h").await.unwrap()), ("m".into(), "my own".into(), "x".into()));
}
