//! Window manager: windows, focus, stacking, moving, resizing, snapping and the taskbar buttons.
use super::menu::{self, item, line};
use crate::dom::{self, Build, Scope, button, el, icon, set_class, style};
use serde::{Deserialize, Serialize};
use std::{cell::{Cell, RefCell}, collections::BTreeMap, rc::{Rc, Weak}};
use web_sys::{Event, HtmlElement, KeyboardEvent, MouseEvent, PointerEvent};

const MIN_W: f64 = 260.0;
const MIN_H: f64 = 140.0;
const SNAP: f64 = 14.0;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rect { pub x: f64, pub y: f64, pub w: f64, pub h: f64 }
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode { Normal, Maximized, Left, Right }
/// A side of a window: -1 for left and top, 1 for right and bottom. (0, 0) is all of it.
pub type Edge = (i8, i8);
/// Where a drag began, and where the window was.
type Start = (f64, f64, Rect);
pub type Positions = BTreeMap<String, Rect>;

pub struct Win {
    pub id: u32, pub app: String, pub body: HtmlElement, pub scope: Scope,
    root: HtmlElement, title: HtmlElement, max: HtmlElement, task: HtmlElement, task_label: HtmlElement,
    rect: Cell<Rect>, mode: Cell<Mode>, minimized: Cell<bool>, z: Cell<u32>, wm: Weak<Wm>,
    /// Owned windows stay above their owner, have no taskbar button and minimize with it.
    owner: Option<Weak<Win>>, owned: RefCell<Vec<Weak<Win>>>, resizable: Cell<bool>,
    /// Called whenever the window may have moved, been shown or been hidden.
    on_place: RefCell<Vec<Rc<dyn Fn()>>>,
    /// Element that takes the keyboard when the window gets focus.
    focus: RefCell<Option<HtmlElement>>,
    /// Returns false to keep the window open (for example to ask about unsaved changes).
    guard: RefCell<Option<Rc<dyn Fn() -> bool>>>,
    on_close: RefCell<Vec<Box<dyn FnOnce()>>>,
}
pub struct Wm { pub area: HtmlElement, tasks: HtmlElement, wins: RefCell<Vec<Rc<Win>>>, next: Cell<u32>, top: Cell<u32>, /** The window the user chose last. */ current: Cell<u32>, pub positions: RefCell<Positions>, pub on_moved: RefCell<Option<Box<dyn Fn()>>>, scope: Scope }

impl Wm {
    pub fn new(area: HtmlElement, tasks: HtmlElement) -> Rc<Wm> {
        let wm = Rc::new(Wm { area, tasks, wins: RefCell::default(), next: Cell::new(1), top: Cell::new(1), current: Cell::new(0), positions: RefCell::default(), on_moved: RefCell::default(), scope: Scope::default() });
        let w = wm.clone();
        wm.scope.on(&dom::window(), "resize", move |_: Event| for win in w.wins.borrow().iter() { win.place(); });
        let w = wm.clone();
        // Capturing on the document lets shortcuts work whatever has focus.
        wm.scope.on(&dom::window(), "keydown", move |e: KeyboardEvent| if e.alt_key() && e.shift_key() && !e.ctrl_key() && w.shortcut(&e.code()) { e.prevent_default(); });
        wm
    }
    fn shortcut(self: &Rc<Self>, code: &str) -> bool {
        let Some(win) = self.active() else { return if code == "ArrowUp" { self.cycle(1) } else { false } };
        match code {
            "ArrowLeft" => win.set_mode(if win.mode.get() == Mode::Left { Mode::Normal } else { Mode::Left }),
            "ArrowRight" => win.set_mode(if win.mode.get() == Mode::Right { Mode::Normal } else { Mode::Right }),
            "ArrowUp" => win.set_mode(if win.mode.get() == Mode::Maximized { Mode::Normal } else { Mode::Maximized }),
            "ArrowDown" => win.minimize(),
            "KeyW" => win.close(),
            "KeyN" => return self.cycle(1),
            "KeyP" => return self.cycle(-1),
            _ => return false,
        }
        true
    }
    fn cycle(&self, step: isize) -> bool {
        let wins = self.wins.borrow().clone();
        let Some(n) = (!wins.is_empty()).then_some(wins.len() as isize) else { return false };
        let at = self.active().and_then(|a| wins.iter().position(|w| w.id == a.id)).map_or(0, |i| (i as isize + step).rem_euclid(n));
        wins[at as usize].show();
        true
    }
    pub fn active(&self) -> Option<Rc<Win>> {
        let shown = self.wins.borrow().iter().filter(|w| !w.minimized.get()).cloned().collect::<Vec<_>>();
        shown.iter().find(|w| w.id == self.current.get()).or_else(|| shown.iter().max_by_key(|w| w.z.get())).cloned()
    }
    /// Where something is on the desktop, from the top left of its area.
    pub fn offset(&self, e: &HtmlElement) -> (f64, f64) { let (a, r) = (self.area.get_bounding_client_rect(), e.get_bounding_client_rect()); (r.x() - a.x(), r.y() - a.y()) }
    pub fn size(&self) -> (f64, f64) { self.bounds() }
    fn bounds(&self) -> (f64, f64) { (self.area.client_width() as f64, self.area.client_height() as f64) }
    fn refresh(&self) { let a = self.active().map(|w| w.id); for w in self.wins.borrow().iter() { let on = Some(w.id) == a; set_class(&w.root, "active", on); w.task.set_attribute("aria-pressed", if on { "true" } else { "false" }).ok(); } }

