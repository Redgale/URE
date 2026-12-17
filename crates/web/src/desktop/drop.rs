//! Dragging: files from the computer, and files between windows, the desktop and folders.
//! Any element can take files by naming a folder in `data-drop`, or a program or shortcut in `data-run`.
use super::{Desktop, info::join, launch, ops::{self, Conflicts, Progress}};
use crate::{dom, js::{self, DirHandle, FileHandle}};
use futures::future::LocalBoxFuture;
use js_sys::{Array, Function, Promise, Reflect};
use shelf::{grid::Place, trash};
use std::rc::Rc;
use usi::{OpenFlags, Req, Result};
use vfs::path::dirname;
use wasm_bindgen::{JsCast, JsValue, prelude::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{DataTransfer, DragEvent, Element, Event};

/// Files being dragged inside URE, and the desktop place where that started.
pub struct Drag { paths: Vec<String>, from: Option<Place>, /** Only ever copied, like entries of the menu. */ copy: bool }
enum To { Folder(String), Program(String) }

impl Desktop {
    pub fn drag(&self, paths: Vec<String>, from: Option<Place>) { *self.dragging.borrow_mut() = Some(Drag { paths, from, copy: false }); }
    pub fn drag_copy(&self, path: String) { *self.dragging.borrow_mut() = Some(Drag { paths: vec![path], from: None, copy: true }); }
    pub fn drag_over(&self) { self.dragging.borrow_mut().take(); mark(None); }
}
fn mark(e: Option<&Element>) {
    let same = |o: &Element| Some(o) == e;
    let l = dom::doc().query_selector_all(".drop-target").expect("a valid selector");
    for i in 0..l.length() { if let Some(o) = l.get(i).and_then(|o| o.dyn_into::<Element>().ok()) && !same(&o) { o.class_list().remove_1("drop-target").ok(); } }
    if let Some(e) = e { e.class_list().add_1("drop-target").ok(); }
}
/// What is under the mouse. Things cannot be dropped on themselves, so what is behind them counts.
fn target(d: &Desktop, e: &DragEvent) -> Option<(Element, To)> {
    let drag = d.dragging.borrow();
    let own = |p: &str| drag.as_ref().is_some_and(|d| d.paths.iter().any(|x| x == p));
    let mut at = e.target()?.dyn_into::<Element>().ok();
    while let Some(t) = at.and_then(|a| a.closest("[data-drop], [data-run]").ok().flatten()) {
        if let Some(p) = t.get_attribute("data-drop") { if !own(&p) { return Some((t, To::Folder(p))); } }
        // Files from outside have no path that a program could be given.
        else if let Some(p) = t.get_attribute("data-run") && drag.is_some() && !own(&p) { return Some((t, To::Program(p))); }
        at = t.parent_element();
    }
    None
}
pub fn listen(d: &Rc<Desktop>) {
    let has_files = |t: &DataTransfer| t.types().includes(&"Files".into(), 0);
    { let d2 = d.clone(); d.scope.on(&dom::window(), "dragover", move |e: DragEvent| {
        // Without this the browser would leave the page for a dropped file.
        e.prevent_default();
        let Some(t) = e.data_transfer() else { return };
        let (inside, only_copy) = d2.dragging.borrow().as_ref().map_or((false, false), |d| (true, d.copy));
        let to = if inside || has_files(&t) { target(&d2, &e) } else { None };
        t.set_drop_effect(match &to { None => "none", Some((_, To::Program(_))) => "copy", Some((_, To::Folder(f))) => if !inside || only_copy || (e.ctrl_key() && f != FILES) { "copy" } else { "move" } });
        mark(to.as_ref().map(|t| &t.0));
    }); }
    d.scope.on(&dom::window(), "dragleave", |e: DragEvent| if e.related_target().is_none() { mark(None) });
    let d2 = d.clone();
    d.scope.on(&dom::window(), "drop", move |e: DragEvent| {
        e.prevent_default();
        mark(None);
        let to = target(&d2, &e);
        let drag = d2.dragging.borrow_mut().take();
        let (Some((element, to)), Some(t)) = (to, e.data_transfer()) else { return };
        let on_desk = element.class_list().contains("desk").then(|| d2.desk().view.cell(e.client_x() as f64, e.client_y() as f64));
        let (d, copy) = (d2.clone(), e.ctrl_key() || drag.as_ref().is_some_and(|d| d.copy));
        match (drag, to) {
            (Some(drag), To::Program(p)) => spawn_local(async move { launch::run_with(&d, &p, drag.paths).await }),
            (Some(drag), To::Folder(f)) if f == FILES && !drag.copy => spawn_local(async move { ops::to_trash(&d, drag.paths).await }),
            (Some(drag), To::Folder(f)) => {
                let here: Vec<String> = drag.paths.iter().filter(|p| dirname(p) == f).map(|p| vfs::path::basename(p).to_string()).collect();
                if let (Some(at), Some(from), false) = (on_desk, drag.from, copy) { d.desk().view.move_by(&here, (at.0 - from.0, at.1 - from.1)); return; }
                spawn_local(async move { let names = ops::transfer(&d, drag.paths, &f, copy).await; d.dropped(names, on_desk); });
            }
            (None, To::Folder(f)) if f != FILES => { let found = from_outside(&t); spawn_local(async move { let names = import(&d, found, &f).await; d.dropped(names, on_desk); }); }
            _ => {}
        }
    });
}
const FILES: &str = "/home/user/.local/share/Trash/files";
impl Desktop { fn dropped(&self, names: Vec<String>, at: Option<Place>) { if let Some(at) = at && !names.is_empty() { self.desk().view.place(&names, at); self.files_changed(); } } }

// ---- Files from the computer ----

/// One dropped thing. Browsers offer them in three ways: as handles (Chrome), as entries (others), or only as files.
enum Node { Handle(JsValue), Entry(JsValue), File(web_sys::File) }
type Found = LocalBoxFuture<'static, Vec<Node>>;
/// Must be called during the event; afterwards the browser hides the files.
fn from_outside(t: &DataTransfer) -> Found {
    let items = t.items();
    let mut waiting: Vec<LocalBoxFuture<'static, Option<Node>>> = vec![];
    for i in 0..items.length() {
        let Some(item) = items.get(i).filter(|i| i.kind() == "file") else { continue };
        let call = |name: &str| js::get(&item, name).dyn_into::<Function>().ok().and_then(|f| f.call0(&item).ok()).filter(|v| v.is_truthy());
        let file = item.get_as_file().ok().flatten().map(Node::File);
        let entry = call("webkitGetAsEntry").map(Node::Entry);
        match call("getAsFileSystemHandle") {
            Some(p) => waiting.push(Box::pin(async move { match JsFuture::from(p.unchecked_into::<Promise>()).await { Ok(h) if h.is_truthy() => Some(Node::Handle(h)), _ => entry.or(file) } })),
            None => waiting.push(Box::pin(async move { entry.or(file) })),
        }
    }
    Box::pin(async move { futures::future::join_all(waiting).await.into_iter().flatten().collect() })
}
/// Calls a method of an entry that answers through callbacks.
async fn answer(o: &JsValue, method: &str) -> std::result::Result<JsValue, JsValue> { let f: Function = js::get(o, method).unchecked_into(); JsFuture::from(Promise::new(&mut |ok, fail| { f.call2(o, &ok, &fail).ok(); })).await }
impl Node {
    fn name(&self) -> String { match self { Node::File(f) => f.name(), Node::Handle(o) | Node::Entry(o) => js::get(o, "name").as_string().unwrap_or_default() } }
    fn is_dir(&self) -> bool { match self { Node::File(_) => false, Node::Handle(h) => js::get(h, "kind").as_string().as_deref() == Some("directory"), Node::Entry(e) => js::get(e, "isDirectory").is_truthy() } }
    async fn file(&self) -> Result<web_sys::File> {
        Ok(match self { Node::File(f) => f.clone(), Node::Handle(h) => h.unchecked_ref::<FileHandle>().get_file().await.map_err(js::io_error)?.unchecked_into(), Node::Entry(e) => answer(e, "file").await.map_err(js::io_error)?.unchecked_into() })
    }
    async fn children(&self) -> Result<Vec<Node>> {
        let mut out = vec![];
        match self {
            Node::File(_) => {}
            Node::Handle(h) => { let it = h.unchecked_ref::<DirHandle>().entries(); loop { let n = JsFuture::from(it.next().map_err(js::io_error)?).await.map_err(js::io_error)?; if js::get(&n, "done").is_truthy() { break; } out.push(Node::Handle(js::get(&n, "value").unchecked_into::<Array>().get(1))); } }
            Node::Entry(e) => {
                let reader = js::get(e, "createReader").unchecked_into::<Function>().call0(e).map_err(js::io_error)?;
                // Each call gives some of them, and an empty list at the end.
                loop { let l: Array = answer(&reader, "readEntries").await.map_err(js::io_error)?.unchecked_into(); if l.length() == 0 { break; } out.extend(l.iter().map(Node::Entry)); }
            }
        }
        Ok(out)
    }
}
/// Writes a file from the computer without holding all of it in memory.
pub async fn write_file(d: &Desktop, f: &web_sys::File, to: &str, p: &Progress) -> Result<()> {
    let c = &d.client;
    let fd = c.open(to, OpenFlags { write: true, create: true, truncate: true, ..Default::default() }).await?;
    let (size, mut at) = (f.size(), 0.0);
    let r = async {
        while at < size {
            let end = (at + usi::MAX_IO as f64).min(size);
            p.say(&format!("Copying {} ({} of {})…", f.name(), dom::size_text(at as u64), dom::size_text(size as u64)))?;
            let part = f.slice_with_f64_and_f64(at, end).map_err(js::io_error)?;
            let data = js_sys::Uint8Array::new(&JsFuture::from(part.array_buffer()).await.map_err(js::io_error)?).to_vec();
            c.call(Req::Write { fd, data, at: None }).await?;
            at = end;
        }
        Ok(())
    }.await;
    c.call(Req::Close { fd }).await.ok();
    if r.is_err() { c.call(Req::Unlink { at: to.into() }).await.ok(); }
    r
}
fn write_tree<'a>(d: &'a Desktop, n: Node, to: String, p: &'a Progress) -> LocalBoxFuture<'a, Result<()>> {
    Box::pin(async move {
        if !n.is_dir() { return write_file(d, &n.file().await?, &to, p).await; }
        match d.client.call(Req::Mkdir { at: to.as_str().into() }).await { Err(e) if e.code != usi::Code::EEXIST => return Err(e), _ => {} }
        for c in n.children().await? { let to = join(&to, &c.name()); write_tree(d, c, to, p).await?; }
        Ok(())
    })
}
async fn import(d: &Desktop, found: Found, dir: &str) -> Vec<String> {
    let (nodes, p) = (found.await, Progress::new(d, "Copying from the computer…"));
    let (asks, mut out) = (Conflicts::new(nodes.len()), vec![]);
    for n in nodes {
        let name = n.name();
        let Some(to) = asks.settle(d, dir, &name, n.is_dir()).await else { continue };
        match write_tree(d, n, to.clone(), &p).await {
            Ok(()) => out.push(vfs::path::basename(&to).to_string()),
            Err(e) if e.code == usi::Code::ECANCELED => break,
            Err(e) => d.notify(&format!("Copying “{name}” failed: {e}"), true),
        }
    }
    d.files_changed();
    out
}
/// Files pasted from the computer or chosen in its dialog.
pub async fn import_files(d: &Desktop, files: Vec<web_sys::File>, dir: &str) -> Vec<String> { import(d, Box::pin(async move { files.into_iter().map(Node::File).collect() }), dir).await }
/// Lets the user choose files of the computer.
pub fn choose_files(d: &Rc<Desktop>, dir: String) {
    let i: web_sys::HtmlInputElement = dom::Build::attr(dom::Build::attr(dom::el("input", ""), "type", "file"), "multiple", "").unchecked_into();
    let (d, j) = (d.clone(), i.clone());
    let f = Closure::once_into_js(move |_: Event| { let Some(l) = j.files() else { return }; let files = (0..l.length()).filter_map(|i| l.get(i)).collect(); spawn_local(async move { import_files(&d, files, &dir).await; }); });
    Reflect::set(&i, &"onchange".into(), &f).ok();
    i.click();
}
const _: () = assert!(FILES.len() == trash::DIR.len() + "/files".len());
