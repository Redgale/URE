//! The file manager, after KDE's Dolphin: places, a path to click on, icons or details, and menus instead of rows of buttons.
use super::{Desktop, drop, filemenu, info, launch, menu::{self, item, line, sub}, ops, term, view::{Layout, Owner, Shown, View}, wm::Win};
use crate::dom::{self, Build, button, el, icon, set_class, style};
use serde::{Deserialize, Serialize};
use shelf::names::{SortKey, compare};
use std::{cell::{Cell, RefCell}, rc::{Rc, Weak}};
use vfs::path::{basename, dirname};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{ClipboardEvent, Event, HtmlElement, HtmlInputElement, KeyboardEvent, MouseEvent};

pub const HOME: &str = "/home/user";
pub const DESKTOP: &str = "/home/user/Desktop";
const PLACES: [(&str, &str, &str); 8] = [("home", "Home", HOME), ("monitor", "Desktop", DESKTOP), ("text", "Documents", "/home/user/Documents"), ("export", "Downloads", "/home/user/Downloads"), ("image", "Pictures", "/home/user/Pictures"), ("code", "Projects", "/home/user/Projects"), ("trash", "Trash", launch::TRASH), ("database", "Whole system", "/")];
const COLUMNS: [(&str, SortKey); 4] = [("Name", SortKey::Name), ("Size", SortKey::Size), ("Modified", SortKey::Modified), ("Type", SortKey::Type)];

/// How Files shows folders. Remembered for the next window.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Look { details: bool, hidden: bool, sort: SortKey, descending: bool, size: u32 }
impl Default for Look { fn default() -> Self { Look { details: false, hidden: false, sort: SortKey::Name, descending: false, size: 48 } } }

struct Files {
    this: Weak<Files>, desk: Rc<Desktop>, win: Rc<Win>, view: Rc<View>, path: RefCell<String>, back: RefCell<Vec<String>>, forward: RefCell<Vec<String>>, look: RefCell<Look>,
    back_button: HtmlElement, forward_button: HtmlElement, icons_button: HtmlElement, details_button: HtmlElement,
    crumbs: HtmlElement, address: HtmlInputElement, filter: HtmlInputElement, places: HtmlElement, columns: HtmlElement, status: HtmlElement,
    all: RefCell<Vec<Shown>>, loading: Cell<bool>, again: Cell<bool>,
    /// Gets the chosen file when this window is asking for one.
    asked: RefCell<Option<futures::channel::oneshot::Sender<String>>>,
}

pub fn open(desk: &Rc<Desktop>, path: &str) { start(desk, path, None); }
/// Asks for a file in a window of its own. None when the window is closed instead.
pub async fn pick(desk: &Rc<Desktop>, path: &str) -> Option<String> { let (tx, rx) = futures::channel::oneshot::channel(); start(desk, path, Some(tx)); rx.await.ok() }

