//! The file manager, after KDE's Dolphin: places, a path to click on, icons or details, and menus instead of rows of buttons.
use super::{Desktop, drop, filemenu, info, launch, menu::{self, item, line, sub}, ops, term, view::{Layout, Owner, Shown, View}, wm::Win};
use crate::dom::{self, Build, button, el, icon, set_class, style};
use serde::{Deserialize, Serialize};
use shelf::names::{SortKey, compare};
use std::{cell::{Cell, RefCell}, rc::{Rc, Weak}};
use vfs::path::{basename, dirname};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use usi::{ChooseKind, Choosing};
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
    /// What this window is asking the user for, when it is a chooser (ADR 0024).
    asked: Option<Asked>,
}
/// A chooser's part: what it asks for, its filters and its own controls.
struct Asked { kind: ChooseKind, filters: Vec<(String, Vec<String>)>, filter: Cell<usize>, name: HtmlInputElement, tx: RefCell<Option<Answer>> }
type Answer = futures::channel::oneshot::Sender<Option<Vec<String>>>;

pub fn open(desk: &Rc<Desktop>, path: &str) { start(desk, path, None); }
/// Asks for a file in a window of its own. None when the window is closed instead.
pub async fn pick(desk: &Rc<Desktop>, path: &str) -> Option<String> {
    let ask = Choosing { kind: ChooseKind::Open, title: "Choose a file".into(), folder: path.into(), name: String::new(), filters: vec![], owner: None };
    choose(desk, ask, None).await?.into_iter().next()
}
/// Asks the user for files or a folder, for a program (ADR 0024) or the desktop itself. None when cancelled.
pub async fn choose(desk: &Rc<Desktop>, ask: Choosing, owner: Option<Rc<Win>>) -> Option<Vec<String>> {
    let (tx, rx) = futures::channel::oneshot::channel();
    let path = if ask.folder.is_empty() { HOME.to_string() } else { ask.folder.clone() };
    start(desk, &path, Some((ask, owner, tx)));
    rx.await.ok().flatten()
}

