//! Bindings for browser APIs that web-sys lacks or marks unstable, and small promise helpers.
use js_sys::{Object, Reflect, Uint8Array};
use usi::{Code, Error};
use wasm_bindgen::{JsCast, prelude::*};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = FileSystemDirectoryHandle)]
    #[derive(Clone, Debug)]
    pub type DirHandle;
    #[wasm_bindgen(method, getter)]
    pub fn name(this: &DirHandle) -> String;
    #[wasm_bindgen(method, catch, js_name = getDirectoryHandle)]
    pub async fn dir(this: &DirHandle, name: &str, options: &JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(method, catch, js_name = getFileHandle)]
    pub async fn file(this: &DirHandle, name: &str, options: &JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(method, catch, js_name = removeEntry)]
    pub async fn remove_entry(this: &DirHandle, name: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(method)]
    pub fn entries(this: &DirHandle) -> js_sys::AsyncIterator;
    #[wasm_bindgen(method, catch, js_name = queryPermission)]
    pub async fn query_permission(this: &DirHandle, options: &JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(method, catch, js_name = requestPermission)]
    pub async fn request_permission(this: &DirHandle, options: &JsValue) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(js_name = FileSystemFileHandle)]
    #[derive(Clone, Debug)]
    pub type FileHandle;
    #[wasm_bindgen(method, catch, js_name = getFile)]
    pub async fn get_file(this: &FileHandle) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(method, catch, js_name = createWritable)]
    pub async fn create_writable(this: &FileHandle) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(method, catch, js_name = move)]
    pub async fn move_to(this: &FileHandle, dir: &DirHandle, name: &str) -> Result<JsValue, JsValue>;

    pub type Writable;
    #[wasm_bindgen(method, catch)]
    pub async fn write(this: &Writable, data: &Uint8Array) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(method, catch)]
    pub async fn close(this: &Writable) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(method, catch)]
    pub async fn abort(this: &Writable) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(method, catch, js_name = createSyncAccessHandle)]
    pub async fn create_sync_access_handle(this: &FileHandle) -> Result<JsValue, JsValue>;
    pub type SyncFile;
    #[wasm_bindgen(method, catch, js_name = write)]
    pub fn write_sync(this: &SyncFile, data: &[u8]) -> Result<f64, JsValue>;
    #[wasm_bindgen(method, catch, js_name = truncate)]
    pub fn truncate(this: &SyncFile, size: f64) -> Result<(), JsValue>;
    #[wasm_bindgen(method, js_name = close)]
    pub fn close_sync(this: &SyncFile);

    /// Chrome's; others have none.
    pub type FileSystemObserver;
    #[wasm_bindgen(constructor, catch)]
    pub fn new(callback: &js_sys::Function) -> Result<FileSystemObserver, JsValue>;
    #[wasm_bindgen(method, catch)]
    pub async fn observe(this: &FileSystemObserver, handle: &DirHandle, options: &JsValue) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(catch, js_name = showDirectoryPicker)]
    pub async fn show_directory_picker(options: &JsValue) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(js_name = Element)]
    pub type PageElement;
    #[wasm_bindgen(method, catch, js_name = requestFullscreen)]
    pub async fn request_fullscreen(this: &PageElement, options: &JsValue) -> Result<JsValue, JsValue>;
    type Keyboard;
    #[wasm_bindgen(method)]
    fn lock(this: &Keyboard) -> js_sys::Promise;
    #[wasm_bindgen(method)]
    fn unlock(this: &Keyboard);

    pub type Pixels;
    #[wasm_bindgen(constructor, catch, js_class = "ImageData")]
    pub fn new(data: &js_sys::Uint8ClampedArray, width: u32, height: u32) -> Result<Pixels, JsValue>;

    #[wasm_bindgen(js_namespace = performance, js_name = now)]
    pub fn performance_now() -> f64;
    #[wasm_bindgen(js_name = setTimeout)]
    pub fn set_timeout(f: &js_sys::Function, ms: f64) -> JsValue;
    #[wasm_bindgen(js_name = setInterval)]
    pub fn set_interval(f: &js_sys::Function, ms: f64) -> JsValue;
    #[wasm_bindgen(js_name = clearInterval)]
    pub fn clear_interval(id: &JsValue);
    #[wasm_bindgen(js_namespace = crypto, js_name = getRandomValues)]
    fn random(b: &Uint8Array) -> Uint8Array;
}

