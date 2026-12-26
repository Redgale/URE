//! The kernel worker: connects the kernel crate to workers, storage and the page.
use crate::{idb::IdbJournal, js::{self, BrowserClock, DirHandle}, proto::{Arrival, FromKernel, Opened, RootState, ToKernel, SoundMsg, UnsavedInfo, WindowMsg}, storage::{HandleBackend, Piece}};
use async_trait::async_trait;
use js_sys::{Array, Function, Uint8Array, WebAssembly};
use kernel::{Host, Kernel, Link, Module, Network, SoundChange, Terminal, WindowChange, Worker, builtin, packed::{Packed, Pieces, Stored}, root::{self, Image, Root}};
use std::{cell::{Cell, RefCell}, collections::{HashMap, VecDeque}, rc::Rc};
use usi::{Code, Error, ExitStatus, Grant, Pid, ProcessInit, Req, Result};
use vfs::{Backend, JournalStore, MemoryBackend, MemoryJournal, Options, Vfs};
use wasm_bindgen::{JsCast, JsValue, prelude::*};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{DedicatedWorkerGlobalScope, MessageChannel, MessageEvent, MessagePort, WebSocket};

fn scope() -> DedicatedWorkerGlobalScope { js_sys::global().unchecked_into() }
fn send(m: &FromKernel) { let b = Uint8Array::from(&usi::encode(m)[..]); scope().post_message_with_transfer(&b, &Array::of1(&b.buffer())).ok(); }

// ---- Process workers ----

