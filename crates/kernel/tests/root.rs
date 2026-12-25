use kernel::root::{self, Image, Root};
use std::{cell::Cell, rc::Rc};
use usi::{Code, NodeKind, Result};
use vfs::{Backend, BackendStat, Blob, MemoryBackend};

fn image(v: &str, files: &[(&str, &str)]) -> Image { Image { version: v.into(), files: files.iter().map(|(p, c)| (p.to_string(), c.as_bytes().to_vec())).collect() } }
async fn text(b: &dyn Backend, p: &str) -> String { let (s, f) = b.open(p).await.unwrap(); String::from_utf8(f.read(0, s.size).await.unwrap()).unwrap() }
/// Fails every write after a given number, like a closed tab.
struct Dying(MemoryBackend, Cell<u32>);
#[async_trait::async_trait(?Send)]
impl Backend for Dying {
    async fn may_write(&self, p: &str) -> Result<()> { self.0.may_write(p).await }
    async fn stat(&self, p: &str) -> Result<BackendStat> { self.0.stat(p).await } async fn list(&self, p: &str) -> Result<Vec<(String, NodeKind)>> { self.0.list(p).await } async fn open(&self, p: &str) -> Result<(BackendStat, Rc<dyn Blob>)> { self.0.open(p).await }
    async fn create_file(&self, p: &str) -> Result<BackendStat> { self.0.create_file(p).await } async fn mkdir(&self, p: &str) -> Result<()> { self.0.mkdir(p).await } async fn remove(&self, p: &str) -> Result<()> { self.0.remove(p).await } async fn move_file(&self, a: &str, b: &str) -> Result<bool> { self.0.move_file(a, b).await }
    async fn write(&self, p: &str, d: &[u8]) -> Result<BackendStat> { if self.1.get() == 0 { return Err(Code::EIO.into()); } self.1.set(self.1.get() - 1); self.0.write(p, d).await }
}

#[tokio::test] async fn installs_into_an_empty_folder_and_reopens() {
    let b = MemoryBackend::default(); assert_eq!(root::inspect(&b).await.unwrap(), Root::Empty);
    let id = root::install(&b, &image("1", &[("/system/bin/ls", "v1")]), 5.0, "abc").await.unwrap(); assert_eq!(id, "abc"); assert_eq!(text(&b, "/system/bin/ls").await, "v1"); assert_eq!(b.stat("/home/user/Projects").await.unwrap().kind, NodeKind::Dir);
    assert_eq!(root::inspect(&b).await.unwrap(), Root::Ready { id: "abc".into(), version: "1".into() });
}
#[tokio::test] async fn foreign_folders_are_recognised() { let b = MemoryBackend::default(); b.write("/holiday.jpg", b"x").await.unwrap(); assert_eq!(root::inspect(&b).await.unwrap(), Root::Foreign { files: 1 }); let c = MemoryBackend::default(); c.write("/.DS_Store", b"").await.unwrap(); assert_eq!(root::inspect(&c).await.unwrap(), Root::Empty); }
#[tokio::test] async fn interrupted_install_resumes_with_the_same_identity() {
    let b = Dying(MemoryBackend::default(), Cell::new(2)); let i = image("1", &[("/system/a", "a"), ("/system/b", "b"), ("/system/c", "c")]); root::install(&b, &i, 0.0, "first").await.unwrap_err();
    assert_eq!(root::inspect(&b).await.unwrap(), Root::Incomplete { id: "first".into() }); b.1.set(99); assert_eq!(root::install(&b, &i, 0.0, "second").await.unwrap(), "first"); assert_eq!(text(&b, "/system/c").await, "c");
}
#[tokio::test] async fn upgrade_replaces_system_files_only_and_keeps_edits() {
    let b = MemoryBackend::default(); root::install(&b, &image("1", &[("/system/a", "a1"), ("/system/b", "b1"), ("/system/gone", "g")]), 0.0, "x").await.unwrap(); b.write("/home/user/mine", b"precious").await.unwrap(); b.write("/system/b", b"edited").await.unwrap();
    root::install(&b, &image("2", &[("/system/a", "a2"), ("/system/b", "b2")]), 7.0, "y").await.unwrap(); assert_eq!((text(&b, "/system/a").await, text(&b, "/system/b").await, text(&b, "/home/user/mine").await), ("a2".into(), "b2".into(), "precious".into()));
    assert!(b.stat("/system/gone").await.is_err()); let l = b.list("/.ure/recovered").await.unwrap(); assert_eq!(l.len(), 1); assert_eq!(text(&b, &format!("/.ure/recovered/{}", l[0].0)).await, "edited"); assert_eq!(root::inspect(&b).await.unwrap(), Root::Ready { id: "x".into(), version: "2".into() });
}
#[tokio::test] async fn newer_and_damaged_metadata_are_refused() {
    let b = MemoryBackend::default(); b.mkdir("/.ure").await.unwrap(); b.write("/.ure/install.json", br#"{"format":99,"id":"z","version":"9","complete":true,"created_ms":0,"system":{}}"#).await.unwrap(); assert_eq!(root::inspect(&b).await.unwrap(), Root::Newer { format: 99 });
    root::install(&b, &image("1", &[]), 0.0, "n").await.unwrap_err(); b.write("/.ure/install.json", b"{oops").await.unwrap(); assert_eq!(root::inspect(&b).await.unwrap(), Root::Damaged);
    assert_eq!(root::install(&b, &image("1", &[]), 0.0, "n").await.unwrap(), "n");
}
