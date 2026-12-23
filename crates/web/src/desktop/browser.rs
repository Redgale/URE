//! The Browser (ADR 0048): tabs, the address, bookmarks, history and the sidebar. The pages themselves are in a frame with another origin,
//! where the package `browser` loads them over the wisp server. The two only send each other messages, and what comes from the frame is
//! never trusted, as any page of the web may have sent it: it can fill a tab's label, open tabs, and put files in Downloads.
use super::{Desktop, menu::{self, item, line}, ops, settings, wm::Win};
use crate::{dom::{self, Build, Scope, button, el, icon, set_class, style}, js};
use serde::{Deserialize, Serialize};
use shelf::web::{ENGINES, address, host};
use std::{cell::{Cell, RefCell}, rc::{Rc, Weak}};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::spawn_local;
use web_sys::{Event, HtmlElement, HtmlInputElement, KeyboardEvent, MessageEvent, MouseEvent};

const PROGRAM: &str = "/usr/share/browser/engine.html";
const PLACE: &str = "/home/user/.config/ure/browser";
const DOWNLOADS: &str = "/home/user/Downloads";
/// The page in the frame before it has the program: too long an address would be refused.
const FIRST: &str = "data:text/html,<!doctype html><script>onmessage=m=>{onmessage=null;document.open();document.write(m.data);document.close()};parent.postMessage({t:'empty'},'*')</script>";
/// Everything that a page may want, but not leaving URE for another address.
const SANDBOX: &str = "allow-scripts allow-same-origin allow-forms allow-modals allow-pointer-lock allow-presentation";
const ALLOW: &str = "fullscreen; autoplay; clipboard-read; clipboard-write; encrypted-media; gamepad; picture-in-picture; screen-wake-lock";
/// Assistants for the sidebar: these are their own sites, and some want an account.
const ASSISTANTS: [(&str, &str, &str); 4] = [("ChatGPT", "https://chatgpt.com/", "by OpenAI"), ("Gemini", "https://gemini.google.com/app", "by Google"), ("Duck.ai", "https://duck.ai/", "by DuckDuckGo, without an account"), ("Claude", "https://claude.ai/new", "by Anthropic")];
const PAGES_KEPT: usize = 2000;
const SIDE: f64 = 380.0;
/// The tab of the engine that is the assistant.
const AI: &str = "ai";

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Page { title: String, url: String, #[serde(skip_serializing_if = "Option::is_none")] icon: Option<String>, #[serde(skip_serializing_if = "zero")] at: f64 }
fn zero(n: &f64) -> bool { *n == 0.0 }
#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Kept { search: String, assistant: Option<String>, marks: Vec<Page>, tiles: Vec<Page>, /** The last one last. */ history: Vec<Page>, hide_marks: bool }
impl Default for Kept {
    fn default() -> Self {
        let tiles = [("Wikipedia", "https://www.wikipedia.org/"), ("DuckDuckGo", "https://duckduckgo.com/"), ("GitHub", "https://github.com/"), ("MDN", "https://developer.mozilla.org/"), ("Hacker News", "https://news.ycombinator.com/"), ("Duck.ai", "https://duck.ai/")];
        Kept { search: ENGINES[0].0.into(), assistant: None, marks: vec![], tiles: tiles.map(|(t, u)| Page { title: t.into(), url: u.into(), ..Page::default() }).into(), history: vec![], hide_marks: false }
    }
}
impl Kept { fn engine(&self) -> (&'static str, &'static str, &'static str) { ENGINES.into_iter().find(|e| e.0 == self.search).unwrap_or(ENGINES[0]) } }

#[derive(Clone, Copy, PartialEq)]
enum Side { Marks, Ai, History }
/// Until something is asked for, a tab shows the page for new ones, and the engine does not know it.
struct Tab { id: String, url: String, title: String, icon: Option<String>, loading: bool, back: bool, forward: bool, error: Option<String>, fresh: bool, scope: Scope, root: HtmlElement, face: HtmlElement, label: HtmlElement }
struct Browser {
    desk: Rc<Desktop>, win: Rc<Win>, frame: HtmlElement, strip: HtmlElement, bar: HtmlInputElement, engine: HtmlElement, marks: HtmlElement, side: HtmlElement, cover: HtmlElement,
    back: HtmlElement, forward: HtmlElement, reload: HtmlElement, star: HtmlElement, rail: [(Side, HtmlElement); 3],
    tabs: RefCell<Vec<Tab>>, now: RefCell<String>, made: Cell<u32>, open_side: Cell<Option<Side>>, kept: RefCell<Kept>, server: RefCell<Option<String>>, /** The assistant's page is in the engine. */ ai: Cell<bool>,
    /// Listeners of what is drawn anew from time to time.
    on_cover: Scope, on_side: Scope, on_marks: Scope,
    /// None once the engine runs.
    waiting: RefCell<Option<Vec<JsValue>>>, keys: super::subtle::Keys, saving: Cell<bool>, broken: RefCell<Option<String>>,
}
thread_local! { static OPEN: RefCell<Weak<Browser>> = const { RefCell::new(Weak::new()) }; }

fn tool(i: &str, label: &str) -> HtmlElement { button("tool", "").attr("aria-label", label).attr("title", label).with(&[&icon(i)]) }
fn message(kind: &str, fields: &[(&str, JsValue)]) -> JsValue { let m = js::object(fields); js_sys::Reflect::set(&m, &"t".into(), &kind.into()).ok(); m }
/// A page's picture, or its first letter.
fn face(title: &str, url: &str, icon: Option<&str>) -> HtmlElement {
    if let Some(i) = icon.filter(|i| i.starts_with("data:image/")) { return el("img", "pip").attr("src", i).attr("alt", "").attr("draggable", "false"); }
    let first = [title, host(url)].iter().find_map(|t| t.chars().find(|c| c.is_alphanumeric())).unwrap_or('·');
    let hue = host(url).bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b.into())) % 360;
    let e = el("span", "pip letter").attr("aria-hidden", "true").text(&first.to_uppercase().to_string());
    style(&e, "--hue", &hue.to_string());
    e
}
/// The user's wisp server, unless the network is off.
async fn server(d: &Desktop) -> Option<String> {
    let Ok(b) = d.client.read_file(kernel::CHOICE).await else { return Some(kernel::SERVER.into()) };
    let text = String::from_utf8_lossy(&b).into_owned();
    let l = text.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).unwrap_or(kernel::SERVER);
    (l != "off").then(|| l.into())
}

