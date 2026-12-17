use kernel::builtin;
use pkg::{Installed, Manifest};
use std::{cell::Cell, collections::BTreeMap};
use vfs::{Backend, MemoryBackend};

async fn text(b: &dyn Backend, p: &str) -> Option<String> { let (s, f) = b.open(p).await.ok()?; Some(String::from_utf8(f.read(0, s.size).await.unwrap()).unwrap()) }
fn set(version: &str, packages: &[(&str, &[(&str, &str)])]) -> Vec<u8> {
    builtin::pack(packages.iter().map(|(n, files)| (Manifest { name: n.to_string(), version: version.into(), ..Manifest::default() }, files.iter().map(|(p, c)| (p.to_string(), c.as_bytes().to_vec())).collect())).collect()).unwrap()
}
async fn current(b: &dyn Backend, s: &[u8]) -> bool { text(b, builtin::STATE).await.is_some_and(|t| builtin::is_current(t.as_bytes(), &builtin::id(s))) }
async fn place(b: &dyn Backend, s: &[u8]) { builtin::place(b, s, &|_, _| {}).await.unwrap() }
async fn record(b: &dyn Backend, n: &str) -> Installed { serde_json::from_str(&text(b, &format!("/var/packages/{n}.json")).await.unwrap()).unwrap() }

#[tokio::test] async fn puts_packages_in_place_once_and_pkg_knows_them() {
    let (b, s) = (MemoryBackend::default(), set("1", &[("cc", &[("/usr/bin/cc", "c"), ("/usr/lib/a/b/x.h", "")]), ("js", &[("/usr/bin/js", "j")])]));
    assert!(!current(&b, &s).await);
    let (seen, last) = (Cell::new(0), Cell::new((0, 1))); builtin::place(&b, &s[..], &|d, t| { assert!(d >= last.get().0); last.set((d, t)); seen.set(seen.get() + 1); }).await.unwrap(); assert!(seen.get() >= 3); assert_eq!(last.get().0, last.get().1);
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
#[tokio::test] async fn continues_after_an_interruption_and_refuses_damage() {
    let (b, s) = (MemoryBackend::default(), set("1", &[("cc", &[("/usr/bin/a", "1234"), ("/usr/bin/b", "5678")])]));
    builtin::place(&b, &s[..s.len() - 2], &|_, _| {}).await.unwrap_err(); assert!(!record(&b, "cc").await.complete); assert!(!current(&b, &s).await);
    place(&b, &s).await; assert!(record(&b, "cc").await.complete); assert_eq!(text(&b, "/usr/bin/b").await.unwrap(), "5678"); assert_eq!(text(&b, "/usr/bin/a.yours").await, None);
    let _: BTreeMap<String, String> = record(&b, "cc").await.previous;
}
