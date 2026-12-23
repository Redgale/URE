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
pub fn icon(name: &str) -> HtmlElement { let e = el("span", &format!("icon i-{name}")).attr("aria-hidden", "true"); e.set_inner_html(&icon_svg(name)); e }
/// For lists that are built as one piece of HTML.
pub fn icon_html(name: &str) -> String { format!("<span class=\"icon i-{name}\" aria-hidden=\"true\">{}</span>", icon_svg(name)) }
pub fn escape(text: &str) -> String { let mut out = String::with_capacity(text.len()); for c in text.chars() { match c { '<' => out += "&lt;", '>' => out += "&gt;", '&' => out += "&amp;", '"' => out += "&quot;", c => out.push(c) } } out }
/// Icons that shortcuts may use, in the order the chooser shows them.
pub const ICONS: [&str; 31] = ["program", "terminal", "files", "folder", "editor", "monitor", "settings", "browser", "viewer", "shortcut", "script", "code", "text", "image", "audio", "video", "database", "archive", "package", "star", "heart", "game", "globe", "book", "clock", "tools", "chat", "chart", "music", "home", "trash"];
fn icon_svg(name: &str) -> String {
    let path = match name {
        "terminal" => "M3 4.5h18v15H3zM6.5 9l3 3-3 3M12 15h5", "files" => "M3 19V5h6l2 2.5h10V19zM3 11h18", "editor" => "M5 3h10l4 4v14H5zM8.5 11h7M8.5 14.5h7M8.5 18h4", "monitor" => "M3 4.5h18v15H3zM5.5 12.5h3l2-4.5 3 8 2-3.5h3", "settings" => "M4 7h9M17 7h3M4 17h3M11 17h9M15 4.5a2.5 2.5 0 1 0 .01 0M9 14.5a2.5 2.5 0 1 0 .01 0",
        "link" => "M8 16l8-8M9 8h7v7", "program" => "M3 5h18v14H3zM3 9h18M6 7h.01M8.5 7h.01", "folder" => "M3 19V5h6l2 2.5h10V19z", "file" => "M6 3h8.5L19 7.5V21H6zM14 3v5h5", "text" => "M6 3h8.5L19 7.5V21H6zM14 3v5h5M9 12h7M9 15h7M9 18h4", "code" => "M6 3h8.5L19 7.5V21H6zM14 3v5h5M10.5 12L8.5 14.5l2 2.5M14.5 12l2 2.5-2 2.5",
        "script" => "M6 3h8.5L19 7.5V21H6zM14 3v5h5M9 12l2.5 2.5L9 17M13 17h3", "image" | "viewer" => "M3 5h18v14H3zM3 16l5-5 4 4 3-3 6 5M15.5 9a1.3 1.3 0 1 0 .01 0", "audio" | "music" => "M9 18V6l10-2v12M6.5 15.5a2.5 2.5 0 1 0 .01 0M16.5 13.5a2.5 2.5 0 1 0 .01 0", "video" => "M3 5h18v14H3zM10 9l5 3-5 3z",
        "archive" => "M4 8h16v12H4zM3 4h18v4H3zM10 12h4", "package" => "M4 7.5L12 3l8 4.5v9L12 21l-8-4.5zM4 7.5l8 4.5 8-4.5M12 12v9", "database" => "M4 6c0-4 16-4 16 0v12c0 4-16 4-16 0zM4 6c0 4 16 4 16 0M4 12c0 4 16 4 16 0", "shortcut" => "M5 4h14v16H5zM9.5 14.5l5-5M10.5 9.5h4v4",
        "star" => "M12 3l2.7 5.7 6.3.8-4.6 4.3 1.2 6.2-5.6-3.1L6.4 20l1.2-6.2L3 9.5l6.3-.8z", "heart" => "M12 20C2 13 3 5 8 5c2.5 0 4 2.5 4 2.5S13.5 5 16 5c5 0 6 8-4 15z", "game" => "M7 7h10c4 0 5 10 2.5 10S17 14 15 14H9c-2 0-2 3-4.5 3S3 7 7 7zM8 9v3M6.5 10.5h3M16 10.5h.01", "globe" | "browser" => "M12 3a9 9 0 1 0 .01 0M3 12h18M12 3c5 5 5 13 0 18M12 3c-5 5-5 13 0 18",
        "book" => "M5 4h11a3 3 0 0 1 3 3v13H8a3 3 0 0 1-3-3zM5 17a3 3 0 0 1 3-3h11", "clock" => "M12 3a9 9 0 1 0 .01 0M12 7v5l3.5 2", "tools" => "M14 7a4 4 0 0 1 5-4l-2.5 3 1.5 1.5L21 5a4 4 0 0 1-5 5L8 19a2 2 0 0 1-3-3z", "chat" => "M4 5h16v11h-9l-5 4v-4H4z", "chart" => "M4 4v16h16M8 16v-4M12 16V8M16 16v-6", "home" => "M4 11l8-7 8 7v9H4zM10 20v-6h4v6", "trash" => "M5 7h14l-1 14H6zM3.5 7h17M9 7V4h6v3M10 11v6M14 11v6",
        "menu" => "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z", "close" => "M6 6l12 12M18 6L6 18", "min" => "M6 18h12", "max" => "M6 6h12v12H6z", "restore" => "M8 8V5h11v11h-3M5 8h11v11H5z", "expand" => "M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5", "shrink" => "M9 4v5H4M20 9h-5V4M15 20v-5h5M4 15h5v5",
        "up" => "M12 19V5M6 11l6-6 6 6", "back" => "M19 12H5M11 6l-6 6 6 6", "forward" => "M5 12h14M13 6l6 6-6 6", "refresh" => "M20 12a8 8 0 1 1-2.3-5.7M20 4v4h-4", "icons" => "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z", "details" => "M4 6h.01M8 6h12M4 12h.01M8 12h12M4 18h.01M8 18h12", "search" => "M10.5 4a6.5 6.5 0 1 0 .01 0M15.5 15.5L20 20", "more" => "M4 6h16M4 12h16M4 18h16",
        "check" => "M5 12l5 5 9-10", "down" => "M7 10l5 5 5-5", "sidebar" => "M4 5h16v14H4zM9.5 5v14", "spark" => "M11 4l1.9 5.1L18 11l-5.1 1.9L11 18l-1.9-5.1L4 11l5.1-1.9zM18.5 15v5M16 17.5h5", "right" => "M10 7l5 5-5 5", "cut" => "M7 15.5a2.5 2.5 0 1 0 .01 0M17 15.5a2.5 2.5 0 1 0 .01 0M8.5 16L17 4M15.5 16L7 4", "copy" => "M9 9h11v11H9zM5 15H4V4h11v1", "paste" => "M6 5h12v16H6zM9 3h6v4H9z", "rename" => "M4 20l1-4L16 5l3 3L8 19zM14 7l3 3", "new" => "M12 5v14M5 12h14", "info" | "properties" => "M12 3a9 9 0 1 0 .01 0M12 11v6M12 7.5h.01", "export" => "M12 4v11M7 10l5 5 5-5M4 20h16", _ => "",
    };
    format!("<svg viewBox=\"0 0 24 24\"><path d=\"{path}\"/></svg>")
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
    pub fn on<E: JsCast + 'static>(&self, target: &EventTarget, name: &'static str, f: impl FnMut(E) + 'static) { self.listen(target, name, false, f) }
    /// Before the event reaches its target, so that nothing on the way can stop it.
    pub fn on_capture<E: JsCast + 'static>(&self, target: &EventTarget, name: &'static str, f: impl FnMut(E) + 'static) { self.listen(target, name, true, f) }
    fn listen<E: JsCast + 'static>(&self, target: &EventTarget, name: &'static str, capture: bool, mut f: impl FnMut(E) + 'static) {
        let c = Closure::<dyn FnMut(Event)>::new(move |e: Event| f(e.unchecked_into()));
        // Wheel and touch listeners are passive by default, which would forbid prevent_default.
        target.add_event_listener_with_callback_and_bool(name, c.as_ref().unchecked_ref(), capture).ok();
        self.0.borrow_mut().push((target.clone(), name, c));
    }
    pub fn click(&self, target: &EventTarget, mut f: impl FnMut() + 'static) { self.on(target, "click", move |_: Event| f()); }
    pub fn clear(&self) {
        let old = self.0.take();
        for (t, n, c) in &old { for capture in [false, true] { t.remove_event_listener_with_callback_and_bool(n, c.as_ref().unchecked_ref(), capture).ok(); } }
        // One of these may be running right now; free them once it has returned.
        if !old.is_empty() { js::after(0.0, move || drop(old)); }
    }
}
impl Drop for Scope { fn drop(&mut self) { self.clear(); } }

