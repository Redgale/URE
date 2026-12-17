//! The packages inside the HTML file: C and C++, make, JavaScript. See `kernel::builtin`.
use crate::{client::Client, js::{self, DirHandle}, storage::HandleBackend};
use js_sys::{Function, Promise, Uint8Array};
use std::{cell::Cell, rc::Rc};
use vfs::Backend;
use wasm_bindgen::{JsCast, prelude::*};
use wasm_bindgen_futures::JsFuture;

/// Unpacks `compressed` onto storage.
pub async fn unpack(b: &dyn Backend, compressed: &[u8], progress: &dyn Fn(u64, u64)) -> usi::Result<()> { kernel::builtin::place(b, lzma_rust2::XzReader::new(compressed, false), progress).await }

/// Entry point of the worker that sets up a folder.
#[wasm_bindgen]
pub async fn place_packages(folder: JsValue, compressed: Vec<u8>, say: Function) -> Result<(), JsError> {
    let shown = Cell::new(u64::MAX);
    let folder = folder.unchecked_into::<DirHandle>();
    // The browser's own storage has no name.
    let private = folder.name().is_empty();
    let mut b = HandleBackend::new(folder);
    b.in_place = private;
    unpack(&b, &compressed, &|done, total| { let percent = done * 100 / total.max(1); if shown.replace(percent) != percent { say.call2(&JsValue::NULL, &(percent as f64).into(), &100.into()).ok(); } }).await.map_err(|e| JsError::new(&e.to_string()))
}

/// Puts the packages in the open folder if it does not have them. `packages` is made by the loader, `folder` undefined for a temporary system.
pub async fn ensure(client: &Rc<Client>, folder: &JsValue, packages: &JsValue, say: impl Fn(u32) + 'static) -> Result<(), String> {
    let id = js::get(packages, "id").as_string().unwrap_or_default();
    if id.is_empty() || client.read_file(kernel::builtin::STATE).await.is_ok_and(|s| kernel::builtin::is_current(&s, &id)) { return Ok(()); }
    say(0);
    let call = |name: &str| js::get(packages, name).unchecked_into::<Function>();
    if folder.is_undefined() { let data: Uint8Array = call("bytes").call0(packages).map_err(|e| js::describe(&e))?.unchecked_into(); return client.place_packages(&data).await.map_err(|e| e.to_string()); }
    let progress = Closure::<dyn Fn(f64)>::new(move |f: f64| say((f * 100.0) as u32));
    let done: Promise = call("place").call2(packages, folder, progress.as_ref()).map_err(|e| js::describe(&e))?.unchecked_into();
    JsFuture::from(done).await.map(|_| ()).map_err(|e| js::describe(&e))
}