/// Opens the Browser, or a tab in the one that is open.
pub fn open(d: &Rc<Desktop>, url: Option<&str>) {
    let url = url.and_then(|u| address(u, ENGINES[0].2));
    if let Some(b) = OPEN.with_borrow(Weak::upgrade) { b.win.show(); b.add(url); return; }
    let d = d.clone();
    spawn_local(async move {
        let kept = match d.client.read_file(&format!("{PLACE}/browser.json")).await { Ok(b) => serde_json::from_slice(&b).unwrap_or_default(), Err(_) => Kept::default() };
        // Another click may have been faster.
        if let Some(b) = OPEN.with_borrow(Weak::upgrade) { b.win.show(); return b.add(url); }
        Browser::start(d, kept).add(url);
    });
}

impl Browser {
    fn start(desk: Rc<Desktop>, kept: Kept) -> Rc<Browser> {
        let win = desk.wm.open("browser", "Browser", (1040.0, 700.0));
        win.body.class_list().add_1("browser").ok();
        let strip = el("div", "strip").attr("role", "tablist");
        let plus = tool("new", "New tab");
        let (panel, back, forward, reload) = (tool("sidebar", "Sidebar"), tool("back", "Go back"), tool("forward", "Go forward"), tool("refresh", "Reload"));
        let engine = button("engine", "").attr("aria-label", "Search engine").attr("aria-haspopup", "menu");
        let bar: HtmlInputElement = el("input", "").attr("type", "text").attr("aria-label", "Address or search").attr("spellcheck", "false").attr("autocomplete", "off").unchecked_into();
        let (star, more) = (tool("star", "Bookmark this page"), tool("more", "Browser menu"));
        let marks = el("div", "marks").attr("role", "toolbar").attr("aria-label", "Bookmarks");
        let rail = [(Side::Marks, "star", "Bookmarks"), (Side::Ai, "spark", "AI chat"), (Side::History, "clock", "History")].map(|(s, i, l)| (s, tool(i, l).attr("aria-pressed", "false")));
        let gear = tool("settings", "Network settings");
        let frame = el("iframe", "").attr("title", "Page").attr("sandbox", SANDBOX).attr("allow", ALLOW).attr("src", FIRST);
        let (side, cover) = (el("aside", "side").attr("hidden", ""), el("div", "cover"));
        let rail_root = el("nav", "rail").attr("aria-label", "Sidebar").with(&[&rail[0].1, &rail[1].1, &rail[2].1, &el("span", "gap"), &gear]);
        win.body.clone().with(&[
            &el("div", "tabs").with(&[&strip, &plus]),
            &el("div", "bar").with(&[&panel, &back, &forward, &reload, &el("div", "field").with(&[&engine, bar.unchecked_ref(), &star]), &more]),
            &marks, &el("div", "below").with(&[&rail_root, &el("div", "content").with(&[&frame, &cover, &side])]),
        ]);
        let b = Rc::new(Browser { desk, win: win.clone(), frame, strip, bar, engine, marks, side, cover, back, forward, reload, star, rail, tabs: RefCell::default(), now: RefCell::default(), made: Cell::new(0), open_side: Cell::new(None), kept: RefCell::new(kept), server: RefCell::new(None), ai: Cell::new(false), on_cover: Scope::default(), on_side: Scope::default(), on_marks: Scope::default(), waiting: RefCell::new(Some(vec![])), keys: Default::default(), saving: Cell::new(false), broken: RefCell::new(None) });
        OPEN.set(Rc::downgrade(&b));
        let on = |e: &HtmlElement, f: fn(&Rc<Browser>)| { let w = Rc::downgrade(&b); win.scope.click(e, move || if let Some(b) = w.upgrade() { f(&b) }); };
        on(&plus, |b| b.add(None));
        on(&panel, |b| { let hidden = b.win.body.class_list().toggle("no-rail").unwrap_or(false); if hidden { b.set_side(None); } });
        on(&b.back, |b| b.tell_now("back")); on(&b.forward, |b| b.tell_now("forward"));
        on(&b.reload, |b| b.again());
        on(&b.star, |b| b.mark());
        on(&b.engine, |b| b.choose_engine());
        on(&more, |b| b.menu());
        on(&gear, |b| settings::open(&b.desk));
        for (s, e) in &b.rail { let (s, w) = (*s, Rc::downgrade(&b)); win.scope.click(e, move || if let Some(b) = w.upgrade() { b.set_side((b.open_side.get() != Some(s)).then_some(s)) }); }
        { let w = Rc::downgrade(&b); win.scope.on(&b.bar, "keydown", move |e: KeyboardEvent| if let Some(b) = w.upgrade() { match e.key().as_str() { "Enter" => { let t = b.bar.value(); b.go(&t); } "Escape" => { b.draw_bar(true); b.bar.select(); } _ => {} } }); }
        { let w = Rc::downgrade(&b); win.scope.on(&b.bar, "focus", move |_: Event| if let Some(b) = w.upgrade() { b.bar.select(); }); }
        { let w = Rc::downgrade(&b); win.scope.on(&b.bar, "blur", move |_: Event| if let Some(b) = w.upgrade() && b.tab(|t| !t.fresh) == Some(true) { b.draw_bar(true); }); }
        { let w = Rc::downgrade(&b); win.scope.on(&win.body, "keydown", move |e: KeyboardEvent| if let Some(b) = w.upgrade() && b.key(&e.key(), e.ctrl_key() || e.meta_key(), e.alt_key(), e.shift_key()) { e.prevent_default(); e.stop_propagation(); }); }
        { let w = Rc::downgrade(&b); win.scope.on(&dom::window(), "message", move |e: MessageEvent| if let Some(b) = w.upgrade() && b.is_engine(&e) { b.receive(&e.data()) }); }
        // A click on a page is only seen by the frame: the page around it hears that it lost the keyboard.
        { let w = Rc::downgrade(&b); win.scope.on(&dom::window(), "blur", move |_: Event| if let Some(b) = w.upgrade() && dom::doc().active_element().is_some_and(|a| a.is_same_node(Some(&b.frame))) { menu::close(false); b.win.show_quietly(); }); }
        // The choice of the server may change while the Browser is open.
        { let w = Rc::downgrade(&b); win.keep(b.desk.every(3000.0, move || if let Some(b) = w.upgrade() { spawn_local(async move { b.look_at_server().await }) })); }
        b.draw_engine(); b.draw_marks();
        { let b = b.clone(); win.on_close(move || { OPEN.set(Weak::new()); b.tabs.borrow_mut().clear(); }); }
        b
    }

