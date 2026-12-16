//! The full screen button. While it is on, the browser hands every key to URE, and holding Esc is the way out.
use super::Desktop;
use crate::{dom::{self, Build, el, icon}, js::{self, PageElement}};
use std::rc::Rc;
use wasm_bindgen::{JsCast, prelude::Closure};
use wasm_bindgen_futures::spawn_local;
use web_sys::{Event, HtmlElement, KeyboardEvent};

struct Key<'a> { key: &'a str, ctrl: bool, alt: bool, shift: bool, meta: bool }
/// Whether a browser would act on this key itself, instead of typing or editing with it. Locking the keyboard only lets
/// the page see these keys first: without this, Ctrl+W would still close the tab.
fn is_browser_shortcut(k: &Key) -> bool {
    let mut chars = k.key.chars();
    let letter = match (chars.next(), chars.next()) { (Some(c), None) => Some(c.to_ascii_lowercase()), _ => None };
    let editing = matches!(k.key, "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown" | "Home" | "End" | "Backspace" | "Delete" | "Insert" | "Enter" | "Control" | "Shift" | "AltGraph" | "Dead");
    let function = k.key.len() > 1 && k.key.strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok());
    if function || k.key == "Alt" || k.key.starts_with("Browser") { return true; }
    match (k.ctrl || k.meta, k.alt) {
        // AltGr arrives as Ctrl+Alt on Windows and types characters.
        (true, true) => letter.is_none() && !editing,
        (true, false) => !editing && !letter.is_some_and(|c| if k.shift { "vz".contains(c) } else { "acvxyz".contains(c) }),
        // Option types other characters on a Mac, which are never plain letters.
        (false, true) => letter.is_some_and(|c| c.is_ascii_alphanumeric()) || k.key.starts_with("Arrow") || k.key == "Home",
        (false, false) => false,
    }
}

fn is_on() -> bool { dom::doc().fullscreen_element().is_some() }
async fn enter(d: Rc<Desktop>) {
    // Both have to start during the click, which is what permits them.
    let lock = js::lock_keyboard();
    let page: PageElement = dom::doc().document_element().expect("a page has a root element").unchecked_into();
    if let Err(e) = page.request_fullscreen(&js::object(&[("navigationUI", "hide".into())])).await { js::unlock_keyboard(); d.notify(&format!("Full screen is not available: {}", js::describe(&e)), true); return; }
    let Some(lock) = lock else { d.notify("This browser cannot lock the keyboard: Esc leaves full screen at once, and shortcuts such as Ctrl+W still reach the browser.", true); return };
    match wasm_bindgen_futures::JsFuture::from(lock).await {
        Ok(_) => d.notify("The keyboard is locked to URE. Hold Esc to leave full screen.", false),
        Err(e) => d.notify(&format!("The keyboard is not locked, so shortcuts such as Ctrl+W still reach the browser: {}", js::describe(&e)), true),
    }
}
pub fn button(d: &Rc<Desktop>) -> HtmlElement {
    let b = el("button", "fullscreen").attr("type", "button");
    let show = { let b = b.clone(); move || {
        let (on, label) = if is_on() { ("true", "Leave full screen (or hold Esc)") } else { ("false", "Full screen, with the keyboard locked to URE") };
        dom::empty(&b);
        b.clone().attr("aria-pressed", on).attr("aria-label", "Full screen").attr("title", label).with(&[&icon(if is_on() { "shrink" } else { "expand" })]);
    } };
    show();
    { let d2 = d.clone(); d.scope.click(&b, move || {
        // The button took the focus; typing should go on in the window.
        if let Some(w) = d2.wm.active() { w.show(); }
        if is_on() { dom::doc().exit_fullscreen(); } else { spawn_local(enter(d2.clone())); }
    }); }
    d.scope.on(&dom::doc(), "fullscreenchange", move |_: Event| { if !is_on() { js::unlock_keyboard(); } show(); });
    // Capturing, because dialogs keep their keys to themselves. Lives as long as the page.
    let hold = Closure::<dyn FnMut(KeyboardEvent)>::new(|e: KeyboardEvent| if is_on() && is_browser_shortcut(&Key { key: &e.key(), ctrl: e.ctrl_key(), alt: e.alt_key(), shift: e.shift_key(), meta: e.meta_key() }) { e.prevent_default(); });
    dom::window().add_event_listener_with_callback_and_bool("keydown", hold.as_ref().unchecked_ref(), true).ok();
    hold.forget();
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    /// "C-S-v" is Ctrl+Shift+V; A is Alt and M is Meta.
    fn held(s: &str) -> bool { let (mods, key) = s.rsplit_once('-').unwrap_or(("", s)); let has = |m| mods.split('-').any(|x| x == m); is_browser_shortcut(&Key { key, ctrl: has("C"), alt: has("A"), shift: has("S"), meta: has("M") }) }
    #[test]
    fn browser_shortcuts_are_held() { for k in ["C-w", "C-t", "C-n", "C-S-T", "C-S-C", "C-Tab", "C-1", "C-PageDown", "C-+", "M-w", "M-q", "A-d", "A-ArrowLeft", "A-Home", "Alt", "F1", "F5", "F11", "F12", "BrowserBack"] { assert!(held(k), "{k}"); } }
    #[test]
    fn typing_and_editing_are_not() { for k in ["a", "F", "ß", "Tab", "Escape", "Enter", "C-a", "C-c", "C-v", "C-x", "C-z", "C-S-Z", "C-S-V", "M-c", "C-ArrowLeft", "C-S-End", "C-Backspace", "S-Insert", "C-A-@", "C-A-€", "A-å", "Control", "Shift", "AltGraph"] { assert!(!held(k), "{k}"); } }
}