fn start(desk: &Rc<Desktop>, path: &str, asked: Option<futures::channel::oneshot::Sender<String>>) {
    let win = desk.wm.open("files", "Files", (820.0, 520.0));
    let tool = |i: &str, label: &str| button("tool", "").attr("aria-label", label).attr("title", label).with(&[&icon(i)]);
    let (back, forward, up, icons, details, search, more) = (tool("back", "Back"), tool("forward", "Forward"), tool("up", "Parent folder"), tool("icons", "Icons"), tool("details", "Details"), tool("search", "Filter"), tool("more", "Menu"));
    let input = |class: &str, label: &str| el("input", class).attr("type", "text").attr("aria-label", label).attr("spellcheck", "false").attr("hidden", "").unchecked_into::<HtmlInputElement>();
    let (address, filter) = (input("address", "Folder path"), input("filter", "Show only names containing"));
    filter.set_placeholder("Show only…");
    let crumbs = el("div", "crumbs");
    let places = el("nav", "places").attr("aria-label", "Places");
    let columns = el("div", "columns").attr("hidden", "");
    let view = View::new(desk, el("div", "view").attr("aria-label", "Files"), Layout::Icons);
    let status = el("div", "status").attr("role", "status");
    let size: HtmlInputElement = el("input", "zoom").attr("type", "range").attr("min", "24").attr("max", "128").attr("step", "8").attr("aria-label", "Size of icons").unchecked_into();
    let look = desk.config.borrow().files.clone();
    size.set_value(&look.size.to_string());
    win.body.class_list().add_1("files").ok();
    win.body.clone().with(&[
        &el("div", "toolbar").with(&[&back, &forward, &up, &icons, &details, &el("div", "where").with(&[&crumbs, &address]), &filter, &search, &more]),
        &el("div", "split").with(&[&places, &el("div", "main").with(&[&columns, &view.root])]),
        &el("div", "footer").with(&[&status, &size]),
    ]);
    let f = Rc::new_cyclic(|this| Files { this: this.clone(), desk: desk.clone(), win: win.clone(), view: view.clone(), path: RefCell::default(), back: RefCell::default(), forward: RefCell::default(), look: RefCell::new(look), back_button: back.clone(), forward_button: forward.clone(), icons_button: icons.clone(), details_button: details.clone(),
        crumbs: crumbs.clone(), address, filter, places: places.clone(), columns: columns.clone(), status, all: RefCell::default(), loading: Cell::default(), again: Cell::default(), asked: RefCell::new(asked) });
    let owner: Rc<dyn Owner> = f.clone();
    view.own(Rc::downgrade(&owner));
    let on = |e: &HtmlElement, g: fn(&Rc<Files>)| { let f = Rc::downgrade(&f); win.scope.click(e, move || if let Some(f) = f.upgrade() { g(&f) }); };
    on(&back, |f| f.step(true)); on(&forward, |f| f.step(false)); on(&up, |f| f.up());
    on(&icons, |f| f.change(|l| l.details = false)); on(&details, |f| f.change(|l| l.details = true));
    on(&search, |f| if f.filter.hidden() { f.show_filter() } else { f.hide_filter() });
    on(&more, |f| { let r = f.win.body.query_selector("[aria-label=Menu]").ok().flatten().expect("the button exists").get_bounding_client_rect(); menu::open((r.left(), r.bottom() + 2.0), f.options()) });
    { let g = Rc::downgrade(&f); win.scope.on(&crumbs, "click", move |e: Event| if let Some(f) = g.upgrade() { match path_at(&e) { Some(p) => f.go(p), None => f.edit_path() } }); }
    { let g = Rc::downgrade(&f); win.scope.on(&places, "click", move |e: Event| if let (Some(f), Some(p)) = (g.upgrade(), path_at(&e)) { f.go(p) }); }
    { let g = Rc::downgrade(&f); win.scope.on(&places, "contextmenu", move |e: MouseEvent| if let (Some(f), Some(p)) = (g.upgrade(), path_at(&e)) { e.prevent_default(); e.stop_propagation(); f.place_menu((e.client_x() as f64, e.client_y() as f64), p) }); }
    { let g = Rc::downgrade(&f); win.scope.on(&columns, "click", move |e: Event| if let Some(f) = g.upgrade() && let Some(n) = e.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()).and_then(|t| t.get_attribute("data-column")).and_then(|n| n.parse::<usize>().ok()) { f.change(|l| { l.descending = l.sort == COLUMNS[n].1 && !l.descending; l.sort = COLUMNS[n].1; }) }); }
    { let g = Rc::downgrade(&f); win.scope.on(&f.address, "keydown", move |e: KeyboardEvent| if let Some(f) = g.upgrade() { match e.key().as_str() { "Enter" => { let p = f.address.value(); f.show_path(); f.go(p); dom::focus(&f.view.root); } "Escape" => { f.show_path(); dom::focus(&f.view.root); } _ => {} } }); }
    { let g = Rc::downgrade(&f); win.scope.on(&f.address, "blur", move |_: Event| if let Some(f) = g.upgrade() { f.show_path() }); }
    { let g = Rc::downgrade(&f); win.scope.on(&f.filter, "input", move |_: Event| if let Some(f) = g.upgrade() { f.arrange() }); }
    { let g = Rc::downgrade(&f); win.scope.on(&f.filter, "keydown", move |e: KeyboardEvent| if let Some(f) = g.upgrade() { match e.key().as_str() { "Escape" => f.hide_filter(), "Enter" | "ArrowDown" => { e.prevent_default(); dom::focus(&f.view.root); if f.view.chosen().is_empty() && let Some(s) = f.view.all().first() { f.view.select_one(&s.item.name); } } _ => {} } }); }
    { let g = Rc::downgrade(&f); win.scope.on(&win.body, "keydown", move |e: KeyboardEvent| if let Some(f) = g.upgrade() && f.window_key(&e) { e.prevent_default(); }); }
    { let (g, z) = (Rc::downgrade(&f), size.clone()); win.scope.on(&size, "input", move |_: Event| if let Some(f) = g.upgrade() { f.look.borrow_mut().size = z.value_as_number() as u32; f.apply_size(); }); }
    { let g = Rc::downgrade(&f); win.scope.on(&size, "change", move |_: Event| if let Some(f) = g.upgrade() { f.change(|_| {}) }); }
    { let g = Rc::downgrade(&f); win.scope.on(&view.root, "paste", move |e: ClipboardEvent| if let Some(f) = g.upgrade() { f.paste_outside(&e) }); }
    // Files change through other programs and outside URE, so the visible folder is read again regularly.
    { let g = Rc::downgrade(&f); win.keep(desk.every(2500.0, move || if let Some(f) = g.upgrade() && f.win.visible() { f.reload() })); }
    { let g = Rc::downgrade(&f); win.keep(desk.on_files(move || if let Some(f) = g.upgrade() { f.draw_places(); f.reload() })); }
    if f.asked.borrow().is_some() { win.set_title("Choose a file"); }
    win.focus_on(&view.root);
    f.apply_look();
    f.draw_places();
    f.show(path.into());
    win.keep(f);
}
fn path_at(e: &Event) -> Option<String> { e.target()?.dyn_into::<web_sys::Element>().ok()?.closest("[data-drop]").ok()??.get_attribute("data-drop") }
fn place_html(i: &str, name: &str, path: &str, here: &str) -> String { let p = dom::escape(path); format!("<button type=\"button\" class=\"place\" data-drop=\"{p}\" title=\"{p}\"{}>{}<span>{}</span></button>", if path == here { " aria-current=\"true\"" } else { "" }, dom::icon_html(i), dom::escape(name)) }

