//! Small helpers for building DOM from Rust.
use crate::js;
use std::cell::RefCell;
use wasm_bindgen::{JsCast, prelude::Closure};
use web_sys::{Document, Event, EventTarget, HtmlButtonElement, HtmlDialogElement, HtmlElement, HtmlInputElement, Window};

pub fn window() -> Window { js_sys::global().unchecked_into() }
pub fn doc() -> Document { window().document().expect("a page has a document") }
pub fn body() -> HtmlElement { doc().body().expect("a page has a body") }

pub fn el(tag: &str, class: &str) -> HtmlElement { let e: HtmlElement = doc().create_element(tag).expect("valid tag").unchecked_into(); if !class.is_empty() { e.set_class_name(class); } e }
pub fn button(class: &str, label: &str) -> HtmlElement { el("button", class).attr("type", "button").text(label) }
pub fn icon(name: &str) -> HtmlElement {
    let path = match name {
        "terminal" => "M4 6l5 5-5 5M11 17h8", "files" => "M3 6h6l2 2h10v11H3z", "editor" => "M6 3h9l4 4v14H6zM9 11h7M9 15h7", "monitor" => "M3 13h4l3-8 4 14 3-6h4", "settings" => "M4 7h9M17 7h3M4 17h3M11 17h9M13 4.5v5M7 14.5v5",
        "program" => "M3 5h18v14H3zM3 9h18", "menu" => "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z", "close" => "M6 6l12 12M18 6L6 18", "min" => "M6 18h12", "max" => "M6 6h12v12H6z", "restore" => "M8 8V5h11v11h-3M5 8h11v11H5z", "folder" => "M3 6h6l2 2h10v11H3z", "file" => "M6 3h9l4 4v14H6z", "expand" => "M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5", "shrink" => "M9 4v5H4M20 9h-5V4M15 20v-5h5M4 15h5v5", "up" => "M12 19V5M6 11l6-6 6 6", "back" => "M19 12H5M11 6l-6 6 6 6", "refresh" => "M20 12a8 8 0 1 1-2.3-5.7M20 4v4h-4", _ => "",
    };
    let e = el("span", "icon").attr("aria-hidden", "true");
    e.set_inner_html(&format!("<svg viewBox=\"0 0 24 24\"><path d=\"{path}\"/></svg>"));
    e
}
pub trait Build: Sized { fn text(self, t: &str) -> Self; fn attr(self, k: &str, v: &str) -> Self; fn with(self, children: &[&HtmlElement]) -> Self; }
impl Build for HtmlElement {
    fn text(self, t: &str) -> Self { self.set_text_content(Some(t)); self }
    fn attr(self, k: &str, v: &str) -> Self { self.set_attribute(k, v).ok(); self }
    fn with(self, children: &[&HtmlElement]) -> Self { for c in children { self.append_child(c).ok(); } self }
}
pub fn empty(e: &HtmlElement) { e.set_text_content(None); }
pub fn set_class(e: &HtmlElement, class: &str, on: bool) { e.class_list().toggle_with_force(class, on).ok(); }
pub fn style(e: &HtmlElement, k: &str, v: &str) { e.style().set_property(k, v).ok(); }
pub fn focus(e: &HtmlElement) { e.focus().ok(); }

