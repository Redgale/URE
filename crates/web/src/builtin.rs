//! The programs inside the HTML file: Bash, C and C++, Python and others. See `kernel::builtin` and ADR 0062.
use crate::{client::Client, js::{self, DirHandle}, proto::{Arrival, ToKernel}, storage::{HandleBackend, Piece}};
use futures::channel::oneshot;
use js_sys::{Function, Promise, Uint8Array};
use kernel::{builtin::{self, Head, Index}, packed::{Pieces, Source}};
use std::{cell::{Cell, RefCell}, io::Read, rc::Rc};
use usi::{Code, Error};
use wasm_bindgen::{JsCast, prelude::*};
use wasm_bindgen_futures::{JsFuture, spawn_local};

/// News of files that gave way is sent this often, not for each of thousands.
const NEWS_MS: f64 = 15.0;

fn unxz(b: &[u8]) -> usi::Result<Vec<u8>> {
    let mut out = vec![];
    lzma_rust2::XzReader::new(b, false).read_to_end(&mut out).map_err(|e| Error::new(Code::EIO, format!("the programs inside this page are damaged: {e}")))?;
    Ok(out)
}
fn thrown(e: Error) -> JsError { JsError::new(&e.to_string()) }
/// Entry point of the workers that each unpack some pieces.
#[wasm_bindgen]
pub fn unpack_piece(compressed: &[u8]) -> Result<web_sys::Blob, JsError> {
    let b = unxz(compressed).map_err(thrown)?;
    web_sys::Blob::new_with_u8_array_sequence(&js_sys::Array::of1(&Uint8Array::from(&b[..]))).map_err(|e| JsError::new(&js::describe(&e)))
}
/// Entry point of the worker that sets up a folder, or nothing but memory if there is none. `piece` promises the piece with that number,
/// and `say` gets each `Arrival`, encoded.
#[wasm_bindgen]
pub async fn set_up(folder: JsValue, head: &[u8], piece: Function, say: Function) -> Result<(), JsError> {
    let tell = |a: Arrival| { say.call1(&JsValue::NULL, &Uint8Array::from(&usi::encode(&a)[..])).ok(); };
    run(folder, head, piece, &tell).await.map_err(thrown)
}
/// The pieces that other workers unpack. Each is asked for when it is needed.
struct Unpacked { all: Pieces, piece: Function }
#[async_trait::async_trait(?Send)]
impl Source for Unpacked {
    fn ready(&self, start: u64, end: u64) -> bool { self.all.ready(start, end) }
    async fn read(&self, start: u64, end: u64) -> usi::Result<Vec<u8>> {
        for n in self.all.missing(start, end) {
            let p: Promise = self.piece.call1(&JsValue::NULL, &(n as u32).into()).map_err(js::io_error)?.unchecked_into();
            self.all.put(n, Rc::new(Piece(JsFuture::from(p).await.map_err(js::io_error)?.unchecked_into())));
        }
        self.all.read(start, end).await
    }
}
async fn run(folder: JsValue, head: &[u8], piece: Function, tell: &dyn Fn(Arrival)) -> usi::Result<()> {
    let head: Head = usi::decode(head)?;
    let mut index: Index = usi::decode(&unxz(&head.index)?)?;
    index.mtime_ms = js_sys::Date::now().floor();
    if folder.is_undefined() { tell(Arrival::Show { index, pieces: head.pieces, removed: vec![], busy: vec![] }); return Ok(()); }
    let folder = folder.unchecked_into::<DirHandle>();
    // The browser's own storage has no name.
    let private = folder.name().is_empty();
    let mut b = HandleBackend::new(folder);
    b.in_place = private;
    let b = Rc::new(b);
    let plan = builtin::plan(b.clone(), &index).await?;
    tell(Arrival::Show { index: index.clone(), pieces: head.pieces.clone(), removed: plan.removed.iter().cloned().collect(), busy: plan.busy().into_iter().collect() });
    // A file that gives way counts as much as 32 KB of the contents.
    let (total, done, shown) = (index.size() + plan.len() as u64 * (32 << 10), Cell::new(0), Cell::new(0));
    let more = |n: u64| { done.set(done.get() + n); let percent = (done.get() * 100 / total.max(1)).min(100) as u32; if shown.replace(percent) != percent { tell(Arrival::Progress(percent)); } };
    let (here, last) = (RefCell::new(vec![]), Cell::new(0.0));
    let news = || { last.set(js::performance_now()); let l = here.take(); if !l.is_empty() { tell(Arrival::Here(l)); } };
    let gone = |p: &str| { here.borrow_mut().push(p.to_string()); more(32 << 10); if js::performance_now() - last.get() > NEWS_MS { news(); } };
    let make_room = async { let r = plan.carry_out(&*b, &gone).await; news(); r };
    let store = async { if builtin::stored(&*b, &index).await { return Ok(()); } builtin::store(&*b, &index, &Unpacked { all: Pieces::new(head.pieces), piece }, &more).await };
    futures::try_join!(make_room, store)?;
    builtin::finish(&*b, &index, &plan).await
}

/// Shows the programs in the open folder unless it `has` them, by their id. `packages` is made by the loader, `folder` undefined for a temporary system.
/// This returns as soon as the kernel knows which files there are: whoever opens one waits until its contents are unpacked.
pub async fn ensure(client: &Rc<Client>, folder: &JsValue, packages: &JsValue, has: Option<&str>) -> Result<(), String> {
    let id = js::get(packages, "id").as_string().unwrap_or_default();
    if id.is_empty() || has == Some(&id) { return Ok(()); }
    let (tx, rx) = oneshot::channel();
    let first = Rc::new(RefCell::new(Some(tx)));
    let started = Rc::new(move |r: Result<(), String>| match first.take() { Some(tx) => { tx.send(r).ok(); true } None => false });
    // A number and a piece, or an encoded `Arrival`.
    let hear = { let (c, started) = (client.clone(), started.clone()); Closure::<dyn Fn(JsValue, JsValue)>::new(move |what: JsValue, blob: JsValue| {
        if let Some(n) = what.as_f64() { return c.tell_with(ToKernel::Arriving(Arrival::Piece(n as u32)), &blob); }
        match usi::decode(&what.unchecked_into::<Uint8Array>().to_vec()) {
            Ok(Arrival::Progress(p)) => c.set_up(Some(p)),
            Ok(a) => { let show = matches!(a, Arrival::Show { .. }); c.tell(ToKernel::Arriving(a)); if show { started(Ok(())); } }
            Err(_) => {}
        }
    }) };
    let done: Promise = js::get(packages, "place").unchecked_into::<Function>().call2(packages, folder, hear.as_ref()).map_err(|e| js::describe(&e))?.unchecked_into();
    let (c, stored) = (client.clone(), !folder.is_undefined());
    spawn_local(async move {
        let r = JsFuture::from(done).await.map(|_| ()).map_err(|e| js::describe(&e));
        drop(hear);
        c.tell(ToKernel::Arriving(Arrival::Settled(stored && r.is_ok())));
        c.set_up(None);
        if let Err(e) = &r && !started(r.clone()) { c.problem(failed(e)); }
    });
    rx.await.unwrap_or(Ok(()))
}
pub fn failed(why: &str) -> String { format!("Bash, C, C++, Python and the other programs could not be put into the folder: {why}. URE tries again at the next start.") }
