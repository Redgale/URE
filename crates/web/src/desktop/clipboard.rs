//! Text that the user and programs copy and paste (ADR 0045). The kernel has it as `/dev/clipboard`; this keeps it and the browser's
//! clipboard the same as far as the browser lets a page do that. What was copied outside URE comes when the user pastes it here.
use super::Desktop;
use crate::{dom, js, proto::ToKernel};
use js_sys::Function;
use std::{cell::RefCell, rc::{Rc, Weak}};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{ClipboardEvent, Event, HtmlInputElement, HtmlTextAreaElement};

/// What the browser's clipboard had when URE last knew. The browser may refuse what a program copies: then the user's next
/// Ctrl+V brings an old text, which must not replace the program's.
#[derive(Default)]
pub struct Text(RefCell<Option<String>>);
impl Text {
    /// Whether the user copied this since.
    fn is_new(&self, text: &str) -> bool { if self.0.borrow().as_deref() == Some(text) { return false; } *self.0.borrow_mut() = Some(text.into()); true }
}
impl Desktop {
    /// Puts text on both clipboards.
    pub fn copy(self: &Rc<Self>, text: &str) { self.client.tell(ToKernel::Copied(text.into())); self.give_browser(text.into()); }
    fn give_browser(self: &Rc<Self>, text: String) {
        let d = Rc::downgrade(self);
        spawn_local(async move { if dom::copy_text(&text).await && let Some(d) = d.upgrade() { *d.text.0.borrow_mut() = Some(text); } });
    }
    /// The browser's clipboard has this.
    pub fn pasted(&self, text: String) { if self.text.is_new(&text) { self.client.tell(ToKernel::Copied(text)); } }
}
pub fn listen(d: &Rc<Desktop>) {
    let on = |f: fn(&Rc<Desktop>, ClipboardEvent)| { let d = Rc::downgrade(d); move |e: ClipboardEvent| if let Some(d) = d.upgrade() { f(&d, e) } };
    // Before anybody else hears of it, so that a program that gets the key finds the text.
    d.scope.on_capture(&dom::window(), "paste", on(|d, e| if let Some(t) = e.clipboard_data().and_then(|c| c.get_data("text/plain").ok()).filter(|t| !t.is_empty()) { d.pasted(t) }));
    for name in ["copy", "cut"] { d.scope.on_capture(&dom::window(), name, on(|d, _| { let t = selected(); if !t.is_empty() { d.pasted(t) } })); }
    { let d2 = Rc::downgrade(d); d.client.on_copied(move |t| if let Some(d) = d2.upgrade() { d.give_browser(t) }); }
    let d2 = Rc::downgrade(d);
    d.scope.on(&dom::window(), "focus", move |_: Event| { let d = d2.clone(); spawn_local(async move { look(d).await; }) });
}
/// The text that Ctrl+C takes.
fn selected() -> String {
    let field = dom::doc().active_element().and_then(|e| match e.dyn_into::<HtmlTextAreaElement>() {
        Ok(t) => Some((t.value(), t.selection_start(), t.selection_end())),
        Err(e) => e.dyn_into::<HtmlInputElement>().ok().map(|i| (i.value(), i.selection_start(), i.selection_end())),
    });
    // Browsers count in UTF-16.
    if let Some((value, Ok(Some(a)), Ok(Some(b)))) = field && a < b { return String::from(js_sys::JsString::from(value).slice(a, b)); }
    dom::window().get_selection().ok().flatten().map(|s| String::from(s.to_string())).unwrap_or_default()
}
/// Who comes back to URE may have copied something elsewhere. Only looks if the user has allowed that before: it never asks.
async fn look(d: Weak<Desktop>) -> Option<()> {
    let permissions = js::get(&js::global("navigator"), "permissions");
    let ask = js::get(&permissions, "query").dyn_into::<Function>().ok()?.call1(&permissions, &js::object(&[("name", JsValue::from("clipboard-read"))])).ok()?;
    let state = js::get(&JsFuture::from(ask.dyn_into::<js_sys::Promise>().ok()?).await.ok()?, "state");
    if state.as_string()? != "granted" { return None; }
    let text = dom::paste_text().await.filter(|t| !t.is_empty())?;
    d.upgrade()?.pasted(text);
    Some(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_old_text_of_the_browser_is_not_new() { let t = super::Text::default(); assert!(t.is_new("a")); assert!(!t.is_new("a")); assert!(t.is_new("b")); assert!(t.is_new("a")); }
}
