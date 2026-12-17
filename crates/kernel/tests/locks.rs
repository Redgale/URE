//! Advisory file locks: fcntl's for a process and for an open file, and flock's.
mod common;
use common::*;
use usi::*;

const RW: OpenFlags = OpenFlags { write: true, ..R };
impl T {
    async fn opened(&self) -> (Pid, Fd) { let p = self.spawn(&["/bin/cat"], |_| ()).await.unwrap(); (p, self.fd(p, "/tmp/f", RW).await.unwrap()) }
    async fn lock(&self, (p, fd): (Pid, Fd), kind: LockKind, (start, len): (u64, u64), to: Option<bool>) -> Result<()> { self.k.call(p, Req::Lock { fd, kind, start, len, to, block: false }).await.map(|_| ()) }
    async fn holder(&self, (p, fd): (Pid, Fd), start: u64) -> Option<LockInfo> { self.k.call(p, Req::LockedBy { fd, kind: LockKind::Process, start, len: 1, exclusive: true }).await.unwrap().lock().unwrap() }
}
const SHARED: Option<bool> = Some(false);
const ALONE: Option<bool> = Some(true);
use LockKind::{File, Flock, Process};

t!(processes_lock_parts_of_a_file, |t| { t.file("/tmp/f", b"0123456789").await; let (a, b) = (t.opened().await, t.opened().await);
    t.lock(a, Process, (0, 4), SHARED).await.unwrap(); t.lock(b, Process, (2, 4), SHARED).await.unwrap(); err!(t.lock(b, Process, (0, 1), ALONE), EAGAIN); t.lock(b, Process, (4, 1), ALONE).await.unwrap(); err!(t.lock(a, Process, (0, 0), ALONE), EAGAIN);
    t.lock(b, Process, (0, 0), None).await.unwrap(); t.lock(a, Process, (0, 0), ALONE).await.unwrap(); t.lock(a, Process, (3, 2), None).await.unwrap(); t.lock(b, Process, (3, 2), ALONE).await.unwrap(); err!(t.lock(b, Process, (2, 1), SHARED), EAGAIN); err!(t.lock(b, Process, (900, 1), SHARED), EAGAIN);
    assert_eq!(t.holder(b, 7).await, Some(LockInfo { exclusive: true, start: 5, len: 0, pid: a.0 })); assert_eq!(t.holder(b, 3).await, None, "its own lock"); });
t!(locks_need_a_file_opened_for_it, |t| { t.file("/tmp/f", b"").await; let (p, _) = t.opened().await; let r = t.fd(p, "/tmp/f", R).await.unwrap(); t.lock((p, r), Process, (0, 1), SHARED).await.unwrap(); err!(t.lock((p, r), Process, (0, 1), ALONE), EBADF); t.lock((p, r), Flock, (0, 0), ALONE).await.unwrap(); err!(t.lock((p, 0), Process, (0, 1), SHARED), EINVAL); err!(t.lock((p, 99), Process, (0, 1), SHARED), EBADF); });
t!(closing_any_descriptor_of_the_file_or_ending_releases_a_process_lock, |t| { t.file("/tmp/f", b"").await; let (a, b) = (t.opened().await, t.opened().await); t.lock(a, Process, (0, 0), ALONE).await.unwrap(); let other = t.fd(a.0, "/tmp/f", R).await.unwrap(); t.k.call(a.0, Req::Close { fd: other }).await.unwrap(); t.lock(b, Process, (0, 0), ALONE).await.unwrap();
    t.k.call(b.0, Req::Exit { code: 0, error: None }).await.ok(); t.lock(a, Process, (0, 0), ALONE).await.unwrap(); });
t!(flock_belongs_to_the_open_file, |t| { t.file("/tmp/f", b"").await; let a = t.opened().await; let second = t.fd(a.0, "/tmp/f", RW).await.unwrap(); let dup = t.k.call(a.0, Req::Dup { fd: a.1, to: None }).await.unwrap().num().unwrap() as Fd;
    t.lock(a, Flock, (0, 0), ALONE).await.unwrap(); t.lock((a.0, dup), Flock, (0, 0), ALONE).await.unwrap(); err!(t.lock((a.0, second), Flock, (0, 0), SHARED), EAGAIN); t.lock((a.0, second), File, (0, 0), SHARED).await.unwrap();
    t.k.call(a.0, Req::Close { fd: a.1 }).await.unwrap(); err!(t.lock((a.0, second), Flock, (0, 0), SHARED), EAGAIN); t.k.call(a.0, Req::Close { fd: dup }).await.unwrap(); t.lock((a.0, second), Flock, (0, 0), SHARED).await.unwrap(); });
t!(waiting_for_a_lock, |t| { t.file("/tmp/f", b"").await; let (a, b) = (t.opened().await, t.opened().await); t.lock(a, Flock, (0, 0), ALONE).await.unwrap(); let mut w = Box::pin(t.k.call(b.0, Req::Lock { fd: b.1, kind: Flock, start: 0, len: 0, to: ALONE, block: true })); assert!(blocked(&mut w).await); t.k.call(a.0, Req::Close { fd: a.1 }).await.unwrap(); w.await.unwrap(); });
