//! Terminal window: a vt100 screen drawn as DOM rows, so text can be selected, copied and read aloud.
use super::{Desktop, files, ops, menu::{self, item, line}, wm::Win};
use crate::{client::TermEvent, dom::{self, Build, el, style}, js, proto::ToKernel};
use std::{cell::{Cell, RefCell}, num::NonZeroU16, rc::Rc};
use usi::SpawnArgs;
use vt100::{Callbacks, Color, MouseProtocolMode, Parser, Screen};
use web_sys::{ClipboardEvent, Event, HtmlElement, HtmlTextAreaElement, KeyboardEvent, MouseEvent, WheelEvent};
use wasm_bindgen::{JsCast, prelude::Closure};
use wasm_bindgen_futures::spawn_local;

const SCROLLBACK: usize = 5000;
const PALETTE: [&str; 16] = ["#1d2530", "#e5636e", "#6fc28b", "#dcb267", "#6ba6ee", "#b98ae0", "#57bdc4", "#c8d0da", "#627082", "#f28a92", "#93dba9", "#efcb8b", "#94c0f7", "#d0abee", "#83d8dd", "#f3f6fa"];

fn nz(n: u16) -> NonZeroU16 { NonZeroU16::new(n).unwrap_or(NonZeroU16::MIN) }
fn css(c: Color) -> Option<String> {
    match c {
        Color::Default => None, Color::Rgb(r, g, b) => Some(format!("rgb({r},{g},{b})")), Color::Idx(i @ 0..16) => Some(PALETTE[i as usize].into()),
        Color::Idx(i @ 16..232) => { let v = |n: u8| if n == 0 { 0 } else { 55 + n as u16 * 40 }; let n = i - 16; Some(format!("rgb({},{},{})", v(n / 36), v(n / 6 % 6), v(n % 6))) }
        Color::Idx(i) => { let v = 8 + (i as u16 - 232) * 10; Some(format!("rgb({v},{v},{v})")) }
    }
}
/// Answers that the program is waiting for, and title changes.
#[derive(Default)]
struct Events { answers: Vec<u8>, title: Option<String> }
impl Callbacks for Events {
    fn set_window_title(&mut self, _: &mut Screen, t: &[u8]) { self.title = Some(String::from_utf8_lossy(t).into_owned()); }
    fn unhandled_csi(&mut self, s: &mut Screen, i1: Option<u8>, _: Option<u8>, params: &[&[u16]], c: char) {
        match (i1, params.first().and_then(|p| p.first()), c) {
            (None, Some(6), 'n') => { let (r, c) = s.cursor_position(); self.answers.extend(format!("\x1b[{};{}R", r + 1, c + 1).bytes()); }
            (None, Some(5), 'n') => self.answers.extend(b"\x1b[0n"),
            (None, _, 'c') => self.answers.extend(b"\x1b[?62;22c"),
            _ => {}
        }
    }
}
/// What a key sends to the program, or None when the browser should handle it.
pub fn key_bytes(key: &str, ctrl: bool, alt: bool, shift: bool, app_cursor: bool) -> Option<Vec<u8>> {
    let modifier = 1 + shift as u8 + 2 * alt as u8 + 4 * ctrl as u8;
    let arrow = |c: char| if modifier > 1 { format!("\x1b[1;{modifier}{c}") } else if app_cursor { format!("\x1bO{c}") } else { format!("\x1b[{c}") };
    let tilde = |n: u8| if modifier > 1 { format!("\x1b[{n};{modifier}~") } else { format!("\x1b[{n}~") };
    let s = match key {
        "Enter" => "\r".into(), "Backspace" => if ctrl { "\x17".into() } else if alt { "\x1b\x7f".into() } else { "\x7f".into() }, "Escape" => "\x1b".into(), "Tab" => if shift { "\x1b[Z".into() } else { "\t".into() },
        "ArrowUp" => arrow('A'), "ArrowDown" => arrow('B'), "ArrowRight" => arrow('C'), "ArrowLeft" => arrow('D'), "Home" => arrow('H'), "End" => arrow('F'),
        "Insert" => tilde(2), "Delete" => tilde(3), "PageUp" => tilde(5), "PageDown" => tilde(6),
        "F1" => "\x1bOP".into(), "F2" => "\x1bOQ".into(), "F3" => "\x1bOR".into(), "F4" => "\x1bOS".into(), "F5" => tilde(15), "F6" => tilde(17), "F7" => tilde(18), "F8" => tilde(19), "F9" => tilde(20), "F10" => tilde(21), "F11" => tilde(23), "F12" => tilde(24),
        k => {
            let mut it = k.chars();
            let (Some(c), None) = (it.next(), it.next()) else { return None };
            if ctrl { let b = match c.to_ascii_lowercase() { c @ 'a'..='z' => c as u8 - b'a' + 1, ' ' | '@' => 0, '[' => 27, '\\' => 28, ']' => 29, '^' => 30, '_' | '/' => 31, _ => return None }; let mut v = vec![b]; if alt { v.insert(0, 27); } return Some(v); }
            // Plain text arrives through the input event, which also covers dead keys and input methods.
            if alt { format!("\x1b{c}") } else { return None }
        }
    };
    Some(s.into_bytes())
}

