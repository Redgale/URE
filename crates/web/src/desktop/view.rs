//! A view of files that can be selected, opened, renamed and dragged. The desktop and Files both use it.
use super::{Desktop, info::Known};
use crate::dom::{self, Build, Scope, el, escape, set_class, style};
use shelf::{grid::{self, Places}, names::{self, Item}};
use std::{cell::{Cell, RefCell}, collections::BTreeSet, fmt::Write, rc::{Rc, Weak}};
use wasm_bindgen::JsCast;
use web_sys::{DragEvent, Element, Event, HtmlElement, HtmlInputElement, KeyboardEvent, MouseEvent, PointerEvent};

/// Size of a place for an icon on the desktop, and the space around them.
const CELL: (f64, f64) = (104.0, 96.0);
const EDGE: f64 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Layout { Icons, Details, Desktop }
#[derive(Clone, PartialEq)]
pub struct Shown { pub item: Item, pub path: String, pub known: Known }
/// What a view is part of.
pub trait Owner {
    fn activate(&self, items: Vec<Shown>);
    /// For the selected items, or for the place itself when there are none.
    fn menu(&self, at: (f64, f64));
    fn selection_changed(&self) {}
    fn renamed(&self, item: Shown, name: String);
    fn key(&self, _: &KeyboardEvent) -> bool { false }
    fn moved(&self) {}
}
pub struct View {
    pub root: HtmlElement, desk: Rc<Desktop>, layout: Cell<Layout>, owner: RefCell<Option<Weak<dyn Owner>>>,
    shown: RefCell<Vec<Shown>>, selected: RefCell<BTreeSet<String>>, /** Where the keyboard is. */ cursor: RefCell<Option<String>>, /** Where a range starts. */ anchor: RefCell<Option<String>>,
    typed: RefCell<(f64, String)>, renaming: Cell<bool>, /** To be selected once they appear. */ wanted: RefCell<Vec<String>>, band: RefCell<Option<Band>>,
    /// Desktop only: places the user chose, and places in use.
    pub saved: RefCell<Places>, places: RefCell<Places>,
    scope: Scope,
}
struct Band { from: (f64, f64), before: BTreeSet<String>, element: HtmlElement }

fn name_of(e: &Element) -> Option<String> { e.get_attribute("data-name") }
fn item_at(e: &Event) -> Option<Element> { e.target()?.dyn_into::<Element>().ok()?.closest(".item").ok().flatten() }

impl View {
    pub fn new(desk: &Rc<Desktop>, root: HtmlElement, layout: Layout) -> Rc<View> {
        let root = root.attr("role", "listbox").attr("aria-multiselectable", "true").attr("tabindex", "0");
        let v = Rc::new(View { root, desk: desk.clone(), layout: Cell::new(layout), owner: RefCell::default(), shown: RefCell::default(), selected: RefCell::default(), cursor: RefCell::default(), anchor: RefCell::default(), typed: RefCell::default(), renaming: Cell::default(), wanted: RefCell::default(), band: RefCell::default(), saved: RefCell::default(), places: RefCell::default(), scope: Scope::default() });
        v.set_layout(layout);
        v.listen();
        v
    }
    pub fn own(&self, o: Weak<dyn Owner>) { *self.owner.borrow_mut() = Some(o); }
    fn owner(&self) -> Option<Rc<dyn Owner>> { self.owner.borrow().as_ref().and_then(Weak::upgrade) }
    pub fn layout(&self) -> Layout { self.layout.get() }
    pub fn set_layout(&self, l: Layout) { self.layout.set(l); for (c, x) in [("icons", Layout::Icons), ("details", Layout::Details), ("desk", Layout::Desktop)] { set_class(&self.root, c, l == x); } self.draw(); }
    pub fn busy(&self) -> bool { self.renaming.get() || self.band.borrow().is_some() }