/// Shows a modal dialog and waits for a button. Returns the button's index, or None for Escape.
pub async fn dialog(title: &str, content: &[&HtmlElement], buttons: &[&str]) -> Option<usize> { dialog_with(title, |_| content.iter().map(|e| (*e).clone()).collect(), buttons).await }
/// Like `dialog`, for contents that can end it themselves: they get a function that ends it with a number.
pub async fn dialog_with(title: &str, content: impl FnOnce(std::rc::Rc<dyn Fn(usize)>) -> Vec<HtmlElement>, buttons: &[&str]) -> Option<usize> {
    let d: HtmlDialogElement = el("dialog", "dialog").attr("aria-label", title).unchecked_into();
    let row = el("div", "dialog-buttons");
    let scope = Scope::default();
    let (tx, rx) = futures::channel::oneshot::channel();
    let tx = std::rc::Rc::new(std::cell::Cell::new(Some(tx)));
    let end: std::rc::Rc<dyn Fn(usize)> = { let tx = tx.clone(); std::rc::Rc::new(move |i| if let Some(tx) = tx.take() { tx.send(Some(i)).ok(); }) };
    for (i, b) in buttons.iter().enumerate() {
        let e = button(if i + 1 == buttons.len() { "primary" } else { "" }, b);
        row.append_child(&e).ok();
        let end = end.clone();
        scope.click(&e, move || end(i));
    }
    let last = buttons.len().checked_sub(1);
    { let tx = tx.clone(); scope.on(&d, "cancel", move |_: Event| if let Some(tx) = tx.take() { tx.send(None).ok(); }); }
    let content = content(end);
    scope.on(&d, "keydown", move |e: web_sys::KeyboardEvent| {
        e.stop_propagation();
        if e.key() == "Enter" && e.target().is_some_and(|t| t.dyn_ref::<HtmlButtonElement>().is_none()) && let Some(tx) = tx.take() { e.prevent_default(); tx.send(last).ok(); }
    });
    d.clone().unchecked_into::<HtmlElement>().with(&[&el("h2", "").text(title)]).with(&content.iter().collect::<Vec<_>>()).with(&[&row]);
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
/// `YYYY-MM-DDThh:mm:ss` in the user's time zone.
pub fn local_time(ms: f64) -> String { let d = js_sys::Date::new(&ms.into()); format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", d.get_full_year(), d.get_month() + 1, d.get_date(), d.get_hours(), d.get_minutes(), d.get_seconds()) }
/// Puts text on the computer's clipboard. Browsers do not always allow that; tells whether this one did.
pub async fn copy_text(text: &str) -> bool { let c = js::get(&js::global("navigator"), "clipboard"); if c.is_undefined() { return false; } wasm_bindgen_futures::JsFuture::from(c.unchecked_into::<web_sys::Clipboard>().write_text(text)).await.is_ok() }
pub async fn paste_text() -> Option<String> { let c = js::get(&js::global("navigator"), "clipboard"); if c.is_undefined() { return None; } wasm_bindgen_futures::JsFuture::from(c.unchecked_into::<web_sys::Clipboard>().read_text()).await.ok()?.as_string() }