struct Term {
    desk: Rc<Desktop>, win: Rc<Win>, parser: RefCell<Parser<Events>>, id: Cell<u32>, ended: Cell<bool>,
    screen: HtmlElement, input: HtmlTextAreaElement, probe: HtmlElement, rows: RefCell<Vec<(HtmlElement, String)>>, cursor: HtmlElement,
    cell: Cell<(f64, f64)>, painting: Cell<bool>, size: Cell<(u16, u16)>,
    after: After,
    /// Typed before the program was started.
    early: RefCell<Vec<u8>>,
}

/// Whether the window closes with its program: only if that went well, never, so that one sees the result, or always.
#[derive(Clone, Copy, PartialEq)]
enum After { Close, Stay, CloseAlways }

/// Opens a terminal running the shell, or the given program.
pub fn open(desk: &Rc<Desktop>, cwd: &str, program: Option<Vec<String>>) {
    let after = if program.is_some() { After::Stay } else { After::Close };
    let args = SpawnArgs { argv: program.unwrap_or_default(), env: Some(super::shell_env()), cwd: Some(cwd.into()), grants: Some(super::shell_grants()), ..SpawnArgs::default() };
    start(desk, "Terminal", args, after);
}
/// For a program (`xterm -e`). `closed` is called with the window's end.
pub fn open_for(desk: &Rc<Desktop>, ask: usi::Terminal, closed: impl FnOnce() + 'static) {
    let mut args = ask.args;
    // Programs that begin without a terminal have no name for one.
    let env = args.env.get_or_insert_default();
    env.retain(|(k, _)| k != "TERM");
    env.push(("TERM".into(), "xterm-256color".into()));
    let win = start(desk, ask.title.as_deref().unwrap_or("Terminal"), args, if ask.hold { After::Stay } else { After::CloseAlways });
    win.on_close(closed);
}
/// `args` without a command: the shell.
fn start(desk: &Rc<Desktop>, title: &str, args: SpawnArgs, after: After) -> Rc<Win> {
    let win = desk.wm.open("terminal", title, (740.0, 440.0));
    let input: HtmlTextAreaElement = el("textarea", "term-input").attr("aria-label", "Terminal input").attr("autocapitalize", "off").attr("autocomplete", "off").attr("autocorrect", "off").attr("spellcheck", "false").unchecked_into();
    let probe = el("span", "term-probe").text(&"W".repeat(50));
    let (screen, cursor) = (el("div", "term-screen").attr("role", "log"), el("div", "term-cursor"));
    win.body.class_list().add_1("term").ok();
    win.body.clone().with(&[&screen, &cursor, &input, &probe]);
    let t = Rc::new(Term { desk: desk.clone(), win: win.clone(), parser: RefCell::new(Parser::new_with_callbacks(nz(24), nz(80), SCROLLBACK, Events::default())), id: Cell::new(0), ended: Cell::default(), screen, input, probe, rows: RefCell::default(), cursor, cell: Cell::new((8.0, 17.0)), painting: Cell::default(), size: Cell::new((80, 24)), after, early: RefCell::default() });
    t.measure();
    t.listen();
    win.focus_on(&t.input);
    let starting = t.clone();
    spawn_local(async move {
        let t = starting;
        // Until the built-in packages are in place there is only the small shell.
        let argv = if !args.argv.is_empty() { args.argv } else if ops::exists(&t.desk, "/usr/bin/bash").await { vec!["bash".into()] } else { vec!["/system/bin/sh".into()] };
        if !t.win.is_open() { return; }
        let args = SpawnArgs { argv, ..args };
        let (cols, rows) = t.size.get();
        let weak = Rc::downgrade(&t);
        t.id.set(t.desk.client.term_open(cols, rows, args, move |e| if let Some(t) = weak.upgrade() { t.event(e) }));
        let typed = t.early.take();
        t.send(&typed);
    });
    let keep = t.clone();
    win.on_close(move || { keep.desk.client.term_close(keep.id.get()); });
    win
}

