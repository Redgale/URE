//! Windows that belong to programs: shows their pictures and sends them what the user does.
use super::{Desktop, wm::Win};
use crate::{client::Client, dom::{self, Build, el}, js, proto::{ToKernel, WindowMsg}};
use js_sys::{Uint8Array, Uint8ClampedArray};
use std::{cell::{Cell, RefCell}, collections::HashMap, rc::Rc};
use usi::{Pid, PointerAction, Req, Signal, WindowEvent};
use wasm_bindgen::{JsCast, JsValue, prelude::Closure};
use wasm_bindgen_futures::spawn_local;
use web_sys::{CanvasRenderingContext2d, Event, HtmlCanvasElement, HtmlTextAreaElement, KeyboardEvent, PointerEvent, WheelEvent};

/// A program may take this long to react to the close button before the user is offered to stop it.
const PATIENCE_MS: f64 = 2000.0;
/// Longer typed text is split, because an event in C has room for 39 bytes.
const TEXT_BYTES: usize = 36;

struct Program { id: u32, client: Rc<Client>, win: Rc<Win>, canvas: HtmlCanvasElement, input: HtmlTextAreaElement, size: Cell<(u32, u32, u32)>, asked: Cell<Option<f64>> }

pub fn listen(desk: &Rc<Desktop>) {
    let (d, all) = (Rc::downgrade(desk), RefCell::new(HashMap::<u32, Rc<Program>>::new()));
    desk.client.on_window(move |id, change, pixels| {
        let Some(d) = d.upgrade() else { return };
        let of = |id| all.borrow().get(&id).cloned();
        match change {
            WindowMsg::Open { pid, title, width, height } => { let p = Program::open(&d, id, pid, &title, (width, height)); all.borrow_mut().insert(id, p); }
            WindowMsg::Title(t) => if let Some(p) = of(id) { p.win.set_title(&t) },
            WindowMsg::Frame { width, height } => if let Some(p) = of(id) { p.draw(width, height, pixels) },
            WindowMsg::Close => { let p = all.borrow_mut().remove(&id); if let Some(p) = p { p.win.close_now() } }
        }
    });
}
fn modifiers(shift: bool, ctrl: bool, alt: bool, meta: bool) -> u32 { [(shift, usi::MOD_SHIFT), (ctrl, usi::MOD_CTRL), (alt, usi::MOD_ALT), (meta, usi::MOD_META)].iter().filter(|m| m.0).map(|m| m.1).sum() }
/// The browser's button masks have right before middle.
fn buttons(b: u16) -> u32 { (b as u32 & 1) | (b as u32 & 2) << 1 | (b as u32 & 4) >> 1 }