    /// Shows these items, keeping what is selected. Does nothing when they are the same as before.
    pub fn show(&self, items: Vec<Shown>) {
        if self.busy() || (*self.shown.borrow() == items && self.root.has_child_nodes()) { return; }
        *self.shown.borrow_mut() = items;
        self.draw();
        let found: BTreeSet<String> = { let w = self.wanted.borrow(); self.shown.borrow().iter().map(|s| &s.item.name).filter(|n| w.contains(n)).cloned().collect() };
        if let Some(f) = found.first() { self.wanted.borrow_mut().clear(); self.put_cursor(f); *self.anchor.borrow_mut() = Some(f.clone()); self.select(found); }
    }
    pub fn select_new(&self, names: Vec<String>) { *self.wanted.borrow_mut() = names; }
    pub fn draw(&self) {
        let (top, left) = (self.root.scroll_top(), self.root.scroll_left());
        let shown = self.shown.borrow();
        let names: BTreeSet<&str> = shown.iter().map(|s| s.item.name.as_str()).collect();
        let was = self.selected.borrow().len();
        self.selected.borrow_mut().retain(|n| names.contains(n.as_str()));
        let desktop = self.layout.get() == Layout::Desktop;
        if desktop { *self.places.borrow_mut() = grid::arrange(&shown.iter().map(|s| s.item.name.clone()).collect::<Vec<_>>(), &self.saved.borrow(), self.size()); }
        let (selected, places, details) = (self.selected.borrow(), self.places.borrow(), self.layout.get() == Layout::Details);
        let mut h = String::with_capacity(shown.len() * 400);
        for s in shown.iter() {
            let (name, path, label) = (escape(&s.item.name), escape(&s.path), escape(&s.known.label));
            write!(h, "<div class=\"item{}\" role=\"option\" draggable=\"true\" data-name=\"{name}\" data-path=\"{path}\" aria-selected=\"{}\" title=\"{label}\"", if self.desk.is_cut(&s.path) { " cut" } else { "" }, selected.contains(&s.item.name)).ok();
            if s.item.dir { write!(h, " data-drop=\"{path}\"").ok(); } else if s.known.runs { write!(h, " data-run=\"{path}\"").ok(); }
            if desktop && let Some(p) = places.get(&s.item.name) { write!(h, " style=\"left:{}px;top:{}px\"", EDGE + p.0 as f64 * CELL.0, EDGE + p.1 as f64 * CELL.1).ok(); }
            write!(h, "><span class=\"pic\">{}</span><span class=\"name\">{label}</span>", s.known.picture()).ok();
            if details { write!(h, "<span class=\"size\">{}</span><span class=\"time\">{}</span><span class=\"type\">{}</span>", if s.item.dir { String::new() } else { dom::size_text(s.item.size) }, escape(&dom::time_text(s.item.mtime_ms)), escape(s.known.ty.label)).ok(); }
            h += "</div>";
        }
        if shown.is_empty() && !desktop { h += "<p class=\"nothing\">Nothing here.</p>"; }
        self.root.set_inner_html(&h);
        self.root.set_scroll_top(top); self.root.set_scroll_left(left);
        let changed = was != selected.len();
        drop((shown, selected, places));
        if changed && let Some(o) = self.owner() { o.selection_changed(); }
    }

    // ---- Selecting ----
    pub fn chosen(&self) -> Vec<Shown> { let s = self.selected.borrow(); self.shown.borrow().iter().filter(|i| s.contains(&i.item.name)).cloned().collect() }
    pub fn paths(&self) -> Vec<String> { self.chosen().into_iter().map(|s| s.path).collect() }
    pub fn all(&self) -> Vec<Shown> { self.shown.borrow().clone() }
    pub fn select(&self, names: BTreeSet<String>) {
        *self.selected.borrow_mut() = names;
        let s = self.selected.borrow();
        for e in self.elements() { let on = name_of(&e).is_some_and(|n| s.contains(&n)); e.set_attribute("aria-selected", if on { "true" } else { "false" }).ok(); }
        drop(s);
        if let Some(o) = self.owner() { o.selection_changed(); }
    }
    pub fn select_one(&self, name: &str) { self.put_cursor(name); *self.anchor.borrow_mut() = Some(name.into()); self.select([name.to_string()].into()); }
    fn put_cursor(&self, name: &str) {
        *self.cursor.borrow_mut() = Some(name.into());
        if let Some(e) = self.element(name) { let o = web_sys::ScrollIntoViewOptions::new(); o.set_block(web_sys::ScrollLogicalPosition::Nearest); e.scroll_into_view_with_scroll_into_view_options(&o); }
    }
    fn elements(&self) -> Vec<Element> { let c = self.root.children(); (0..c.length()).filter_map(|i| c.item(i)).filter(|e| e.has_attribute("data-name")).collect() }
    fn element(&self, name: &str) -> Option<Element> { self.elements().into_iter().find(|e| name_of(e).as_deref() == Some(name)) }
    fn range(&self, to: &str) -> BTreeSet<String> {
        let shown = self.shown.borrow();
        let at = |n: &str| shown.iter().position(|s| s.item.name == n);
        let (Some(b), a) = (at(to), self.anchor.borrow().as_deref().and_then(at)) else { return BTreeSet::new() };
        let a = a.unwrap_or(b);
        shown[a.min(b)..=a.max(b)].iter().map(|s| s.item.name.clone()).collect()
    }
    fn click(&self, name: &str, ctrl: bool, shift: bool) {
        if shift { let r = self.range(name); self.put_cursor(name); self.select(r); }
        else if ctrl { let mut s = self.selected.borrow().clone(); if !s.remove(name) { s.insert(name.into()); } self.put_cursor(name); *self.anchor.borrow_mut() = Some(name.into()); self.select(s); }
        else { self.select_one(name); }
    }

