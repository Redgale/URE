use kernel::{packed::Packed, root::{self, Image, Root}};
use std::{cell::Cell, rc::Rc};
use usi::{Code, NodeKind, Result};
use vfs::{Backend, BackendStat, Blob, MemoryBackend};

fn image(v: &str, files: &[(&str, &str)]) -> Image { Image { id: format!("{v} {files:?}"), version: v.into(), files: files.iter().map(|(p, c)| (p.to_string(), c.as_bytes().to_vec())).collect() } }
/// What programs see.
async fn view(b: &Rc<MemoryBackend>, i: &Image) -> Packed { let p = Packed::new(b.clone()); let (at, removed) = root::system(&**b).await.unwrap(); p.show_system(i.files.clone(), at, removed); p }
fn ready(id: &str, i: &Image) -> Root { Root::Ready { id: id.into(), version: i.version.clone(), image: i.id.clone() } }
async fn text(b: &dyn Backend, p: &str) -> String { let (s, f) = b.open(p).await.unwrap(); String::from_utf8(f.read(0, s.size).await.unwrap()).unwrap() }
/// Fails every write after a given number, like a closed tab.
struct Dying(Rc<MemoryBackend>, Cell<u32>);
#[async_trait::async_trait(?Send)]
impl Backend for Dying {
    async fn may_write(&self, p: &str) -> Result<()> { self.0.may_write(p).await }
    async fn stat(&self, p: &str) -> Result<BackendStat> { self.0.stat(p).await } async fn list(&self, p: &str) -> Result<Vec<(String, NodeKind)>> { self.0.list(p).await } async fn open(&self, p: &str) -> Result<(BackendStat, Rc<dyn Blob>)> { self.0.open(p).await }
    async fn create_file(&self, p: &str) -> Result<BackendStat> { self.0.create_file(p).await } async fn mkdir(&self, p: &str) -> Result<()> { self.0.mkdir(p).await } async fn remove(&self, p: &str) -> Result<()> { self.0.remove(p).await } async fn move_file(&self, a: &str, b: &str) -> Result<bool> { self.0.move_file(a, b).await }
    async fn write(&self, p: &str, d: &[u8]) -> Result<BackendStat> { if self.1.get() == 0 { return Err(Code::EIO.into()); } self.1.set(self.1.get() - 1); self.0.write(p, d).await }
}

