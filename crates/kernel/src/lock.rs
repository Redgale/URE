//! Advisory file locks. They keep nobody from reading or writing who does not ask for them.
use super::*;
use usi::{LockInfo, LockKind};

#[derive(Clone, PartialEq)]
enum Owner { Process(Pid), Desc(*const Desc) }
#[derive(Clone)]
struct Lock { node: NodeRef, owner: Owner, pid: Pid, /** flock and fcntl do not see each other. */ flock: bool, start: u64, /** Not included. */ end: u64, exclusive: bool }
#[derive(Default)]
pub struct Locks { held: RefCell<Vec<Lock>>, released: Waiters }
impl Locks {
    fn drop_if(&self, gone: impl Fn(&Lock) -> bool) {
        let mut held = self.held.borrow_mut();
        let before = held.len();
        held.retain(|l| !gone(l));
        let some = held.len() != before;
        drop(held);
        if some { self.released.wake(); }
    }
    /// The process closed a descriptor of this file, which ends all its locks on it: the rule of POSIX.
    pub(super) fn closed(&self, pid: Pid, node: &NodeRef) { self.drop_if(|l| l.owner == Owner::Process(pid) && Rc::ptr_eq(&l.node, node)); }
    pub(super) fn ended(&self, pid: Pid) { self.drop_if(|l| l.owner == Owner::Process(pid)); }
    pub(super) fn desc_gone(&self, d: *const Desc) { self.drop_if(|l| l.owner == Owner::Desc(d)); }
    fn in_the_way(&self, new: &Lock) -> Option<Lock> {
        self.held.borrow().iter().filter(|l| Rc::ptr_eq(&l.node, &new.node) && l.flock == new.flock && l.owner != new.owner && l.start < new.end && new.start < l.end && (l.exclusive || new.exclusive)).min_by_key(|l| l.start).cloned()
    }
    /// Replaces what the owner held in this part of the file.
    fn put(&self, new: Lock, lock: bool) {
        let mut held = self.held.borrow_mut();
        let (own, mut rest): (Vec<_>, Vec<_>) = held.drain(..).partition(|l| Rc::ptr_eq(&l.node, &new.node) && l.flock == new.flock && l.owner == new.owner && l.start < new.end && new.start < l.end);
        for l in own {
            if l.start < new.start { rest.push(Lock { end: new.start, ..l.clone() }); }
            if l.end > new.end { rest.push(Lock { start: new.end, ..l }); }
        }
        if lock { rest.push(new); }
        *held = rest;
        drop(held);
        self.released.wake();
    }
}
impl Kernel {
    fn wanted(&self, p: &Proc, fd: Fd, kind: LockKind, start: u64, len: u64, exclusive: bool) -> Result<Lock> {
        let d = p.fd(fd)?;
        let File::Node(node) = &d.file else { return Err(Code::EINVAL.into()) };
        let owner = if kind == LockKind::Process { Owner::Process(p.pid) } else { Owner::Desc(Rc::as_ptr(&d)) };
        let end = if len == 0 { u64::MAX } else { start.checked_add(len).ok_or(Code::EINVAL)? };
        Ok(Lock { node: node.clone(), owner, pid: p.pid, flock: kind == LockKind::Flock, start, end, exclusive })
    }
    pub(super) async fn lock(&self, p: &Proc, fd: Fd, kind: LockKind, (start, len): (u64, u64), to: Option<bool>, block: bool) -> Reply {
        let new = self.wanted(p, fd, kind, start, len, to == Some(true))?;
        let f = p.fd(fd)?.flags.get();
        if kind != LockKind::Flock && to.is_some_and(|alone| if alone { !f.write } else { !f.read }) { return Err(Code::EBADF.into()); }
        let free = || (to.is_none() || self.locks.in_the_way(&new).is_none()).then_some(());
        if free().is_none() {
            if !block { return Err(Code::EAGAIN.into()); }
            self.interruptible(p, self.locks.released.until(free)).await?;
        }
        self.locks.put(new, to.is_some());
        Ok(Val::Unit)
    }
    pub(super) fn locked_by(&self, p: &Proc, fd: Fd, kind: LockKind, (start, len): (u64, u64), exclusive: bool) -> Reply {
        let found = self.locks.in_the_way(&self.wanted(p, fd, kind, start, len, exclusive)?);
        Ok(Val::Lock(found.map(|l| LockInfo { exclusive: l.exclusive, start: l.start, len: if l.end == u64::MAX { 0 } else { l.end - l.start }, pid: l.pid })))
    }
}
