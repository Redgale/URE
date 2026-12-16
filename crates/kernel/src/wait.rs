use std::{cell::RefCell, future::{Future, poll_fn}, task::{Poll, Waker}};

/// Futures waiting for some shared state to change. Dropping a waiting future simply stops it waiting.
#[derive(Default)]
pub struct Waiters(RefCell<Vec<Waker>>);
impl Waiters {
    pub fn wake(&self) { let w = std::mem::take(&mut *self.0.borrow_mut()); w.into_iter().for_each(Waker::wake); }
    pub fn add(&self, w: &Waker) { let mut v = self.0.borrow_mut(); if !v.iter().any(|x| x.will_wake(w)) { v.push(w.clone()); } }
    /// Resolves once `f` returns a value, checking again after every `wake`.
    pub fn until<'a, T: 'a>(&'a self, mut f: impl FnMut() -> Option<T> + 'a) -> impl Future<Output = T> + 'a {
        poll_fn(move |cx| match f() { Some(v) => Poll::Ready(v), None => { self.add(cx.waker()); Poll::Pending } })
    }
}
