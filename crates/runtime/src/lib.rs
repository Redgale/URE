//! Process side of URE. `Process` carries system calls to the kernel and serves the program's imports.
//! One asynchronous implementation covers both builds: over shared memory every call completes immediately
//! (the worker blocks), over messages the program is suspended with JSPI.

mod ahead;
mod ffi;
mod interfaces;
mod linux;
mod linux64;
mod linux_socket;
mod memory;
mod wasi;

use futures::{channel::oneshot, task::noop_waker_ref};
use js_sys::{Array, BigInt, Uint8Array, WebAssembly};
use memory::Memory;
use std::{cell::{Cell, RefCell}, collections::{HashMap, HashSet}, future::Future, pin::Pin, rc::Rc, task::{Context, Poll}};
use usi::{Fd, ProcessInit, Reply, Req, Val};
use wasm_bindgen::{JsCast, prelude::*};
use wasm_bindgen_futures::future_to_promise;
use web_sys::{MessageEvent, MessagePort};

pub(crate) struct Core {
    pub init: ProcessInit,
    pub memory: Memory,
    /// Reply waiting to be copied out by `ure_v0.reply`.
    pub reply: RefCell<Vec<u8>>,
    /// Directory listings in progress, so paging does not see changes half-way.
    pub listings: RefCell<HashMap<Fd, Rc<Vec<wasi::Dirent>>>>,
    /// Descriptors opened for synchronous writing, with their WASI flags.
    pub synced: RefCell<HashMap<Fd, u8>>,
    /// How far a Linux program has read a directory.
    pub places: RefCell<HashMap<Fd, u64>>,
    /// The mode for the next file or folder that a program for WASI makes: `path_open` cannot tell it.
    pub next_mode: Cell<Option<u16>>,
    /// What a Linux program has set about its sockets: descriptor, level, option.
    pub options: RefCell<HashMap<(Fd, u32, u32), Vec<u8>>>,
    /// Where a Linux program's arguments are, how long they are, and the environment behind them.
    pub arguments: Cell<(u32, u32, u32)>,
    /// The names that threads other than the first gave themselves.
    pub names: RefCell<HashMap<u32, String>>,
    /// How many threads a Linux program has made.
    pub last_thread: Cell<u32>,
    /// The children that each thread speaks for, because they run in this memory (`linux::borrow`). The last is the innermost.
    /// Whether the program has 64-bit pointers (`linux64`), and whether the kernel has signals for it.
    pub wide: Cell<bool>, /** PR_SET_KEEPCAPS, only to be told again. */ pub keeps_rights: Cell<bool>, pub signals_wait: Cell<bool>,
    pub borrowed: RefCell<HashMap<u32, Vec<linux::Borrowed>>>,
    /// A Linux program, whose handlers say more (sdk/musl/src/ure/signal.c).
    pub linux: Cell<bool>,
    /// The request that each of its threads waits for, and the threads that have to handle a signal.
    active: RefCell<HashMap<u32, u32>>,
    next_key: Cell<u32>,
    nudged: RefCell<HashSet<u32>>,
    /// The last call ended with EINTR although its thread handled no signal.
    spurious: Cell<bool>,
    /// This process is over; nothing more may be reported about it.
    ended: Cell<bool>,
    /// Runs the program's signal handlers (sdk/libc/signal.c). Returns 1 if interrupted calls may go on.
    handlers: RefCell<Option<js_sys::Function>>,
    /// What left a handler by a jump or a crash, to be thrown at the program's own call.
    thrown: RefCell<Option<JsValue>>,
    /// The thread that the running call belongs to (threads.js). 0 is the first one.
    thread: Cell<u32>,
    /// When the program last talked to the kernel.
    pub last_call: Cell<f64>,
    /// The size of the inside of each window, as the program opened it and as its events said since: EGL's window surfaces are
    /// that big (gl.js).
    pub sizes: RefCell<HashMap<Fd, (u32, u32)>>,
    /// What is known without asking the kernel.
    ahead: RefCell<ahead::Ahead>, /** Whether signals that this process holds back had come when the kernel answered last. */ held: Cell<bool>,
    port: MessagePort,
    #[cfg(feature = "threads")]
    shared: RefCell<Option<js_sys::SharedArrayBuffer>>,
    next_id: Cell<u32>,
    waiting: RefCell<HashMap<u32, oneshot::Sender<Answer>>>,
}

