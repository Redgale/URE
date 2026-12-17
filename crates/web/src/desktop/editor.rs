//! Plain text editor.
use super::Desktop;
use crate::dom::{self, Build, button, el};
use std::{cell::{Cell, RefCell}, rc::Rc};
use usi::Req;
use vfs::path::basename;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{Event, HtmlTextAreaElement, KeyboardEvent};

const LIMIT: u64 = 8 << 20;
struct Editor { desk: Rc<Desktop>, win: Rc<super::wm::Win>, /** Empty until a new text is saved for the first time. */ path: RefCell<String>, saved: RefCell<String>, mtime: Cell<f64>, text: HtmlTextAreaElement, status: web_sys::HtmlElement, /** The file uses CRLF line ends, which a text area cannot hold. */ crlf: Cell<bool> }

pub fn open(desk: &Rc<Desktop>, path: &str) {
    let (desk, path) = (desk.clone(), path.to_string());
    spawn_local(async move {
        let loaded = async {
            let s = desk.client.call(Req::Stat { at: path.as_str().into() }).await?.stat()?;
            if s.size > LIMIT { return Err(usi::Error::new(usi::Code::EFBIG, format!("{} is too large for the text editor", dom::size_text(s.size)))); }
            let b = desk.client.read_file(&path).await?;
            // Editing anything else as text would damage it.
            let t = String::from_utf8(b).ok().filter(|t| !t.contains('\0')).ok_or(usi::Error::new(usi::Code::ENOTSUP, "this is not a UTF-8 text file"))?;
            Ok((s.mtime_ms, t))
        }.await;
        match loaded { Ok((m, t)) => show(desk, path, m, t), Err(e) => desk.notify(&format!("{}: {e}", basename(&path)), true) }
    });
}
/// A new text without a file.
pub fn open_new(desk: &Rc<Desktop>) { show(desk.clone(), String::new(), 0.0, String::new()); }
fn title_of(path: &str) -> &str { if path.is_empty() { "New text" } else { basename(path) } }
fn show(desk: Rc<Desktop>, path: String, mtime: f64, content: String) {
    let win = desk.wm.open("editor", title_of(&path), (640.0, 460.0));
    let text: HtmlTextAreaElement = el("textarea", "editor").attr("aria-label", &format!("Contents of {}", title_of(&path))).attr("spellcheck", "false").attr("wrap", "off").unchecked_into();
    let crlf = content.contains("\r\n");
    let content = if crlf { content.replace("\r\n", "\n") } else { content };
    text.set_value(&content);
    let save = button("", "Save");
    let status = el("span", "status").attr("role", "status").text(&path);
    win.body.clone().with(&[&el("div", "toolbar").with(&[&save, &status]), &text]);
    let e = Rc::new(Editor { desk, win: win.clone(), path: RefCell::new(path), saved: RefCell::new(content), mtime: Cell::new(mtime), text, status, crlf: Cell::new(crlf) });
    { let w = Rc::downgrade(&e); win.scope.click(&save, move || if let Some(e) = w.upgrade() { spawn_local(async move { e.save().await; }) }); }
    { let w = Rc::downgrade(&e); win.scope.on(&e.text, "input", move |_: Event| if let Some(e) = w.upgrade() { e.title() }); }
    { let w = Rc::downgrade(&e); win.scope.on(&win.body, "keydown", move |k: KeyboardEvent| if (k.ctrl_key() || k.meta_key()) && k.key().eq_ignore_ascii_case("s") { k.prevent_default(); if let Some(e) = w.upgrade() { spawn_local(async move { e.save().await; }) } }); }
    { let w = Rc::downgrade(&e); win.guard(move || { let Some(e) = w.upgrade() else { return true }; if !e.dirty() { return true; }
        spawn_local(async move { match dom::dialog("Save changes?", &[&el("p", "").text(&format!("“{}” has changes that are not saved.", title_of(&e.path.borrow())))], &["Cancel", "Discard", "Save"]).await { Some(1) => e.win.close_now(), Some(2) => if e.save().await { e.win.close_now() }, _ => {} } });
        false }); }
    win.focus_on(&e.text);
    win.keep(e);
}
impl Editor {
    fn dirty(&self) -> bool { self.text.value() != *self.saved.borrow() }
    fn title(&self) { let p = self.path.borrow(); self.win.set_title(&format!("{}{}", if self.dirty() { "• " } else { "" }, title_of(&p))); self.status.set_text_content(Some(&p)); }
    async fn save(&self) -> bool {
        let c = &self.desk.client;
        if self.path.borrow().is_empty() {
            let Some(p) = dom::ask("Save this text", "File", "/home/user/Documents/text.txt", "Save").await else { return false };
            let Ok(p) = vfs::path::resolve(super::files::HOME, &p) else { return false };
            if super::ops::exists(&self.desk, &p).await && !dom::confirm("Replace this file?", &format!("“{p}” already exists."), "Replace").await { return false; }
            *self.path.borrow_mut() = p;
        } else {
            let path = self.path.borrow().clone();
            let now = c.call(Req::Stat { at: path.as_str().into() }).await.and_then(usi::Val::stat).map(|s| s.mtime_ms).ok();
            if now.is_some_and(|n| n != self.mtime.get()) && !dom::confirm("Overwrite?", &format!("“{}” was changed by something else after you opened it. Saving replaces those changes.", basename(&path)), "Overwrite").await { return false; }
        }
        let path = self.path.borrow().clone();
        let text = self.text.value();
        let bytes = if self.crlf.get() { text.replace('\n', "\r\n") } else { text.clone() };
        if let Err(e) = c.write_file(&path, bytes.as_bytes()).await { self.desk.notify(&format!("Saving {} failed: {e}", basename(&path)), true); return false; }
        if let Ok(s) = c.call(Req::Stat { at: path.as_str().into() }).await.and_then(usi::Val::stat) { self.mtime.set(s.mtime_ms); }
        *self.saved.borrow_mut() = text;
        self.title();
        self.status.set_text_content(Some(&format!("{path} — saved")));
        self.desk.files_changed();
        true
    }
}