type Listener = (EventTarget, &'static str, Closure<dyn FnMut(Event)>);
/// Event listeners that live as long as the thing that owns them.
#[derive(Default)]
pub struct Scope(RefCell<Vec<Listener>>);
impl Scope {
    pub fn on<E: JsCast + 'static>(&self, target: &EventTarget, name: &'static str, mut f: impl FnMut(E) + 'static) {
        let c = Closure::<dyn FnMut(Event)>::new(move |e: Event| f(e.unchecked_into()));
        // Wheel and touch listeners are passive by default, which would forbid prevent_default.
        target.add_event_listener_with_callback_and_bool(name, c.as_ref().unchecked_ref(), false).ok();
        self.0.borrow_mut().push((target.clone(), name, c));
    }
    pub fn click(&self, target: &EventTarget, mut f: impl FnMut() + 'static) { self.on(target, "click", move |_: Event| f()); }
    pub fn clear(&self) {
        let old = self.0.take();
        for (t, n, c) in &old { t.remove_event_listener_with_callback(n, c.as_ref().unchecked_ref()).ok(); }
        // One of these may be running right now; free them once it has returned.
        if !old.is_empty() { js::after(0.0, move || drop(old)); }
    }
}
impl Drop for Scope { fn drop(&mut self) { self.clear(); } }

/// Shows a modal dialog and waits for a button. Returns the button's index, or None for Escape.
pub async fn dialog(title: &str, content: &[&HtmlElement], buttons: &[&str]) -> Option<usize> {
    let d: HtmlDialogElement = el("dialog", "dialog").attr("aria-label", title).unchecked_into();
    let row = el("div", "dialog-buttons");
    let scope = Scope::default();
    let (tx, rx) = futures::channel::oneshot::channel();
    let tx = std::rc::Rc::new(std::cell::Cell::new(Some(tx)));
    for (i, b) in buttons.iter().enumerate() {
        let e = button(if i + 1 == buttons.len() { "primary" } else { "" }, b);
        row.append_child(&e).ok();
        let tx = tx.clone();
        scope.click(&e, move || if let Some(tx) = tx.take() { tx.send(Some(i)).ok(); });
    }
    let last = buttons.len().checked_sub(1);
    { let tx = tx.clone(); scope.on(&d, "cancel", move |_: Event| if let Some(tx) = tx.take() { tx.send(None).ok(); }); }
    scope.on(&d, "keydown", move |e: web_sys::KeyboardEvent| {
        e.stop_propagation();
        if e.key() == "Enter" && e.target().is_some_and(|t| t.dyn_ref::<HtmlButtonElement>().is_none()) && let Some(tx) = tx.take() { e.prevent_default(); tx.send(last).ok(); }
    });
    d.clone().unchecked_into::<HtmlElement>().with(&[&el("h2", "").text(title)]).with(content).with(&[&row]);
    body().append_child(&d).ok();
    d.show_modal().ok();
    let r = rx.await.ok().flatten();
    d.close(); d.remove();
    r
}
pub async fn confirm(title: &str, text: &str, action: &str) -> bool { dialog(title, &[&el("p", "").text(text)], &["Cancel", action]).await == Some(1) }
pub async fn ask(title: &str, label: &str, initial: &str, action: &str) -> Option<String> {
    let input: HtmlInputElement = el("input", "").attr("type", "text").attr("autofocus", "").unchecked_into();
    input.set_value(initial);
    js::after(0.0, { let i = input.clone(); let stem = initial.rfind('.').filter(|i| *i > 0).unwrap_or(initial.len()) as u32; move || { i.set_selection_range(0, stem).ok(); } });
    let field = el("label", "field").with(&[&el("span", "").text(label), &input]);
    let r = dialog(title, &[&field], &["Cancel", action]).await;
    let v = input.value().trim().to_string();
    (r == Some(1) && !v.is_empty()).then_some(v)
}

pub fn size_text(n: u64) -> String { match n { 0..1000 => format!("{n} B"), 1000..1_000_000 => format!("{:.1} KB", n as f64 / 1e3), 1_000_000..1_000_000_000 => format!("{:.1} MB", n as f64 / 1e6), _ => format!("{:.2} GB", n as f64 / 1e9) } }
pub fn time_text(ms: f64) -> String { if ms <= 0.0 { return "".into(); } js_sys::Date::new(&ms.into()).to_locale_string("default", &js::object(&[("dateStyle", "medium".into()), ("timeStyle", "short".into())])).into() }
/// Hands a file to the browser's downloads.
pub fn download(name: &str, data: &[u8]) {
    let Ok(blob) = web_sys::Blob::new_with_u8_array_sequence(&js_sys::Array::of1(&js_sys::Uint8Array::from(data))) else { return };
    let Ok(url) = web_sys::Url::create_object_url_with_blob(&blob) else { return };
    let a: web_sys::HtmlAnchorElement = el("a", "").unchecked_into();
    a.set_href(&url); a.set_download(name); a.click();
    js::after(10_000.0, move || { web_sys::Url::revoke_object_url(&url).ok(); });
}
