//! Windows that belong to programs: shows their pictures and sends them what the user does.
use super::{Desktop, wm::{Mode, Win, Wm}};
use crate::{client::Client, dom::{self, Build, Scope, el, set_class, style}, js, proto::{ToKernel, WindowMsg}};
use js_sys::{Uint8Array, Uint8ClampedArray};
use std::{cell::{Cell, RefCell}, collections::HashMap, rc::{Rc, Weak}};
use usi::{Pid, PointerAction, Req, Signal, WindowEvent, WindowSetting};
use wasm_bindgen::{JsCast, JsValue, prelude::Closure};
use wasm_bindgen_futures::spawn_local;
use web_sys::{CanvasRenderingContext2d, Event, HtmlCanvasElement, HtmlElement, HtmlTextAreaElement, KeyboardEvent, PointerEvent, WheelEvent};

/// A program may take this long to react to the close button before the user is offered to stop it.
const PATIENCE_MS: f64 = 2000.0;
/// How long a key that pastes waits for the browser to say what.
const PASTE_MS: f64 = 100.0;
/// Longer typed text is split, because an event in C has room for 39 bytes.
const TEXT_BYTES: usize = 36;

/// A program's window: framed by the window manager, or a popup, which is only its picture (ADR 0023).
struct Program {
    id: u32, client: Rc<Client>, wm: Rc<Wm>, frame: Option<Rc<Win>>, /** What holds the canvas. */ inside: HtmlElement, canvas: HtmlCanvasElement,
    /// Takes the keyboard. Popups have none: the keyboard stays where it was.
    input: Option<HtmlTextAreaElement>, scope: Scope, size: Cell<(u32, u32, u32)>, asked: Cell<Option<f64>>,
    owner: Option<Weak<Program>>, owned: RefCell<Vec<Weak<Program>>>,
    /// A popup's place, from its owner's inside.
    offset: Cell<(f64, f64)>,
    grab: Cell<bool>, /** The last `Move` sent. */ told: Cell<Option<(i32, i32, u32, u32)>>,
    /// The user is pasting: the key, and what came after it, wait until the browser has said what is pasted.
    waiting: RefCell<Option<Vec<WindowEvent>>>,
    observer: RefCell<Option<(web_sys::ResizeObserver, Closure<dyn FnMut()>)>>,
}
type All = Rc<RefCell<HashMap<u32, Rc<Program>>>>;

pub fn listen(desk: &Rc<Desktop>) {
    let (d, all) = (Rc::downgrade(desk), All::default());
    let a = all.clone();
    desk.client.on_window(move |id, change, pixels| {
        let Some(d) = d.upgrade() else { return };
        let of = |id| a.borrow().get(&id).cloned();
        match change {
            WindowMsg::Open { pid, title, width, height, owner, popup, transparent, at } => {
                let owner = owner.and_then(of);
                let p = Program::open(&d, id, pid, &title, (width, height), owner.as_ref(), popup, transparent, at);
                a.borrow_mut().insert(id, p);
            }
            WindowMsg::Title(t) => if let Some(f) = of(id).and_then(|p| p.frame.clone()) { f.set_title(&t) },
            WindowMsg::Set(s) => if let Some(p) = of(id) { p.set(s) },
            WindowMsg::Frame { width, height } => if let Some(p) = of(id) { p.draw(width, height, pixels) },
            WindowMsg::Close => { let p = a.borrow_mut().remove(&id); if let Some(p) = p { p.close() } }
        }
    });
    // Programs asking for files get the file manager as a chooser over their window (ADR 0024).
    { let (d, a) = (Rc::downgrade(desk), all.clone()); desk.client.on_choose(move |choice, ask, owner| {
        let Some(d) = d.upgrade() else { return };
        // A popup's chooser belongs to the framed window it belongs to.
        let mut p = owner.and_then(|id| a.borrow().get(&id).cloned());
        while let Some(q) = p.clone() && q.frame.is_none() { p = q.owner.as_ref().and_then(Weak::upgrade); }
        let frame = p.and_then(|p| p.frame.clone());
        spawn_local(async move { let paths = super::files::choose(&d, ask, frame).await; d.client.tell(ToKernel::Chosen { choice, paths }); });
    }); }
    { let d = Rc::downgrade(desk); desk.client.on_terminal(move |choice, ask| if let Some(d) = d.upgrade() {
        let client = d.client.clone();
        super::term::open_for(&d, ask, move || client.tell(ToKernel::Chosen { choice, paths: None }));
    }); }
    // A press anywhere but a grabbing window's inside and its popups ends the grab.
    desk.scope.on_capture(&dom::window(), "pointerdown", move |e: PointerEvent| {
        let target = e.target().and_then(|t| t.dyn_into::<web_sys::Node>().ok());
        let grabbing: Vec<Rc<Program>> = all.borrow().values().filter(|p| p.grab.get()).cloned().collect();
        for p in grabbing { if !p.holds(target.as_ref()) { p.grab.set(false); p.send(WindowEvent::Outside); } }
    });
}
fn modifiers(shift: bool, ctrl: bool, alt: bool, meta: bool) -> u32 { [(shift, usi::MOD_SHIFT), (ctrl, usi::MOD_CTRL), (alt, usi::MOD_ALT), (meta, usi::MOD_META)].iter().filter(|m| m.0).map(|m| m.1).sum() }
/// The browser's button masks have right before middle.
fn buttons(b: u16) -> u32 { (b as u32 & 1) | (b as u32 & 2) << 1 | (b as u32 & 4) >> 1 }