type Shared = Rc<State>;
/// A line of a shell script often starts this many programs at once.
const SPARE: usize = 4;
struct State {
    /// Compiled crates/runtime, and a blob URL of its worker script.
    runtime: JsValue, script: String,
    /// Workers started ahead of time, which have the runtime already: that takes longer than everything else in a launch.
    spare: RefCell<VecDeque<web_sys::Worker>>, /** More of them are on their way. */ filling: Cell<bool>, me: std::rc::Weak<State>,
    backend: RefCell<Option<(Rc<dyn Backend>, bool)>>, packed: RefCell<Option<Rc<Packed>>>, /** The built-in programs that are being unpacked. */ arriving: RefCell<Option<(builtin::Index, Rc<Pieces>)>>, kernel: RefCell<Option<Rc<Kernel>>>, desktop: Cell<Pid>, terms: RefCell<HashMap<u32, Rc<Terminal>>>,
    /// A process table update is already on its way.
    announcing: Cell<bool>,
    /// Programs waiting for the user to choose files.
    choosing: RefCell<HashMap<u32, futures::channel::oneshot::Sender<Option<Vec<String>>>>>, next_choice: Cell<u32>,
}
struct Thread { worker: web_sys::Worker, port: MessagePort, #[cfg(feature = "threads")] shared: JsValue, _closures: (Closure<dyn Fn(MessageEvent)>, Closure<dyn Fn(web_sys::Event)>) }
struct BrowserWorker { state: Shared, pid: Pid, module: JsValue, memory: JsValue, threads: RefCell<Vec<Thread>> }

impl State {
    fn new_worker(&self) -> Result<web_sys::Worker> { let w = web_sys::Worker::new(&self.script).map_err(js::io_error)?; w.post_message(&js::object(&[("runtime", self.runtime.clone())])).map_err(js::io_error)?; Ok(w) }
    fn worker(&self) -> Result<web_sys::Worker> {
        let ready = self.spare.borrow_mut().pop_front();
        // The one that was started first is the likeliest to be ready.
        let w = match ready { Some(w) => w, None => self.new_worker()? };
        // The program comes first.
        self.fill();
        Ok(w)
    }
    /// One worker at a time, as each takes most of a millisecond during which nobody gets an answer.
    fn fill(&self) {
        if self.spare.borrow().len() >= SPARE || self.filling.replace(true) { return; }
        let me = self.me.clone();
        js::after(0.0, move || if let Some(s) = me.upgrade() { s.filling.set(false); if let Ok(w) = s.new_worker() { s.spare.borrow_mut().push_back(w); s.fill(); } });
    }
    fn kernel(&self) -> Result<Rc<Kernel>> { self.kernel.borrow().clone().ok_or(Error::new(Code::EBUSY, "no folder is open yet")) }
}
/// Answers one worker's system calls.
fn serve(state: &Shared, pid: Pid, port: &MessagePort, shared: JsValue) -> Closure<dyn Fn(MessageEvent)> {
    let (state, port) = (state.clone(), port.clone());
    #[cfg(feature = "threads")]
    let rest = Rc::new(RefCell::new(Vec::<u8>::new()));
    Closure::new(move |e: MessageEvent| {
        let a: Array = e.data().unchecked_into();
        let Ok(k) = state.kernel() else { return };
        k.note_memory(pid, a.get(1).as_f64().unwrap_or_default() as u64);
        #[cfg(feature = "threads")]
        if a.get(2).is_null() { shared_reply(&shared, &rest, None); return; }
        let (id, req, port) = (a.get(0), usi::decode::<Req>(&a.get(2).unchecked_into::<Uint8Array>().to_vec()), port.clone());
        #[cfg(feature = "threads")]
        let (shared, rest) = (shared.clone(), rest.clone());
        #[cfg(not(feature = "threads"))]
        let _ = &shared;
        let attached = Some(a.get(3)).filter(|v| !v.is_undefined()).map(|v| Box::new(v) as Box<dyn std::any::Any>);
        spawn_local(async move {
            let told = req.as_ref().is_ok_and(|r| matches!(r, Req::Told { .. }) || matches!(r, Req::As { req, .. } if matches!(**req, Req::Told { .. })));
            // A program never continues after exiting or giving way to another, so those calls get no answer.
            let exiting = matches!(req, Ok(Req::Exit { .. }));
            let replacing = matches!(req, Ok(Req::Exec { .. }));
            let reply = match req { Ok(r) => k.call_with(pid, r, attached).await, Err(e) => Err(e) };
            if told || exiting || (replacing && reply.is_ok()) { return; }
            let (signals, changes) = (k.signals_waiting(pid), k.changes());
            let bytes = usi::encode(&reply);
            #[cfg(feature = "threads")]
            // A program with threads stops blocking, and then numbers its calls.
            if !shared.is_undefined() && id == 0 { shared_reply(&shared, &rest, Some((bytes, signals, changes))); return; }
            let b = Uint8Array::from(&bytes[..]);
            port.post_message_with_transferable(&Array::of(&[id, b.clone().into(), signals.into(), changes.names.into(), changes.contents.into()]), &Array::of1(&b.buffer())).ok();
        });
    })
}
/// Lets a worker that is blocked in a system call leave by itself.
#[cfg(feature = "threads")]
fn wake_to_end(sab: &JsValue) { if !sab.is_undefined() { let head = js_sys::Int32Array::new_with_byte_offset_and_length(sab, 0, 2); js_sys::Atomics::store(&head, 0, 2).ok(); js_sys::Atomics::notify(&head, 0).ok(); } }
/// Writes the next chunk of a reply into shared memory and wakes the worker. `new` starts a reply; None continues it.
#[cfg(feature = "threads")]
fn shared_reply(sab: &JsValue, rest: &RefCell<Vec<u8>>, new: Option<(Vec<u8>, u32, usi::Changes)>) {
    use js_sys::{Atomics, Int32Array};
    let head = Int32Array::new_with_byte_offset_and_length(sab, 0, 5);
    let mut rest = rest.borrow_mut();
    if let Some((b, signals, changes)) = new { for (i, v) in [b.len() as i32, signals as i32, changes.names as i32, changes.contents as i32].into_iter().enumerate() { head.set_index(i as u32 + 1, v); } *rest = b; }
    let n = rest.len().min(usi::SHARED_CHUNK as usize);
    Uint8Array::new_with_byte_offset_and_length(sab, usi::SHARED_HEADER, n as u32).copy_from(&rest[..n]);
    rest.drain(..n);
    Atomics::store(&head, 0, 1).ok();
    Atomics::notify(&head, 0).ok();
}
impl BrowserWorker {
    fn launch(&self, init: &ProcessInit, image: Option<Array>) -> Result<()> {
        let worker = self.state.worker()?;
        let ch = MessageChannel::new().map_err(js::io_error)?;
        #[cfg(feature = "threads")]
        let shared = if js::isolated() { JsValue::from(js_sys::SharedArrayBuffer::new(usi::SHARED_HEADER + usi::SHARED_CHUNK)) } else { JsValue::UNDEFINED };
        #[cfg(not(feature = "threads"))]
        let shared = JsValue::UNDEFINED;
        let port = ch.port1();
        let on_call = serve(&self.state, self.pid, &port, shared.clone());
        port.set_onmessage(Some(on_call.as_ref().unchecked_ref()));
        let (state, pid) = (self.state.clone(), self.pid);
        let on_error = Closure::<dyn Fn(web_sys::Event)>::new(move |e: web_sys::Event| { if let Ok(k) = state.kernel() { k.worker_failed(pid, js::get(&e, "message").as_string().unwrap_or("the worker stopped".into())); } });
        worker.set_onerror(Some(on_error.as_ref().unchecked_ref()));
        let data = js::object(&[("runtime", self.state.runtime.clone()), ("program", self.module.clone()), ("init", Uint8Array::from(&usi::encode(init)[..]).into()), ("port", ch.port2().into()), ("shared", shared.clone()), ("memory", self.memory.clone()), ("image", image.clone().into())]);
        let moved = Array::of1(&ch.port2());
        if let Some(i) = &image { moved.push(&i.get(0).unchecked_into::<Uint8Array>().buffer()); }
        worker.post_message_with_transfer(&data, &moved).map_err(js::io_error)?;
        self.threads.borrow_mut().push(Thread { worker, port, #[cfg(feature = "threads")] shared, _closures: (on_call, on_error) });
        Ok(())
    }
}
impl Worker for BrowserWorker {
    fn start_thread(&self, init: ProcessInit) -> Result<()> { self.launch(&init, None) }
    fn terminate(&self) {
        let threads = self.threads.take();
        for t in &threads { #[cfg(feature = "threads")] wake_to_end(&t.shared); t.worker.terminate(); t.port.set_onmessage(None); t.port.close(); }
        // This can run inside one of these closures, so they are freed afterwards.
        js::after(0.0, move || drop(threads));
    }
}
/// The connection to the wisp server.
struct SocketLink { socket: WebSocket, closures: Option<(Closure<dyn Fn(MessageEvent)>, Closure<dyn Fn(web_sys::Event)>)> }
impl Link for SocketLink { fn send(&self, message: &[u8]) { self.socket.send_with_u8_array(message).ok(); } }
impl Drop for SocketLink {
    fn drop(&mut self) {
        self.socket.set_onmessage(None); self.socket.set_onclose(None); self.socket.close().ok();
        // This can run inside one of these closures, so they are freed afterwards.
        let c = self.closures.take();
        js::after(0.0, move || drop(c));
    }
}
#[async_trait(?Send)]
impl Host for BrowserHost {
    async fn compile(&self, wasm: Vec<u8>) -> Result<Module> {
        let m = JsFuture::from(WebAssembly::compile(&Uint8Array::from(&wasm[..]))).await.map_err(|e| Error::new(Code::ENOEXEC, js::describe(&e)))?;
        Ok(Rc::new(m))
    }
    fn random(&self, bytes: &mut [u8]) { if let Ok(c) = scope().unchecked_ref::<web_sys::WorkerGlobalScope>().crypto() { for b in bytes.chunks_mut(65536) { c.get_random_values_with_u8_array(b).ok(); } } }
    fn machine(&self) -> usi::Machine {
        let n = js::global("navigator");
        // In units of 1 GiB, and not in every browser.
        let memory = js::get(&n, "deviceMemory").as_f64().map(|g| (g * (1u64 << 30) as f64) as u64);
        usi::Machine { cores: js::get(&n, "hardwareConcurrency").as_f64().map_or(1, |c| c as u32).max(1), memory, browser: js::browser() }
    }
    async fn space(&self) -> Option<(u64, u64)> {
        let s: web_sys::StorageManager = js::get(&js::global("navigator"), "storage").dyn_into().ok()?;
        let e = JsFuture::from(s.estimate().ok()?).await.ok()?;
        let (quota, usage) = (js::get(&e, "quota").as_f64()?, js::get(&e, "usage").as_f64()?);
        Some((quota as u64, (quota - usage).max(0.0) as u64))
    }
    fn link(&self, url: &str, offer: &[&str], tell: Rc<dyn Fn(Network)>) -> Result<Box<dyn Link>> {
        let offers: Array = offer.iter().map(|o| JsValue::from_str(o)).collect();
        let socket = if offer.is_empty() { WebSocket::new(url) } else { WebSocket::new_with_str_sequence(url, &offers) }.map_err(|e| Error::new(Code::ENETUNREACH, js::describe(&e)))?;
        socket.set_binary_type(web_sys::BinaryType::Arraybuffer);
        let hear = tell.clone();
        // The protocol has no text.
        let message = Closure::<dyn Fn(MessageEvent)>::new(move |e: MessageEvent| if let Ok(b) = e.data().dyn_into::<js_sys::ArrayBuffer>() { hear(Network::Message(Uint8Array::new(&b).to_vec())); });
        let closed = Closure::<dyn Fn(web_sys::Event)>::new(move |_| tell(Network::Closed));
        socket.set_onmessage(Some(message.as_ref().unchecked_ref()));
        socket.set_onclose(Some(closed.as_ref().unchecked_ref()));
        Ok(Box::new(SocketLink { socket, closures: Some((message, closed)) }))
    }
    fn start(&self, init: ProcessInit, module: &Module, image: Option<Box<dyn std::any::Any>>) -> Result<Box<dyn Worker>> {
        if !self.0.can_run() { return Err(Error::new(Code::ENOTSUP, "this browser can run programs only in an isolated page or with JSPI, and has neither")); }
        let memory = match init.shared_memory {
            Some((min, max)) => WebAssembly::Memory::new(js::object(&[("initial", min.into()), ("maximum", max.into()), ("shared", true.into())]).unchecked_ref()).map_err(|e| Error::new(Code::ENOMEM, js::describe(&e)))?.into(),
            None => JsValue::UNDEFINED,
        };
        let module = module.downcast_ref::<JsValue>().ok_or(Code::ENOEXEC)?.clone();
        let w = BrowserWorker { state: self.0.clone(), pid: init.pid, module, memory, threads: RefCell::default() };
        let image = image.and_then(|i| i.downcast::<JsValue>().ok()).and_then(|i| i.dyn_into::<Array>().ok());
        if init.fork.is_some() && image.is_none() { return Err(Code::EINVAL.into()); }
        w.launch(&init, image)?;
        Ok(Box::new(w))
    }
    fn threads(&self) -> bool { cfg!(feature = "threads") && js::isolated() }
    fn window(&self, window: u32, change: WindowChange) {
        let change = match change {
            WindowChange::Open { pid, title, width, height, owner, popup, transparent, at } => WindowMsg::Open { pid, title, width, height, owner, popup, transparent, at },
            WindowChange::Title(t) => WindowMsg::Title(t),
            WindowChange::Set(s) => WindowMsg::Set(s),
            WindowChange::Close => WindowMsg::Close,
            // Pixels pass through without being copied.
            WindowChange::Frame { width, height, pixels } => {
                // RGBA bytes, or GL's picture (ADR 0025).
                let Some(pixels) = pixels.downcast_ref::<JsValue>() else { return };
                let moved: JsValue = match pixels.dyn_ref::<Uint8Array>() { Some(b) => b.buffer().into(), None if pixels.is_instance_of::<web_sys::ImageBitmap>() => pixels.clone(), None => return };
                let b = Uint8Array::from(&usi::encode(&FromKernel::Window { window, change: WindowMsg::Frame { width, height } })[..]);
                scope().post_message_with_transfer(&Array::of2(&b, pixels), &Array::of1(&moved)).ok();
                return;
            }
        };
        send(&FromKernel::Window { window, change });
    }
    fn sound(&self, sound: u32, change: SoundChange) {
        let change = match change {
            SoundChange::Open { pid, rate, channels, format } => SoundMsg::Open { pid, rate, channels, format },
            SoundChange::Pause(p) => SoundMsg::Pause(p),
            SoundChange::Drop { generation } => SoundMsg::Drop { generation },
            SoundChange::Close => SoundMsg::Close,
            // The PCM is copied once, into a buffer that then moves to the page.
            SoundChange::Play { generation, pcm } => {
                let (b, pcm) = (Uint8Array::from(&usi::encode(&FromKernel::Sound { sound, change: SoundMsg::Play { generation } })[..]), Uint8Array::from(&pcm[..]));
                scope().post_message_with_transfer(&Array::of2(&b, &pcm), &Array::of1(&pcm.buffer())).ok();
                return;
            }
        };
        send(&FromKernel::Sound { sound, change });
    }
    fn copied(&self, text: String) { send(&FromKernel::Copied(text)); }
    async fn choose(&self, pid: Pid, ask: usi::Choosing, owner: Option<u32>) -> Option<Vec<String>> {
        let (choice, (tx, rx)) = (self.0.next_choice.replace(self.0.next_choice.get() + 1), futures::channel::oneshot::channel());
        self.0.choosing.borrow_mut().insert(choice, tx);
        send(&FromKernel::Choose { choice, pid, ask, owner });
        rx.await.ok().flatten()
    }
    async fn terminal(&self, _: Pid, ask: usi::Terminal) {
        let (choice, (tx, rx)) = (self.0.next_choice.replace(self.0.next_choice.get() + 1), futures::channel::oneshot::channel());
        self.0.choosing.borrow_mut().insert(choice, tx);
        send(&FromKernel::Terminal { choice, ask });
        rx.await.ok();
    }
    fn changed(&self) {
        if self.0.announcing.replace(true) { return; }
        let s = self.0.clone();
        js::after(50.0, move || { s.announcing.set(false); if let Ok(k) = s.kernel() { send(&FromKernel::Processes(k.processes())); } });
    }
}
/// The kernel's view of this worker.
struct BrowserHost(Shared);
impl State { fn can_run(&self) -> bool { js::jspi() || (cfg!(feature = "threads") && js::isolated()) } }

// ---- Opening a root ----

async fn inspect(s: &Shared, handle: JsValue) -> Result<RootState> {
    let (backend, durable): (Rc<dyn Backend>, bool) = if handle.is_undefined() || handle.is_null() { (Rc::new(MemoryBackend::default()), false) } else {
        let folder = Rc::new(HandleBackend::new(handle.unchecked_into::<DirHandle>()));
        let watching = folder.clone();
        wasm_bindgen_futures::spawn_local(async move { watching.watch().await });
        (folder, true)
    };
    let r = root::inspect(&*backend).await?;
    *s.backend.borrow_mut() = Some((backend, durable));
    Ok(match r { Root::Empty => RootState::Empty, Root::Foreign { files } => RootState::Foreign { files }, Root::Ready { version, .. } => RootState::Ready { version }, Root::Incomplete { .. } => RootState::Incomplete, Root::Newer { format } => RootState::Newer { format }, Root::Damaged => RootState::Damaged })
}
/// Keeps other tabs out of this root for as long as this worker lives.
async fn lock(id: &str) -> Result<()> {
    let locks = js::get(&js::global("navigator"), "locks");
    let Ok(request) = js::get(&locks, "request").dyn_into::<Function>() else { return Ok(()) };
    let (tx, rx) = futures::channel::oneshot::channel();
    let held = Closure::once_into_js(move |lock: JsValue| -> JsValue { tx.send(!lock.is_null()).ok(); if lock.is_null() { JsValue::UNDEFINED } else { js_sys::Promise::new(&mut |_, _| {}).into() } });
    request.call3(&locks, &format!("ure-root-{id}").into(), &js::object(&[("ifAvailable", true.into())]), &held).map_err(js::io_error)?;
    if rx.await.unwrap_or(true) { Ok(()) } else { Err(Error::new(Code::EBUSY, "this URE folder is already open in another tab or window")) }
}
/// Removed programs are noted this long after the first of them: whoever removes one often removes thousands.
const SAVED_AFTER_MS: f64 = 250.0;
async fn save(p: Rc<Packed>) { while p.save().await.is_err() { js::sleep(2000.0).await; } }
/// News of the workers that unpack the built-in programs.
async fn arrive(s: &Shared, a: Arrival, attached: JsValue) {
    let Some(packed) = s.packed.borrow().clone() else { return };
    match a {
        Arrival::Show { index, pieces, removed, busy } => {
            let from = Rc::new(Pieces::new(pieces));
            packed.show(&index, from.clone(), removed.into_iter().collect()); packed.busy(&busy.into_iter().collect());
            *s.arriving.borrow_mut() = Some((index, from));
        }
        Arrival::Piece(n) => if let Some((_, p)) = &*s.arriving.borrow() { p.put(n as usize, Rc::new(Piece(attached.unchecked_into()))); },
        Arrival::Here(l) => l.iter().for_each(|p| packed.here(p)),
        Arrival::Progress(_) => {}
        Arrival::Settled(whole) => {
            let Some((index, pieces)) = s.arriving.take() else { return packed.settled(false) };
            let real = s.backend.borrow().as_ref().map(|b| b.0.clone());
            if let Some(real) = real && whole {
                for p in [builtin::STATE, builtin::FOLDER] { real.changed_outside(p); }
                // The pieces take memory, or room for the browser's own copy.
                packed.moved(Rc::new(Stored::new(real, &index)));
            }
            packed.settled(whole); pieces.over();
        }
    }
}
async fn open(s: &Shared, image: JsValue) -> Result<Opened> {
    let (backend, durable) = s.backend.borrow().clone().ok_or(Code::EINVAL)?;
    let image: Image = usi::decode(&image.unchecked_into::<Uint8Array>().to_vec())?;
    let (id, upgraded) = match root::inspect(&*backend).await? {
        Root::Ready { id, image: has, .. } if has == image.id => { lock(&id).await?; (id, false) }
        r => {
            let known = match &r { Root::Ready { id, .. } | Root::Incomplete { id } => Some(id.clone()), _ => None };
            let id = known.clone().unwrap_or_else(js::random_id);
            lock(&id).await?;
            (root::install(&*backend, &image, js_sys::Date::now(), &id).await?, matches!(&r, Root::Ready { version, .. } if *version != image.version))
        }
    };
    let mut report = Opened { upgraded, ..Opened::default() };
    let journal: Rc<dyn JournalStore> = if !durable { Rc::new(MemoryJournal::default()) } else {
        match IdbJournal::open(&id, Box::new(|e| send(&FromKernel::Problem(format!("Crash protection stopped working: {e}"))))).await { Ok(j) => j, Err(e) => { report.no_journal = Some(e.to_string()); Rc::new(MemoryJournal::default()) } }
    };
    let on_unsaved = move |u: vfs::Unsaved| if durable { send(&FromKernel::Unsaved(UnsavedInfo { files: u.files, bytes: u.bytes, blocked: u.blocked })) };
    let packed = Rc::new(Packed::new(backend.clone()));
    let (at, removed) = root::system(&*backend).await?;
    packed.show_system(image.files, at, removed);
    if let Some((index, removed)) = builtin::present(&*backend).await? { packed.show(&index, Rc::new(Stored::new(backend.clone(), &index)), removed); report.programs = Some(index.id); }
    { let p = packed.clone(); packed.on_change(Box::new(move || js::after(SAVED_AFTER_MS, { let p = p.clone(); move || spawn_local(save(p)) }))); }
    *s.packed.borrow_mut() = Some(packed.clone());
    let vfs = Vfs::new(packed, journal, Rc::new(BrowserClock), Options { flush_delay_ms: 250.0, on_unsaved: Some(Box::new(on_unsaved)) });
    let r = vfs.recover().await?;
    report.restored = r.restored; report.conflicts = r.conflicts;
    let k = Kernel::new(vfs, Rc::new(BrowserHost(s.clone())), Rc::new(BrowserClock));
    s.desktop.set(k.create_root(vec![Grant::rw("/")]));
    *s.kernel.borrow_mut() = Some(k);
    Ok(report)
}

// ---- Messages from the page ----

async fn term_open(s: &Shared, term: u32, size: (u16, u16), args: usi::SpawnArgs) -> Result<()> {
    let k = s.kernel()?;
    let t = Rc::new(k.open_terminal(size, Box::new(move |b| send(&FromKernel::TermOutput { term, data: b.to_vec() }))));
    s.terms.borrow_mut().insert(term, t.clone());
    let pid = t.spawn(args).await?;
    let status = k.call(s.desktop.get(), Req::Wait { pid }).await?.status()?;
    send(&FromKernel::TermExited { term, status });
    Ok(())
}
async fn handle(s: Shared, id: u32, m: ToKernel, attached: JsValue) {
    let term = |t: u32| s.terms.borrow().get(&t).cloned();
    match m {
        ToKernel::Inspect => send(&FromKernel::Inspected { id, result: inspect(&s, attached).await }),
        ToKernel::Open => send(&FromKernel::Opened { id, result: open(&s, attached).await }),
        ToKernel::Arriving(a) => arrive(&s, a, attached).await,
        ToKernel::Call(req) => { let reply = match s.kernel() { Ok(k) => k.call(s.desktop.get(), req).await, Err(e) => Err(e) }; send(&FromKernel::Reply { id, reply }); }
        ToKernel::SetGrants(pid, g) => { let reply = s.kernel().and_then(|k| k.set_grants(pid, g)).map(|_| usi::Val::Unit); send(&FromKernel::Reply { id, reply }); }
        ToKernel::TermOpen { term, cols, rows, args } => if let Err(e) = term_open(&s, term, (cols, rows), args).await { send(&FromKernel::TermExited { term, status: ExitStatus { code: 127, signal: None, error: Some(e.to_string()) } }); },
        ToKernel::TermInput { term: t, data } => if let Some(t) = term(t) { t.tty.input(&data) },
        ToKernel::TermResize { term: t, cols, rows } => if let Some(t) = term(t) { t.tty.resize(cols, rows) },
        ToKernel::TermAck { term: t, bytes } => if let Some(t) = term(t) { t.tty.ack(bytes as usize) },
        ToKernel::WindowEvent { window, event } => if let Ok(k) = s.kernel() { k.window_event(window, event) },
        ToKernel::WindowShown { window } => if let Ok(k) = s.kernel() { k.window_shown(window) },
        ToKernel::SoundPlayed { sound, generation, frames } => if let Ok(k) = s.kernel() { k.sound_played(sound, generation, frames) },
        ToKernel::Copied(text) => if let Ok(k) = s.kernel() { k.copied_outside(text) },
        ToKernel::Chosen { choice, paths } => { let tx = s.choosing.borrow_mut().remove(&choice); if let Some(tx) = tx { tx.send(paths).ok(); } }
        ToKernel::TermClose { term: t } => { let t = s.terms.borrow_mut().remove(&t); if let Some(t) = t { t.close() } }
    }
}

/// Entry point of the kernel worker.
#[wasm_bindgen]
pub fn start_kernel(runtime: JsValue, process_script: String) {
    let s: Shared = Rc::new_cyclic(|me| State { runtime, script: process_script, spare: RefCell::default(), filling: Cell::default(), me: me.clone(), backend: RefCell::default(), packed: RefCell::default(), arriving: RefCell::default(), kernel: RefCell::default(), desktop: Cell::default(), terms: RefCell::default(), announcing: Cell::default(), choosing: RefCell::default(), next_choice: Cell::default() });
    let on_message = Closure::<dyn Fn(MessageEvent)>::new(move |e: MessageEvent| {
        let a: Array = e.data().unchecked_into();
        let Ok(m) = usi::decode::<ToKernel>(&a.get(1).unchecked_into::<Uint8Array>().to_vec()) else { return };
        // Keystrokes and acknowledgements must stay in order; everything handled synchronously does.
        spawn_local(handle(s.clone(), a.get(0).as_f64().unwrap_or_default() as u32, m, a.get(2)));
    });
    scope().set_onmessage(Some(on_message.as_ref().unchecked_ref()));
    on_message.forget(); // lives as long as the worker
}