    // ---- the engine ----
    fn is_engine(&self, e: &MessageEvent) -> bool { let w = js::get(&self.frame, "contentWindow"); e.source().is_some_and(|s| JsValue::from(s) == w) }
    fn post(&self, m: &JsValue) {
        let w = js::get(&self.frame, "contentWindow");
        // Its origin has no name that could be given here; nothing else is ever in this frame.
        if let Ok(f) = js::get(&w, "postMessage").dyn_into::<js_sys::Function>() { f.call2(&w, m, &"*".into()).ok(); }
    }
    /// Sends it once the engine runs.
    fn tell(&self, m: JsValue) { if let Some(q) = &mut *self.waiting.borrow_mut() { q.push(m); return; } self.post(&m); }
    fn tell_tab(&self, kind: &str, id: &str) { self.tell(message(kind, &[("id", id.into())])); }
    fn tell_now(&self, kind: &str) { let id = self.now.borrow().clone(); self.tell_tab(kind, &id); }
    async fn load_engine(self: Rc<Self>) {
        // At the very first start, the packages are still being unpacked.
        let mut tries = 0;
        let program = loop {
            if let Ok(b) = self.desk.client.read_file(PROGRAM).await { break Some(b); }
            if tries > 20 && self.desk.client.setting_up.get().is_none() { break None; }
            tries += 1;
            js::sleep(500.0).await;
            if !self.win.is_open() { return; }
        };
        match program {
            Some(b) => self.post(&String::from_utf8_lossy(&b).as_ref().into()),
            None => { *self.broken.borrow_mut() = Some("The package “browser” is not installed. Settings puts back URE’s own programs at the next start.".into()); self.draw_cover(); }
        }
    }
    async fn start_engine(self: Rc<Self>) {
        let text = |n: &'static str| { let d = self.desk.clone(); async move { d.client.read_file(&format!("{PLACE}/{n}.json")).await.ok().and_then(|b| String::from_utf8(b).ok()) } };
        let kept = js::object(&[]);
        if let Some(c) = text("cookies").await { js_sys::Reflect::set(&kept, &"cookies".into(), &c.into()).ok(); }
        if let Some(s) = text("storage").await.and_then(|s| js_sys::JSON::parse(&s).ok()) { js_sys::Reflect::set(&kept, &"storage".into(), &s).ok(); }
        let s = server(&self.desk).await;
        *self.server.borrow_mut() = s.clone();
        self.post(&message("start", &[("wisp", s.unwrap_or_default().into()), ("kept", kept)]));
    }
    async fn look_at_server(self: Rc<Self>) {
        if self.waiting.borrow().is_some() { return; }
        let s = server(&self.desk).await;
        if *self.server.borrow() == s { return; }
        *self.server.borrow_mut() = s.clone();
        self.tell(message("wisp", &[("url", s.unwrap_or_default().into())]));
    }
    fn receive(self: &Rc<Self>, m: &JsValue) {
        let (text, yes) = (|k: &str| js::get(m, k).as_string(), |k: &str| js::get(m, k).is_truthy());
        match text("t").as_deref() {
            Some("empty") => spawn_local(self.clone().load_engine()),
            Some("ready") => spawn_local(self.clone().start_engine()),
            Some("started") => { let q = self.waiting.take(); for m in q.into_iter().flatten() { self.post(&m); } self.show(); }
            Some("failed") => { *self.broken.borrow_mut() = Some(format!("The Browser cannot start here: {}", text("why").unwrap_or_default())); self.draw_cover(); }
            Some("opened") => { let Some(id) = text("id") else { return }; if self.tabs.borrow().len() < 100 { let after = text("after"); self.insert(id.clone(), after.as_deref(), false); if !yes("background") { self.select(&id); } } }
            Some("tab") => { let Some(id) = text("id") else { return }; self.update(&id, text("url").unwrap_or_default(), text("title").unwrap_or_default(), text("icon"), yes("loading"), yes("back"), yes("forward"), text("error")); }
            Some("key") => { self.key(&text("key").unwrap_or_default(), yes("ctrl"), yes("alt"), yes("shift")); }
            Some("keep") => if let (Some(what), Some(data)) = (text("what").filter(|w| ["cookies", "storage"].contains(&w.as_str())), text("data")) { let d = self.desk.clone(); spawn_local(async move { ops::mkdirs(&d, PLACE).await.ok(); d.client.write_file(&format!("{PLACE}/{what}.json"), data.as_bytes()).await.ok(); }); },
            Some("subtle") => { let (b, op, args, n) = (self.clone(), text("op").unwrap_or_default(), js::get(m, "args"), js::get(m, "n")); spawn_local(async move { let a = b.keys.run(&op, &args).await; for (k, v) in [("t", "subtle".into()), ("n", n)] { js_sys::Reflect::set(&a, &k.into(), &v).ok(); } b.post(&a); }); }
            Some("download") => if let Ok(b) = js::get(m, "data").dyn_into::<js_sys::ArrayBuffer>() { let b = js_sys::Uint8Array::new(&b).to_vec(); let (d, name) = (self.desk.clone(), text("name").unwrap_or_default()); spawn_local(async move { download(&d, &name, &b).await }); },
            _ => {}
        }
    }