    fn listen(self: &Rc<Self>) {
        let weak = || Rc::downgrade(self);
        let on_item = |e: &Event| item_at(e).and_then(|i| name_of(&i));
        let v = weak();
        self.scope.on(&self.root, "pointerdown", move |e: PointerEvent| {
            let Some(v) = v.upgrade() else { return };
            if e.target().is_some_and(|t| t.dyn_ref::<HtmlInputElement>().is_some()) { return; }
            match on_item(&e) {
                // Pressing selects at once, so that the item can be dragged. A selected one waits for the click, which a drag prevents.
                Some(n) => if !e.ctrl_key() && !e.shift_key() && !e.meta_key() && !v.selected.borrow().contains(&n) { v.select_one(&n); },
                None if e.button() == 0 => v.start_band(&e),
                None => {}
            }
        });
        let v = weak();
        self.scope.on(&self.root, "click", move |e: MouseEvent| if let (Some(v), Some(n)) = (v.upgrade(), on_item(&e)) && e.target().is_none_or(|t| t.dyn_ref::<HtmlInputElement>().is_none()) { v.click(&n, e.ctrl_key() || e.meta_key(), e.shift_key()) });
        let v = weak();
        self.scope.on(&self.root, "dblclick", move |e: MouseEvent| if let Some(v) = v.upgrade() && on_item(&e).is_some() && !v.renaming.get() { v.activate() });
        let v = weak();
        self.scope.on(&self.root, "contextmenu", move |e: MouseEvent| {
            let Some(v) = v.upgrade() else { return };
            if e.target().is_some_and(|t| t.dyn_ref::<HtmlInputElement>().is_some()) { return; }
            e.prevent_default(); e.stop_propagation();
            dom::focus(&v.root);
            match on_item(&e) { Some(n) => if !v.selected.borrow().contains(&n) { v.select_one(&n) }, None => v.select(BTreeSet::new()) }
            if let Some(o) = v.owner() { o.menu((e.client_x() as f64, e.client_y() as f64)); }
        });
        let v = weak();
        self.scope.on(&self.root, "dragstart", move |e: DragEvent| {
            let (Some(v), Some(n), Some(d)) = (v.upgrade(), on_item(&e), e.data_transfer()) else { return };
            if v.renaming.get() { e.prevent_default(); return; }
            if !v.selected.borrow().contains(&n) { v.select_one(&n); }
            let paths = v.paths();
            d.set_effect_allowed("copyMove");
            d.set_data("text/plain", &paths.join("\n")).ok();
            v.desk.drag(paths, v.desk_cell(&e));
        });
        let v = weak();
        self.scope.on(&self.root, "dragend", move |_: DragEvent| if let Some(v) = v.upgrade() { v.desk.drag_over(); });
        let v = weak();
        self.scope.on(&self.root, "keydown", move |e: KeyboardEvent| if let Some(v) = v.upgrade() && !v.renaming.get() && v.key(&e) { e.prevent_default(); e.stop_propagation(); });
        for name in ["pointermove", "pointerup", "lostpointercapture"] {
            let v = weak();
            self.scope.on(&self.root, name, move |e: PointerEvent| if let Some(v) = v.upgrade() { if name == "pointermove" { v.draw_band(&e) } else if let Some(b) = v.band.take() { b.element.remove(); } });
        }
    }
    pub fn activate(&self) { let c = self.chosen(); if !c.is_empty() && let Some(o) = self.owner() { o.activate(c); } }