impl Program {
    fn open(desk: &Rc<Desktop>, id: u32, pid: Pid, title: &str, (w, h): (u32, u32)) -> Rc<Program> {
        let win = desk.wm.open("program", title, (w as f64, h as f64));
        let canvas: HtmlCanvasElement = el("canvas", "").unchecked_into();
        // Takes the keyboard, so that dead keys and input methods work.
        let input: HtmlTextAreaElement = el("textarea", "term-input").attr("aria-label", &format!("Keyboard input for {title}")).attr("autocapitalize", "off").attr("autocomplete", "off").attr("autocorrect", "off").attr("spellcheck", "false").unchecked_into();
        win.body.class_list().add_1("program").ok();
        win.body.clone().with(&[&canvas, &input]);
        win.fit(w as f64, h as f64);
        let p = Rc::new(Program { id, client: desk.client.clone(), win: win.clone(), canvas, input, size: Cell::default(), asked: Cell::default() });
        p.measure();
        p.listen();
        let q = Rc::downgrade(&p);
        win.guard(move || { if let Some(p) = q.upgrade() { p.ask_to_close(pid) } false });
        win.focus_on(&p.input);
        p
    }
    fn send(&self, event: WindowEvent) { self.client.tell(ToKernel::WindowEvent { window: self.id, event }); }
    fn ask_to_close(&self, pid: Pid) {
        self.send(WindowEvent::Close);
        let now = js::performance_now();
        let Some(t) = self.asked.get() else { self.asked.set(Some(now)); return };
        if now - t < PATIENCE_MS { return; }
        let c = self.client.clone();
        spawn_local(async move {
            let text = "The program was asked to close and has not done so. Stopping it loses whatever it has not saved.";
            if dom::dialog("This program is still open", &[&el("p", "").text(text)], &["Keep waiting", "Force stop"]).await == Some(1) { c.call(Req::Kill { pid, signal: Signal::Kill }).await.ok(); }
        });
    }
    fn measure(&self) {
        let (w, h) = (self.win.body.client_width() as u32, self.win.body.client_height() as u32);
        let size = (w, h, (dom::window().device_pixel_ratio() * 100.0).round() as u32);
        // A minimized window has no size, which is nothing the program needs to know.
        if w > 0 && h > 0 && self.size.replace(size) != size { self.send(WindowEvent::Resize { width: w, height: h, scale: size.2 }); }
    }
    fn draw(&self, w: u32, h: u32, pixels: JsValue) {
        let shown = || {
            if self.canvas.width() != w { self.canvas.set_width(w); }
            if self.canvas.height() != h { self.canvas.set_height(h); }
            let data = js::Pixels::new(&Uint8ClampedArray::new(&pixels.unchecked_into::<Uint8Array>().buffer()), w, h).ok()?;
            let ctx: CanvasRenderingContext2d = self.canvas.get_context("2d").ok()??.unchecked_into();
            ctx.put_image_data(data.unchecked_ref(), 0.0, 0.0).ok()
        };
        shown();
        // The next picture can come once the screen has shown this one. Hidden pages get no animation frames.
        let (c, window) = (self.client.clone(), self.id);
        let done = move || c.tell(ToKernel::WindowShown { window });
        if self.win.visible() { dom::window().request_animation_frame(Closure::once_into_js(done).unchecked_ref()).ok(); } else { js::after(100.0, done); }
    }
    fn listen(self: &Rc<Self>) {
        let s = &self.win.scope;
        for (name, action) in [("pointermove", PointerAction::Move), ("pointerdown", PointerAction::Down), ("pointerup", PointerAction::Up), ("pointerleave", PointerAction::Leave)] {
            let p = Rc::downgrade(self);
            s.on(&self.canvas, name, move |e: PointerEvent| {
                let Some(p) = p.upgrade() else { return };
                // Dragging out of the window keeps going, as programs expect.
                if action == PointerAction::Down { p.canvas.set_pointer_capture(e.pointer_id()).ok(); }
                let all = buttons(e.buttons());
                let send = |action, button: u32| p.send(WindowEvent::Pointer { action, x: e.offset_x(), y: e.offset_y(), button, buttons: all, modifiers: modifiers(e.shift_key(), e.ctrl_key(), e.alt_key(), e.meta_key()) });
                // While one button is down, browsers report the others as movements.
                match (action, e.button()) { (PointerAction::Move, b @ 0..) => send(if all >> b & 1 == 1 { PointerAction::Down } else { PointerAction::Up }, b as u32), (a, b) => send(a, b.max(0) as u32) }
            });
        }
        s.on(&self.canvas, "contextmenu", |e: Event| e.prevent_default());
        // Otherwise the click would take the focus away from the input.
        let p = Rc::downgrade(self);
        s.on(&self.canvas, "mousedown", move |e: Event| { e.prevent_default(); if let Some(p) = p.upgrade() { dom::focus(&p.input); } });
        let p = Rc::downgrade(self);
        s.on(&self.canvas, "wheel", move |e: WheelEvent| {
            e.prevent_default();
            let Some(p) = p.upgrade() else { return };
            let unit = match e.delta_mode() { 1 => 16.0, 2 => p.size.get().1 as f64, _ => 1.0 };
            p.send(WindowEvent::Wheel { x: e.offset_x(), y: e.offset_y(), dx: (e.delta_x() * unit).round() as i32, dy: (e.delta_y() * unit).round() as i32, modifiers: modifiers(e.shift_key(), e.ctrl_key(), e.alt_key(), e.meta_key()) });
        });
        for (name, down) in [("keydown", true), ("keyup", false)] {
            let p = Rc::downgrade(self);
            s.on(&self.input, name, move |e: KeyboardEvent| {
                // Alt+Shift belongs to the window manager, and an input method's keys to the input method.
                let Some(p) = p.upgrade().filter(|_| !e.is_composing() && !(down && e.alt_key() && e.shift_key())) else { return };
                let key = e.key();
                let mut one = key.chars();
                let symbol = match (one.next(), one.next()) { (Some(c), None) => c as u32, _ => 0 };
                let m = modifiers(e.shift_key(), e.ctrl_key(), e.alt_key(), e.meta_key());
                p.send(WindowEvent::Key { down, repeat: e.repeat(), key: hid(&e.code()), symbol, modifiers: m });
                // Characters go on to become text. AltGr reports Ctrl+Alt on Windows but still types.
                let types = (symbol != 0 && (m & (usi::MOD_CTRL | usi::MOD_META) == 0 || e.get_modifier_state("AltGraph"))) || key == "Dead" || key == "Process";
                if !types { e.prevent_default(); }
            });
        }
        for name in ["input", "compositionend"] {
            let p = Rc::downgrade(self);
            s.on(&self.input, name, move |e: Event| { let Some(p) = p.upgrade() else { return }; if js::get(&e, "isComposing").is_truthy() { return; } let t = p.input.value(); p.input.set_value(""); for t in split(&t) { p.send(WindowEvent::Text(t.into())); } });
        }
        for (name, on) in [("focus", true), ("blur", false)] { let p = Rc::downgrade(self); s.on(&self.input, name, move |_: Event| if let Some(p) = p.upgrade() { p.send(WindowEvent::Focus(on)); }); }
        let p = Rc::downgrade(self);
        let f = Closure::<dyn FnMut()>::new(move || if let Some(p) = p.upgrade() { p.measure(); });
        if let Ok(o) = web_sys::ResizeObserver::new(f.as_ref().unchecked_ref()) { o.observe(&self.win.body); self.win.on_close(move || { o.disconnect(); js::after(0.0, move || drop(f)); }); }
    }
}
fn split(mut t: &str) -> Vec<&str> { let mut out = vec![]; while !t.is_empty() { let (a, b) = t.split_at(t.floor_char_boundary(TEXT_BYTES)); out.push(a); t = b; } out }
/// `KeyboardEvent.code` as a USB HID usage, or 0.
fn hid(code: &str) -> u32 {
    const REST: [(&str, u32); 63] = [("Digit0", 39), ("Enter", 40), ("Escape", 41), ("Backspace", 42), ("Tab", 43), ("Space", 44), ("Minus", 45), ("Equal", 46), ("BracketLeft", 47), ("BracketRight", 48), ("Backslash", 49), ("Semicolon", 51), ("Quote", 52), ("Backquote", 53), ("Comma", 54), ("Period", 55), ("Slash", 56), ("CapsLock", 57),
        ("PrintScreen", 70), ("ScrollLock", 71), ("Pause", 72), ("Insert", 73), ("Home", 74), ("PageUp", 75), ("Delete", 76), ("End", 77), ("PageDown", 78), ("ArrowRight", 79), ("ArrowLeft", 80), ("ArrowDown", 81), ("ArrowUp", 82), ("NumLock", 83), ("NumpadDivide", 84), ("NumpadMultiply", 85), ("NumpadSubtract", 86), ("NumpadAdd", 87), ("NumpadEnter", 88), ("Numpad0", 98), ("NumpadDecimal", 99), ("IntlBackslash", 100), ("ContextMenu", 101), ("NumpadEqual", 103),
        ("IntlRo", 135), ("KanaMode", 136), ("IntlYen", 137), ("Convert", 138), ("NonConvert", 139), ("Lang1", 144), ("Lang2", 145), ("AudioVolumeMute", 127), ("AudioVolumeUp", 128), ("AudioVolumeDown", 129), ("NumpadComma", 133),
        ("ControlLeft", 224), ("ShiftLeft", 225), ("AltLeft", 226), ("MetaLeft", 227), ("ControlRight", 228), ("ShiftRight", 229), ("AltRight", 230), ("MetaRight", 231), ("Help", 117), ("Undo", 122)];
    if let Some(&[c @ b'A'..=b'Z']) = code.strip_prefix("Key").map(str::as_bytes) { return 4 + (c - b'A') as u32; }
    let numbered = |prefix: &str, max: u32, first: u32| code.strip_prefix(prefix).and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=max).contains(n)).map(|n| first + n - 1);
    numbered("Digit", 9, 30).or_else(|| numbered("F", 12, 58)).or_else(|| numbered("Numpad", 9, 89)).or_else(|| REST.iter().find(|r| r.0 == code).map(|r| r.1)).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys_have_their_usb_numbers() { for (c, n) in [("KeyA", 4), ("KeyZ", 29), ("Digit1", 30), ("Digit0", 39), ("F1", 58), ("F12", 69), ("F13", 0), ("Numpad1", 89), ("Numpad0", 98), ("ArrowUp", 82), ("MetaRight", 231), ("", 0), ("Key", 0)] { assert_eq!(hid(c), n, "{c}"); } }
    #[test]
    fn long_text_is_split_between_characters() { let t = "日本語".repeat(9); let s = split(&t); assert!(s.iter().all(|s| s.len() <= TEXT_BYTES)); assert_eq!(s.concat(), t); assert!(split("").is_empty()); assert_eq!(buttons(2), 4); assert_eq!(buttons(4), 2); }
}