    // ---- tabs ----
    fn tab<T>(&self, f: impl FnOnce(&Tab) -> T) -> Option<T> { let now = self.now.borrow(); self.tabs.borrow().iter().find(|t| t.id == *now).map(f) }
    fn add(self: &Rc<Self>, url: Option<String>) {
        let id = format!("tab-{}", self.made.replace(self.made.get() + 1));
        self.insert(id.clone(), None, true);
        self.select(&id);
        match url { Some(u) => self.go(&u), None => self.focus() }
    }
    fn insert(self: &Rc<Self>, id: String, after: Option<&str>, fresh: bool) {
        let (picture, label, close) = (el("span", "picture"), el("span", "label").text("New tab"), button("shut", "").attr("aria-label", "Close tab").attr("title", "Close tab").with(&[&icon("close")]));
        let scope = Scope::default();
        let root = el("div", "tab").attr("role", "tab").attr("tabindex", "0").with(&[&picture, &label, &close]);
        let on = |e: &HtmlElement, name: &'static str, f: fn(&Rc<Browser>, &str, &MouseEvent)| { let (w, id) = (Rc::downgrade(self), id.clone()); scope.on(e, name, move |e: MouseEvent| if let Some(b) = w.upgrade() { f(&b, &id, &e) }); };
        on(&root, "pointerdown", |b, id, e| if e.button() == 0 && e.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()).is_none_or(|t| t.closest(".shut").ok().flatten().is_none()) { b.select(id) });
        on(&root, "auxclick", |b, id, e| if e.button() == 1 { b.shut(id) });
        on(&root, "contextmenu", |b, id, e| { e.prevent_default(); e.stop_propagation(); b.tab_menu(id, (e.client_x() as f64, e.client_y() as f64)); });
        on(&close, "click", |b, id, _| b.shut(id));
        { let (w, id) = (Rc::downgrade(self), id.clone()); scope.on(&root, "keydown", move |e: KeyboardEvent| if let Some(b) = w.upgrade() && ["Enter", " "].contains(&e.key().as_str()) { b.select(&id) }); }
        let mut tabs = self.tabs.borrow_mut();
        let at = after.and_then(|a| tabs.iter().position(|t| t.id == a)).map_or(tabs.len(), |i| i + 1);
        self.strip.insert_before(&root, tabs.get(at).map(|t| t.root.unchecked_ref())).ok();
        tabs.insert(at, Tab { id, url: String::new(), title: "New tab".into(), icon: None, loading: false, back: false, forward: false, error: None, fresh, scope, root, face: picture, label });
    }
    fn select(self: &Rc<Self>, id: &str) {
        *self.now.borrow_mut() = id.into();
        for t in self.tabs.borrow().iter() { let on = t.id == id; set_class(&t.root, "now", on); t.root.set_attribute("aria-selected", if on { "true" } else { "false" }).ok(); if on { t.root.scroll_into_view_with_bool(false); } }
        self.draw_bar(true);
        self.draw_cover();
        self.show();
        self.focus();
        // And again after the click that chose the tab.
        let b = self.clone();
        js::after(0.0, move || b.focus());
    }
    /// The keyboard goes to the page, or to the address where there is none.
    fn focus(&self) { self.win.focus_on(if self.tab(|t| t.fresh || t.error.is_some()) == Some(false) { &self.frame } else { self.bar.unchecked_ref() }); }
    fn shut(self: &Rc<Self>, id: &str) {
        let mut tabs = self.tabs.borrow_mut();
        let Some(at) = tabs.iter().position(|t| t.id == id) else { return };
        let gone = tabs.remove(at);
        gone.root.remove();
        gone.scope.clear();
        let next = tabs.get(at.min(tabs.len().saturating_sub(1))).map(|t| t.id.clone());
        drop(tabs);
        if !gone.fresh { self.tell_tab("close", id); }
        if *self.now.borrow() != id { return; }
        match next { Some(n) => self.select(&n), None => self.win.close() }
    }
    fn step(self: &Rc<Self>, by: isize) {
        let to = { let (tabs, now) = (self.tabs.borrow(), self.now.borrow()); let Some(at) = tabs.iter().position(|t| t.id == *now) else { return }; tabs[(at as isize + by).rem_euclid(tabs.len() as isize) as usize].id.clone() };
        self.select(&to);
    }
    /// What the engine says of a tab.
    #[expect(clippy::too_many_arguments)]
    fn update(self: &Rc<Self>, id: &str, url: String, title: String, picture: Option<String>, loading: bool, back: bool, forward: bool, error: Option<String>) {
        if id == AI { return self.draw_side_error(error); }
        let visit = {
            let mut tabs = self.tabs.borrow_mut();
            let Some(t) = tabs.iter_mut().find(|t| t.id == id) else { return };
            let picture = picture.filter(|_| error.is_none());
            let (title, url) = (title.chars().take(300).collect::<String>(), if url.starts_with("about:") { String::new() } else { url.chars().take(8000).collect() });
            if t.icon != picture || t.url != url || t.loading != loading || t.title != title {
                dom::empty(&t.face);
                let shown = if loading { el("span", "spinner") } else { face(&title, &url, picture.as_deref()) };
                t.face.append_child(&shown).ok();
            }
            t.label.set_text_content(Some(if title.is_empty() { host(&url) } else { &title }));
            t.root.set_title(&title);
            (t.url, t.title, t.icon, t.loading, t.back, t.forward, t.error) = (url, title, picture, loading, back, forward, error);
            (!loading && t.error.is_none() && t.url.starts_with("http")).then(|| Page { title: t.title.clone(), url: t.url.clone(), icon: t.icon.clone().filter(|i| i.len() < 20000), at: js_sys::Date::now() })
        };
        if let Some(p) = visit { self.visited(p); }
        if *self.now.borrow() != id { return; }
        self.draw_bar(false); self.draw_cover(); self.show();
        // There is nothing in the frame any more that could use the keyboard.
        if self.tab(|t| t.error.is_some()) == Some(true) && dom::doc().active_element().is_some_and(|a| a.is_same_node(Some(&self.frame))) { self.focus(); }
    }
    fn go(self: &Rc<Self>, typed: &str) {
        let Some(url) = address(typed, self.kept.borrow().engine().2) else { return };
        let id = self.now.borrow().clone();
        let fresh = { let mut tabs = self.tabs.borrow_mut(); let Some(t) = tabs.iter_mut().find(|t| t.id == id) else { return }; (t.url, t.error, t.loading) = (url.clone(), None, true); std::mem::replace(&mut t.fresh, false) };
        self.tell(message(if fresh { "open" } else { "load" }, &[("id", id.into()), ("url", url.into())]));
        self.draw_bar(true); self.draw_cover(); self.show();
        self.focus();
    }
    fn again(self: &Rc<Self>) { match self.tab(|t| (t.loading, t.fresh)) { Some((_, true)) | None => {} Some((true, _)) => self.tell_now("stop"), _ => self.tell_now("reload") } }

    // ---- drawing ----
    /// Tells the engine what is seen of it.
    fn show(&self) {
        let shown = self.tab(|t| (!t.fresh && t.error.is_none()).then(|| t.id.clone())).flatten();
        let side = self.open_side.get();
        let width = if side.is_some() { SIDE.min(self.win.body.client_width() as f64 * 0.6).round() } else { 0.0 };
        style(&self.win.body, "--side", &format!("{width}px"));
        let ai = side == Some(Side::Ai) && self.ai.get() && !self.side.class_list().contains("whole");
        self.tell(message("show", &[("id", shown.map_or(JsValue::NULL, Into::into)), ("side", if ai { AI.into() } else { JsValue::NULL }), ("width", width.into()), ("top", 44.0.into())]));
    }
    fn draw_bar(&self, always: bool) {
        let Some((url, title, loading, back, forward, fresh)) = self.tab(|t| (t.url.clone(), t.title.clone(), t.loading, t.back, t.forward, t.fresh)) else { return };
        // Not while somebody types.
        if always || !dom::doc().active_element().is_some_and(|a| a.is_same_node(Some(&self.bar))) { self.bar.set_value(&url); }
        let off = |e: &HtmlElement, off: bool| if off { e.set_attribute("disabled", "").ok(); } else { e.remove_attribute("disabled").ok(); };
        off(&self.back, !back); off(&self.forward, !forward); off(&self.reload, fresh); off(&self.star, fresh || url.is_empty());
        self.reload.set_inner_html(&dom::icon_html(if loading { "close" } else { "refresh" }));
        let l = if loading { "Stop" } else { "Reload" }; self.reload.set_attribute("aria-label", l).ok(); self.reload.set_title(l);
        let marked = self.kept.borrow().marks.iter().any(|m| m.url == url);
        set_class(&self.star, "on", marked);
        let l = if marked { "Remove this bookmark" } else { "Bookmark this page" }; self.star.set_attribute("aria-label", l).ok(); self.star.set_title(l);
        self.win.set_title(&if fresh || title.is_empty() { "Browser".into() } else { format!("{title} – Browser") });
    }
    fn draw_engine(&self) {
        let (_, name, url) = self.kept.borrow().engine();
        dom::empty(&self.engine);
        self.engine.clone().with(&[&face(name, url, None), &icon("down")]);
        self.engine.set_title(&format!("Search engine: {name}"));
        self.bar.set_placeholder(&format!("Search with {name} or enter address"));
    }
    /// What URE shows in place of a page: that for new tabs, or why there is none.
    fn draw_cover(self: &Rc<Self>) {
        let state = self.tab(|t| (t.fresh, t.error.clone(), t.url.clone()));
        let broken = self.broken.borrow().clone();
        let key = format!("{state:?}{broken:?}{}", self.kept.borrow().search);
        if self.cover.get_attribute("data-shows").as_deref() == Some(&key) { return; }
        self.cover.set_attribute("data-shows", &key).ok();
        dom::empty(&self.cover);
        self.on_cover.clear();
        let Some((fresh, error, url)) = state else { return };
        let shown = fresh || error.is_some() || broken.is_some();
        if shown { self.cover.remove_attribute("hidden").ok(); } else { self.cover.set_attribute("hidden", "").ok(); return; }
        if let Some(why) = broken.or(error) {
            let waiting = self.waiting.borrow().is_some();
            let off = self.server.borrow().is_none() && !waiting;
            let (again, network) = (button("primary", "Try again"), button("", "Network settings"));
            { let w = Rc::downgrade(self); self.on_cover.click(&again, move || if let Some(b) = w.upgrade() { let u = b.tab(|t| t.url.clone()).unwrap_or_default(); b.go(&u) }); }
            { let w = Rc::downgrade(self); self.on_cover.click(&network, move || if let Some(b) = w.upgrade() { settings::open(&b.desk) }); }
            let (title, say, details) = if off { ("The network is off", "Settings can let programs and the Browser use it.", String::new()) } else if waiting { ("The Browser does not run", why.as_str(), String::new()) } else { ("This page could not be loaded", shelf::web::why(&why), why.clone()) };
            let more = el("details", "").with(&[&el("summary", "").text("Details"), &el("p", "").text(&details)]);
            if details.is_empty() { more.set_attribute("hidden", "").ok(); }
            self.cover.clone().with(&[&el("div", "failed").with(&[&el("h1", "").text(title), &el("p", "soft").text(&url), &el("p", "").text(say), &more, &el("div", "dialog-buttons").with(&[&network, &again])])]);
            return;
        }
        let k = self.kept.borrow();
        let search: HtmlInputElement = el("input", "").attr("type", "text").attr("spellcheck", "false").attr("aria-label", "Search the web").attr("placeholder", &format!("Search with {} or enter address", k.engine().1)).unchecked_into();
        { let (w, s) = (Rc::downgrade(self), search.clone()); self.on_cover.on(&search, "keydown", move |e: KeyboardEvent| if e.key() == "Enter" && let Some(b) = w.upgrade() { let t = s.value(); b.go(&t) }); }
        let tiles = el("div", "tiles");
        for p in &k.tiles { let t = button("tile", "").attr("title", &p.url).with(&[&el("span", "plate").with(&[&face(&p.title, &p.url, p.icon.as_deref())]), &el("span", "label").text(&p.title)]); self.page_button(&self.on_cover, &t, p, true); tiles.append_child(&t).ok(); }
        self.cover.clone().with(&[&el("div", "fresh").with(&[&el("div", "brand").with(&[&icon("browser"), &el("span", "").text("URE Browser")]), &el("label", "search").with(&[&face(k.engine().1, k.engine().2, None), search.unchecked_ref()]), &tiles])]);
    }
    /// Opens the page here, or with the middle button or Ctrl in a tab of its own.
    fn page_button(self: &Rc<Self>, scope: &Scope, e: &HtmlElement, p: &Page, tile: bool) {
        for name in ["click", "auxclick"] { let (w, u) = (Rc::downgrade(self), p.url.clone()); scope.on(e, name, move |e: MouseEvent| if let Some(b) = w.upgrade() { if e.button() == 1 || e.ctrl_key() { b.add(Some(u.clone())) } else if e.button() == 0 { b.go(&u) } }); }
        let (w, p) = (Rc::downgrade(self), p.clone());
        scope.on(e, "contextmenu", move |e: MouseEvent| {
            let Some(b) = w.upgrade() else { return };
            e.prevent_default(); e.stop_propagation();
            let act = |f: fn(&Rc<Browser>, &Page)| { let (b, p) = (b.clone(), p.clone()); move || f(&b, &p) };
            let pinned = b.kept.borrow().tiles.iter().any(|t| t.url == p.url);
            let mut l = vec![item("new", "Open in a new tab", "", act(|b, p| b.add(Some(p.url.clone())))), line()];
            l.push(if pinned { item("", "Remove from the new tab page", "", act(|b, p| { b.kept.borrow_mut().tiles.retain(|t| t.url != p.url); b.changed(); })) } else { item("", "Show on the new tab page", "", act(|b, p| { b.kept.borrow_mut().tiles.push(p.clone()); b.changed(); })) });
            if !tile { l.push(item("trash", "Remove", "", act(|b, p| { { let mut k = b.kept.borrow_mut(); k.marks.retain(|m| m.url != p.url); if b.open_side.get() == Some(Side::History) { k.history.retain(|m| m.url != p.url); } } b.changed(); }))); }
            menu::open((e.client_x() as f64, e.client_y() as f64), l);
        });
    }
    fn changed(self: &Rc<Self>) { self.cover.remove_attribute("data-shows").ok(); self.draw_cover(); self.draw_marks(); self.draw_bar(false); self.draw_side(); self.save(); }
    fn draw_marks(self: &Rc<Self>) {
        let k = self.kept.borrow();
        if k.hide_marks { self.marks.set_attribute("hidden", "").ok(); return; }
        self.marks.remove_attribute("hidden").ok();
        dom::empty(&self.marks);
        self.on_marks.clear();
        if k.marks.is_empty() { self.marks.append_child(&el("span", "soft").text("The star beside an address keeps a page here.")).ok(); }
        for p in &k.marks { let e = button("", "").attr("title", &format!("{}\n{}", p.title, p.url)).with(&[&face(&p.title, &p.url, p.icon.as_deref()), &el("span", "label").text(&p.title)]); self.page_button(&self.on_marks, &e, p, false); self.marks.append_child(&e).ok(); }
    }

    // ---- the sidebar ----
    fn set_side(self: &Rc<Self>, s: Option<Side>) {
        self.open_side.set(s);
        for (k, e) in &self.rail { e.set_attribute("aria-pressed", if s == Some(*k) { "true" } else { "false" }).ok(); }
        self.draw_side();
        self.show();
    }
    fn draw_side(self: &Rc<Self>) {
        dom::empty(&self.side);
        self.on_side.clear();
        let Some(s) = self.open_side.get() else { self.side.set_attribute("hidden", "").ok(); return };
        self.side.remove_attribute("hidden").ok();
        let close = tool("close", "Close sidebar");
        { let w = Rc::downgrade(self); self.on_side.click(&close, move || if let Some(b) = w.upgrade() { b.set_side(None) }); }
        let assistant = self.kept.borrow().assistant.as_ref().and_then(|a| ASSISTANTS.into_iter().find(|x| x.0 == a));
        set_class(&self.side, "whole", s != Side::Ai || assistant.is_none());
        if s == Side::Ai {
            let Some((name, url, _)) = assistant else {
                let list = el("div", "assistants");
                for (n, u, by) in ASSISTANTS { let e = button("", "").with(&[&face(n, u, None), &el("span", "label").text(n), &el("small", "").text(by)]); let w = Rc::downgrade(self); self.on_side.click(&e, move || if let Some(b) = w.upgrade() { b.assist(n) }); list.append_child(&e).ok(); }
                self.side.clone().with(&[&el("header", "").with(&[&el("h2", "").text("AI chat"), &close]), &el("p", "").text("Choose an assistant to keep beside your pages. Each is its own site, with its own terms, and sees what you write to it. Some ask for an account or whether you are a person, and may refuse to work through a wisp server."), &list]);
                return;
            };
            let (which, again, tab) = (button("which", "").attr("aria-label", "Assistant").attr("aria-haspopup", "menu").with(&[&face(name, url, None), &el("span", "label").text(name), &icon("down")]), tool("refresh", "Start again"), tool("expand", "Open in a tab"));
            { let w = Rc::downgrade(self); let at = which.clone(); self.on_side.click(&which, move || if w.strong_count() > 0 {
                let r = at.get_bounding_client_rect();
                menu::open((r.x(), r.bottom() + 4.0), ASSISTANTS.map(|(n, ..)| { let w = w.clone(); item("", n, "", move || if let Some(b) = w.upgrade() { b.assist(n) }).tick(n == name) }).into());
            }); }
            { let w = Rc::downgrade(self); self.on_side.click(&again, move || if let Some(b) = w.upgrade() { b.assist(name) }); }
            { let w = Rc::downgrade(self); self.on_side.click(&tab, move || if let Some(b) = w.upgrade() { b.set_side(None); b.add(Some(url.into())) }); }
            self.side.clone().with(&[&el("header", "").with(&[&which, &el("span", "gap"), &again, &tab, &close]), &el("p", "trouble").attr("hidden", "").attr("role", "status")]);
            if !self.ai.replace(true) { self.tell(message("open", &[("id", AI.into()), ("url", url.into())])); }
            return;
        }
        let k = self.kept.borrow();
        let (title, pages): (_, Vec<&Page>) = if s == Side::Marks { ("Bookmarks", k.marks.iter().collect()) } else { ("History", k.history.iter().rev().take(300).collect()) };
        let list = el("div", "pages");
        if pages.is_empty() { list.append_child(&el("p", "soft").text(if s == Side::Marks { "No bookmarks yet. The star beside an address makes one." } else { "Nothing yet." })).ok(); }
        for p in pages { let e = button("", "").attr("title", &p.url).with(&[&face(&p.title, &p.url, p.icon.as_deref()), &el("span", "label").text(&p.title), &el("small", "").text(host(&p.url))]); self.page_button(&self.on_side, &e, p, false); list.append_child(&e).ok(); }
        self.side.clone().with(&[&el("header", "").with(&[&el("h2", "").text(title), &close]), &list]);
    }
    /// Shows this assistant from its first page.
    fn assist(self: &Rc<Self>, name: &str) {
        let Some((_, url, _)) = ASSISTANTS.into_iter().find(|a| a.0 == name) else { return };
        self.kept.borrow_mut().assistant = Some(name.into());
        if self.ai.replace(true) { self.tell(message("load", &[("id", AI.into()), ("url", url.into())])); } else { self.tell(message("open", &[("id", AI.into()), ("url", url.into())])); }
        self.draw_side(); self.show(); self.save();
    }
    fn draw_side_error(&self, error: Option<String>) {
        let Ok(Some(p)) = self.side.query_selector(".trouble") else { return };
        match error { Some(e) => { p.set_text_content(Some(&format!("This assistant could not be loaded. {}", shelf::web::why(&e)))); p.remove_attribute("hidden").ok(); } None => { p.set_attribute("hidden", "").ok(); } }
    }

    // ---- what is kept ----
    fn visited(self: &Rc<Self>, p: Page) {
        {
            let mut k = self.kept.borrow_mut();
            // Titles and pictures come a little later than the page.
            for m in { let Kept { marks, tiles, .. } = &mut *k; marks.iter_mut().chain(tiles) } { if m.url == p.url && p.icon.is_some() { m.icon = p.icon.clone(); } }
            if k.history.last().is_some_and(|l| l.url == p.url && l.title == p.title && l.icon == p.icon) { return; }
            k.history.retain(|h| h.url != p.url);
            k.history.push(p);
            let more = k.history.len().saturating_sub(PAGES_KEPT);
            k.history.drain(..more);
        }
        if self.open_side.get() == Some(Side::History) { self.draw_side(); }
        self.save();
    }
    fn save(self: &Rc<Self>) {
        if self.saving.replace(true) { return; }
        let b = self.clone();
        js::after(500.0, move || {
            b.saving.set(false);
            let Ok(json) = serde_json::to_vec(&*b.kept.borrow()) else { return };
            spawn_local(async move { ops::mkdirs(&b.desk, PLACE).await.ok(); if let Err(e) = b.desk.client.write_file(&format!("{PLACE}/browser.json"), &json).await { b.desk.notify(&format!("The Browser could not keep its bookmarks and history: {e}"), true); } });
        });
    }
    fn mark(self: &Rc<Self>) {
        let Some(p) = self.tab(|t| Page { title: if t.title.is_empty() { host(&t.url).into() } else { t.title.clone() }, url: t.url.clone(), icon: t.icon.clone().filter(|i| i.len() < 20000), at: 0.0 }).filter(|p| !p.url.is_empty()) else { return };
        { let mut k = self.kept.borrow_mut(); let n = k.marks.len(); k.marks.retain(|m| m.url != p.url); if k.marks.len() == n { k.marks.push(p); } }
        self.changed();
    }

    // ---- keys and menus ----
    fn key(self: &Rc<Self>, key: &str, ctrl: bool, alt: bool, shift: bool) -> bool {
        let k = key.to_lowercase();
        if alt && shift && !ctrl { return self.win.shortcut(&if k.len() == 1 { format!("Key{}", k.to_uppercase()) } else { key.to_string() }); }
        match k.as_str() {
            "t" if ctrl || alt => self.add(None),
            "w" if ctrl || alt => { let id = self.now.borrow().clone(); self.shut(&id) }
            "l" if ctrl => dom::focus(self.bar.unchecked_ref()),
            "d" if alt => dom::focus(self.bar.unchecked_ref()),
            "f6" => dom::focus(self.bar.unchecked_ref()),
            "r" if ctrl => self.again(),
            "f5" => self.again(),
            "d" if ctrl => self.mark(),
            "h" if ctrl => self.set_side((self.open_side.get() != Some(Side::History)).then_some(Side::History)),
            "tab" if ctrl => self.step(if shift { -1 } else { 1 }),
            "arrowleft" if alt => self.tell_now("back"),
            "arrowright" if alt => self.tell_now("forward"),
            _ => return false,
        }
        true
    }
    fn act(self: &Rc<Self>, f: impl Fn(&Rc<Browser>) + 'static) -> impl Fn() + 'static { let w = Rc::downgrade(self); move || if let Some(b) = w.upgrade() { f(&b) } }
    fn tab_menu(self: &Rc<Self>, id: &str, at: (f64, f64)) {
        let (i, j, k) = (id.to_string(), id.to_string(), id.to_string());
        menu::open(at, vec![
            item("new", "New tab", "Alt+T", self.act(|b| b.add(None))), item("refresh", "Reload", "", self.act(move |b| b.tell_tab("reload", &i))),
            item("copy", "Duplicate", "", self.act(move |b| { let u = b.tabs.borrow().iter().find(|t| t.id == j).map(|t| t.url.clone()).filter(|u| !u.is_empty()); b.add(u) })), line(), item("close", "Close", "Alt+W", self.act(move |b| b.shut(&k))),
        ]);
    }
    fn choose_engine(self: &Rc<Self>) {
        let (r, now) = (self.engine.get_bounding_client_rect(), self.kept.borrow().search.clone());
        menu::open((r.x(), r.bottom() + 6.0), ENGINES.map(|(k, name, _)| item("", name, "", self.act(move |b| { b.kept.borrow_mut().search = k.into(); b.draw_engine(); b.changed(); })).tick(k == now)).into());
    }
    fn menu(self: &Rc<Self>) {
        let r = self.marks.parent_element().map(|p| p.get_bounding_client_rect()).unwrap_or_else(|| self.win.body.get_bounding_client_rect());
        let hidden = self.kept.borrow().hide_marks;
        menu::open((r.right() - 8.0, r.y() + 84.0), vec![
            item("new", "New tab", "Alt+T", self.act(|b| b.add(None))), item("star", "Bookmark this page", "Ctrl+D", self.act(|b| b.mark())), line(),
            item("", "Bookmarks bar", "", self.act(|b| { { let mut k = b.kept.borrow_mut(); k.hide_marks = !k.hide_marks; } b.changed(); })).tick(!hidden),
            item("star", "Bookmarks", "", self.act(|b| b.set_side(Some(Side::Marks)))), item("clock", "History", "Ctrl+H", self.act(|b| b.set_side(Some(Side::History)))), item("spark", "AI chat", "", self.act(|b| b.set_side(Some(Side::Ai)))), line(),
            item("files", "Downloads", "", self.act(|b| { let d = b.desk.clone(); spawn_local(async move { ops::mkdirs(&d, DOWNLOADS).await.ok(); super::files::open(&d, DOWNLOADS) }) })),
            item("trash", "Forget history, cookies and site data", "", self.act(|b| { let b = b.clone(); spawn_local(async move { if dom::confirm("Forget what sites and the Browser have kept?", "You will be signed out of sites, and the history is emptied. Bookmarks stay.", "Forget").await { b.kept.borrow_mut().history.clear(); b.tell(message("forget", &[])); b.changed(); } }) })),
            line(), item("settings", "Network settings", "", self.act(|b| settings::open(&b.desk))),
        ]);
    }
}
/// Puts it into Downloads under a name that is free. The name comes from a page.
async fn download(d: &Rc<Desktop>, name: &str, data: &[u8]) {
    let name: String = name.rsplit(['/', '\\']).next().unwrap_or("").chars().filter(|c| !c.is_control()).take(150).collect();
    let name = name.trim().trim_start_matches('.');
    let r: usi::Result<String> = async { ops::mkdirs(d, DOWNLOADS).await?; let name = ops::free_number(d, DOWNLOADS, if name.is_empty() { "download" } else { name }).await; d.client.write_file(&super::info::join(DOWNLOADS, &name), data).await?; Ok(name) }.await;
    match r { Ok(n) => { d.notify(&format!("“{n}” is in Downloads."), false); d.files_changed(); } Err(e) => d.notify(&format!("The download could not be saved: {e}"), true) }
}