    // ---- The rectangle drawn with the mouse ----
    fn inside(&self, e: &PointerEvent) -> (f64, f64) { let r = self.root.get_bounding_client_rect(); (e.client_x() as f64 - r.left() + self.root.scroll_left() as f64, e.client_y() as f64 - r.top() + self.root.scroll_top() as f64) }
    fn start_band(&self, e: &PointerEvent) {
        // The scroll bar is not part of the place.
        let r = self.root.get_bounding_client_rect();
        if e.client_x() as f64 - r.left() > self.root.client_width() as f64 { return; }
        let keep = e.ctrl_key() || e.shift_key() || e.meta_key();
        if !keep { self.select(BTreeSet::new()); }
        self.root.set_pointer_capture(e.pointer_id()).ok();
        let element = el("div", "band").attr("hidden", "");
        self.root.append_child(&element).ok();
        *self.band.borrow_mut() = Some(Band { from: self.inside(e), before: self.selected.borrow().clone(), element });
    }
    fn draw_band(&self, e: &PointerEvent) {
        let to = self.inside(e);
        let names = {
            let band = self.band.borrow();
            let Some(b) = &*band else { return };
            let ((x0, x1), (y0, y1)) = ((b.from.0.min(to.0), b.from.0.max(to.0)), (b.from.1.min(to.1), b.from.1.max(to.1)));
            if x1 - x0 + y1 - y0 < 5.0 { return; }
            b.element.remove_attribute("hidden").ok();
            for (k, v) in [("left", x0), ("top", y0), ("width", x1 - x0), ("height", y1 - y0)] { style(&b.element, k, &format!("{v}px")); }
            let mut s = b.before.clone();
            s.extend(self.elements().into_iter().filter(|e| { let e: &HtmlElement = e.unchecked_ref(); let (x, y) = (e.offset_left() as f64, e.offset_top() as f64); x < x1 && x + e.offset_width() as f64 > x0 && y < y1 && y + e.offset_height() as f64 > y0 }).filter_map(|e| name_of(&e)));
            s
        };
        if names != *self.selected.borrow() { self.select(names); }
    }

    // ---- Keyboard ----
    fn key(self: &Rc<Self>, e: &KeyboardEvent) -> bool {
        let (k, ctrl, alt) = (e.key(), e.ctrl_key() || e.meta_key(), e.alt_key());
        if let Some(o) = self.owner() && o.key(e) { return true; }
        if alt { return false; }
        match k.as_str() {
            "ArrowUp" | "ArrowDown" | "ArrowLeft" | "ArrowRight" | "Home" | "End" | "PageUp" | "PageDown" => {
                let Some(n) = self.neighbour(&k) else { return true };
                if e.shift_key() { if self.anchor.borrow().is_none() { *self.anchor.borrow_mut() = self.cursor.borrow().clone(); } let r = self.range(&n); self.put_cursor(&n); self.select(r); } else if ctrl { self.put_cursor(&n); } else { self.select_one(&n); }
            }
            "a" | "A" if ctrl => { let all = self.shown.borrow().iter().map(|s| s.item.name.clone()).collect(); self.select(all) }
            "Escape" if !self.selected.borrow().is_empty() => self.select(BTreeSet::new()),
            "Enter" => self.activate(),
            "F2" => self.rename(),
            "ContextMenu" | "F10" if k != "F10" || e.shift_key() => {
                let r = self.cursor.borrow().as_deref().filter(|c| self.selected.borrow().contains(*c)).and_then(|c| self.element(c)).map_or_else(|| self.root.get_bounding_client_rect(), |e| e.get_bounding_client_rect());
                if let Some(o) = self.owner() { o.menu((r.left() + 24.0, r.top() + 24.0)); }
            }
            k if k.chars().count() == 1 && !ctrl && (k != " " || !self.typed.borrow().1.is_empty()) => {
                let now = js_sys::Date::now();
                let text = { let mut t = self.typed.borrow_mut(); if now - t.0 > 1000.0 { t.1.clear(); } t.0 = now; t.1 += &k.to_lowercase(); t.1.clone() };
                let found = self.shown.borrow().iter().find(|s| s.known.label.to_lowercase().starts_with(&text)).map(|s| s.item.name.clone());
                if let Some(n) = found { self.select_one(&n); }
            }
            _ => return false,
        }
        true
    }
    /// The item that an arrow key leads to: the nearest one in that direction, judged by where it is on the screen.
    fn neighbour(&self, key: &str) -> Option<String> {
        let all = self.elements();
        let (first, last) = (all.first()?, all.last()?);
        let centre = |e: &Element| { let r = e.get_bounding_client_rect(); (r.left() + r.width() / 2.0, r.top() + r.height() / 2.0) };
        let cursor = self.cursor.borrow().clone();
        let Some(now) = cursor.and_then(|c| all.iter().find(|e| name_of(e).as_ref() == Some(&c))) else { return name_of(if matches!(key, "End" | "ArrowUp" | "PageDown") { last } else { first }) };
        let (x, y) = centre(now);
        let page = self.root.client_height() as f64 * 0.9;
        let found = match key {
            "Home" => Some(first), "End" => Some(last),
            _ => all.iter().filter_map(|e| {
                let (a, b) = centre(e);
                let (along, across) = match key { "ArrowLeft" => (x - a, b - y), "ArrowRight" => (a - x, b - y), "ArrowUp" | "PageUp" => (y - b, a - x), _ => (b - y, a - x) };
                let far = if key.starts_with("Page") { (along - page).abs() } else { along };
                (along > 1.0).then_some((far + across.abs() * 3.0, e))
            }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|r| r.1),
        };
        name_of(found.unwrap_or(now))
    }