pub fn object(fields: &[(&str, JsValue)]) -> JsValue { let o = Object::new(); for (k, v) in fields { Reflect::set(&o, &(*k).into(), v).ok(); } o.into() }
pub fn get(o: &JsValue, key: &str) -> JsValue { Reflect::get(o, &key.into()).unwrap_or(JsValue::UNDEFINED) }
pub fn global(key: &str) -> JsValue { get(&js_sys::global(), key) }
pub fn create() -> JsValue { object(&[("create", true.into())]) }
pub fn readwrite() -> JsValue { object(&[("mode", "readwrite".into()), ("id", "ure".into())]) }
pub fn random_id() -> String { let b = Uint8Array::new_with_length(16); random(&b); b.to_vec().iter().map(|b| format!("{b:02x}")).collect() }
pub fn describe(e: &JsValue) -> String { let (n, m) = (get(e, "name").as_string().unwrap_or_default(), get(e, "message").as_string().unwrap_or_else(|| format!("{e:?}"))); if n.is_empty() || n == "Error" { m } else { format!("{n}: {m}") } }
pub fn io_error(e: JsValue) -> Error { Error::new(Code::EIO, describe(&e)) }
/// The Keyboard Lock API, which only Chromium browsers have.
fn keyboard() -> Option<Keyboard> { let k = get(&global("navigator"), "keyboard"); (!get(&k, "lock").is_undefined()).then(|| k.unchecked_into()) }
/// Asks for keys that the browser or the system would keep. Takes effect in full screen.
pub fn lock_keyboard() -> Option<js_sys::Promise> { keyboard().map(|k| k.lock()) }
pub fn unlock_keyboard() { if let Some(k) = keyboard() { k.unlock(); } }
pub fn jspi() -> bool { !get(&global("WebAssembly"), "Suspending").is_undefined() }
/// The browser's name and version, such as "Chrome 158".
pub fn browser() -> String {
    let agent = get(&global("navigator"), "userAgent").as_string().unwrap_or_default();
    // Others name Chrome and Safari as well, so theirs come first.
    [("Edg/", "Edge"), ("OPR/", "Opera"), ("Firefox/", "Firefox"), ("Chrome/", "Chrome"), ("Version/", "Safari")].iter()
        .find_map(|(mark, name)| Some(format!("{name} {}", agent.split_once(mark)?.1.split(['.', ' ']).next()?))).unwrap_or("a browser".into())
}
/// The browser's time zone by its name in the IANA database.
pub fn time_zone() -> Option<String> { get(&js_sys::Intl::DateTimeFormat::default().resolved_options().into(), "timeZone").as_string() }
pub fn isolated() -> bool { global("crossOriginIsolated").is_truthy() && !global("SharedArrayBuffer").is_undefined() }

/// Runs a closure once after a delay. The closure frees itself.
/// Waits this long.
pub async fn sleep(ms: f64) { let p = js_sys::Promise::new(&mut |ok, _| { set_timeout(&ok, ms); }); wasm_bindgen_futures::JsFuture::from(p).await.ok(); }
pub fn after(ms: f64, f: impl FnOnce() + 'static) { set_timeout(Closure::once_into_js(f).unchecked_ref(), ms); }

pub struct BrowserClock;
impl vfs::Clock for BrowserClock {
    fn now_ms(&self) -> f64 { js_sys::Date::now() }
    fn steady_ms(&self) -> f64 { get(&global("performance"), "timeOrigin").as_f64().unwrap_or(0.0) + performance_now() }
    fn after(&self, ms: f64, f: futures::future::LocalBoxFuture<'static, ()>) { after(ms, move || wasm_bindgen_futures::spawn_local(f)); }
}