/// The reply, whether signals wait for the program, and what has changed by now.
type Answer = (Vec<u8>, u32, usi::Changes);

impl Core {
    /// `attached` is handed over, not copied: bytes' buffer, or a picture (`ImageBitmap`) itself.
    fn post(&self, id: u32, req: Option<&[u8]>, attached: Option<JsValue>) {
        let msg = Array::of(&[id.into(), (self.memory.size() as f64).into(), req.map_or(JsValue::NULL, |r| Uint8Array::from(r).into())]);
        let moved = Array::new();
        if let Some(a) = attached { msg.push(&a); 
            // A fork sends its memory with a list of the libraries that it loaded.
            let first = a.dyn_ref::<Array>().map_or_else(|| a.clone(), |l| l.get(0));
            moved.push(&first.dyn_ref::<Uint8Array>().map_or_else(|| first.clone(), |b| b.buffer().into()));
         }
        self.port.post_message_with_transferable(&msg, &moved).expect("kernel port");
    }
    pub async fn raw(&self, req: &[u8]) -> Vec<u8> { self.raw_with(req, None).await }
    pub async fn raw_with(&self, req: &[u8], mut attached: Option<JsValue>) -> Vec<u8> {
        let child = self.child();
        // Such a child may have its own state of what is known.
        let plain = (child.is_empty() || self.apart()).then(|| self.known(req)).flatten();
        if let Some(Req::Exit { .. } | Req::Exec { .. }) = plain { self.flush(matches!(plain, Some(Req::Exit { .. }))).await; }
        let instead = if let Some(r) = &plain {
            let mut ahead = self.ahead.borrow_mut();
            if let Some(v) = ahead.answer(r, wasi::performance_now()) { self.spurious.set(false); if let Some(t) = ahead.tells() { self.post(0, Some(&[child, usi::encode(&t)].concat()), None); } return usi::encode(&v); }
            ahead.instead(r).map(|(r, asked)| (usi::encode(&r), r, asked))
        } else { None };
        // What this process's handlers are for waits until it speaks for itself again.
        if !child.is_empty() { let r = self.exchange(instead.as_ref().map_or(req, |i| &i.0), attached).await.0; return self.learnt(plain.as_ref(), &instead, r); }
        loop {
            let thread = self.thread.get();
            let (mut reply, signals) = self.exchange_for(thread, instead.as_ref().map_or(req, |i| &i.0), attached.take()).await;
            reply = self.learnt(plain.as_ref(), &instead, reply);
            self.last_call.set(wasi::performance_now());
            self.spurious.set(false);
            let nudged = self.nudged.borrow_mut().remove(&thread);
            let handlers = if signals || nudged { self.handlers.borrow().clone() } else { None };
            let Some(f) = handlers else { self.signals_wait.set(self.signals_wait.get() || signals); return reply };
            let done = match f.call1(&JsValue::NULL, &thread.into()) { Ok(p) if p.is_instance_of::<js_sys::Promise>() => wasm_bindgen_futures::JsFuture::from(p.unchecked_into::<js_sys::Promise>()).await, r => r };
            let failed = done.is_err();
            let done = done.map_or_else(|e| { *self.thrown.borrow_mut() = Some(e); 0 }, |v| v.as_f64().unwrap_or_default() as u32);
            // Whether what was interrupted may go on, and whether this thread had nothing to do with the signal.
            let (go_on, other) = if self.linux.get() { (done != 4 && !failed, done == 2) } else { (done == 1, thread != 0 && thread != ASIDE) };
            let interrupted = || matches!(usi::decode::<Reply>(&reply), Ok(Err(e)) if e.code == usi::Code::EINTR);
            if !interrupted() { return reply; }
            // What other threads wait for goes on. Those who wait for a time know how much is left (`wasi::poll`).
            let timed = matches!(usi::decode(req), Ok(Req::Poll { .. } | Req::EpollWait { .. } | Req::WaitSignal { .. }));
            self.spurious.set(other);
            if other && !timed { continue; }
            let waits = matches!(usi::decode(req), Ok(Req::Open { .. } | Req::Read { .. } | Req::ReadLine { .. } | Req::Write { .. } | Req::Wait { .. } | Req::WaitAny { .. } | Req::WaitFor { .. }))
                || self.linux.get() && matches!(usi::decode(req), Ok(Req::WriteQuietly { .. } | Req::Accept { .. } | Req::Connect { .. } | Req::SendTo { .. } | Req::ReceiveFrom { .. } | Req::Pass { .. } | Req::ReceiveWith { .. } | Req::Peek { .. } | Req::Splice { .. } | Req::Lock { .. }));
            if !(go_on && waits) { return reply; }
        }
    }
    /// The answer as the program expects it. `ahead` hears of it.
    fn learnt(&self, plain: Option<&Req>, instead: &Option<(Vec<u8>, Req, u64)>, reply: Vec<u8>) -> Vec<u8> {
        let (mut ahead, now) = (self.ahead.borrow_mut(), wasi::performance_now());
        if let Some((_, asks, asked)) = instead {
            return usi::encode(&usi::decode::<Reply>(&reply).and_then(|r| match asks { Req::Look { at, .. } => ahead.looked(at.clone(), r, now), Req::ReadOn { .. } => ahead.ran(asks, r, *asked, now), _ => ahead.opened(r, *asked, now) }));
        }
        if plain.is_some_and(ahead::Ahead::opens) && let Ok(Ok(v)) = usi::decode::<Reply>(&reply) { ahead.is_open(plain.unwrap(), &v); }
        reply
    }
    /// Whether a child that runs in this memory has its own `ahead`.
    fn apart(&self) -> bool { self.borrowed.borrow().get(&self.thread.get()).and_then(|v| v.last()).is_some_and(|b| b.ahead.is_some()) }
    /// The request, if it may be one that `ahead` answers or changes. Large writes are not looked at.
    fn known(&self, req: &[u8]) -> Option<Req> {
        let write = usi::encode(&Req::Write { fd: 0, data: vec![], at: None })[0];
        (req.first() != Some(&write) || self.ahead.borrow().gathers.is_some()).then(|| usi::decode(req).ok()).flatten()
    }
    /// Tells the kernel what it has yet to know. When the program ends, only what it wrote.
    async fn flush(&self, ends: bool) {
        let before = { let mut a = self.ahead.borrow_mut(); if ends { a.ends() } else { a.leaves() } };
        if !before.is_empty() { self.exchange(&usi::encode(&Req::After { before, req: Box::new(Req::Getpid) }), None).await; }
    }
    /// Whether the last call was interrupted by a signal that is not this thread's affair.
    pub fn spurious(&self) -> bool { self.spurious.get() }
    /// The threads of a Linux program can be interrupted one by one.
    async fn exchange_for(&self, thread: u32, req: &[u8], attached: Option<JsValue>) -> (Vec<u8>, bool) {
        // The host has to see the end of a program as such.
        if self.last_thread.get() == 0 || matches!(usi::decode(req), Ok(Req::Exit { .. } | Req::Exec { .. })) { return self.exchange(req, attached).await; }
        let key = self.next_key.replace(self.next_key.get().wrapping_add(1).max(1));
        self.active.borrow_mut().insert(thread, key);
        let mut whole = usi::encode(&Req::Keyed { key, req: Box::new(Req::Getpid) });
        whole.truncate(whole.len() - usi::encode(&Req::Getpid).len());
        whole.extend(req);
        let r = self.exchange(&whole, attached).await;
        self.active.borrow_mut().remove(&thread);
        r
    }
    /// What precedes the requests of a child that runs in this memory (`Req::As`).
    fn child(&self) -> Vec<u8> {
        let nothing = usi::encode(&Req::Getpid).len();
        let one = |b: &linux::Borrowed| { let mut v = usi::encode(&Req::As { child: b.child, req: Box::new(Req::Getpid) }); v.truncate(v.len() - nothing); v };
        self.borrowed.borrow().get(&self.thread.get()).map_or(vec![], |v| v.iter().flat_map(one).collect())
    }
    /// One request and its answer, and whether signals wait for the program.
    async fn exchange(&self, req: &[u8], attached: Option<JsValue>) -> (Vec<u8>, bool) {
        let before = self.ahead.borrow_mut().leaves();
        let (child, apart) = (self.child(), self.apart());
        let after = if before.is_empty() { vec![] } else { let mut w = usi::encode(&Req::After { before, req: Box::new(Req::Getpid) }); w.truncate(w.len() - usi::encode(&Req::Getpid).len()); w };
        // What is untold is the child's own, or that of the process it runs in.
        let whole = (!child.is_empty() || !after.is_empty()).then(|| if apart { [&child, &after, req].concat() } else { [&after, &child, req].concat() });
        let (reply, signals, changes) = self.carry(whole.as_deref().unwrap_or(req), attached).await;
        self.held.set(signals & usi::HELD != 0);
        self.ahead.borrow_mut().came(changes, !apart && signals & usi::HELD != 0, wasi::performance_now());
        (reply, signals & usi::DUE != 0)
    }
    async fn carry(&self, req: &[u8], attached: Option<JsValue>) -> Answer {
        #[cfg(feature = "threads")]
        { let shared = self.shared.borrow(); if let Some(sab) = shared.as_ref() { return self.raw_shared(sab, req, attached); } }
        let id = self.next_id.replace(self.next_id.get().wrapping_add(1));
        let (tx, rx) = oneshot::channel();
        self.waiting.borrow_mut().insert(id, tx);
        self.post(id, Some(req), attached);
        rx.await.unwrap_or_default()
    }
    /// Blocks this worker until the kernel answers. Long answers arrive in chunks.
    #[cfg(feature = "threads")]
    fn raw_shared(&self, sab: &js_sys::SharedArrayBuffer, req: &[u8], mut attached: Option<JsValue>) -> Answer {
        use js_sys::{Atomics, Int32Array};
        let head = Int32Array::new_with_byte_offset_and_length(sab, 0, 5);
        let mut out = vec![];
        let mut next = Some(req);
        loop {
            Atomics::store(&head, 0, 0).expect("shared header");
            self.post(0, next.take(), attached.take());
            // Waking up proves nothing: the kernel may only now be getting round to the wake-up for the previous answer.
            while Atomics::load(&head, 0).expect("shared header") == 0 { Atomics::wait(&head, 0, 0).expect("a worker may block"); }
            if head.get_index(0) == 2 { self.stop(); }
            let total = head.get_index(1) as usize;
            let n = (total - out.len()).min(usi::SHARED_CHUNK as usize);
            out.extend(Uint8Array::new_with_byte_offset_and_length(sab, usi::SHARED_HEADER, n as u32).to_vec());
            if out.len() >= total { return (out, head.get_index(2) as u32, usi::Changes { names: head.get_index(3) as u32, contents: head.get_index(4) as u32 }); }
        }
    }
    /// Leaves the program by throwing, so that the browser can free this worker at once. A worker that stays
    /// blocked is freed only after a delay of seconds.
    #[cfg(feature = "threads")]
    fn stop(&self) -> ! { self.ended.set(true); wasm_bindgen::throw_str("process ended") }
    /// Reports the end of the process. The kernel never answers; it ends this worker.
    pub async fn exit(&self, code: i32, error: Option<String>) {
        self.flush(true).await;
        let req = Req::Exit { code, error };
        #[cfg(feature = "threads")]
        if self.shared.borrow().is_some() { self.post(0, Some(&usi::encode(&req)), None); self.stop(); }
        self.sys(req).await.ok();
    }
    pub async fn sys(&self, req: Req) -> Reply { usi::decode::<Reply>(&self.raw(&usi::encode(&req)).await)? }
}