impl Files {
    fn me(&self) -> Option<Rc<Files>> { self.this.upgrade() }
    // ---- Where ----
    fn go(self: &Rc<Self>, to: String) {
        let was = self.path.borrow().clone();
        if was != to { self.back.borrow_mut().push(was); self.forward.borrow_mut().clear(); }
        self.show(to);
    }
    fn step(self: &Rc<Self>, back: bool) {
        let (from, to) = if back { (&self.back, &self.forward) } else { (&self.forward, &self.back) };
        let Some(p) = from.borrow_mut().pop() else { return };
        to.borrow_mut().push(self.path.borrow().clone());
        self.show(p);
    }
    fn up(self: &Rc<Self>) { let p = self.path.borrow().clone(); if p != "/" { self.go(dirname(&p).to_string()); self.view.select_new(vec![basename(&p).into()]); } }
    fn show(self: &Rc<Self>, to: String) {
        let to = match vfs::path::normalize(&to) { Ok(p) => p, Err(e) => { self.desk.notify(&format!("Opening {to} failed: {e}"), true); return } };
        let name = match to.as_str() { "/" => "Whole system", HOME => "Home", launch::TRASH => "Trash", p => basename(p) }.to_string();
        if self.asked.borrow().is_none() { self.win.set_title(&format!("{name} — Files")); }
        if to != *self.path.borrow() { self.filter.set_value(""); self.filter.set_hidden(true); self.view.select(Default::default()); self.all.borrow_mut().clear(); }
        self.view.root.set_attribute("data-drop", &to).ok();
        *self.path.borrow_mut() = to;
        // A button that is switched off here would take the keyboard with it.
        if dom::doc().active_element().is_some_and(|e| e.tag_name() == "BUTTON" && self.win.body.contains(Some(&e))) { dom::focus(&self.view.root); }
        self.show_path(); self.draw_places();
        for (b, l) in [(&self.back_button, &self.back), (&self.forward_button, &self.forward)] { if l.borrow().is_empty() { b.set_attribute("disabled", "").ok(); } else { b.remove_attribute("disabled").ok(); } }
        self.loading.set(false);
        self.reload();
    }
    fn show_path(&self) {
        let path = self.path.borrow();
        let (mut at, mut parts) = match path.as_str() { p if p == launch::TRASH => (launch::TRASH.to_string(), vec![("Trash".to_string(), launch::TRASH.to_string())]), p if vfs::path::within(p, HOME) => (HOME.to_string(), vec![("Home".to_string(), HOME.to_string())]), _ => (String::new(), vec![("System".to_string(), "/".to_string())]) };
        for p in path.get(at.len()..).unwrap_or_default().split('/').filter(|p| !p.is_empty()) { at = format!("{at}/{p}"); parts.push((p.into(), at.clone())); }
        self.crumbs.set_inner_html(&parts.iter().map(|(n, p)| format!("<button type=\"button\" class=\"crumb\" data-drop=\"{}\">{}</button>", dom::escape(p), dom::escape(n))).collect::<Vec<_>>().join("<span class=\"gt\" aria-hidden=\"true\"></span>"));
        self.crumbs.set_hidden(false); self.address.set_hidden(true);
    }
    fn edit_path(&self) { self.address.set_value(&self.path.borrow()); self.crumbs.set_hidden(true); self.address.set_hidden(false); dom::focus(&self.address); self.address.select(); }
    fn show_filter(&self) { self.filter.set_hidden(false); dom::focus(&self.filter); self.filter.select(); }
    fn hide_filter(&self) { self.filter.set_value(""); self.filter.set_hidden(true); self.arrange(); dom::focus(&self.view.root); }
    fn draw_places(&self) {
        let here = self.path.borrow();
        let mut h: String = PLACES.iter().map(|(i, n, p)| place_html(i, n, p, &here)).collect();
        for p in &self.desk.config.borrow().places { h += &place_html("star", basename(p), p, &here); }
        if self.places.inner_html() != h { self.places.set_inner_html(&h); }
    }
    fn place_menu(self: &Rc<Self>, at: (f64, f64), p: String) {
        let d = &self.desk;
        let mut m = vec![item("", "Open", "", { let (f, p) = (self.clone(), p.clone()); move || f.go(p.clone()) }), item("files", "Open in a new window", "", { let (d, p) = (d.clone(), p.clone()); move || open(&d, &p) })];
        if p == launch::TRASH { m.push(item("trash", "Empty trash", "", { let d = d.clone(); move || { let d = d.clone(); spawn_local(async move { ops::empty_trash(&d).await }) } })); }
        else { m.push(item("terminal", "Open a terminal here", "", { let (d, p) = (d.clone(), p.clone()); move || term::open(&d, &p, None) })); }
        if d.config.borrow().places.contains(&p) { m.push(item("close", "Remove from places", "", { let d = d.clone(); move || { d.config.borrow_mut().places.retain(|x| *x != p); d.save_config(); d.files_changed(); } })); }
        menu::open(at, m);
    }

