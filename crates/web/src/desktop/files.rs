//! File explorer.
use super::{Desktop, editor, term, wm::Win};
use crate::{archive, dom::{self, Build, button, el, icon, set_class}, js};
use std::{cell::{Cell, RefCell}, rc::Rc};
use usi::{At, DirEntry, NodeKind, Req, Result, Signal, Stat};
use vfs::path::{basename, dirname};
use wasm_bindgen::{JsCast, prelude::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{DragEvent, Event, FileList, HtmlElement, HtmlInputElement, KeyboardEvent};

struct Files {
    desk: Rc<Desktop>, win: Rc<Win>, path: RefCell<String>, history: RefCell<Vec<String>>, entries: RefCell<Vec<(DirEntry, Option<Stat>)>>, selected: RefCell<Option<String>>,
    address: HtmlInputElement, list: HtmlElement, status: HtmlElement, back: HtmlElement, actions: Vec<HtmlElement>, rows: dom::Scope, loading: Cell<bool>,
}
fn join(dir: &str, name: &str) -> String { if dir == "/" { format!("/{name}") } else { format!("{dir}/{name}") } }

fn name_ends(path: &str, extension: &str) -> bool { path.to_lowercase().ends_with(extension) }

pub fn open(desk: &Rc<Desktop>, path: &str) {
    let win = desk.wm.open("files", "Files", (680.0, 440.0));
    let tool = |i: &str, label: &str| button("tool", "").attr("aria-label", label).attr("title", label).with(&[&icon(i)]);
    let (back, up, refresh) = (tool("back", "Back"), tool("up", "Parent folder"), tool("refresh", "Refresh"));
    let address: HtmlInputElement = el("input", "address").attr("type", "text").attr("aria-label", "Folder path").attr("spellcheck", "false").unchecked_into();
    let (new_folder, new_file, import, terminal) = (button("", "New folder"), button("", "New file"), button("", "Import"), button("", "Terminal here"));
    let (rename, export, delete) = (button("", "Rename"), button("", "Export"), button("", "Delete"));
    let list = el("div", "file-list").attr("role", "listbox").attr("aria-label", "Files").attr("tabindex", "0");
    let status = el("div", "status").attr("role", "status");
    win.body.clone().with(&[&el("div", "toolbar").with(&[&back, &up, &refresh, &address]), &el("div", "toolbar").with(&[&new_folder, &new_file, &import, &terminal, &el("span", "gap"), &rename, &export, &delete]), &list, &status]);
    let f = Rc::new(Files { desk: desk.clone(), win: win.clone(), path: RefCell::new(String::new()), history: RefCell::default(), entries: RefCell::default(), selected: RefCell::default(), address, list, status, back: back.clone(), actions: vec![rename.clone(), export.clone(), delete.clone()], rows: dom::Scope::default(), loading: Cell::default() });
    let on = |e: &HtmlElement, g: fn(Rc<Files>)| { let f = Rc::downgrade(&f); win.scope.click(e, move || if let Some(f) = f.upgrade() { g(f) }); };
    on(&back, |f| { let p = f.history.borrow_mut().pop(); if let Some(p) = p { f.show(p); } });
    on(&up, |f| { let p = dirname(&f.path.borrow()).to_string(); f.go(p); });
    on(&refresh, |f| f.reload());
    on(&new_folder, |f| f.ask_name("New folder", "Name", "", "Create", |f, p| async move { f.desk.client.call(Req::Mkdir { at: p.as_str().into() }).await.map(|_| ()) }));
    on(&new_file, |f| f.ask_name("New file", "Name", "", "Create", |f, p| async move { let fd = f.desk.client.open(&p, usi::OpenFlags { write: true, create: true, exclusive: true, ..Default::default() }).await?; f.desk.client.call(Req::Close { fd }).await.map(|_| ()) }));
    on(&terminal, |f| term::open(&f.desk, &f.path.borrow(), None));
    on(&import, |f| f.pick_import());
    on(&rename, |f| f.rename());
    on(&export, |f| f.export());
    on(&delete, |f| f.delete());
    { let g = Rc::downgrade(&f); win.scope.on(&f.address, "keydown", move |e: KeyboardEvent| if e.key() == "Enter" && let Some(f) = g.upgrade() { f.go(f.address.value()) }); }
    { let g = Rc::downgrade(&f); win.scope.on(&f.list, "keydown", move |e: KeyboardEvent| if let Some(f) = g.upgrade() && f.key(&e.key()) { e.prevent_default(); }); }
    { let g = f.list.clone(); win.scope.on(&f.list, "dragover", move |e: DragEvent| { e.prevent_default(); e.stop_propagation(); set_class(&g, "drop", true); }); }
    { let g = f.list.clone(); win.scope.on(&f.list, "dragleave", move |_: Event| set_class(&g, "drop", false)); }
    { let g = Rc::downgrade(&f); win.scope.on(&f.list, "drop", move |e: DragEvent| { e.prevent_default(); e.stop_propagation(); if let Some(f) = g.upgrade() { set_class(&f.list, "drop", false); if let Some(l) = e.data_transfer().and_then(|d| d.files()) { f.import(l); } } }); }
    // Files change through other programs and outside URE, so the visible folder is read again regularly.
    let g = Rc::downgrade(&f);
    win.keep(desk.every(2500.0, move || if let Some(f) = g.upgrade() && f.win.visible() { f.reload() }));
    win.focus_on(&f.list);
    f.show(path.into());
    win.keep(f);
}

impl Files {
    fn go(self: &Rc<Self>, to: String) { let was = self.path.borrow().clone(); if was != to { self.history.borrow_mut().push(was); } self.show(to); }
    fn show(self: &Rc<Self>, to: String) {
        let to = match vfs::path::normalize(&to) { Ok(p) => p, Err(e) => { self.fail("Open", &e); return } };
        self.address.set_value(&to); self.win.set_title(&if to == "/" { "Files".into() } else { format!("{} — Files", basename(&to)) });
        *self.path.borrow_mut() = to; *self.selected.borrow_mut() = None; self.loading.set(false);
        self.reload();
    }
    fn reload(self: &Rc<Self>) {
        if self.loading.replace(true) { return; }
        let f = self.clone();
        spawn_local(async move {
            let path = f.path.borrow().clone();
            let r = f.read(&path).await;
            if *f.path.borrow() != path { return; } // moved on meanwhile
            f.loading.set(false);
            match r {
                Ok(e) => { let same = *f.entries.borrow() == e && f.list.has_child_nodes(); *f.entries.borrow_mut() = e; if !same { f.draw(); } f.summary(); }
                Err(e) => { f.entries.borrow_mut().clear(); f.draw(); f.status.set_text_content(Some(&format!("{e}"))); }
            }
            set_class(&f.back, "off", f.history.borrow().is_empty());
        });
    }
    async fn read(&self, path: &str) -> Result<Vec<(DirEntry, Option<Stat>)>> {
        let mut l = self.desk.client.list(path).await?;
        l.sort_by_key(|e| (e.kind == NodeKind::File, e.name.to_lowercase(), e.name.clone()));
        let stats = futures::future::join_all(l.iter().map(|e| { let p = join(path, &e.name); async move { if e.kind == NodeKind::Dir { return None; } self.desk.client.call(Req::Stat { at: p.as_str().into() }).await.and_then(usi::Val::stat).ok() } })).await;
        Ok(l.into_iter().zip(stats).collect())
    }
    fn summary(&self) { let e = self.entries.borrow(); let bytes: u64 = e.iter().filter_map(|e| e.1.map(|s| s.size)).sum(); self.status.set_text_content(Some(&format!("{} item{}, {}", e.len(), if e.len() == 1 { "" } else { "s" }, dom::size_text(bytes)))); }
    fn draw(self: &Rc<Self>) {
        let top = self.list.scroll_top();
        self.rows.clear();
        dom::empty(&self.list);
        if self.entries.borrow().is_empty() { self.list.append_child(&el("p", "nothing").text("This folder is empty.")).ok(); }
        for (e, s) in self.entries.borrow().iter() {
            let dir = e.kind == NodeKind::Dir;
            let row = el("div", "file").attr("role", "option").attr("data-name", &e.name).with(&[&icon(if dir { "folder" } else { "file" }), &el("span", "name").text(&e.name), &el("span", "size").text(&s.map(|s| dom::size_text(s.size)).unwrap_or_default()), &el("span", "time").text(&s.map(|s| dom::time_text(s.mtime_ms)).unwrap_or_default())]);
            let (f, n) = (Rc::downgrade(self), e.name.clone());
            self.rows.click(&row, move || if let Some(f) = f.upgrade() { f.select(Some(n.clone())) });
            let (f, n) = (Rc::downgrade(self), e.name.clone());
            self.rows.on(&row, "dblclick", move |_: Event| if let Some(f) = f.upgrade() { f.activate(&n) });
            self.list.append_child(&row).ok();
        }
        let keep = self.selected.borrow().clone().filter(|n| self.entries.borrow().iter().any(|e| e.0.name == *n));
        self.select(keep);
        self.list.set_scroll_top(top);
    }
    fn select(&self, name: Option<String>) {
        for e in self.actions.iter() { if name.is_none() { e.set_attribute("disabled", "").ok(); } else { e.remove_attribute("disabled").ok(); } }
        let mut c = self.list.first_element_child();
        while let Some(e) = c { let on = name.is_some() && e.get_attribute("data-name") == name; e.set_attribute("aria-selected", if on { "true" } else { "false" }).ok(); if on { let o = web_sys::ScrollIntoViewOptions::new(); o.set_block(web_sys::ScrollLogicalPosition::Nearest); e.scroll_into_view_with_scroll_into_view_options(&o); } c = e.next_element_sibling(); }
        *self.selected.borrow_mut() = name;
    }
    fn key(self: &Rc<Self>, key: &str) -> bool {
        let names: Vec<String> = self.entries.borrow().iter().map(|e| e.0.name.clone()).collect();
        let at = self.selected.borrow().as_ref().and_then(|s| names.iter().position(|n| n == s));
        let last = names.len().saturating_sub(1);
        match key {
            "ArrowDown" => self.select(names.get(at.map_or(0, |i| (i + 1).min(last))).cloned()), "ArrowUp" => self.select(names.get(at.map_or(last, |i| i.saturating_sub(1))).cloned()),
            "Home" => self.select(names.first().cloned()), "End" => self.select(names.last().cloned()),
            "Enter" => if let Some(i) = at { self.activate(&names[i]) }, "Backspace" => { let p = dirname(&self.path.borrow()).to_string(); self.go(p) }
            "Delete" => self.delete(), "F2" => self.rename(), "F5" => self.reload(), _ => return false,
        }
        true
    }
    fn fail(&self, what: &str, e: &usi::Error) { self.desk.notify(&format!("{what} failed: {e}"), true); }
    fn activate(self: &Rc<Self>, name: &str) {
        let Some(kind) = self.entries.borrow().iter().find(|e| e.0.name == name).map(|e| e.0.kind) else { return };
        let path = join(&self.path.borrow(), name);
        if kind == NodeKind::Dir { return self.go(path); }
        let f = self.clone();
        spawn_local(async move {
            if name_ends(&path, ".urepkg") { return f.install(path).await; }
            // Programs run in a terminal; everything else opens as text.
            let head = async { let fd = f.desk.client.open(&path, usi::OpenFlags { read: true, ..Default::default() }).await?; let r = f.desk.client.call(Req::Read { fd, len: 16, at: None }).await; f.desk.client.call(Req::Close { fd }).await.ok(); r?.data() }.await;
            match head { Ok(h) if h.starts_with(b"\0asm") || h.starts_with(b"#!") => term::open(&f.desk, &f.path.borrow(), Some(vec![path])), Ok(_) => editor::open(&f.desk, &path), Err(e) => f.fail("Open", &e) }
        });
    }
    /// Shows what a package is, then lets `pkg` install it where its progress can be seen.
    async fn install(&self, path: String) {
        let m = match self.desk.client.read_file(&path).await { Ok(b) => pkg::read_manifest(std::io::Cursor::new(b)), Err(e) => Err(e.to_string()) };
        let m = match m { Ok(m) => m, Err(e) => return self.desk.notify(&format!("{} cannot be installed: {e}", basename(&path)), true) };
        let text = |t: &str| el("p", "").text(t);
        let content = [text(&m.description), text(&format!("{} {}, {} files. Licence: {}.", m.name, m.version, m.files.len(), m.license)), text("Nobody has reviewed this package. Its programs can read and change your files in this URE folder, so install it only if you trust where it came from.")];
        if dom::dialog(&format!("Install {}?", m.title), &content.each_ref(), &["Cancel", "Install"]).await == Some(1) { term::open(&self.desk, "/", Some(["/system/bin/pkg", "install", &path].map(String::from).into())); }
    }
    fn chosen(&self) -> Option<String> { self.selected.borrow().as_ref().map(|n| join(&self.path.borrow(), n)) }
    /// Asks for a name in this folder and does something with the resulting path.
    fn ask_name<F: Future<Output = Result<()>> + 'static>(self: Rc<Self>, title: &'static str, label: &'static str, initial: &str, action: &'static str, then: impl FnOnce(Rc<Files>, String) -> F + 'static) {
        let initial = initial.to_string();
        spawn_local(async move {
            let Some(name) = dom::ask(title, label, &initial, action).await else { return };
            if name.contains('/') || name == "." || name == ".." { self.desk.notify("A name cannot contain “/” or be “.” or “..”.", true); return; }
            let path = join(&self.path.borrow(), &name);
            match then(self.clone(), path).await { Ok(()) => *self.selected.borrow_mut() = Some(name), Err(e) => self.fail(title, &e) }
            self.reload();
        });
    }
    fn rename(self: &Rc<Self>) {
        let Some(from) = self.chosen() else { return };
        self.clone().ask_name("Rename", "New name", basename(&from), "Rename", { let from = from.clone(); |f, to| async move {
            if from == to { return Ok(()); }
            if f.desk.client.call(Req::Stat { at: to.as_str().into() }).await.is_ok() && !dom::confirm("Replace file?", &format!("“{}” already exists here.", basename(&to)), "Replace").await { return Ok(()); }
            f.desk.client.call(Req::Rename { from: from.as_str().into(), to: to.as_str().into() }).await.map(|_| ())
        } });
    }
    fn delete(self: &Rc<Self>) {
        let Some(path) = self.chosen() else { return };
        let f = self.clone();
        spawn_local(async move {
            let dir = f.entries.borrow().iter().any(|e| e.0.name == basename(&path) && e.0.kind == NodeKind::Dir);
            if !dom::confirm("Delete?", &format!("“{}”{} will be removed from your folder. This cannot be undone.", basename(&path), if dir { " and everything in it" } else { "" }), "Delete").await { return; }
            if let Err(e) = remove(&f.desk, path, dir).await { f.fail("Delete", &e); }
            f.reload();
        });
    }
    fn export(self: &Rc<Self>) {
        let Some(path) = self.chosen() else { return };
        let f = self.clone();
        spawn_local(async move {
            let dir = f.entries.borrow().iter().any(|e| e.0.name == basename(&path) && e.0.kind == NodeKind::Dir);
            let r = if dir { archive::export(&f.desk.client, &path).await } else { f.desk.client.read_file(&path).await };
            match r { Ok(b) => dom::download(&if dir { format!("{}.zip", basename(&path)) } else { basename(&path).into() }, &b), Err(e) => f.fail("Export", &e) }
        });
    }
    fn pick_import(self: Rc<Self>) {
        let i: HtmlInputElement = el("input", "").attr("type", "file").attr("multiple", "").unchecked_into();
        let (f, j) = (self, i.clone());
        let c = Closure::once_into_js(move || if let Some(l) = j.files() { f.import(l) });
        i.set_onchange(Some(c.unchecked_ref()));
        i.click();
    }
    fn import(self: &Rc<Self>, l: FileList) {
        let f = self.clone();
        spawn_local(async move {
            let dir = f.path.borrow().clone();
            for i in 0..l.length() {
                let Some(file) = l.get(i) else { continue };
                let to = join(&dir, &file.name());
                if f.desk.client.call(Req::Stat { at: to.as_str().into() }).await.is_ok() && !dom::confirm("Replace file?", &format!("“{}” already exists here.", file.name()), "Replace").await { continue; }
                f.status.set_text_content(Some(&format!("Importing {}…", file.name())));
                let r = match JsFuture::from(file.array_buffer()).await { Ok(b) => f.desk.client.write_file(&to, &js_sys::Uint8Array::new(&b).to_vec()).await, Err(e) => Err(js::io_error(e)) };
                if let Err(e) = r { f.fail(&format!("Importing {}", file.name()), &e); }
            }
            f.reload();
        });
    }
}
/// Folders are removed by the system's own `rm -r`, with access to nothing but the folder that contains them.
async fn remove(desk: &Rc<Desktop>, path: String, dir: bool) -> Result<()> {
    if !dir { return desk.client.call(Req::Unlink { at: At::from(path.as_str()) }).await.map(|_| ()); }
    let s = desk.run(vec!["/system/bin/rm".into(), "-r".into(), "--".into(), path.clone()], vec![usi::Grant::rw(dirname(&path)), usi::Grant::ro("/system")]).await?;
    if s.0.code == 0 { Ok(()) } else { Err(usi::Error::new(usi::Code::EIO, if s.1.is_empty() { s.0.signal.map_or("rm failed", Signal::name).to_string() } else { s.1 })) }
}