#[tokio::test] async fn installs_into_an_empty_folder_and_reopens() {
    let b = Rc::new(MemoryBackend::default()); assert_eq!(root::inspect(&*b).await.unwrap(), Root::Empty); let i = image("1", &[("/system/bin/ls", "v1")]);
    let id = root::install(&*b, &i, 5.0, "abc").await.unwrap(); assert_eq!(id, "abc"); assert_eq!(root::inspect(&*b).await.unwrap(), ready("abc", &i)); assert_eq!(b.stat("/home/user/Projects").await.unwrap().kind, NodeKind::Dir);
    // The system shows, and is no file of the folder.
    let v = view(&b, &i).await; assert_eq!(text(&v, "/system/bin/ls").await, "v1"); assert_eq!(v.stat("/system/bin/ls").await.unwrap().mtime_ms, 5.0); assert!(b.stat("/system/bin/ls").await.is_err());
}
#[tokio::test] async fn foreign_folders_are_recognised() { let b = MemoryBackend::default(); b.write("/holiday.jpg", b"x").await.unwrap(); assert_eq!(root::inspect(&b).await.unwrap(), Root::Foreign { files: 1 }); let c = MemoryBackend::default(); c.write("/.DS_Store", b"").await.unwrap(); assert_eq!(root::inspect(&c).await.unwrap(), Root::Empty); }
#[tokio::test] async fn interrupted_install_resumes_with_the_same_identity() {
    let m = Rc::new(MemoryBackend::default()); let b = Dying(m.clone(), Cell::new(1)); let i = image("1", &[("/system/a", "a")]); root::install(&b, &i, 0.0, "first").await.unwrap_err();
    assert_eq!(root::inspect(&b).await.unwrap(), Root::Incomplete { id: "first".into() }); b.1.set(99); assert_eq!(root::install(&b, &i, 0.0, "second").await.unwrap(), "first"); assert_eq!(text(&view(&m, &i).await, "/system/a").await, "a");
}
#[tokio::test] async fn an_upgrade_replaces_system_files_only_and_keeps_edits() {
    let b = Rc::new(MemoryBackend::default()); let one = image("1", &[("/system/a", "a1"), ("/system/b", "b1"), ("/system/c", "c")]); root::install(&*b, &one, 0.0, "x").await.unwrap();
    let v = view(&b, &one).await; v.write("/home/user/mine", b"precious").await.unwrap(); v.write("/system/b", b"edited").await.unwrap(); v.remove("/system/c").await.unwrap(); v.save().await.unwrap();
    let v = view(&b, &one).await; assert_eq!(text(&v, "/system/b").await, "edited"); assert!(v.stat("/system/c").await.is_err());
    let two = image("2", &[("/system/a", "a2"), ("/system/b", "b2"), ("/system/c", "c")]); root::install(&*b, &two, 7.0, "y").await.unwrap(); let v = view(&b, &two).await;
    assert_eq!((text(&v, "/system/a").await, text(&v, "/system/b").await, text(&v, "/system/c").await, text(&v, "/home/user/mine").await), ("a2".into(), "b2".into(), "c".into(), "precious".into()));
    let l = b.list("/.ure/recovered").await.unwrap(); assert_eq!(l.len(), 1); assert_eq!(text(&*b, &format!("/.ure/recovered/{}", l[0].0)).await, "edited"); assert_eq!(root::inspect(&*b).await.unwrap(), ready("x", &two));
}
/// Until December 2026, each was a file of the folder. Other files that happen to have such a name are the user's.
#[tokio::test] async fn takes_over_a_folder_with_system_files() {
    let b = Rc::new(MemoryBackend::default()); for d in ["/.ure", "/system", "/etc"] { b.mkdir(d).await.unwrap(); } for (p, c) in [("/system/a", "a1"), ("/system/b", "edited"), ("/system/gone", "g"), ("/etc/hosts", "mine")] { b.write(p, c.as_bytes()).await.unwrap(); }
    let sums = [("/system/a", "a1"), ("/system/b", "b1"), ("/system/gone", "g")].map(|(p, c)| (p, pkg::hash(c.as_bytes()))); b.write("/.ure/install.json", serde_json::json!({ "format": 1, "id": "old", "version": "1", "complete": true, "created_ms": 3, "system": std::collections::BTreeMap::from(sums) }).to_string().as_bytes()).await.unwrap();
    let i = image("1", &[("/system/a", "a2"), ("/system/b", "b2"), ("/etc/hosts", "h")]); assert_ne!(root::inspect(&*b).await.unwrap(), ready("old", &i)); assert_eq!(root::install(&*b, &i, 7.0, "y").await.unwrap(), "old"); let v = view(&b, &i).await;
    assert_eq!((text(&v, "/system/a").await, text(&v, "/system/b").await, text(&v, "/etc/hosts").await), ("a2".into(), "b2".into(), "mine".into())); assert!(b.stat("/system/a").await.is_err() && v.stat("/system/gone").await.is_err()); assert_eq!(b.list("/.ure/recovered").await.unwrap().len(), 1);
}
#[tokio::test] async fn a_folder_with_a_damaged_description_gets_the_present_system() {
    let b = Rc::new(MemoryBackend::default()); for d in ["/.ure", "/system"] { b.mkdir(d).await.unwrap(); } b.write("/system/a", b"a1").await.unwrap(); b.write("/.ure/install.json", b"{").await.unwrap();
    let i = image("2", &[("/system/a", "a2")]); root::install(&*b, &i, 0.0, "n").await.unwrap(); assert_eq!(text(&view(&b, &i).await, "/system/a").await, "a2");
}
#[tokio::test] async fn newer_and_damaged_metadata_are_refused() {
    let b = MemoryBackend::default(); b.mkdir("/.ure").await.unwrap(); b.write("/.ure/install.json", br#"{"format":99,"id":"z","version":"9","complete":true,"created_ms":0,"system":{}}"#).await.unwrap(); assert_eq!(root::inspect(&b).await.unwrap(), Root::Newer { format: 99 });
    root::install(&b, &image("1", &[]), 0.0, "n").await.unwrap_err(); b.write("/.ure/install.json", b"{oops").await.unwrap(); assert_eq!(root::inspect(&b).await.unwrap(), Root::Damaged);
    assert_eq!(root::install(&b, &image("1", &[]), 0.0, "n").await.unwrap(), "n");
}
