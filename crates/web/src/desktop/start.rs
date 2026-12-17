//! The programs menu: everything with a shortcut in one of the `applications` folders, with a search field.
use super::{Desktop, files::DESKTOP, launch::{self, App}, menu::{self, item, line}, ops, properties};
use crate::dom::{self, Build, button, el, escape, icon, icon_html};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{DragEvent, Element, Event, HtmlElement, HtmlInputElement, KeyboardEvent, MouseEvent, Node};

struct Start { desk: Rc<Desktop>, launcher: HtmlElement, root: HtmlElement, search: HtmlInputElement, list: HtmlElement, apps: RefCell<Vec<App>>, shown: RefCell<Vec<usize>> }
/// Returns the button and the menu.
pub fn new(d: &Rc<Desktop>) -> (HtmlElement, HtmlElement) {
    let launcher = button("launcher", "").attr("aria-haspopup", "menu").attr("aria-expanded", "false").with(&[&icon("menu"), &el("span", "").text("URE")]);
    let search: HtmlInputElement = el("input", "").attr("type", "text").attr("aria-label", "Search programs").attr("placeholder", "Search programs").attr("spellcheck", "false").unchecked_into();
    let list = el("div", "apps").attr("role", "menu").attr("aria-label", "Programs");
    let root = el("div", "menu").attr("hidden", "").with(&[&list, &search]);
    let s = Rc::new(Start { desk: d.clone(), launcher: launcher.clone(), root: root.clone(), search, list, apps: RefCell::default(), shown: RefCell::default() });
    { let s = s.clone(); d.scope.click(&launcher, move || if s.root.hidden() { s.open() } else { s.close(true) }); }
    { let s = s.clone(); d.scope.on(&dom::window(), "pointerdown", move |e: Event| { let t: Option<Element> = e.target().and_then(|t| t.dyn_into().ok()); let node = t.as_ref().map(|t| t.unchecked_ref::<Node>()); if !s.root.contains(node) && !s.launcher.contains(node) && t.is_none_or(|t| t.closest(".context").ok().flatten().is_none()) { s.close(false); } }); }
    { let s2 = s.clone(); d.scope.on(&s.search, "input", move |_: Event| s2.draw()); }
    { let s2 = s.clone(); d.scope.on(&s.list, "click", move |e: Event| if let Some(a) = s2.app(&e) { s2.run(&a) }); }
    { let s2 = s.clone(); d.scope.on(&s.list, "dragstart", move |e: DragEvent| if let (Some(a), Some(t)) = (s2.app(&e), e.data_transfer()) { t.set_effect_allowed("copy"); t.set_data("text/plain", &a.path).ok(); s2.desk.drag_copy(a.path.clone()); let s3 = s2.clone(); crate::js::after(0.0, move || s3.root.class_list().add_1("away").unwrap_or_default()); }); }
    { let s2 = s.clone(); d.scope.on(&s.list, "dragend", move |_: Event| { s2.desk.drag_over(); s2.close(false); }); }
    { let s2 = s.clone(); d.scope.on(&root, "contextmenu", move |e: MouseEvent| if let Some(a) = s2.app(&e) { e.prevent_default(); e.stop_propagation(); s2.menu(a, (e.client_x() as f64, e.client_y() as f64)); }); }
    { let s2 = s.clone(); d.scope.on(&root, "keydown", move |e: KeyboardEvent| if s2.key(&e) { e.prevent_default(); e.stop_propagation(); }); }
    (launcher, root)
}
impl Start {
    fn open(self: &Rc<Self>) {
        self.search.set_value("");
        self.draw();
        self.root.class_list().remove_1("away").ok();
        self.root.set_hidden(false);
        self.launcher.set_attribute("aria-expanded", "true").ok();
        dom::focus(&self.search);
        // Shortcuts may have been added since the last time.
        let s = self.clone();
        spawn_local(async move { *s.apps.borrow_mut() = launch::apps(&s.desk).await.into_iter().filter(App::shown).collect(); s.draw(); });
    }
    fn close(&self, refocus: bool) { if self.root.hidden() { return; } self.root.set_hidden(true); self.launcher.set_attribute("aria-expanded", "false").ok(); if refocus { dom::focus(&self.launcher); } }
    fn draw(&self) {
        let (apps, q) = (self.apps.borrow(), self.search.value().trim().to_lowercase());
        let mut found: Vec<usize> = (0..apps.len()).filter(|i| q.is_empty() || apps[*i].name.to_lowercase().contains(&q) || apps[*i].entry.get("Comment").unwrap_or_default().to_lowercase().contains(&q)).collect();
        // Names before descriptions, and names that start with it before others.
        found.sort_by_key(|i| { let n = apps[*i].name.to_lowercase(); if n.starts_with(&q) { 0 } else if n.contains(&q) { 1 } else { 2 } });
        if !q.is_empty() && found.iter().any(|i| apps[*i].name.to_lowercase().contains(&q)) { found.retain(|i| apps[*i].name.to_lowercase().contains(&q)); }
        let h: String = found.iter().enumerate().map(|(n, i)| { let a = &apps[*i]; let pic = a.entry.get("Icon").filter(|i| dom::ICONS.contains(&i.as_str())).unwrap_or("program".into());
            format!("<button type=\"button\" role=\"menuitem\" draggable=\"true\" data-app=\"{i}\" title=\"{}\"{}>{}<span>{}</span></button>", escape(&a.entry.get("Comment").unwrap_or_default()), if n == 0 && !q.is_empty() { " class=\"first\"" } else { "" }, icon_html(&pic), escape(&a.name)) }).collect();
        self.list.set_inner_html(if h.is_empty() && !apps.is_empty() { "<p class=\"nothing\">No program is called that.</p>" } else { &h });
        drop(apps);
        *self.shown.borrow_mut() = found;
    }
    fn app(&self, e: &Event) -> Option<App> { let i: usize = e.target()?.dyn_into::<Element>().ok()?.closest("[data-app]").ok()??.get_attribute("data-app")?.parse().ok()?; self.apps.borrow().get(i).cloned() }
    fn run(&self, a: &App) { self.close(false); let (d, a) = (self.desk.clone(), a.clone()); spawn_local(async move { launch::run(&d, &a.entry, &a.path, vec![]).await }); }
    fn key(self: &Rc<Self>, e: &KeyboardEvent) -> bool {
        let items = self.list.children();
        let n = self.shown.borrow().len() as u32;
        let at = (0..n).find(|i| items.item(*i) == dom::doc().active_element());
        let focus = |i: u32| if let Some(b) = items.item(i) { dom::focus(b.unchecked_ref()) };
        match e.key().as_str() {
            "Escape" => self.close(true),
            "ArrowDown" if n > 0 => focus(at.map_or(0, |a| (a + 1) % n)), "ArrowUp" if n > 0 => focus(at.map_or(n - 1, |a| (a + n - 1) % n)),
            "Enter" if at.is_none() => { let first = self.shown.borrow().first().and_then(|i| self.apps.borrow().get(*i).cloned()); if let Some(a) = first { self.run(&a) } }
            // Typing anywhere searches.
            k if k.chars().count() == 1 && k != " " && at.is_some() && !e.ctrl_key() && !e.alt_key() => { dom::focus(&self.search); return false; }
            _ => return false,
        }
        true
    }
    fn menu(self: &Rc<Self>, a: App, at: (f64, f64)) {
        let act = |f: fn(Rc<Start>, App)| { let (s, a) = (self.clone(), a.clone()); move || f(s.clone(), a.clone()) };
        let own = a.path.starts_with(launch::PLACES[2]);
        menu::open(at, vec![
            item("", "Open", "", act(|s, a| s.run(&a))),
            item("shortcut", "Add to desktop", "", act(|s, a| spawn_local(async move { let mut e = a.entry.clone(); e.set("NoDisplay", None); launch::save_entry(&s.desk, &e, DESKTOP, &a.name).await; }))),
            line(),
            item("trash", "Remove from this menu", "", act(|s, a| spawn_local(async move { ops::to_trash(&s.desk, vec![a.path.clone()]).await; s.open(); }))).off(!own),
            // Entries of URE itself cannot be changed, but a changed copy of one takes its place.
            item("info", "Properties", "", act(|s, a| { s.close(false); spawn_local(async move { let p = format!("{}/{}.desktop", launch::PLACES[2], a.id); if a.path != p { ops::mkdirs(&s.desk, launch::PLACES[2]).await.ok(); if let Err(e) = s.desk.client.write_file(&p, a.entry.to_string().as_bytes()).await { return s.desk.notify(&e.to_string(), true); } } properties::open(&s.desk, vec![p]); }) })),
        ]);
    }
}
