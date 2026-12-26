//! The page's connection to the kernel worker.
use crate::{js, proto::{FromKernel, Opened, RootState, ToKernel, SoundMsg, UnsavedInfo, WindowMsg}};
use futures::channel::oneshot;
use js_sys::{Array, Uint8Array};
use std::{cell::{Cell, RefCell}, collections::HashMap, rc::Rc};
use usi::{Code, DirEntry, Error, ExitStatus, Fd, OpenFlags, ProcInfo, Reply, Req, Result};
use wasm_bindgen::{JsCast, JsValue, prelude::Closure};
use web_sys::{MessageEvent, Worker};

pub enum TermEvent { Output(Vec<u8>), Exited(ExitStatus) }
type Listener = Rc<dyn Fn()>;
/// Window number, change, and the pixels if it is a picture.
type OnWindow = Box<dyn Fn(u32, WindowMsg, JsValue)>;
pub struct Client {
    worker: Worker, next: Cell<u32>, waiting: RefCell<HashMap<u32, oneshot::Sender<FromKernel>>>, terms: RefCell<HashMap<u32, Rc<dyn Fn(TermEvent)>>>,
    pub processes: RefCell<Vec<ProcInfo>>, pub unsaved: RefCell<UnsavedInfo>, /** How far the built-in programs are, in percent. */ pub setting_up: Cell<Option<u32>>,
    listeners: RefCell<Vec<(u32, Listener)>>, on_problem: RefCell<Option<Box<dyn Fn(String)>>>, on_window: RefCell<Option<OnWindow>>, on_message: RefCell<Option<Closure<dyn Fn(MessageEvent)>>>,
    on_copied: RefCell<Option<Box<dyn Fn(String)>>>,
    on_choose: RefCell<Option<Box<dyn Fn(u32, usi::Choosing, Option<u32>)>>>,
    on_terminal: RefCell<Option<Box<dyn Fn(u32, usi::Terminal)>>>,
    on_sound: RefCell<Option<Box<dyn Fn(u32, SoundMsg, JsValue)>>>,
}
/// Stops the notifications when dropped.
pub struct Subscription(Rc<Client>, u32);
impl Drop for Subscription { fn drop(&mut self) { self.0.listeners.borrow_mut().retain(|l| l.0 != self.1); } }

