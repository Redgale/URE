//! What starting a program asks of storage.
#[macro_use] mod common;
use common::*;
use kernel::Kernel;
use std::{cell::RefCell, rc::Rc};
use usi::*;
use vfs::{Backend, BackendStat, Blob, MemoryBackend, MemoryJournal, Options, Vfs};

/// Notes who asks for more than a glance.
struct Asked(MemoryBackend, RefCell<Vec<String>>);
#[async_trait::async_trait(?Send)]
impl Backend for Asked {
    async fn may_write(&self, p: &str) -> Result<()> { self.0.may_write(p).await }
    async fn stat(&self, p: &str) -> Result<BackendStat> { self.1.borrow_mut().push(p.into()); self.0.stat(p).await }
    async fn glance(&self, p: &str) -> Result<BackendStat> { self.0.stat(p).await }
    async fn list(&self, p: &str) -> Result<Vec<(String, NodeKind)>> { self.0.list(p).await }
    async fn open(&self, p: &str) -> Result<(BackendStat, Rc<dyn Blob>)> { self.1.borrow_mut().push(p.into()); self.0.open(p).await }
    async fn create_file(&self, p: &str) -> Result<BackendStat> { self.0.create_file(p).await }
    async fn write(&self, p: &str, d: &[u8]) -> Result<BackendStat> { self.0.write(p, d).await }
    async fn mkdir(&self, p: &str) -> Result<()> { self.0.mkdir(p).await }
    async fn remove(&self, p: &str) -> Result<()> { self.0.remove(p).await }
    async fn move_file(&self, a: &str, b: &str) -> Result<bool> { self.0.move_file(a, b).await }
}
#[tokio::test(flavor = "current_thread")] async fn a_program_that_was_started_before_needs_no_question_to_storage() {
    local(async {
        let b = Rc::new(Asked(MemoryBackend::default(), RefCell::default())); for d in ["/usr", "/usr/bin", "/tmp"] { b.mkdir(d).await.unwrap(); }
        b.write("/usr/bin/box", WASM).await.unwrap(); b.write("/usr/bin/sed", b"#!ure-applet /usr/bin/box\n").await.unwrap(); b.write("/usr/bin/script", b"#!/usr/bin/box -x\n").await.unwrap();
        let v = Vfs::new(b.clone(), Rc::new(MemoryJournal::default()), Rc::new(TokioClock), Options { flush_delay_ms: 1e9, on_unsaved: None });
        let h = Rc::new(FakeHost::default()); let k = Kernel::new(v, h.clone(), Rc::new(TokioClock)); let d = k.create_root(vec![Grant::rw("/")]);
        let start = async |name: &str| { k.call(d, Req::Spawn(SpawnArgs { argv: strs(&[name]), cwd: Some("/tmp".into()), ..Default::default() })).await.map(|_| h.started.borrow().last().unwrap().argv.clone()) };
        for name in ["/usr/bin/sed", "/usr/bin/script"] { start(name).await.unwrap(); }
        b.1.borrow_mut().clear();
        assert_eq!(start("/usr/bin/sed").await.unwrap(), ["/usr/bin/sed"]); assert_eq!(start("/usr/bin/script").await.unwrap(), ["/usr/bin/box", "-x", "/usr/bin/script"]);
        let asked = b.1.borrow().iter().filter(|p| p.starts_with("/usr/bin/")).cloned().collect::<Vec<_>>(); assert_eq!(asked, Vec::<String>::new());
        // What takes its place is seen for what it is.
        b.write("/usr/bin/sed", b"#!/usr/bin/box --other\n").await.unwrap(); assert_eq!(start("/usr/bin/sed").await.unwrap(), ["/usr/bin/box", "--other", "/usr/bin/sed"]);
        b.write("/usr/bin/sed", b"just some text, no program").await.unwrap(); start("/usr/bin/sed").await.unwrap_err();
        b.remove("/usr/bin/sed").await.unwrap(); start("/usr/bin/sed").await.unwrap_err();
    }).await
}