/// The module that ffi.js needs for a signature: a trampoline for calls, or a stub for a function made at run time.
#[wasm_bindgen]
pub fn ffi_module(stub: bool, signature: &str) -> Option<Vec<u8>> { if stub { ffi::stub(signature) } else { ffi::trampoline(signature) } }

#[wasm_bindgen]
pub struct Process { core: Rc<Core>, _on_message: Closure<dyn Fn(MessageEvent)> }

/// The first thread too, for the signal handlers that run beside its own calls (threads.js).
pub(crate) const ASIDE: u32 = u32::MAX;
/// Runs a future as far as it goes. Finished: its number. Otherwise: a promise, which JSPI waits for.
fn drive(core: &Rc<Core>, thread: u32, mut call: Pin<Box<dyn Future<Output = i32>>>) -> JsValue {
    let c = core.clone();
    let mut f = Box::pin(std::future::poll_fn(move |cx| { c.thread.set(thread); call.as_mut().poll(cx) }));
    let result = |core: &Core, v: i32| match core.thrown.borrow_mut().take() { Some(e) => Err(e), None => Ok(v.into()) };
    match f.as_mut().poll(&mut Context::from_waker(noop_waker_ref())) {
        Poll::Ready(v) => result(core, v).unwrap_or_else(|e| wasm_bindgen::throw_val(e)),
        Poll::Pending => { let core = core.clone(); future_to_promise(async move { let v = f.await; result(&core, v) }).into() }
    }
}

