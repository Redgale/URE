//! Menus that open where the user right-clicks. Only one is open at a time, with at most one submenu per level.
use crate::dom::{self, Build, Scope, el, icon, icon_html, style};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::JsCast;
use web_sys::{Element, Event, HtmlElement, KeyboardEvent};

pub struct Item { label: String, icon: &'static str, keys: &'static str, off: bool, kind: Kind }
enum Kind { Act(Rc<dyn Fn()>), Sub(Vec<Item>), Line }
pub fn item(icon: &'static str, label: &str, keys: &'static str, f: impl Fn() + 'static) -> Item { Item { label: label.into(), icon, keys, off: false, kind: Kind::Act(Rc::new(f)) } }
pub fn sub(icon: &'static str, label: &str, items: Vec<Item>) -> Item { Item { label: label.into(), icon, keys: "", off: items.is_empty(), kind: Kind::Sub(items) } }
pub fn line() -> Item { Item { label: String::new(), icon: "", keys: "", off: true, kind: Kind::Line } }
impl Item {
    pub fn off(mut self, off: bool) -> Item { self.off |= off; self }
    /// Shows a tick in place of the icon.
    pub fn tick(mut self, on: bool) -> Item { self.icon = if on { "check" } else { "" }; self }
}

struct Open { levels: Vec<HtmlElement>, scopes: Vec<Scope>, outside: Scope, /** What had the keyboard before. */ before: Option<HtmlElement> }
thread_local! { static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) }; }

pub fn close(refocus: bool) {
    let Some(o) = OPEN.take() else { return };
    for l in &o.levels { l.remove(); }
    o.outside.clear();
    if refocus && let Some(b) = o.before { dom::focus(&b); }
}
/// Closes submenus until this many levels are left.
fn trim(levels: usize) { OPEN.with_borrow_mut(|o| if let Some(o) = o { while o.levels.len() > levels { o.levels.pop().expect("more levels than asked for").remove(); drop(o.scopes.pop()); } }); }

/// Opens a menu with its corner at a point, as far as it fits.
pub fn open((x, y): (f64, f64), items: Vec<Item>) {
    close(false);
    let before = dom::doc().active_element().and_then(|e| e.dyn_into().ok());
    let outside = Scope::default();
    let inside = |e: &Event| e.target().and_then(|t| t.dyn_into::<Element>().ok()).is_some_and(|t| t.closest(".context").ok().flatten().is_some());
    outside.on(&dom::window(), "pointerdown", move |e: Event| if !inside(&e) { close(false) });
    outside.on(&dom::window(), "blur", |_: Event| close(false));
    outside.on(&dom::window(), "resize", |_: Event| close(false));
    OPEN.set(Some(Open { levels: vec![], scopes: vec![], outside, before }));
    level((x, y), x, items, false);
}
fn level((x, y): (f64, f64), left_edge: f64, items: Vec<Item>, focus_first: bool) {
    let root = el("div", "context").attr("role", "menu").attr("tabindex", "-1");
    let scope = Scope::default();
    let depth = OPEN.with_borrow(|o| o.as_ref().map_or(0, |o| o.levels.len()));
    for i in items {
        if matches!(i.kind, Kind::Line) { root.append_child(&el("div", "line").attr("role", "separator")).ok(); continue; }
        let b = dom::button("", "").attr("role", "menuitem").attr("tabindex", "-1").with(&[&icon(i.icon), &el("span", "label").text(&i.label), &el("span", "keys").attr("aria-hidden", "true").text(i.keys)]);
        if i.off { b.set_attribute("disabled", "").ok(); }
        match i.kind {
            Kind::Act(f) => { scope.click(&b, move || { close(true); f(); }); scope.on(&b, "pointerenter", move |_: Event| trim(depth + 1)); }
            Kind::Sub(items) => {
                b.set_attribute("aria-haspopup", "menu").ok();
                b.insert_adjacent_html("beforeend", &icon_html("right")).ok();
                let (b2, r2) = (b.clone(), root.clone());
                let show = Rc::new(move |focus: bool| {
                    if b2.get_attribute("aria-expanded").is_some() && OPEN.with_borrow(|o| o.as_ref().is_some_and(|o| o.levels.len() > depth + 1)) { return; }
                    trim(depth + 1);
                    if let Ok(Some(e)) = r2.query_selector("[aria-expanded]") { e.remove_attribute("aria-expanded").ok(); }
                    b2.set_attribute("aria-expanded", "true").ok();
                    let r = b2.get_bounding_client_rect();
                    level((r.right() - 4.0, r.top() - 5.0), r.left() + 4.0, items.iter().map(Item::again).collect(), focus);
                });
                { let s = show.clone(); scope.click(&b, move || s(false)); }
                { let (s, b3) = (show.clone(), b.clone()); scope.on(&b, "pointerenter", move |_: Event| if !b3.has_attribute("disabled") { s(false) }); }
                scope.on(&b, "open-sub", move |_: Event| show(true));
            }
            Kind::Line => {}
        }
        root.append_child(&b).ok();
    }
    { let r = root.clone(); scope.on(&root, "keydown", move |e: KeyboardEvent| { e.stop_propagation(); if key(&r, &e.key(), depth) { e.prevent_default(); } }); }
    scope.on(&root, "contextmenu", |e: Event| { e.prevent_default(); e.stop_propagation(); });
    dom::body().append_child(&root).ok();
    let (w, h) = (root.offset_width() as f64, root.offset_height() as f64);
    let (bw, bh) = (dom::body().client_width() as f64, dom::body().client_height() as f64);
    let left = if x + w > bw { if depth == 0 { x - w } else { left_edge - w } } else { x };
    let top = if y + h > bh { if depth == 0 && y > h { y - h } else { bh - h - 4.0 } } else { y };
    style(&root, "left", &format!("{}px", left.max(0.0))); style(&root, "top", &format!("{}px", top.max(0.0)));
    if depth == 0 { dom::focus(&root); } else if focus_first { key(&root, "Home", depth); }
    OPEN.with_borrow_mut(|o| if let Some(o) = o { o.levels.push(root); o.scopes.push(scope); });
}
impl Item { fn again(&self) -> Item { Item { label: self.label.clone(), icon: self.icon, keys: self.keys, off: self.off, kind: match &self.kind { Kind::Act(f) => Kind::Act(f.clone()), Kind::Sub(s) => Kind::Sub(s.iter().map(Item::again).collect()), Kind::Line => Kind::Line } } } }