/// The address of a picture that CSS can show.
fn picture(w: u32, h: u32, rgba: &[u8]) -> Option<String> {
    let c: HtmlCanvasElement = el("canvas", "").unchecked_into();
    c.set_width(w);
    c.set_height(h);
    let ctx: CanvasRenderingContext2d = c.get_context("2d").ok()??.unchecked_into();
    let data = js::Pixels::new(&Uint8ClampedArray::from(rgba), w, h).ok()?;
    ctx.put_image_data(data.unchecked_ref(), 0.0, 0.0).ok()?;
    c.to_data_url().ok()
}
impl Program {
    #[allow(clippy::too_many_arguments)]
    fn open(desk: &Rc<Desktop>, id: u32, pid: Pid, title: &str, (w, h): (u32, u32), owner: Option<&Rc<Program>>, popup: bool, transparent: bool, at: Option<(i32, i32)>) -> Rc<Program> {
        let canvas: HtmlCanvasElement = el("canvas", "").unchecked_into();
        let (frame, inside, input) = if popup {
            let e = el("div", if transparent { "popup" } else { "popup opaque" }).attr("aria-label", title).with(&[&canvas]);
            style(&e, "width", &format!("{w}px")); style(&e, "height", &format!("{h}px"));
            desk.wm.area.append_child(&e).ok();
            (None, e, None)
        } else {
            let win = desk.wm.open_owned("program", title, (w as f64, h as f64), owner.and_then(|o| o.frame.as_ref()));
            // Takes the keyboard, so that dead keys and input methods work.
            let input: HtmlTextAreaElement = el("textarea", "term-input").attr("aria-label", &format!("Keyboard input for {title}")).attr("autocapitalize", "off").attr("autocomplete", "off").attr("autocorrect", "off").attr("spellcheck", "false").unchecked_into();
            win.body.class_list().add_1("program").ok();
            set_class(&win.body, "transparent", transparent);
            win.body.clone().with(&[&canvas, &input]);
            win.fit(w as f64, h as f64);
            (Some(win.clone()), win.body.clone(), Some(input))
        };
        let p = Rc::new(Program { id, client: desk.client.clone(), wm: desk.wm.clone(), frame, inside, canvas, input, scope: Scope::default(), size: Cell::default(), asked: Cell::default(),
            owner: owner.map(Rc::downgrade), owned: RefCell::default(), offset: Cell::default(), grab: Cell::default(), told: Cell::default(), waiting: RefCell::default(), observer: RefCell::default() });
        if let Some(o) = owner { o.owned.borrow_mut().push(Rc::downgrade(&p)); }
        match (&p.frame, at, owner) {
            (None, at, _) => { let ((ox, oy), (x, y)) = (owner.map_or((0.0, 0.0), |o| o.position()), at.unwrap_or_default()); p.offset.set((x as f64 - ox, y as f64 - oy)); p.follow(); }
            (Some(f), Some((x, y)), _) => f.move_inside(x as f64, y as f64),
            // An owned window opens centred over its owner.
            (Some(f), None, Some(o)) => {
                let ((ox, oy), (ow, oh), (w, h)) = (o.position(), (o.inside.client_width() as f64, o.inside.client_height() as f64), (p.inside.client_width() as f64, p.inside.client_height() as f64));
                f.move_inside((ox + (ow - w) / 2.0).round(), (oy + (oh - h) / 2.0).round());
            }
            _ => {}
        }
        p.measure();
        p.listen();
        if let Some(win) = &p.frame {
            let q = Rc::downgrade(&p);
            win.guard(move || { if let Some(p) = q.upgrade() { p.ask_to_close(pid) } false });
            let q = Rc::downgrade(&p);
            win.on_place(move || if let Some(p) = q.upgrade() { p.moved() });
            if let Some(i) = &p.input { win.focus_on(i); }
        }
        p
    }
    /// Where the inside is, from the top left of the desktop's area.
    fn position(&self) -> (f64, f64) { match &self.frame { Some(f) => f.inside().0, None => self.wm.offset(&self.inside) } }
    /// Shown on the screen: popups only with their owner.
    fn shown(&self) -> bool { self.inside.is_connected() && match &self.frame { Some(f) => f.visible(), None => self.owner.as_ref().and_then(Weak::upgrade).is_some_and(|o| o.shown()) } }
    /// Whether this node is in the inside of this window or of one of its popups.
    fn holds(&self, n: Option<&web_sys::Node>) -> bool { self.canvas.contains(n) || self.owned.borrow().iter().filter_map(Weak::upgrade).any(|p| p.frame.is_none() && p.holds(n)) }
    /// Puts a popup where it belongs, after its owner moved.
    fn follow(&self) {
        if self.frame.is_some() { return; }
        let owner = self.owner.as_ref().and_then(Weak::upgrade);
        let ((ox, oy), (dx, dy)) = (owner.as_ref().map_or((0.0, 0.0), |o| o.position()), self.offset.get());
        style(&self.inside, "left", &format!("{}px", ox + dx)); style(&self.inside, "top", &format!("{}px", oy + dy));
        style(&self.inside, "display", if owner.is_some_and(|o| o.shown()) { "" } else { "none" });
        self.moved();
    }
    /// Tells the program where its window is now, if that changed, and moves its popups along.
    fn moved(&self) {
        if self.size.get().0 > 0 {
            let ((x, y), (dw, dh)) = (self.position(), self.wm.size());
            let ((left, top), now) = (self.frame.as_ref().map_or((0.0, 0.0), |f| f.inside().1), (x.round() as i32, y.round() as i32, dw as u32, dh as u32));
            if self.told.replace(Some(now)) != Some(now) { self.send(WindowEvent::Move { x: now.0, y: now.1, desktop_width: now.2, desktop_height: now.3, left: left.round() as u32, top: top.round() as u32 }); }
        }
        for p in self.owned.borrow().iter().filter_map(Weak::upgrade) { p.follow(); }
    }
    fn set(&self, s: WindowSetting) {
        match (s, &self.frame) {
            (WindowSetting::Position { x, y }, Some(f)) => f.move_inside(x as f64, y as f64),
            (WindowSetting::Position { x, y }, None) => { let (ox, oy) = self.owner.as_ref().and_then(Weak::upgrade).map_or((0.0, 0.0), |o| o.position()); self.offset.set((x as f64 - ox, y as f64 - oy)); self.follow(); }
            (WindowSetting::Size { width, height }, Some(f)) => f.fit(width as f64, height as f64),
            (WindowSetting::Size { width, height }, None) => { style(&self.inside, "width", &format!("{width}px")); style(&self.inside, "height", &format!("{height}px")); }
            (WindowSetting::Resizable(on), Some(f)) => f.set_resizable(on),
            (WindowSetting::Resizable(_), None) => {}
            (WindowSetting::Bare(on), Some(f)) => f.set_bare(on),
            (WindowSetting::Drag { x, y }, Some(f)) => f.drag((x as i8, y as i8)),
            (WindowSetting::Maximized(on), Some(f)) => f.set_mode(if on { Mode::Maximized } else { Mode::Normal }),
            (WindowSetting::Minimize, Some(f)) => f.minimize(),
            (WindowSetting::Bare(_) | WindowSetting::Drag { .. } | WindowSetting::Maximized(_) | WindowSetting::Minimize, None) => {}
            (WindowSetting::Grab(on), _) => self.grab.set(on),
            (WindowSetting::Cursor(c), _) => style(&self.canvas, "cursor", &c),
            (WindowSetting::Pointer { width, height, x, y, pixels }, _) => if let Some(url) = picture(width, height, &pixels) { style(&self.canvas, "cursor", &format!("url({url}) {x} {y}, default")) },
        }
    }
    /// Off the screen, with what it owns. Its descriptor may still be open.
    fn close(&self) {
        self.scope.clear();
        if let Some((o, f)) = self.observer.take() { o.disconnect(); js::after(0.0, move || drop(f)); }
        match &self.frame { Some(f) => f.close_now(), None => self.inside.remove() }
        for p in self.owned.take().iter().filter_map(Weak::upgrade) { p.close(); }
    }
    fn send(&self, event: WindowEvent) { if let Some(w) = &mut *self.waiting.borrow_mut() { w.push(event); return; } self.client.tell(ToKernel::WindowEvent { window: self.id, event }); }
    /// Goes on after a key that pastes.
    fn resume(&self) { for e in self.waiting.take().into_iter().flatten() { self.send(e); } }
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
        let (w, h) = (self.inside.client_width() as u32, self.inside.client_height() as u32);
        let size = (w, h, (dom::window().device_pixel_ratio() * 100.0).round() as u32);
        // A minimized window has no size, which is nothing the program needs to know.
        if w > 0 && h > 0 && self.size.replace(size) != size { self.send(WindowEvent::Resize { width: w, height: h, scale: size.2 }); self.moved(); }
    }
    fn draw(&self, w: u32, h: u32, pixels: JsValue) {
        let shown = || {
            if self.canvas.width() != w { self.canvas.set_width(w); }
            if self.canvas.height() != h { self.canvas.set_height(h); }
            let ctx: CanvasRenderingContext2d = self.canvas.get_context("2d").ok()??.unchecked_into();
            // GL's pictures come drawn (ADR 0025).
            if let Some(b) = pixels.dyn_ref::<web_sys::ImageBitmap>() {
                ctx.clear_rect(0.0, 0.0, w as f64, h as f64);
                let r = ctx.draw_image_with_image_bitmap(b, 0.0, 0.0).ok();
                b.close();
                return r;
            }
            let data = js::Pixels::new(&Uint8ClampedArray::new(&pixels.unchecked_into::<Uint8Array>().buffer()), w, h).ok()?;
            ctx.put_image_data(data.unchecked_ref(), 0.0, 0.0).ok()
        };
        shown();
        // The next picture can come once the screen has shown this one. Hidden pages get no animation frames.
        let (c, window) = (self.client.clone(), self.id);
        let done = move || c.tell(ToKernel::WindowShown { window });
        if self.shown() { dom::window().request_animation_frame(Closure::once_into_js(done).unchecked_ref()).ok(); } else { js::after(100.0, done); }
    }
    fn listen(self: &Rc<Self>) {
        let s = &self.scope;
        for (name, action) in [("pointermove", PointerAction::Move), ("pointerdown", PointerAction::Down), ("pointerup", PointerAction::Up), ("pointerleave", PointerAction::Leave)] {
            let p = Rc::downgrade(self);
            s.on(&self.canvas, name, move |e: PointerEvent| {
                let Some(p) = p.upgrade() else { return };
                // Dragging out of the window keeps going, as programs expect.
                if action == PointerAction::Down { p.canvas.set_pointer_capture(e.pointer_id()).ok(); }
                let all = buttons(e.buttons());
                let send = |action, button: u32| p.send(WindowEvent::Pointer { action, x: e.offset_x(), y: e.offset_y(), button, buttons: all, modifiers: modifiers(e.shift_key(), e.ctrl_key(), e.alt_key(), e.meta_key()), time: e.time_stamp() as u64 as u32 });
                // While one button is down, browsers report the others as movements.
                match (action, e.button()) { (PointerAction::Move, b @ 0..) => send(if all >> b & 1 == 1 { PointerAction::Down } else { PointerAction::Up }, b as u32), (a, b) => send(a, b.max(0) as u32) }
            });
        }
        s.on(&self.canvas, "contextmenu", |e: Event| e.prevent_default());
        // Otherwise the click would take the focus away from the input.
        let p = Rc::downgrade(self);
        s.on(&self.canvas, "mousedown", move |e: Event| { e.prevent_default(); if let Some(i) = p.upgrade().and_then(|p| p.input.clone()) { dom::focus(&i); } });
        let p = Rc::downgrade(self);
        s.on(&self.canvas, "wheel", move |e: WheelEvent| {
            e.prevent_default();
            let Some(p) = p.upgrade() else { return };
            let unit = match e.delta_mode() { 1 => 16.0, 2 => p.size.get().1 as f64, _ => 1.0 };
            p.send(WindowEvent::Wheel { x: e.offset_x(), y: e.offset_y(), dx: (e.delta_x() * unit).round() as i32, dy: (e.delta_y() * unit).round() as i32, modifiers: modifiers(e.shift_key(), e.ctrl_key(), e.alt_key(), e.meta_key()) });
        });
        let p = Rc::downgrade(self);
        let f = Closure::<dyn FnMut()>::new(move || if let Some(p) = p.upgrade() { p.measure(); });
        if let Ok(o) = web_sys::ResizeObserver::new(f.as_ref().unchecked_ref()) { o.observe(&self.inside); *self.observer.borrow_mut() = Some((o, f)); }
        let Some(input) = &self.input else { return };
        for (name, down) in [("keydown", true), ("keyup", false)] {
            let p = Rc::downgrade(self);
            s.on(input, name, move |e: KeyboardEvent| {
                // Alt+Shift belongs to the window manager, and an input method's keys to the input method.
                let Some(p) = p.upgrade().filter(|_| !e.is_composing() && !(down && e.alt_key() && e.shift_key())) else { return };
                let key = e.key();
                let mut one = key.chars();
                let symbol = match (one.next(), one.next()) { (Some(c), None) => c as u32, _ => 0 };
                let m = modifiers(e.shift_key(), e.ctrl_key(), e.alt_key(), e.meta_key());
                let pastes = down && !e.alt_key() && if e.code() == "Insert" { e.shift_key() && !e.ctrl_key() } else { (symbol == 'v' as u32 || symbol == 'V' as u32) && (e.ctrl_key() || e.meta_key()) };
                if pastes && p.waiting.borrow().is_none() {
                    *p.waiting.borrow_mut() = Some(vec![]);
                    // The browser's paste event comes at once, unless it has nothing to paste or does not take this key for it.
                    let p = Rc::downgrade(&p);
                    js::after(PASTE_MS, move || if let Some(p) = p.upgrade() { p.resume(); });
                }
                p.send(WindowEvent::Key { down, repeat: e.repeat(), key: hid(&e.code()), symbol, modifiers: m });
                if pastes { return; }
                // Characters go on to become text. AltGr reports Ctrl+Alt on Windows but still types.
                let types = (symbol != 0 && (m & (usi::MOD_CTRL | usi::MOD_META) == 0 || e.get_modifier_state("AltGraph"))) || key == "Dead" || key == "Process";
                if !types { e.prevent_default(); }
            });
        }
        // The text is on URE's clipboard by now (clipboard.rs), where the program gets it.
        { let p = Rc::downgrade(self); s.on(input, "paste", move |e: Event| { e.prevent_default(); if let Some(p) = p.upgrade() { p.resume(); } }); }
        for name in ["input", "compositionend"] {
            let p = Rc::downgrade(self);
            let i = input.clone();
            s.on(input, name, move |e: Event| { let Some(p) = p.upgrade() else { return }; if js::get(&e, "isComposing").is_truthy() { return; } let t = i.value(); i.set_value(""); for t in split(&t) { p.send(WindowEvent::Text(t.into())); } });
        }
        for (name, on) in [("focus", true), ("blur", false)] { let p = Rc::downgrade(self); s.on(input, name, move |_: Event| if let Some(p) = p.upgrade() { p.send(WindowEvent::Focus(on)); }); }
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