fn start(desk: &Rc<Desktop>, path: &str, chooser: Option<(Choosing, Option<Rc<Win>>, Answer)>) {
    let title = chooser.as_ref().map(|(a, ..)| if !a.title.is_empty() { a.title.clone() } else { match a.kind { ChooseKind::Save => "Save as", ChooseKind::Folder => "Choose a folder", ChooseKind::OpenMany => "Choose files", ChooseKind::Open => "Choose a file" }.into() });
    let win = desk.wm.open_owned("files", title.as_deref().unwrap_or("Files"), (820.0, 520.0), chooser.as_ref().and_then(|c| c.1.as_ref()));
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
    // A chooser: the name, the filters, and its buttons, under the rest.
    let asked = chooser.map(|(ask, _, tx)| {
        let name: HtmlInputElement = el("input", "chosen-name").attr("type", "text").attr("aria-label", "Name").attr("spellcheck", "false").unchecked_into();
        name.set_value(&ask.name);
        name.set_hidden(ask.kind == ChooseKind::Folder);
        let select = el("select", "filters").attr("aria-label", "Show");
        select.set_inner_html(&ask.filters.iter().enumerate().map(|(i, (n, p))| format!("<option value=\"{i}\">{} ({})</option>", dom::escape(n), dom::escape(&p.join(" ")))).collect::<String>());
        select.set_hidden(ask.filters.is_empty());
        let verb = match ask.kind { ChooseKind::Save => "Save", ChooseKind::Folder => "Choose", _ => "Open" };
        let (cancel, choose) = (button("cancel", "Cancel"), button("choose primary", verb));
        win.body.append_child(&el("div", "choosebar").with(&[&name, &select, &cancel, &choose])).ok();
        (Asked { kind: ask.kind, filters: ask.filters, filter: Cell::new(0), name, tx: RefCell::new(Some(tx)) }, select, cancel, choose)
    });
    let parts = asked.as_ref().map(|(_, s, c, o)| (s.clone(), c.clone(), o.clone()));
    let f = Rc::new_cyclic(|this| Files { this: this.clone(), desk: desk.clone(), win: win.clone(), view: view.clone(), path: RefCell::default(), back: RefCell::default(), forward: RefCell::default(), look: RefCell::new(look), back_button: back.clone(), forward_button: forward.clone(), icons_button: icons.clone(), details_button: details.clone(),
        crumbs: crumbs.clone(), address, filter, places: places.clone(), columns: columns.clone(), status, all: RefCell::default(), loading: Cell::default(), again: Cell::default(), asked: asked.map(|a| a.0) });
    if let Some((select, cancel, choose)) = parts {
        { let g = Rc::downgrade(&f); win.scope.on(&select, "change", move |e: Event| if let Some(f) = g.upgrade() && let Some(a) = &f.asked { a.filter.set(e.target().and_then(|t| t.dyn_into::<web_sys::HtmlSelectElement>().ok()).map_or(0, |s| s.selected_index().max(0) as usize)); f.arrange(); }); }
        { let g = Rc::downgrade(&f); win.scope.click(&cancel, move || if let Some(f) = g.upgrade() { f.answer(None) }); }
        { let g = Rc::downgrade(&f); win.scope.click(&choose, move || if let Some(f) = g.upgrade() { f.choose_button() }); }
        { let g = Rc::downgrade(&f); win.scope.on(&f.asked.as_ref().expect("a chooser").name, "keydown", move |e: KeyboardEvent| if e.key() == "Enter" && let Some(f) = g.upgrade() { e.prevent_default(); f.choose_button(); }); }
        // Closing the window is cancelling.
        let g = Rc::downgrade(&f);
        win.on_close(move || if let Some(f) = g.upgrade() && let Some(a) = &f.asked && let Some(tx) = a.tx.take() { tx.send(None).ok(); });
    }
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
        if self.asked.is_none() { self.win.set_title(&format!("{name} — Files")); }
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
        // A chooser shows the files its filter lets through, and for a folder, only folders.
        let passes = |s: &Shown| s.item.dir || self.asked.as_ref().is_none_or(|a| a.kind != ChooseKind::Folder && a.filters.get(a.filter.get()).is_none_or(|(_, p)| p.iter().any(|p| matches(p, &s.item.name))));
        let mut l: Vec<Shown> = self.all.borrow().iter().filter(|s| (look.hidden || !s.item.name.starts_with('.')) && (filter.is_empty() || s.known.label.to_lowercase().contains(&filter)) && passes(s)).cloned().collect();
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
    // ---- Choosing ----
    /// Gives the program its answer and closes the chooser.
    fn answer(&self, paths: Option<Vec<String>>) {
        if let Some(tx) = self.asked.as_ref().and_then(|a| a.tx.take()) { tx.send(paths).ok(); }
        self.win.close_now();
    }
    fn choose_button(self: &Rc<Self>) {
        let Some(a) = &self.asked else { return };
        let (here, chosen) = (self.path.borrow().clone(), self.view.chosen());
        let named = || { let n = a.name.value(); let n = n.trim(); (!n.is_empty()).then(|| if n.starts_with('/') { n.to_string() } else { vfs::path::join(&here, n) }) };
        match a.kind {
            ChooseKind::Folder => self.answer(Some(vec![match &chosen[..] { [s] if s.item.dir => s.path.clone(), _ => here }])),
            // A folder that is chosen is opened instead, as in other choosers.
            _ if matches!(&chosen[..], [s] if s.item.dir) => self.go(chosen[0].path.clone()),
            ChooseKind::OpenMany if chosen.iter().any(|s| !s.item.dir) => self.answer(Some(chosen.iter().filter(|s| !s.item.dir).map(|s| s.path.clone()).collect())),
            ChooseKind::Open | ChooseKind::OpenMany => if let Some(p) = named() { self.answer(Some(vec![p])) },
            ChooseKind::Save => if let Some(p) = named() { self.choose_file(p) },
        }
    }
    /// A file to open, or to save as, which asks before replacing one that exists.
    fn choose_file(self: &Rc<Self>, path: String) {
        if self.asked.as_ref().is_none_or(|a| a.kind != ChooseKind::Save) { self.answer(Some(vec![path])); return; }
        let f = self.clone();
        spawn_local(async move {
            let exists = f.desk.client.call(usi::Req::Stat { at: path.as_str().into() }).await.is_ok();
            let text = format!("{} already exists. Replacing it loses what it holds now.", basename(&path));
            if !exists || dom::dialog(&format!("Replace {}?", basename(&path)), &[&el("p", "").text(&text)], &["Cancel", "Replace"]).await == Some(1) { f.answer(Some(vec![path])); }
        });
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
            if let Some(a) = &self.asked { if a.kind != ChooseKind::Folder && let Some(f) = self.me() { f.choose_file(s.path.clone()); } return; }
        }
        let d = self.desk.clone();
        spawn_local(async move { for i in items { launch::open_path(&d, &i.path).await; } });
    }
    fn menu(&self, at: (f64, f64)) {
        let more = self.me().map(|f| { let mut o = f.options(); o.truncate(4); o.push(line()); o }).unwrap_or_default();
        filemenu::show(&self.desk, &self.view, &self.path.borrow(), at, more);
    }
    fn selection_changed(&self) {
        self.summary();
        // The name shows the file chosen, as other choosers do.
        if let Some(a) = &self.asked && a.kind != ChooseKind::Folder && let [s] = &self.view.chosen()[..] && !s.item.dir { a.name.set_value(&s.item.name); }
    }
    fn renamed(&self, s: Shown, name: String) { let (d, v) = (self.desk.clone(), self.view.clone()); spawn_local(async move { if !s.known.shortcut { v.select_new(vec![name.clone()]); } filemenu::renamed(&d, &s, name).await; }); }
    fn key(&self, e: &KeyboardEvent) -> bool {
        let Some(f) = self.me() else { return false };
        if e.key() == "Backspace" { f.up(); return true; }
        f.window_key(e) || filemenu::key(&self.desk, &self.view, &self.path.borrow(), e)
    }
}

/// Whether a name matches a pattern of a chooser's filter, such as `*.java`: `*` stands for any text, `?` for one character.
/// Letters match in either case, as extensions are written both ways.
fn matches(pattern: &str, name: &str) -> bool {
    fn go(p: &[char], n: &[char]) -> bool {
        match (p.first(), n.first()) {
            (None, None) => true,
            (Some('*'), _) => go(&p[1..], n) || (!n.is_empty() && go(p, &n[1..])),
            (Some('?'), Some(_)) => go(&p[1..], &n[1..]),
            (Some(a), Some(b)) => a.to_lowercase().eq(b.to_lowercase()) && go(&p[1..], &n[1..]),
            _ => false,
        }
    }
    go(&pattern.chars().collect::<Vec<_>>(), &name.chars().collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    #[test]
    fn filter_patterns() {
        for (p, n, want) in [("*.java", "A.java", true), ("*.java", "A.JAVA", true), ("*.java", "A.javas", false), ("*", ".x", true), ("a?c", "abc", true), ("a?c", "ac", false), ("*.tar.*", "x.tar.gz", true), ("", "", true), ("x*", "", false)] { assert_eq!(super::matches(p, n), want, "{p} {n}"); }
    }
}
