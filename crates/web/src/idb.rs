//! IndexedDB: the crash journal, and the remembered folder.
use crate::js;
use async_trait::async_trait;
use futures::channel::oneshot;
use js_sys::{Array, Uint8Array};
use std::{cell::{Cell, RefCell}, rc::{Rc, Weak}};
use usi::{Code, Error, Result};
use vfs::JournalStore;
use wasm_bindgen::{JsCast, JsValue, prelude::Closure};
use web_sys::{IdbDatabase, IdbFactory, IdbKeyRange, IdbOpenDbRequest, IdbRequest, IdbTransaction, IdbTransactionMode::{Readonly, Readwrite}};

const JOURNAL: &str = "journal";
const SETTINGS: &str = "settings";

/// Resolves when `ok` fires on the target, or fails when `error` or `abort` does.
async fn event(target: &JsValue, ok: &str) -> Result<()> {
    let (tx, rx) = oneshot::channel();
    let tx = Rc::new(Cell::new(Some(tx)));
    let handler = |good: bool| { let tx = tx.clone(); Closure::<dyn FnMut()>::new(move || { if let Some(tx) = tx.take() { tx.send(good).ok(); } }) };
    let (yes, no) = (handler(true), handler(false));
    for (name, f) in [(ok, &yes), ("onerror", &no), ("onabort", &no)] { js_sys::Reflect::set(target, &name.into(), f.as_ref()).ok(); }
    if rx.await.unwrap_or(false) { Ok(()) } else { Err(Error::new(Code::EIO, format!("browser database: {}", js::describe(&js::get(target, "error"))))) }
}
async fn result(r: IdbRequest) -> Result<JsValue> { event(&r, "onsuccess").await?; r.result().map_err(js::io_error) }

async fn open() -> Result<IdbDatabase> {
    let f: IdbFactory = js::global("indexedDB").dyn_into().map_err(|_| Error::new(Code::ENOTSUP, "this browser blocks IndexedDB"))?;
    let req: IdbOpenDbRequest = f.open_with_u32("ure", 1).map_err(js::io_error)?;
    let r = req.clone();
    let upgrade = Closure::<dyn FnMut()>::new(move || { if let Ok(db) = r.result() { let db: IdbDatabase = db.unchecked_into(); for s in [JOURNAL, SETTINGS] { db.create_object_store(s).ok(); } } });
    req.set_onupgradeneeded(Some(upgrade.as_ref().unchecked_ref()));
    Ok(result(req.unchecked_into()).await?.unchecked_into())
}
fn begin(db: &IdbDatabase, store: &str, write: bool) -> Result<(IdbTransaction, web_sys::IdbObjectStore)> {
    let tx = db.transaction_with_str_and_mode(store, if write { Readwrite } else { Readonly }).map_err(js::io_error)?;
    let s = tx.object_store(store).map_err(js::io_error)?;
    Ok((tx, s))
}
pub async fn load_setting(key: &str) -> Result<JsValue> { let db = open().await?; let (_tx, s) = begin(&db, SETTINGS, false)?; result(s.get(&key.into()).map_err(js::io_error)?).await }
pub async fn save_setting(key: &str, v: &JsValue) -> Result<()> { let db = open().await?; let (_tx, s) = begin(&db, SETTINGS, true)?; result(s.put_with_key(v, &key.into()).map_err(js::io_error)?).await.map(|_| ()) }

enum Op { Put(Vec<u8>), Clear }
/// Journal records keyed by [root id, sequence]. Appends queue up and go out together, one transaction at a time.
pub struct IdbJournal { me: Weak<IdbJournal>, db: IdbDatabase, root: String, next: Cell<u32>, queue: RefCell<Vec<Op>>, busy: Cell<bool>, /** How many records have been queued, and how many are stored. */ queued: Cell<u64>, stored: Cell<u64>, waiting: RefCell<Vec<(u64, oneshot::Sender<()>)>>, on_failure: Box<dyn Fn(String)> }
impl IdbJournal {
    pub async fn open(root: &str, on_failure: Box<dyn Fn(String)>) -> Result<Rc<IdbJournal>> {
        let db = open().await?;
        let (_tx, s) = begin(&db, JOURNAL, false)?;
        let keys: Array = result(s.get_all_keys_with_key(&Self::range(root)?).map_err(js::io_error)?).await?.unchecked_into();
        let next = keys.iter().last().and_then(|k| k.unchecked_into::<Array>().get(1).as_f64()).map_or(0, |n| n as u32 + 1);
        Ok(Rc::new_cyclic(|me| IdbJournal { me: me.clone(), db, root: root.into(), next: Cell::new(next), queue: RefCell::default(), busy: Cell::default(), queued: Cell::default(), stored: Cell::default(), waiting: RefCell::default(), on_failure }))
    }
    fn range(root: &str) -> Result<JsValue> { let k = |n: f64| Array::of2(&root.into(), &n.into()); IdbKeyRange::bound(&k(0.0), &k(f64::MAX)).map(JsValue::from).map_err(js::io_error) }
    fn push(&self, op: Op) { self.queue.borrow_mut().push(op); self.queued.set(self.queued.get() + 1); self.pump(); }
    fn pump(&self) {
        if self.busy.get() { return; }
        let Some(me) = self.me.upgrade() else { return };
        self.busy.set(true);
        wasm_bindgen_futures::spawn_local(async move {
            loop {
                let ops = std::mem::take(&mut *me.queue.borrow_mut());
                if ops.is_empty() { break; }
                let n = ops.len() as u64;
                if let Err(e) = me.write(ops).await { (me.on_failure)(e.to_string()); }
                me.stored.set(me.stored.get() + n);
                let done: Vec<_> = me.waiting.borrow_mut().extract_if(.., |w| w.0 <= me.stored.get()).collect();
                for (_, w) in done { w.send(()).ok(); }
            }
            me.busy.set(false);
        });
    }
    async fn write(&self, ops: Vec<Op>) -> Result<()> {
        let (tx, s) = begin(&self.db, JOURNAL, true)?;
        // Records before a clear never need to be written.
        let start = ops.iter().rposition(|o| matches!(o, Op::Clear)).unwrap_or(0);
        for op in &ops[start..] {
            match op {
                Op::Put(b) => { let n = self.next.replace(self.next.get() + 1); s.put_with_key(&Uint8Array::from(&b[..]), &Array::of2(&(&self.root).into(), &n.into())).map_err(js::io_error)?; }
                Op::Clear => { s.delete(&Self::range(&self.root)?).map_err(js::io_error)?; }
            }
        }
        event(&tx, "oncomplete").await
    }
}
#[async_trait(?Send)]
impl JournalStore for IdbJournal {
    fn append(&self, record: Vec<u8>) { self.push(Op::Put(record)); }
    async fn settle(&self) { if self.stored.get() < self.queued.get() { let (tx, rx) = oneshot::channel(); self.waiting.borrow_mut().push((self.queued.get(), tx)); rx.await.ok(); } }
    async fn load(&self) -> Result<Vec<Vec<u8>>> {
        self.settle().await;
        let (_tx, s) = begin(&self.db, JOURNAL, false)?;
        let all: Array = result(s.get_all_with_key(&Self::range(&self.root)?).map_err(js::io_error)?).await?.unchecked_into();
        Ok(all.iter().map(|b| b.unchecked_into::<Uint8Array>().to_vec()).collect())
    }
    fn reset(&self) { self.push(Op::Clear); }
}