    // ---- What ----
    fn reload(self: &Rc<Self>) {
        if self.loading.replace(true) { self.again.set(true); return; }
        let f = self.clone();
        spawn_local(async move {
            let path = f.path.borrow().clone();
            let r = info::read(&f.desk, &path).await;
            if *f.path.borrow() != path { return; } // moved on meanwhile
            match r {
                Ok(l) => {
                    *f.all.borrow_mut() = l.clone();
                    f.arrange();
                    f.view.root.set_attribute("data-path", &path).ok();
                    let mut l = l;
                    for fast in [true, false] { let new = info::complete(&f.desk, &mut l, fast).await; if *f.path.borrow() != path { return; }
                        if new { *f.all.borrow_mut() = l.clone(); f.arrange(); } }
                }
                Err(e) => { f.all.borrow_mut().clear(); f.arrange(); f.status.set_text_content(Some(&format!("{path}: {e}"))); }
            }
            f.loading.set(false);
            if f.again.take() { f.reload(); }
        });
    }
    /// Shows what was read last, sorted and filtered.
    fn arrange(&self) {
        let (look, filter) = (self.look.borrow().clone(), self.filter.value().to_lowercase());
        let mut l: Vec<Shown> = self.all.borrow().iter().filter(|s| (look.hidden || !s.item.name.starts_with('.')) && (filter.is_empty() || s.known.label.to_lowercase().contains(&filter))).cloned().collect();
        l.sort_by(|a, b| compare(&a.item, &b.item, look.sort, look.descending));
        self.view.show(l);
        self.summary();
    }
    fn summary(&self) {
        let bytes = |l: &[Shown]| dom::size_text(l.iter().map(|s| s.item.size).sum());
        let (chosen, all) = (self.view.chosen(), self.view.all());
        let files = all.iter().filter(|s| !s.item.dir).count();
        let count = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
        self.status.set_text_content(Some(&match &chosen[..] {
            [] => format!("{}, {} ({})", count(all.len() - files, "folder"), count(files, "file"), bytes(&all)),
            [s] => if s.item.dir { format!("{} — folder", s.item.name) } else { format!("{} — {}, {}", s.item.name, s.known.ty.label, dom::size_text(s.item.size)) },
            l => format!("{} selected, {}", l.len(), bytes(l)),
        }));
    }
    fn change(&self, f: impl FnOnce(&mut Look)) { f(&mut self.look.borrow_mut()); self.desk.config.borrow_mut().files = self.look.borrow().clone(); self.desk.save_config(); self.apply_look(); }
    fn apply_size(&self) { style(&self.view.root, "--pic", &format!("{}px", self.look.borrow().size)); }
    fn apply_look(&self) {
        let l = self.look.borrow().clone();
        let h: String = COLUMNS.iter().enumerate().map(|(n, (name, key))| format!("<button type=\"button\" class=\"column\" data-column=\"{n}\">{name}{}</button>", if *key != l.sort { "" } else if l.descending { " ▾" } else { " ▴" })).collect();
        self.columns.set_inner_html(&h); self.columns.set_hidden(!l.details);
        for (b, on) in [(&self.icons_button, !l.details), (&self.details_button, l.details)] { b.set_attribute("aria-pressed", if on { "true" } else { "false" }).ok(); }
        let layout = if l.details { Layout::Details } else { Layout::Icons };
        if self.view.layout() != layout { self.view.set_layout(layout); }
        set_class(&self.view.root, "fine", l.details);
        self.apply_size();
        self.arrange();
    }
    /// The part of the menu that is about this window.
    fn options(self: &Rc<Self>) -> Vec<menu::Item> {
        let l = self.look.borrow().clone();
        let set = |label: &str, keys: &'static str, on: bool, g: fn(&mut Look)| { let f = self.clone(); item("", label, keys, move || f.change(g)).tick(on) };
        let sort = vec![set("Name", "", l.sort == SortKey::Name, |l| l.sort = SortKey::Name), set("Size", "", l.sort == SortKey::Size, |l| l.sort = SortKey::Size), set("Modified", "", l.sort == SortKey::Modified, |l| l.sort = SortKey::Modified), set("Type", "", l.sort == SortKey::Type, |l| l.sort = SortKey::Type), line(), set("Backwards", "", l.descending, |l| l.descending = !l.descending)];
        let act = |i: &'static str, label: &str, keys: &'static str, g: fn(&Rc<Files>)| { let f = self.clone(); item(i, label, keys, move || g(&f)) };
        vec![sub("details", "Sort by", sort), set("Icons", "Ctrl+1", !l.details, |l| l.details = false), set("Details", "Ctrl+2", l.details, |l| l.details = true), set("Hidden files", "Ctrl+H", l.hidden, |l| l.hidden = !l.hidden), line(), act("search", "Filter", "Ctrl+F", |f| f.show_filter()), act("rename", "Edit the path", "Ctrl+L", |f| f.edit_path()), act("refresh", "Refresh", "F5", |f| f.reload()), act("files", "New window", "Ctrl+N", |f| open(&f.desk, &f.path.borrow()))]
    }
    fn window_key(self: &Rc<Self>, e: &KeyboardEvent) -> bool {
        let (ctrl, alt) = (e.ctrl_key() || e.meta_key(), e.alt_key() && !e.shift_key());
        match e.key().to_lowercase().as_str() {
            "l" if ctrl => self.edit_path(), "f" if ctrl => self.show_filter(), "h" if ctrl => self.change(|l| l.hidden = !l.hidden), "1" if ctrl => self.change(|l| l.details = false), "2" if ctrl => self.change(|l| l.details = true), "n" if ctrl => open(&self.desk, &self.path.borrow()),
            "arrowleft" if alt => self.step(true), "arrowright" if alt => self.step(false), "arrowup" if alt => self.up(), "f5" => self.reload(),
            _ => return false,
        }
        true
    }
    fn paste_outside(&self, e: &ClipboardEvent) {
        let Some(l) = e.clipboard_data().and_then(|d| d.files()).filter(|l| l.length() > 0) else { return };
        e.prevent_default();
        let (d, v, dir) = (self.desk.clone(), self.view.clone(), self.path.borrow().clone());
        let files = (0..l.length()).filter_map(|i| l.get(i)).collect();
        spawn_local(async move { let n = drop::import_files(&d, files, &dir).await; v.select_new(n); d.files_changed(); });
    }
}
impl Owner for Files {
    fn activate(&self, items: Vec<Shown>) {
        if let [s] = &items[..] {
            if s.item.dir { let f = self.me(); if let Some(f) = f { f.go(s.path.clone()); } return; }
            if let Some(tx) = self.asked.take() { tx.send(s.path.clone()).ok(); self.win.close_now(); return; }
        }
        let d = self.desk.clone();
        spawn_local(async move { for i in items { launch::open_path(&d, &i.path).await; } });
    }
    fn menu(&self, at: (f64, f64)) {
        let more = self.me().map(|f| { let mut o = f.options(); o.truncate(4); o.push(line()); o }).unwrap_or_default();
        filemenu::show(&self.desk, &self.view, &self.path.borrow(), at, more);
    }
    fn selection_changed(&self) { self.summary(); }
    fn renamed(&self, s: Shown, name: String) { let (d, v) = (self.desk.clone(), self.view.clone()); spawn_local(async move { if !s.known.shortcut { v.select_new(vec![name.clone()]); } filemenu::renamed(&d, &s, name).await; }); }
    fn key(&self, e: &KeyboardEvent) -> bool {
        let Some(f) = self.me() else { return false };
        if e.key() == "Backspace" { f.up(); return true; }
        f.window_key(e) || filemenu::key(&self.desk, &self.view, &self.path.borrow(), e)
    }
}