    /// The corner or centre where a new window covers the least of the others. Keeps clear of the shortcuts.
    fn free_place(&self, (w, h): (f64, f64)) -> Rect {
        const LEFT: f64 = 124.0;
        let (bw, bh) = self.bounds();
        let (w, h) = (w.min((bw - LEFT - 12.0).max(MIN_W)), h.min((bh - 24.0).max(MIN_H)));
        let (right, bottom) = ((bw - w - 12.0).max(0.0), (bh - h - 12.0).max(0.0));
        let others: Vec<Rect> = self.wins.borrow().iter().filter(|w| !w.minimized.get()).map(|w| w.rect.get()).collect();
        let covered = |x: f64, y: f64| -> f64 { others.iter().map(|o| ((x + w).min(o.x + o.w) - x.max(o.x)).max(0.0) * ((y + h).min(o.y + o.h) - y.max(o.y)).max(0.0)).sum() };
        let left = LEFT.min(right);
        [(left, 12.0), (right, bottom), (right, 12.0), (left, bottom), ((left + right) / 2.0, bottom / 2.0)].into_iter().map(|(x, y)| (covered(x, y), Rect { x, y: y.min(bottom), w, h })).min_by(|a, b| a.0.total_cmp(&b.0)).map_or(Rect { x: 0.0, y: 0.0, w, h }, |p| p.1)
    }
    pub fn open(self: &Rc<Self>, app: &str, title: &str, size: (f64, f64)) -> Rc<Win> { self.open_owned(app, title, size, None) }
    /// A window that belongs to another one, if `owner` is given.
    pub fn open_owned(self: &Rc<Self>, app: &str, title: &str, size: (f64, f64), owner: Option<&Rc<Win>>) -> Rc<Win> {
        let id = self.next.replace(self.next.get() + 1);
        let (bw, bh) = self.bounds();
        let same = self.wins.borrow().iter().filter(|w| w.app == app).count() as f64;
        // Every program has its own idea of its size.
        let mut r = self.positions.borrow().get(app).filter(|_| app != "program").copied().unwrap_or_else(|| self.free_place(size));
        r.w = r.w.min(bw - 16.0).max(MIN_W); r.h = r.h.min(bh - 16.0).max(MIN_H);
        r.x = (r.x + same * 28.0).min(bw - r.w).max(0.0); r.y = (r.y + same * 28.0).min(bh - r.h).max(0.0);
        let control = |i: &str, label: &str, class: &str| el("button", class).attr("type", "button").attr("aria-label", label).attr("title", label).with(&[&icon(i)]);
        let (min, max, close) = (control("min", "Minimize", "control"), control("max", "Maximize", "control"), control("close", "Close", "control close"));
        let title_el = el("span", "title").text(title);
        let bar = el("div", "titlebar").with(&[&icon(app), &title_el, &min, &max, &close]);
        let body = el("div", "win-body");
        let root = el("section", "window").attr("aria-label", title).attr("data-app", app).with(&[&bar, &body]);
        let label = el("span", "").text(title);
        let task = button("task", "").attr("title", title).with(&[&icon(app), &label]);
        let win = Rc::new(Win { id, app: app.into(), body, scope: Scope::default(), root, title: title_el, max, task, task_label: label, rect: Cell::new(r), mode: Cell::new(Mode::Normal), minimized: Cell::new(false), z: Cell::new(0), wm: Rc::downgrade(self), owner: owner.map(Rc::downgrade), owned: RefCell::default(), resizable: Cell::new(true), on_place: RefCell::default(), focus: RefCell::default(), guard: RefCell::default(), on_close: RefCell::default() });
        self.area.append_child(&win.root).ok();
        // An owned window has no button of its own to come back with, so it minimizes only with its owner.
        match owner { Some(o) => { o.owned.borrow_mut().push(Rc::downgrade(&win)); min.set_attribute("hidden", "").ok(); } None => { self.tasks.append_child(&win.task).ok(); } }
        self.wins.borrow_mut().push(win.clone());
        let on = |e: &HtmlElement, f: fn(&Rc<Win>)| { let w = Rc::downgrade(&win); win.scope.click(e, move || if let Some(w) = w.upgrade() { f(&w) }); };
        on(&min, |w| w.minimize());
        on(&win.max, |w| w.set_mode(if w.mode.get() == Mode::Normal { Mode::Maximized } else { Mode::Normal }));
        on(&close, |w| w.close());
        on(&win.task, |w| if w.is_active() { w.minimize() } else { w.show() });
        { let w = Rc::downgrade(&win); win.scope.on(&win.root, "pointerdown", move |_: PointerEvent| if let Some(w) = w.upgrade() { if w.is_active() { w.keep_focus() } else { w.raise() } }); }
        { let w = Rc::downgrade(&win); win.scope.on(&bar, "dblclick", move |_: Event| if let Some(w) = w.upgrade() { w.set_mode(if w.mode.get() == Mode::Normal { Mode::Maximized } else { Mode::Normal }) }); }
        for e in [&bar, &win.task] { let w = Rc::downgrade(&win); win.scope.on(e, "contextmenu", move |e: MouseEvent| if let Some(w) = w.upgrade() { e.prevent_default(); e.stop_propagation(); w.menu((e.client_x() as f64, e.client_y() as f64)); }); }
        // Holding something over a window's button brings the window to the front, so that it can be dropped in it.
        { let w = Rc::downgrade(&win); win.scope.on(&win.task, "dragenter", move |_: Event| if let Some(w) = w.upgrade() { w.show(); }); }
        win.draggable(&bar, (0, 0));
        for (class, edge) in [("n", (0, -1)), ("s", (0, 1)), ("w", (-1, 0)), ("e", (1, 0)), ("nw", (-1, -1)), ("ne", (1, -1)), ("sw", (-1, 1)), ("se", (1, 1))] { let g = el("div", &format!("grip {class}")); win.root.append_child(&g).ok(); win.draggable(&g, edge); }
        win.place();
        win.raise();
        win
    }
}