impl Term {
    fn send(&self, data: &[u8]) {
        if self.ended.get() || data.is_empty() { return; }
        if self.id.get() == 0 { self.early.borrow_mut().extend(data); return; }
        self.parser.borrow_mut().screen_mut().set_scrollback(0);
        self.desk.client.tell(ToKernel::TermInput { term: self.id.get(), data: data.into() });
    }
    fn paste(&self, text: &str) {
        let text = text.replace("\r\n", "\r").replace('\n', "\r");
        // A pasted escape could end the bracket early and run commands.
        if self.parser.borrow().screen().bracketed_paste() { self.send(format!("\x1b[200~{}\x1b[201~", text.replace('\x1b', "")).as_bytes()) } else { self.send(text.as_bytes()) }
    }
    fn listen(self: &Rc<Self>) {
        let s = &self.win.scope;
        let t = Rc::downgrade(self);
        s.on(&self.input, "keydown", move |e: KeyboardEvent| {
            let Some(t) = t.upgrade() else { return };
            let (c, a, sh) = (e.ctrl_key(), e.alt_key(), e.shift_key());
            if t.ended.get() { if e.key() == "Enter" { e.prevent_default(); t.win.close(); } return; }
            // Copy and paste; Alt+Shift belongs to the window manager.
            if e.is_composing() || e.meta_key() || (a && sh) || (c && sh && matches!(e.code().as_str(), "KeyC" | "KeyV")) { if c && sh && e.code() == "KeyC" { e.prevent_default(); dom::doc().unchecked_into::<web_sys::HtmlDocument>().exec_command("copy").ok(); } return; }
            if sh && matches!(e.key().as_str(), "PageUp" | "PageDown") { e.prevent_default(); t.scroll(if e.key() == "PageUp" { 1 } else { -1 } * t.size.get().1 as i64 / 2); return; }
            let app = t.parser.borrow().screen().application_cursor();
            if let Some(b) = key_bytes(&e.key(), c, a, sh, app) { e.prevent_default(); t.send(&b); t.paint_soon(); }
        });
        let t = Rc::downgrade(self);
        s.on(&self.input, "input", move |e: Event| { let Some(t) = t.upgrade() else { return }; if js::get(&e, "isComposing").is_truthy() { return; } let v = t.input.value(); t.input.set_value(""); t.send(v.as_bytes()); });
        let t = Rc::downgrade(self);
        s.on(&self.input, "compositionend", move |_: Event| { let Some(t) = t.upgrade() else { return }; let v = t.input.value(); t.input.set_value(""); t.send(v.as_bytes()); });
        let t = Rc::downgrade(self);
        s.on(&self.input, "paste", move |e: ClipboardEvent| { e.prevent_default(); if let (Some(t), Some(d)) = (t.upgrade(), e.clipboard_data()) { t.paste(&d.get_data("text/plain").unwrap_or_default()); } });
        let t = Rc::downgrade(self);
        s.on(&self.win.body, "wheel", move |e: WheelEvent| {
            let Some(t) = t.upgrade() else { return };
            e.prevent_default();
            let lines = if e.delta_mode() == 1 { e.delta_y() } else { e.delta_y() / t.cell.get().1 };
            let lines = (if lines < 0.0 { lines.floor() } else { lines.ceil() }) as i64;
            let (alt, mouse) = { let p = t.parser.borrow(); (p.screen().alternate_screen(), p.screen().mouse_protocol_mode() != MouseProtocolMode::None) };
            if alt && !mouse { t.send(if lines < 0 { b"\x1b[A" as &[u8] } else { b"\x1b[B" }.repeat(lines.unsigned_abs().min(5) as usize).as_slice()) } else { t.scroll(-lines) }
        });
        let t = Rc::downgrade(self);
        s.on(&self.win.body, "contextmenu", move |e: MouseEvent| if let Some(t) = t.upgrade() {
            e.prevent_default(); e.stop_propagation();
            let text = dom::window().get_selection().ok().flatten().map(|s| String::from(s.to_string())).unwrap_or_default();
            let (a, b) = (t.clone(), t.clone());
            menu::open((e.client_x() as f64, e.client_y() as f64), vec![
                item("copy", "Copy", "Ctrl+Shift+C", { let (d, t) = (t.desk.clone(), text.clone()); move || d.copy(&t) }).off(text.is_empty()),
                item("paste", "Paste", "Ctrl+Shift+V", move || { let t = a.clone(); wasm_bindgen_futures::spawn_local(async move { match dom::paste_text().await { Some(x) => { t.desk.pasted(x.clone()); t.paste(&x) } None => t.desk.notify("The browser did not allow reading the clipboard. Ctrl+Shift+V works without its permission.", true) } dom::focus(&t.input); }) }),
                line(),
                item("files", "Open Files", "", move || files::open(&b.desk, files::HOME)),
            ]);
        });
        // Clicking types into the terminal, unless the click selected text.
        let t = Rc::downgrade(self);
        s.on(&self.win.body, "mouseup", move |_: Event| if let Some(t) = t.upgrade() { let none = dom::window().get_selection().ok().flatten().is_none_or(|s| s.is_collapsed()); if none { dom::focus(&t.input); } });
        let t = Rc::downgrade(self);
        let f = Closure::<dyn FnMut()>::new(move || if let Some(t) = t.upgrade() { t.measure(); });
        if let Ok(o) = web_sys::ResizeObserver::new(f.as_ref().unchecked_ref()) { o.observe(&self.win.body); self.win.on_close(move || { o.disconnect(); js::after(0.0, move || drop(f)); }); }
    }
    fn scroll(&self, lines: i64) { { let mut p = self.parser.borrow_mut(); let at = p.screen().scrollback() as i64 + lines; p.screen_mut().set_scrollback(at.max(0) as usize); } self.paint(); }

