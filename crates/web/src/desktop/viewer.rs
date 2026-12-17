//! Shows pictures, one after the other.
use super::{Desktop, info};
use crate::dom::{Build, button, el, icon, set_class};
use shelf::names::{SortKey, compare};
use std::{cell::RefCell, rc::Rc};
use vfs::path::{basename, dirname};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{Event, HtmlElement, HtmlImageElement, KeyboardEvent};

struct Viewer { desk: Rc<Desktop>, win: Rc<super::wm::Win>, img: HtmlImageElement, status: HtmlElement, path: RefCell<String>, url: RefCell<Option<String>> }
pub fn open(d: &Rc<Desktop>, path: &str) {
    let win = d.wm.open("viewer", basename(path), (640.0, 480.0));
    let tool = |i: &str, label: &str| button("tool", "").attr("aria-label", label).attr("title", label).with(&[&icon(i)]);
    let (back, next, size) = (tool("back", "Previous picture"), tool("forward", "Next picture"), tool("expand", "Real size"));
    let img: HtmlImageElement = el("img", "").attr("alt", basename(path)).attr("draggable", "false").unchecked_into();
    let status = el("span", "status").attr("role", "status");
    let stage = el("div", "stage").attr("tabindex", "0").with(&[&img]);
    win.body.clone().with(&[&el("div", "toolbar").with(&[&back, &next, &size, &status]), &stage]);
    let v = Rc::new(Viewer { desk: d.clone(), win: win.clone(), img, status, path: RefCell::new(path.into()), url: RefCell::default() });
    let step = |by: isize| { let v = Rc::downgrade(&v); move || if let Some(v) = v.upgrade() { spawn_local(async move { v.step(by).await }) } };
    win.scope.click(&back, step(-1)); win.scope.click(&next, step(1));
    { let s = stage.clone(); win.scope.click(&size, move || set_class(&s, "real", !s.class_list().contains("real"))); }
    { let (l, r) = (step(-1), step(1)); win.scope.on(&win.body, "keydown", move |e: KeyboardEvent| if !e.alt_key() { match e.key().as_str() { "ArrowLeft" => l(), "ArrowRight" => r(), _ => {} } }); }
    { let w = Rc::downgrade(&v); win.scope.on(&v.img, "load", move |_: Event| if let Some(v) = w.upgrade() { v.status.set_text_content(Some(&format!("{} × {}", v.img.natural_width(), v.img.natural_height()))) }); }
    { let w = Rc::downgrade(&v); win.scope.on(&v.img, "error", move |_: Event| if let Some(v) = w.upgrade() { v.status.set_text_content(Some("This browser cannot show this picture.")) }); }
    win.focus_on(&stage);
    { let v = v.clone(); spawn_local(async move { v.load().await }); }
    win.on_close(move || v.free());
}
impl Viewer {
    fn free(&self) { if let Some(u) = self.url.take() { web_sys::Url::revoke_object_url(&u).ok(); } }
    async fn load(&self) {
        let path = self.path.borrow().clone();
        self.win.set_title(basename(&path));
        match self.desk.client.read_file(&path).await {
            Ok(b) if *self.path.borrow() == path => { let u = info::picture_url(&b, shelf::types::of(&path, &b[..b.len().min(64)]).mime); self.free(); if let Some(u) = &u { self.img.set_src(u); self.img.set_alt(basename(&path)); } *self.url.borrow_mut() = u; }
            Ok(_) => {}
            Err(e) => self.status.set_text_content(Some(&e.to_string())),
        }
    }
    async fn step(&self, by: isize) {
        let (dir, now) = { let p = self.path.borrow(); (dirname(&p).to_string(), p.clone()) };
        let mut l = info::read(&self.desk, &dir).await.unwrap_or_default();
        l.retain(|s| s.known.ty.icon == "image");
        l.sort_by(|a, b| compare(&a.item, &b.item, SortKey::Name, false));
        if l.is_empty() { return; }
        let at = l.iter().position(|s| s.path == now).map_or(0, |i| (i as isize + by).rem_euclid(l.len() as isize) as usize);
        if l[at].path != now { *self.path.borrow_mut() = l[at].path.clone(); self.load().await; }
    }
}