    // ---- Renaming in place ----
    pub fn rename(self: &Rc<Self>) {
        let chosen = self.chosen();
        let [s] = &chosen[..] else { return };
        let Some(e) = self.element(&s.item.name).and_then(|e| e.query_selector(".name").ok().flatten()) else { return };
        let input: HtmlInputElement = el("input", "rename").attr("type", "text").attr("aria-label", "New name").attr("spellcheck", "false").unchecked_into();
        // A shortcut shows the name written in it, which has no ending.
        let now = s.known.label.clone();
        input.set_value(&now);
        e.set_text_content(None); e.append_child(&input).ok();
        e.parent_element().map(|p| p.set_attribute("draggable", "false"));
        self.renaming.set(true);
        dom::focus(&input);
        let end = if s.item.dir || now != s.item.name { now.len() } else { names::stem(&now) };
        input.set_selection_range(0, now[..end].encode_utf16().count() as u32).ok();
        let scope = Rc::new(Scope::default());
        let finish = { let (v, i, s, scope) = (self.clone(), input.clone(), s.clone(), scope.clone()); Rc::new(move |save: bool| {
            if !v.renaming.replace(false) { return; }
            scope.clear();
            let name = i.value().trim().to_string();
            v.draw();
            dom::focus(&v.root);
            if save && name != now && !name.is_empty() && let Some(o) = v.owner() { o.renamed(s.clone(), name); }
        }) };
        { let f = finish.clone(); scope.on(&input, "keydown", move |e: KeyboardEvent| { e.stop_propagation(); match e.key().as_str() { "Enter" => { e.prevent_default(); f(true) } "Escape" => f(false), _ => {} } }); }
        scope.on(&input, "blur", move |_: Event| finish(true));
    }

    // ---- Places on the desktop ----
    /// How many rows and columns there are.
    fn size(&self) -> (i32, i32) { (((self.root.client_height() as f64 - EDGE) / CELL.1).floor().max(1.0) as i32, ((self.root.client_width() as f64 - EDGE) / CELL.0).floor().max(1.0) as i32) }
    /// The place under the mouse, if this is the desktop.
    fn desk_cell(&self, e: &DragEvent) -> Option<grid::Place> { (self.layout.get() == Layout::Desktop).then(|| self.cell(e.client_x() as f64, e.client_y() as f64)) }
    pub fn cell(&self, x: f64, y: f64) -> grid::Place { let r = self.root.get_bounding_client_rect(); (((x - r.left() - EDGE) / CELL.0).floor() as i32, ((y - r.top() - EDGE) / CELL.1).floor() as i32) }
    /// Puts icons, which may be about to appear, at or around a place.
    pub fn place(&self, names: &[String], at: grid::Place) { let mut now = self.places.borrow().clone(); for n in names { now.insert(n.clone(), at); } self.keep_places(grid::drop_at(&now, names, (0, 0), self.size())); }
    pub fn move_by(&self, names: &[String], by: grid::Place) { let p = grid::drop_at(&self.places.borrow(), names, by, self.size()); self.keep_places(p); }
    pub fn arrange(&self) { self.keep_places(Places::new()); }
    fn keep_places(&self, p: Places) { *self.saved.borrow_mut() = p; self.draw(); if let Some(o) = self.owner() { o.moved(); } }
    pub fn forget_places_of(&self, old: &str, new: &str) { let mut s = self.saved.borrow_mut(); if let Some(p) = s.remove(old).or_else(|| self.places.borrow().get(old).copied()) { s.insert(new.into(), p); } }
}