    /// Fits the character grid to the window.
    fn measure(&self) {
        let r = self.probe.get_bounding_client_rect();
        if r.width() == 0.0 { return; }
        self.cell.set((r.width() / 50.0, r.height()));
        let (w, h) = ((self.win.body.client_width() - 16) as f64, (self.win.body.client_height() - 12) as f64);
        let size = ((w / self.cell.get().0).floor().clamp(2.0, 1000.0) as u16, (h / self.cell.get().1).floor().clamp(1.0, 500.0) as u16);
        if size != self.size.replace(size) {
            self.parser.borrow_mut().set_size(nz(size.1), nz(size.0));
            if self.id.get() != 0 { self.desk.client.tell(ToKernel::TermResize { term: self.id.get(), cols: size.0, rows: size.1 }); }
        }
        self.paint();
    }
    fn event(self: &Rc<Self>, e: TermEvent) {
        match e {
            TermEvent::Output(b) => {
                let (answers, title) = { let mut p = self.parser.borrow_mut(); p.process(&b); let e = p.callbacks_mut(); (std::mem::take(&mut e.answers), e.title.take()) };
                self.send_answers(answers);
                if let Some(t) = title { self.win.set_title(if t.is_empty() { "Terminal" } else { &t }); }
                // The kernel sends more only once this much has been processed, so a flood cannot pile up here.
                self.desk.client.tell(ToKernel::TermAck { term: self.id.get(), bytes: b.len() as u32 });
            }
            TermEvent::Exited(s) => {
                self.ended.set(true);
                if s.error.is_none() && match self.after { After::Close => s.code == 0, After::Stay => false, After::CloseAlways => true } { self.win.close_now(); return; }
                let why = s.error.map(|e| format!(": {e}")).or(s.signal.map(|s| format!(" (signal {})", s.name()))).unwrap_or_default();
                self.parser.borrow_mut().process(format!("\r\n\x1b[0;2m[The program ended with code {}{why}. Press Enter to close.]\x1b[0m", s.code).as_bytes());
            }
        }
        self.paint_soon();
    }
    fn send_answers(&self, a: Vec<u8>) { if !a.is_empty() && !self.ended.get() { self.desk.client.tell(ToKernel::TermInput { term: self.id.get(), data: a }); } }
    fn paint_soon(self: &Rc<Self>) {
        if self.painting.replace(true) { return; }
        let t = Rc::downgrade(self);
        let f = Closure::once_into_js(move || if let Some(t) = t.upgrade() { t.painting.set(false); t.paint(); });
        dom::window().request_animation_frame(f.unchecked_ref()).ok();
    }
    /// Redraws the rows that changed.
    fn paint(&self) {
        let p = self.parser.borrow();
        let s = p.screen();
        let (n_rows, n_cols) = s.size();
        let mut rows = self.rows.borrow_mut();
        while rows.len() > n_rows.get() as usize { if let Some((e, _)) = rows.pop() { e.remove(); } }
        while rows.len() < n_rows.get() as usize { let e = el("div", "term-row"); self.screen.append_child(&e).ok(); rows.push((e, String::new())); }
        for (i, (e, old)) in rows.iter_mut().enumerate() { let html = row_html(s, i as u16, n_cols.get()); if html != *old { e.set_inner_html(&html); *old = html; } }
        let ((r, c), (w, h)) = (s.cursor_position(), self.cell.get());
        let r = r as usize + s.scrollback();
        let shown = !s.hide_cursor() && r < n_rows.get() as usize && !self.ended.get();
        for (k, v) in [("display", if shown { "block" } else { "none" }.to_string()), ("left", format!("{}px", 8.0 + c as f64 * w)), ("top", format!("{}px", 6.0 + r as f64 * h)), ("width", format!("{w}px")), ("height", format!("{h}px"))] { style(&self.cursor, k, &v); }
        // Input methods show their candidates next to the cursor.
        style(&self.input, "left", &format!("{}px", 8.0 + c as f64 * w)); style(&self.input, "top", &format!("{}px", 6.0 + r as f64 * h));
    }
}
/// One row as HTML, merging neighbouring cells of the same style.
fn row_html(s: &Screen, row: u16, cols: u16) -> String {
    let (mut out, mut run, mut current) = (String::new(), String::new(), String::new());
    let mut flush = |run: &mut String, style: &str| { if !run.is_empty() { if style.is_empty() { out += run; } else { out += &format!("<span style=\"{style}\">{run}</span>"); } run.clear(); } };
    let last = (0..cols).rev().find(|c| s.cell(row, *c).is_some_and(|c| c.has_contents() || c.bgcolor() != Color::Default || c.inverse())).map_or(0, |c| c + 1);
    for c in 0..last {
        let Some(cell) = s.cell(row, c) else { continue };
        if cell.is_wide_continuation() { continue; }
        let (mut fg, mut bg) = (css(cell.fgcolor()), css(cell.bgcolor()));
        if cell.inverse() { (fg, bg) = (Some(bg.unwrap_or("var(--term-bg)".into())), Some(fg.unwrap_or("var(--term-fg)".into()))); }
        let mut st = String::new();
        if let Some(f) = fg { st += &format!("color:{f};"); }
        if let Some(b) = bg { st += &format!("background:{b};"); }
        for (on, css) in [(cell.bold(), "font-weight:700;"), (cell.dim(), "opacity:.65;"), (cell.italic(), "font-style:italic;"), (cell.underline(), "text-decoration:underline;")] { if on { st += css; } }
        // Characters that fallback fonts may draw at another width get their own box, which keeps columns aligned.
        let text = if cell.has_contents() { cell.contents() } else { " " };
        if cell.is_wide() || !text.is_ascii() { st += &format!("display:inline-block;overflow:hidden;vertical-align:top;height:1lh;width:{}ch;", if cell.is_wide() { 2 } else { 1 }); flush(&mut run, &current); current.clear(); }
        if st != current { flush(&mut run, &current); current = st; }
        for ch in text.chars() { match ch { '<' => run += "&lt;", '&' => run += "&amp;", c => run.push(c) } }
        if cell.is_wide() || !text.is_ascii() { flush(&mut run, &current); current.clear(); }
    }
    flush(&mut run, &current);
    out
}

#[cfg(test)]
mod tests {
    use super::key_bytes;
    #[test]
    fn keys_send_what_programs_expect() {
        let k = |key, ctrl, alt, shift, app| key_bytes(key, ctrl, alt, shift, app).map(|b| String::from_utf8(b).unwrap());
        for (got, want) in [(k("Enter", false, false, false, false), "\r"), (k("c", true, false, false, false), "\x03"), (k("ArrowUp", false, false, false, false), "\x1b[A"), (k("ArrowUp", false, false, false, true), "\x1bOA"), (k("ArrowLeft", true, false, false, true), "\x1b[1;5D"), (k("Tab", false, false, true, false), "\x1b[Z"), (k("b", false, true, false, false), "\x1bb"), (k("Delete", false, false, false, false), "\x1b[3~")] { assert_eq!(got.as_deref(), Some(want)); }
        for key in ["a", "é", "Shift", "Dead"] { assert_eq!(k(key, false, false, false, false), None, "{key} is text or nothing"); }
    }
}