#[wasm_bindgen]
impl Process {
    #[wasm_bindgen(constructor)]
    pub fn new(init: &[u8], port: MessagePort, shared: JsValue) -> Result<Process, JsError> {
        #[cfg(not(feature = "threads"))]
        let _ = shared;
        let core = Rc::new(Core { wide: Cell::default(), keeps_rights: Cell::default(), signals_wait: Cell::default(), ahead: RefCell::default(), held: Cell::default(), init: usi::decode(init).map_err(|e| JsError::new(&e.to_string()))?, memory: Memory::default(), reply: RefCell::default(), listings: RefCell::default(), synced: RefCell::default(), places: RefCell::default(), borrowed: RefCell::default(), last_thread: Cell::default(), names: RefCell::default(), arguments: Cell::default(), linux: Cell::default(), active: RefCell::default(), next_key: Cell::new(1), nudged: RefCell::default(), spurious: Cell::default(), options: RefCell::default(), next_mode: Cell::new(None), ended: Cell::default(), handlers: RefCell::default(), thrown: RefCell::default(), thread: Cell::default(), last_call: Cell::default(), sizes: RefCell::default(), port,
            #[cfg(feature = "threads")] shared: RefCell::new(shared.dyn_into().ok()), next_id: Cell::new(1), waiting: RefCell::default() });
        {
            let mut a = core.ahead.borrow_mut();
            a.off = core.init.thread.is_some() || core.init.shared_memory.is_some();
            a.begin(&core.init.begin, wasi::performance_now());
            a.gathers = core.init.env.iter().find(|(k, _)| k == "URE_GATHER").and_then(|(_, v)| v.parse().ok());
        }
        let c = core.clone();
        let on_message = Closure::<dyn Fn(MessageEvent)>::new(move |e: MessageEvent| {
            let a: Array = e.data().unchecked_into();
            let id = a.get(0).as_f64().unwrap_or_default() as u32;
            if let Some(tx) = c.waiting.borrow_mut().remove(&id) { { let n = |i| a.get(i).as_f64().unwrap_or_default() as u32; tx.send((a.get(1).unchecked_into::<Uint8Array>().to_vec(), n(2), usi::Changes { names: n(3), contents: n(4) })).ok(); } }
        });
        core.port.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        Ok(Process { core, _on_message: on_message })
    }
    pub fn import_id(&self, module: &str, name: &str) -> i32 { wasi::import_id(module, name) }
    pub fn call(&self, id: u32, thread: u32, args: Vec<JsValue>) -> JsValue {
        let args = args.iter().map(|a| a.as_f64().map(|f| f as i64).or_else(|| a.dyn_ref::<BigInt>().and_then(|b| i64::try_from(b.clone()).ok())).unwrap_or_default()).collect();
        drive(&self.core, thread, wasi::dispatch(self.core.clone(), id, args))
    }
    /// From now on calls do not block the worker, because threads take turns on it.
    pub fn by_message(&self) {
        #[cfg(feature = "threads")]
        self.core.shared.take();
    }
    /// Whether no thread of the program has anything to do, though none waits for an answer.
    pub fn idle(&self, all: bool) { self.core.post(0, Some(&usi::encode(&Req::Idle(all))), None); }
    /// Ends what a thread of a Linux program waits for, because it has to handle a signal.
    pub fn interrupt(&self, thread: u32) {
        let key = self.core.active.borrow().get(&thread).copied();
        if let Some(key) = key { self.core.nudged.borrow_mut().insert(thread); self.core.post(0, Some(&usi::encode(&Req::Interrupt { key })), None); }
    }
    pub fn set_memory(&self, m: WebAssembly::Memory) { self.core.memory.set(m); }
    pub fn thread(&self) -> Option<Vec<i32>> { self.core.init.thread.map(|(tid, arg)| vec![tid as i32, arg]) }
    pub fn set_handlers(&self, f: js_sys::Function) { *self.core.handlers.borrow_mut() = Some(f); }
    /// The stack pointer of the fork that this process continues.
    pub fn forked(&self) -> Option<u32> { self.core.init.fork }
    /// The size of a window's inside as far as the program knows it, for EGL (gl.js): [width, height], or nothing.
    pub fn window_size(&self, fd: u32) -> Option<Vec<u32>> { self.core.sizes.borrow().get(&fd).map(|(w, h)| vec![*w, *h]) }
    /// Shows a picture of GL's in a window, as `window_present` shows pixels (eglSwapBuffers, gl.js). Returns 0, or a negative error code.
    pub fn present_bitmap(&self, thread: u32, fd: u32, width: u32, height: u32, bitmap: JsValue) -> JsValue {
        let core = self.core.clone();
        drive(&self.core, thread, Box::pin(async move {
            let reply = core.raw_with(&usi::encode(&Req::WindowPresent { fd, width, height }), Some(bitmap)).await;
            match usi::decode::<Reply>(&reply).and_then(|r| r) { Ok(_) => 0, Err(e) => -(e.code as i32) }
        }))
    }
    /// What a copy of this process has to know, besides its memory: how far a Linux program has read its folders, and what it set about its sockets.
    pub fn known(&self) -> Vec<u8> { usi::encode(&(self.core.linux.get(), self.core.arguments.get(), &*self.core.places.borrow(), &*self.core.options.borrow(), &*self.core.synced.borrow())) }
    pub fn learn(&self, known: &[u8]) {
        let Ok((linux, arguments, places, options, synced)) = usi::decode(known) else { return };
        self.core.linux.set(linux); self.core.arguments.set(arguments);
        (*self.core.places.borrow_mut(), *self.core.options.borrow_mut(), *self.core.synced.borrow_mut()) = (places, options, synced);
    }
    /// Starts a copy of this process. `image` is its memory and the libraries it loaded, as prelude.js packs them. Returns the copy's number, or a negative error code.
    pub fn fork(&self, stack: u32, image: Array) -> JsValue {
        let core = self.core.clone();
        drive(&self.core, 0, Box::pin(async move { match usi::decode::<Reply>(&core.raw_with(&usi::encode(&Req::Fork { stack }), Some(image.into())).await).and_then(|r| r).and_then(Val::num) { Ok(pid) => pid as i32, Err(e) => -(e.code as i32) } }))
    }
    /// The program returned normally.
    pub fn finished(&self) {
        let (core, thread) = (self.core.clone(), self.core.init.thread.is_some());
        drive(&self.core, 0, Box::pin(async move { if thread { core.sys(Req::ThreadDone).await.ok(); } else { core.exit(0, None).await; } 0 }));
    }
    /// The program trapped or could not start. Says so on its error stream, like a native crash.
    pub fn crashed(&self, why: String) {
        let core = self.core.clone();
        if core.ended.get() { return; }
        drive(&self.core, 0, Box::pin(async move {
            let name = core.init.argv.first().cloned().unwrap_or_default();
            core.sys(Req::Write { fd: 2, data: format!("{name}: {why}\n").into_bytes(), at: None }).await.ok();
            core.exit(134, Some(why)).await;
            0
        }));
    }
}

pub(crate) fn unit(r: Reply) -> Result<(), usi::Error> { match r? { Val::Unit | Val::Num(_) => Ok(()), _ => Err(usi::Code::EIO.into()) } }