fn key(root: &HtmlElement, key: &str, depth: usize) -> bool {
    let all = root.query_selector_all("button:not(:disabled)").expect("a valid selector");
    let items: Vec<HtmlElement> = (0..all.length()).filter_map(|i| all.get(i)).map(|n| n.unchecked_into()).collect();
    let active = dom::doc().active_element();
    let at = items.iter().position(|i| Some(i.as_ref()) == active.as_ref());
    let n = items.len();
    if n == 0 { if key == "Escape" { close(true); } return true; }
    let to = match key {
        "ArrowDown" => at.map_or(0, |a| (a + 1) % n), "ArrowUp" => at.map_or(n - 1, |a| (a + n - 1) % n), "Home" => 0, "End" => n - 1,
        "Escape" => { if depth == 0 { close(true); } else { back(depth); } return true; }
        "ArrowLeft" => { if depth > 0 { back(depth); } return true; }
        "ArrowRight" => { if let Some(a) = at && items[a].has_attribute("aria-haspopup") { items[a].dispatch_event(&Event::new("open-sub").expect("a valid event name")).ok(); } return true; }
        "Enter" | " " => { if let Some(a) = at { if items[a].has_attribute("aria-haspopup") { items[a].dispatch_event(&Event::new("open-sub").expect("a valid event name")).ok(); } else { items[a].click(); } } return true; }
        "Tab" => return true,
        k => { let k = k.to_lowercase(); let from = at.map_or(0, |a| a + 1); match (0..n).map(|i| (from + i) % n).find(|i| k.chars().count() == 1 && items[*i].inner_text().trim().to_lowercase().starts_with(&k)) { Some(i) => i, None => return false } }
    };
    dom::focus(&items[to]);
    true
}
/// Leaves a submenu for the item that opened it.
fn back(depth: usize) {
    trim(depth);
    let parent = OPEN.with_borrow(|o| o.as_ref().and_then(|o| o.levels.last().cloned()));
    if let Some(b) = parent.and_then(|p| p.query_selector("[aria-expanded]").ok().flatten()) { dom::focus(b.unchecked_ref()); }
}
