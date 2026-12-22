//! What programs hear about the files that they watch.
mod common;
use common::*;
use usi::*;

const ALL: u32 = 0xfff;
impl T {
    async fn watcher(&self) -> Fd { let fd = self.c(Req::Watcher).await.unwrap().num().unwrap() as Fd; self.c(Req::SetFdFlags { fd, append: false, nonblock: true }).await.unwrap(); fd }
    async fn watch(&self, fd: Fd, path: &str, mask: u32) -> Result<u64> { self.c(Req::Watch { fd, at: path.into(), mask, follow: true }).await?.num() }
    /// Watch, what happened, and the name.
    async fn heard(&self, fd: Fd) -> Vec<(i32, u32, String)> {
        let Ok(b) = self.read(fd, 4096, None).await else { return vec![] };
        let (mut out, mut at) = (vec![], 0);
        while at < b.len() { let n = |i: usize| u32::from_le_bytes(b[at + i..at + i + 4].try_into().unwrap()); let len = n(12) as usize; out.push((n(0) as i32, n(4), String::from_utf8(b[at + 16..at + 16 + len].to_vec()).unwrap().trim_end_matches('\0').into())); at += 16 + len; }
        out
    }
}
fn e(w: i32, m: u32, n: &str) -> (i32, u32, String) { (w, m, n.into()) }

t!(a_folder_tells_what_happens_in_it, |t| { let w = t.watcher().await; assert_eq!(t.watch(w, "/tmp", ALL).await.unwrap(), 1); err!(t.watch(w, "/none", ALL), ENOENT); err!(t.watch(w, "/tmp", 0), EINVAL); err!(t.watch(99, "/tmp", ALL), EBADF);
    t.file("/tmp/f", b"x").await; assert_eq!(t.heard(w).await, [e(1, 0x100, "f"), e(1, 0x20, "f"), e(1, 2, "f"), e(1, 8, "f")]); t.file("/home/f", b"x").await; assert_eq!(t.heard(w).await, []);
    t.c(Req::TruncateAt { at: "/tmp/f".into(), size: 0 }).await.unwrap(); assert_eq!(t.heard(w).await, [e(1, 2, "f")]); t.c(Req::Unlink { at: "/tmp/f".into() }).await.unwrap(); assert_eq!(t.heard(w).await, [e(1, 0x200, "f")]);
    t.c(Req::Mkdir { at: "/tmp/d".into() }).await.unwrap(); assert_eq!(t.heard(w).await, [e(1, 0x4000_0100, "d")]); t.c(Req::Unwatch { fd: w, watch: 1 }).await.unwrap(); assert_eq!(t.heard(w).await, [e(1, 0x8000, "")]); err!(t.c(Req::Unwatch { fd: w, watch: 1 }), EINVAL); });
t!(watches_go_along_when_their_folder_moves, |t| { t.c(Req::Mkdir { at: "/tmp/d".into() }).await.unwrap(); t.file("/tmp/d/f", b"x").await; let w = t.watcher().await; t.watch(w, "/tmp/d/f", 2).await.unwrap();
    t.c(Req::Rename { from: "/tmp/d".into(), to: "/tmp/e".into() }).await.unwrap(); t.file("/tmp/e/f", b"y").await; assert_eq!(t.heard(w).await, [e(1, 2, "")]); });
t!(reading_waits_for_an_event, |t| { let w = t.watcher().await; t.c(Req::SetFdFlags { fd: w, append: false, nonblock: false }).await.unwrap(); t.watch(w, "/tmp", 0x100).await.unwrap(); let mut r = Box::pin(t.read(w, 4096, None)); assert!(blocked(&mut r).await); t.file("/tmp/f", b"").await; assert_eq!(r.await.unwrap().len(), 32); });
t!(what_others_change_is_told_once_and_what_ure_saves_is_not, |t| { t.file("/tmp/f", b"x").await; let w = t.watcher().await; t.watch(w, "/tmp", 0x302).await.unwrap(); let soon = async || tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    t.file("/tmp/f", b"y").await; assert_eq!(t.heard(w).await, [e(1, 2, "f")]); t.c(Req::Sync { fd: None }).await.unwrap(); t.b.say("/tmp/f", vfs::Outside::Modified); soon().await; assert_eq!(t.heard(w).await, []);
    vfs::Backend::write(&*t.b, "/tmp/f", b"theirs").await.unwrap(); t.b.say("/tmp/f", vfs::Outside::Modified); t.b.say("/tmp/f", vfs::Outside::Modified); soon().await; assert_eq!(t.heard(w).await, [e(1, 2, "f")]);
    vfs::Backend::write(&*t.b, "/tmp/new", b"theirs").await.unwrap(); t.b.say("/tmp/new", vfs::Outside::Appeared); soon().await; assert_eq!(t.heard(w).await, [e(1, 0x100, "new"), e(1, 2, "new")]);
    vfs::Backend::remove(&*t.b, "/tmp/new").await.unwrap(); t.b.say("/tmp/new", vfs::Outside::Gone); soon().await; assert_eq!(t.heard(w).await, [e(1, 0x200, "new")]); });