impl Win {
    pub fn set_title(&self, t: &str) { self.title.set_text_content(Some(t)); self.task_label.set_text_content(Some(t)); self.task.set_title(t); self.root.set_attribute("aria-label", t).ok(); }
    /// Where the inside is, from the top left of the desktop's area, and how wide the frame is at the left and at the top.
    pub fn inside(&self) -> ((f64, f64), (f64, f64)) {
        let Some(wm) = self.wm.upgrade() else { return ((0.0, 0.0), (0.0, 0.0)) };
        let ((x, y), (rx, ry)) = (wm.offset(&self.body), wm.offset(&self.root));
        ((x, y), (x - rx, y - ry))
    }
    /// Puts the inside here, as far as the window stays reachable.
    /// Where a program puts its window. The whole window stays on the desktop where it fits, as window managers keep
    /// windows that programs place: a program does not know the sizes URE gives windows at least.
    pub fn move_inside(&self, x: f64, y: f64) {
        let ((ix, iy), _) = self.inside();
        let r = self.rect.get();
        let (bw, bh) = self.wm.upgrade().map_or((f64::MAX, f64::MAX), |wm| wm.bounds());
        let keep = |v: f64, size: f64, room: f64| if size <= room { v.clamp(0.0, room - size) } else { 0.0 };
        self.mode.set(Mode::Normal);
        self.rect.set(Rect { x: keep(r.x + x - ix, r.w, bw), y: keep(r.y + y - iy, r.h, bh), ..r });
        self.place();
    }
    pub fn set_resizable(&self, on: bool) { self.resizable.set(on); set_class(&self.root, "fixed", !on); if on { self.max.remove_attribute("hidden").ok(); } else { self.max.set_attribute("hidden", "").ok(); self.set_mode(Mode::Normal); } }
    pub fn on_place(&self, f: impl Fn() + 'static) { self.on_place.borrow_mut().push(Rc::new(f)); }
    fn placed(&self) { let f = self.on_place.borrow().clone(); for f in f { f() } }
    pub fn focus_on(&self, e: &HtmlElement) { *self.focus.borrow_mut() = Some(e.clone()); if self.is_active() { dom::focus(e); } }
    /// Makes the inside this large, as far as there is room.
    pub fn fit(&self, w: f64, h: f64) {
        let Some((bw, bh)) = self.wm.upgrade().map(|w| w.bounds()) else { return };
        let mut r = self.rect.get();
        r.w = (w + r.w - self.body.client_width() as f64).clamp(MIN_W, bw.max(MIN_W)); r.h = (h + r.h - self.body.client_height() as f64).clamp(MIN_H, bh.max(MIN_H));
        r.x = r.x.min(bw - r.w).max(0.0); r.y = r.y.min(bh - r.h).max(0.0);
        self.rect.set(r); self.place();
    }
    pub fn guard(&self, f: impl Fn() -> bool + 'static) { *self.guard.borrow_mut() = Some(Rc::new(f)); }
    pub fn on_close(&self, f: impl FnOnce() + 'static) { self.on_close.borrow_mut().push(Box::new(f)); }
    /// Keeps something alive until the window closes.
    pub fn keep<T: 'static>(&self, v: T) { self.on_close(move || drop(v)); }
    /// Shown, in a tab that is itself visible.
    pub fn visible(&self) -> bool { !self.minimized.get() && !dom::doc().hidden() }
    pub fn is_open(&self) -> bool { self.root.is_connected() }
    fn menu(self: &Rc<Self>, at: (f64, f64)) {
        let act = |f: fn(&Win)| { let w = Rc::downgrade(self); move || if let Some(w) = w.upgrade() { f(&w) } };
        menu::open(at, vec![
            if self.minimized.get() { item("up", "Show", "", act(|w| w.show())) } else { item("min", "Minimize", "Alt+Shift+↓", act(|w| w.minimize())) },
            item("max", if self.mode.get() == Mode::Maximized { "Restore" } else { "Maximize" }, "Alt+Shift+↑", act(|w| { w.show(); w.set_mode(if w.mode.get() == Mode::Maximized { Mode::Normal } else { Mode::Maximized }) })),
            item("back", "Left half", "Alt+Shift+←", act(|w| { w.show(); w.set_mode(Mode::Left) })), item("forward", "Right half", "Alt+Shift+→", act(|w| { w.show(); w.set_mode(Mode::Right) })),
            line(), item("close", "Close", "Alt+Shift+W", act(|w| w.close())),
        ]);
    }
    fn is_active(&self) -> bool { self.wm.upgrade().and_then(|w| w.active()).is_some_and(|a| a.id == self.id) }

    fn place(&self) {
        let Some(wm) = self.wm.upgrade() else { return };
        let (bw, bh) = wm.bounds();
        let r = match self.mode.get() {
            Mode::Maximized => Rect { x: 0.0, y: 0.0, w: bw, h: bh }, Mode::Left => Rect { x: 0.0, y: 0.0, w: (bw / 2.0).floor(), h: bh }, Mode::Right => Rect { x: (bw / 2.0).floor(), y: 0.0, w: bw - (bw / 2.0).floor(), h: bh },
            // Always leave enough of the title bar on screen to grab.
            Mode::Normal => { let mut r = self.rect.get(); r.x = r.x.clamp(80.0 - r.w, (bw - 80.0).max(0.0)); r.y = r.y.clamp(0.0, (bh - 32.0).max(0.0)); r }
        };
        for (k, v) in [("left", r.x), ("top", r.y), ("width", r.w), ("height", r.h)] { style(&self.root, k, &format!("{v}px")); }
        set_class(&self.root, "filled", self.mode.get() != Mode::Normal);
        let label = if self.mode.get() == Mode::Normal { "Maximize" } else { "Restore" };
        self.max.set_attribute("aria-label", label).ok(); self.max.set_title(label);
        dom::empty(&self.max); self.max.append_child(&icon(if self.mode.get() == Mode::Normal { "max" } else { "restore" })).ok();
        self.placed();
    }
    pub fn set_mode(&self, m: Mode) { if self.resizable.get() || m == Mode::Normal { self.mode.set(m); } self.place(); }
    /// To the front, without the keyboard, and what it owns above it.
    fn lift(&self) {
        let Some(wm) = self.wm.upgrade() else { return };
        wm.top.set(wm.top.get() + 1); self.z.set(wm.top.get());
        style(&self.root, "z-index", &self.z.get().to_string());
        for w in self.owned.borrow().iter().filter_map(Weak::upgrade) { w.lift(); }
    }
    fn raise(&self) {
        let Some(wm) = self.wm.upgrade() else { return };
        self.lift();
        wm.current.set(self.id);
        wm.refresh();
        let Some(f) = self.focus.borrow().clone() else { return };
        dom::focus(&f);
        self.keep_focus();
    }
    /// After a click in this window: the browser may have moved the focus to something in the window or to a menu, which is right, or nowhere.
    fn keep_focus(&self) {
        let Some(f) = self.focus.borrow().clone() else { return };
        let root = self.root.clone();
        crate::js::after(0.0, move || { let at = dom::doc().active_element(); if !root.contains(at.as_ref().map(|e| e.as_ref())) && !at.is_some_and(|e| e.closest(".context").ok().flatten().is_some()) && !root.class_list().contains("minimized") && root.class_list().contains("active") { dom::focus(&f); } });
    }
    /// Comes to the front, but leaves the keyboard to the frame in it that has it.
    pub fn show_quietly(&self) { let Some(wm) = self.wm.upgrade() else { return }; self.lift(); wm.current.set(self.id); wm.refresh(); }
    /// URE's own keys for windows, that something in this one was given in its place.
    pub fn shortcut(&self, code: &str) -> bool { self.show_quietly(); self.wm.upgrade().is_some_and(|wm| wm.shortcut(code)) }
    pub fn show(&self) {
        // An owned window comes back with its owner.
        if let Some(o) = self.owner.as_ref().and_then(Weak::upgrade).filter(|o| o.minimized.get()) { o.show(); }
        self.minimized.set(false); set_class(&self.root, "minimized", false);
        for w in self.owned.borrow().iter().filter_map(Weak::upgrade) { w.minimized.set(false); set_class(&w.root, "minimized", false); w.placed(); }
        self.raise(); self.placed();
    }
    pub fn minimize(&self) {
        self.minimized.set(true); set_class(&self.root, "minimized", true); self.placed();
        for w in self.owned.borrow().iter().filter_map(Weak::upgrade) { w.minimized.set(true); set_class(&w.root, "minimized", true); w.placed(); }
        let Some(wm) = self.wm.upgrade() else { return };
        match wm.active() { Some(next) => next.raise(), None => wm.refresh() }
    }
    pub fn close(&self) { let g = self.guard.borrow().clone(); if g.is_none_or(|g| g()) { self.close_now(); } }
    pub fn close_now(&self) {
        let Some(wm) = self.wm.upgrade() else { return };
        // Keeps this window alive until we are done with it.
        let Some(me) = ({ let mut w = wm.wins.borrow_mut(); w.iter().position(|w| w.id == self.id).map(|i| w.remove(i)) }) else { return };
        for f in me.on_close.take() { f(); }
        // Owned windows go with their owner, as a program's do.
        for w in me.owned.take().iter().filter_map(Weak::upgrade) { w.close_now(); }
        me.guard.take();
        me.scope.clear();
        me.root.remove(); me.task.remove();
        match wm.active() { Some(next) => next.raise(), None => wm.refresh() }
    }

    /// Without the title bar. The inside keeps its size.
    pub fn set_bare(&self, on: bool) {
        let (w, h) = (self.body.client_width() as f64, self.body.client_height() as f64);
        set_class(&self.root, "bare", on);
        if self.mode.get() == Mode::Normal { self.fit(w, h) } else { self.place() }
    }
    /// Moves the window (edge (0,0)) or resizes it by the given edge while a pointer drags `handle`.
    fn draggable(self: &Rc<Self>, handle: &HtmlElement, edge: Edge) {
        let start: Rc<Cell<Option<Start>>> = Rc::default();
        let (w, s, h) = (Rc::downgrade(self), start.clone(), handle.clone());
        self.scope.on(handle, "pointerdown", move |e: PointerEvent| {
            let Some(w) = w.upgrade() else { return };
            if e.button() != 0 || e.target().is_some_and(|t| wasm_bindgen::JsCast::dyn_ref::<web_sys::Element>(&t).is_some_and(|t| t.closest("button").ok().flatten().is_some())) || !w.can_drag(edge) { return; }
            h.set_pointer_capture(e.pointer_id()).ok();
            s.set(Some((e.client_x() as f64, e.client_y() as f64, w.rect.get())));
        });
        let (w, s) = (Rc::downgrade(self), start.clone());
        self.scope.on(handle, "pointermove", move |e: PointerEvent| if let Some(w) = w.upgrade() { w.dragged(edge, &s, &e); });
        let (w, s) = (Rc::downgrade(self), start);
        self.scope.on(handle, "lostpointercapture", move |e: PointerEvent| if let Some(w) = w.upgrade() { w.dropped(edge, &s, &e); });
    }
    /// The same for a pointer that is pressed already, somewhere inside, until its release.
    pub fn drag(self: &Rc<Self>, edge: Edge) {
        if !self.can_drag(edge) { return; }
        let (start, scope): (Rc<Cell<Option<Start>>>, _) = (Rc::default(), Rc::new(Scope::default()));
        // The listeners hold the scope that holds them, until one of them ends it.
        let end = { let scope = scope.clone(); move || { let scope = scope.clone(); crate::js::after(0.0, move || scope.clear()); } };
        let (w, s, done) = (Rc::downgrade(self), start.clone(), end.clone());
        scope.on(&dom::window(), "pointermove", move |e: PointerEvent| {
            let Some(w) = w.upgrade().filter(|w| e.buttons() != 0 && w.is_open()) else { return done() };
            if s.get().is_none() { s.set(Some((e.client_x() as f64, e.client_y() as f64, w.rect.get()))); }
            w.dragged(edge, &s, &e);
        });
        for name in ["pointerup", "pointercancel"] {
            let (w, s, done) = (Rc::downgrade(self), start.clone(), end.clone());
            scope.on(&dom::window(), name, move |e: PointerEvent| { if let Some(w) = w.upgrade() { w.dropped(edge, &s, &e); } done(); });
        }
    }
    fn can_drag(&self, edge: Edge) -> bool { edge == (0, 0) || self.mode.get() == Mode::Normal && self.resizable.get() }
    fn dragged(&self, edge: Edge, start: &Cell<Option<Start>>, e: &PointerEvent) {
        let Some((x, y, r)) = start.get() else { return };
        let (dx, dy) = (e.client_x() as f64 - x, e.client_y() as f64 - y);
        if edge == (0, 0) {
            if self.mode.get() != Mode::Normal {
                if dx.abs() + dy.abs() < 6.0 { return; }
                // Dragging a filled window detaches it, keeping the pointer over its title bar.
                let r = Rect { x: e.client_x() as f64 - r.w / 2.0, y: 0.0, ..r };
                self.rect.set(r); self.set_mode(Mode::Normal);
                start.set(Some((e.client_x() as f64, e.client_y() as f64, r)));
                return;
            }
            self.rect.set(Rect { x: r.x + dx, y: (r.y + dy).max(0.0), ..r });
        } else {
            let mut n = r;
            if edge.0 > 0 { n.w = (r.w + dx).max(MIN_W); } else if edge.0 < 0 { n.w = (r.w - dx).max(MIN_W); n.x = r.x + r.w - n.w; }
            if edge.1 > 0 { n.h = (r.h + dy).max(MIN_H); } else if edge.1 < 0 { n.h = (r.h - dy).clamp(MIN_H, r.y + r.h); n.y = r.y + r.h - n.h; }
            self.rect.set(n);
        }
        self.place();
    }
    fn dropped(&self, edge: Edge, start: &Cell<Option<Start>>, e: &PointerEvent) {
        let (Some((x, y, _)), Some(wm)) = (start.take(), self.wm.upgrade()) else { return };
        let moved = (e.client_x() as f64 - x).abs() + (e.client_y() as f64 - y).abs() > 2.0;
        if edge == (0, 0) && moved {
            let (bw, _) = wm.bounds();
            let (px, py) = (e.client_x() as f64, e.client_y() as f64);
            if py < SNAP / 2.0 { self.set_mode(Mode::Maximized) } else if px < SNAP { self.set_mode(Mode::Left) } else if px > bw - SNAP { self.set_mode(Mode::Right) }
        }
        if moved && self.mode.get() == Mode::Normal { wm.positions.borrow_mut().insert(self.app.clone(), self.rect.get()); if let Some(f) = &*wm.on_moved.borrow() { f() } }
    }
}