impl Client {
    pub fn new(worker: Worker) -> Rc<Client> {
        let c = Rc::new(Client { worker, next: Cell::new(1), waiting: RefCell::default(), terms: RefCell::default(), processes: RefCell::default(), unsaved: RefCell::default(), setting_up: Cell::default(), listeners: RefCell::default(), on_problem: RefCell::default(), on_window: RefCell::default(), on_copied: RefCell::default(), on_message: RefCell::default(), on_choose: RefCell::default(), on_terminal: RefCell::default(), on_sound: RefCell::default() });
        let me = c.clone();
        let f = Closure::<dyn Fn(MessageEvent)>::new(move |e: MessageEvent| {
            let (bytes, attached) = match e.data().dyn_into::<Array>() { Ok(a) => (a.get(0), a.get(1)), Err(b) => (b, JsValue::UNDEFINED) };
            if let Ok(m) = usi::decode::<FromKernel>(&bytes.unchecked_into::<Uint8Array>().to_vec()) { me.receive(m, attached) }
        });
        c.worker.set_onmessage(Some(f.as_ref().unchecked_ref()));
        *c.on_message.borrow_mut() = Some(f);
        c
    }
    pub fn on_problem(&self, f: impl Fn(String) + 'static) { *self.on_problem.borrow_mut() = Some(Box::new(f)); }
    /// Programs asking for files: the choice's number, what they ask and the window it belongs to. Answer with `ToKernel::Chosen`.
    pub fn on_sound(&self, f: impl Fn(u32, SoundMsg, JsValue) + 'static) { *self.on_sound.borrow_mut() = Some(Box::new(f)); }
    pub fn on_terminal(&self, f: impl Fn(u32, usi::Terminal) + 'static) { *self.on_terminal.borrow_mut() = Some(Box::new(f)); }
    pub fn on_choose(&self, f: impl Fn(u32, usi::Choosing, Option<u32>) + 'static) { *self.on_choose.borrow_mut() = Some(Box::new(f)); }
    /// Programs copying text.
    pub fn on_copied(&self, f: impl Fn(String) + 'static) { *self.on_copied.borrow_mut() = Some(Box::new(f)); }
    pub fn on_window(&self, f: impl Fn(u32, WindowMsg, JsValue) + 'static) { *self.on_window.borrow_mut() = Some(Box::new(f)); }
    fn receive(&self, m: FromKernel, attached: JsValue) {
        match m {
            FromKernel::Inspected { id, .. } | FromKernel::Opened { id, .. } | FromKernel::Reply { id, .. } => { let w = self.waiting.borrow_mut().remove(&id); if let Some(tx) = w { tx.send(m).ok(); } }
            FromKernel::TermOutput { term, data } => self.term(term, TermEvent::Output(data)),
            FromKernel::TermExited { term, status } => self.term(term, TermEvent::Exited(status)),
            FromKernel::Processes(p) => { *self.processes.borrow_mut() = p; self.notify(); }
            FromKernel::Unsaved(u) => { *self.unsaved.borrow_mut() = u; self.notify(); }
            FromKernel::Window { window, change } => if let Some(f) = &*self.on_window.borrow() { f(window, change, attached) },
            FromKernel::Sound { sound, change } => if let Some(f) = &*self.on_sound.borrow() { f(sound, change, attached) },
            FromKernel::Copied(t) => if let Some(f) = &*self.on_copied.borrow() { f(t) },
            FromKernel::Problem(p) => if let Some(f) = &*self.on_problem.borrow() { f(p) },
            FromKernel::Terminal { choice, ask } => if let Some(f) = &*self.on_terminal.borrow() { f(choice, ask) },
            FromKernel::Choose { choice, ask, owner, .. } => if let Some(f) = &*self.on_choose.borrow() { f(choice, ask, owner) },
        }
    }
    fn term(&self, id: u32, e: TermEvent) { let f = self.terms.borrow().get(&id).cloned(); if let Some(f) = f { f(e) } }
    fn notify(&self) { let l: Vec<Listener> = self.listeners.borrow().iter().map(|l| l.1.clone()).collect(); for f in l { f() } }
    /// Calls `f` whenever processes or unsaved changes change.
    pub fn subscribe(self: &Rc<Self>, f: impl Fn() + 'static) -> Subscription { let id = self.id(); self.listeners.borrow_mut().push((id, Rc::new(f))); Subscription(self.clone(), id) }
    /// How far the built-in programs are, in percent, while they are being put in place.
    pub fn set_up(&self, percent: Option<u32>) { if self.setting_up.replace(percent) != percent { self.notify(); } }
    pub fn problem(&self, p: String) { if let Some(f) = &*self.on_problem.borrow() { f(p); } }
    fn id(&self) -> u32 { self.next.replace(self.next.get() + 1) }
    fn post(&self, id: u32, m: &ToKernel, attached: &JsValue) { let b = Uint8Array::from(&usi::encode(m)[..]); self.worker.post_message(&Array::of3(&id.into(), &b, attached)).expect("the kernel worker accepts messages"); }
    async fn request(&self, m: &ToKernel, attached: &JsValue) -> Result<FromKernel> {
        let (id, (tx, rx)) = (self.id(), oneshot::channel());
        self.waiting.borrow_mut().insert(id, tx);
        self.post(id, m, attached);
        rx.await.map_err(|_| Error::new(Code::EIO, "the kernel stopped"))
    }
    pub async fn inspect(&self, handle: &JsValue) -> Result<RootState> { match self.request(&ToKernel::Inspect, handle).await? { FromKernel::Inspected { result, .. } => result, _ => Err(Code::EIO.into()) } }
    pub async fn open_root(&self, image: &JsValue) -> Result<Opened> { match self.request(&ToKernel::Open, image).await? { FromKernel::Opened { result, .. } => result, _ => Err(Code::EIO.into()) } }
    async fn reply(&self, m: ToKernel) -> Reply { match self.request(&m, &JsValue::UNDEFINED).await? { FromKernel::Reply { reply, .. } => reply, _ => Err(Code::EIO.into()) } }
    pub async fn call(&self, req: Req) -> Reply { self.reply(ToKernel::Call(req)).await }
    pub async fn set_grants(&self, pid: usi::Pid, g: Vec<usi::Grant>) -> Reply { self.reply(ToKernel::SetGrants(pid, g)).await }

    /// Connects a terminal. `f` must not be called again after `term_close`.
    pub fn term_open(&self, cols: u16, rows: u16, args: usi::SpawnArgs, f: impl Fn(TermEvent) + 'static) -> u32 { let term = self.id(); self.terms.borrow_mut().insert(term, Rc::new(f)); self.tell(ToKernel::TermOpen { term, cols, rows, args }); term }
    pub fn term_close(&self, term: u32) { let f = self.terms.borrow_mut().remove(&term); js::after(0.0, move || drop(f)); self.tell(ToKernel::TermClose { term }); }
    pub fn tell(&self, m: ToKernel) { self.tell_with(m, &JsValue::UNDEFINED); }
    pub fn tell_with(&self, m: ToKernel, attached: &JsValue) { self.post(0, &m, attached); }

    pub async fn open(&self, path: &str, flags: OpenFlags) -> Result<Fd> { self.call(Req::Open { at: path.into(), flags }).await?.num().map(|n| n as Fd) }
    pub async fn list(&self, path: &str) -> Result<Vec<DirEntry>> { let fd = self.open(path, OpenFlags { read: true, directory: true, ..OpenFlags::default() }).await?; let r = self.call(Req::Readdir { fd }).await; self.call(Req::Close { fd }).await.ok(); r?.entries() }
    pub async fn read_file(&self, path: &str) -> Result<Vec<u8>> {
        let fd = self.open(path, OpenFlags { read: true, ..OpenFlags::default() }).await?;
        let mut out = vec![];
        let r = loop { match self.call(Req::Read { fd, len: usi::MAX_IO as u32, at: None }).await.and_then(usi::Val::data) { Ok(b) if b.is_empty() => break Ok(()), Ok(b) => out.extend(b), Err(e) => break Err(e) } };
        self.call(Req::Close { fd }).await.ok();
        r.map(|_| out)
    }
    pub async fn write_file(&self, path: &str, data: &[u8]) -> Result<()> {
        let fd = self.open(path, OpenFlags { write: true, create: true, truncate: true, ..OpenFlags::default() }).await?;
        let mut r = Ok(());
        for c in data.chunks(usi::MAX_IO) { if let Err(e) = self.call(Req::Write { fd, data: c.to_vec(), at: None }).await { r = Err(e); break; } }
        self.call(Req::Close { fd }).await.ok();
        r
    }
}
