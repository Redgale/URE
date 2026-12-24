//! The packages inside the HTML file: C and C++, make, JavaScript. See `kernel::builtin`.
use crate::{client::Client, js::{self, DirHandle}, proto::{Arrival, ToKernel}, storage::HandleBackend};
use futures::channel::oneshot;
use js_sys::{Function, Promise, Uint8Array};
use kernel::builtin::{STATE, Step, is_current, place};
use std::{cell::{Cell, RefCell}, rc::Rc};
use vfs::Backend;
use wasm_bindgen::{JsCast, prelude::*};
use wasm_bindgen_futures::{JsFuture, spawn_local};

/// News of files that arrived is sent this often, not for each of thousands.
const NEWS_MS: f64 = 15.0;

/// Unpacks `compressed` onto storage.
pub async fn unpack(b: &dyn Backend, compressed: &[u8], say: &dyn Fn(Step)) -> usi::Result<()> {
    // Of all time zones only the user's own is needed at once; nobody waits for licences and source code.
    const ZONES: &str = "/usr/share/zoneinfo/";
    let own = js::time_zone().unwrap_or_default();
    place(b, lzma_rust2::XzReader::new(compressed, false), &|p| p.strip_prefix(ZONES).is_some_and(|z| z != own) || ["/usr/share/licenses/", "/usr/src/"].iter().any(|d| p.starts_with(d)), say).await
}

/// Entry point of the worker that sets up a folder. `say` gets each `Arrival`, encoded.
#[wasm_bindgen]
pub async fn place_packages(folder: JsValue, compressed: Vec<u8>, say: Function) -> Result<(), JsError> {
    let folder = folder.unchecked_into::<DirHandle>();
    // The browser's own storage has no name.
    let private = folder.name().is_empty();
    let mut b = HandleBackend::new(folder);
    b.in_place = private;
    let tell = |a: Arrival| { say.call1(&JsValue::NULL, &Uint8Array::from(&usi::encode(&a)[..])).ok(); };
    let (shown, here, last) = (Cell::new(u32::MAX), RefCell::new(vec![]), Cell::new(0.0));
    let news = || { last.set(js::performance_now()); let l = here.take(); if !l.is_empty() { tell(Arrival::Here(l)); } };
    let r = unpack(&b, &compressed, &|step| match step {
        Step::Coming(l) => tell(Arrival::Coming(l)),
        Step::Here(p) => { here.borrow_mut().push(p); if js::performance_now() - last.get() > NEWS_MS { news(); } }
        Step::Progress(done, total) => { let percent = (done * 100 / total.max(1)) as u32; if shown.replace(percent) != percent { tell(Arrival::Progress(percent)); } }
    }).await;
    news();
    r.map_err(|e| JsError::new(&e.to_string()))
}

/// Puts the packages in the open folder if it does not have them. `packages` is made by the loader, `folder` undefined for a temporary system.
/// For a folder this returns as soon as the kernel knows which files are coming: whoever needs one waits for it (`kernel::builtin::Arriving`).
pub async fn ensure(client: &Rc<Client>, folder: &JsValue, packages: &JsValue) -> Result<(), String> {
    let id = js::get(packages, "id").as_string().unwrap_or_default();
    if id.is_empty() || client.read_file(STATE).await.is_ok_and(|s| is_current(&s, &id)) { return Ok(()); }
    let call = |name: &str| js::get(packages, name).unchecked_into::<Function>();
    if folder.is_undefined() { let data: Uint8Array = call("bytes").call0(packages).map_err(|e| js::describe(&e))?.unchecked_into(); return client.place_packages(&data).await.map_err(|e| e.to_string()); }
    let (tx, rx) = oneshot::channel();
    let first = Rc::new(RefCell::new(Some(tx)));
    let started = move |r: Result<(), String>| match first.take() { Some(tx) => { tx.send(r).ok(); true } None => false };
    let started = Rc::new(started);
    let hear = { let (c, started) = (client.clone(), started.clone()); Closure::<dyn Fn(Uint8Array)>::new(move |b: Uint8Array| match usi::decode(&b.to_vec()) {
        Ok(Arrival::Progress(p)) => c.set_up(Some(p)),
        Ok(a) => { let coming = matches!(a, Arrival::Coming(_)); c.tell(ToKernel::Arriving(a)); if coming { started(Ok(())); } }
        Err(_) => {}
    }) };
    let done: Promise = call("place").call2(packages, folder, hear.as_ref()).map_err(|e| js::describe(&e))?.unchecked_into();
    let c = client.clone();
    spawn_local(async move {
        let r = JsFuture::from(done).await.map(|_| ()).map_err(|e| js::describe(&e));
        drop(hear);
        c.tell(ToKernel::Arriving(Arrival::Settled));
        c.set_up(None);
        if let Err(e) = &r && !started(r.clone()) { c.problem(failed(e)); }
    });
    rx.await.unwrap_or(Ok(()))
}
pub fn failed(why: &str) -> String { format!("C, C++, make and JavaScript could not be set up: {why}. URE tries again at the next start.") }
