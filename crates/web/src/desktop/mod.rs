//! The desktop: boot screen, window manager, taskbar and built-in apps. Everything it does goes through the kernel.
mod boot;
mod browser;
mod clipboard;
mod desk;
mod drop;
mod editor;
mod filemenu;
mod files;
mod fullscreen;
mod info;
mod launch;
mod menu;
mod monitor;
mod ops;
mod program;
mod properties;
mod settings;
mod sound;
mod start;
mod subtle;
mod term;
mod view;
mod viewer;
mod wm;

use crate::{client::Client, dom::{self, Build, Scope, button, el, icon, set_class}, js, proto::Opened};
use serde::{Deserialize, Serialize};
use std::{cell::{OnceCell, RefCell}, collections::BTreeMap, rc::{Rc, Weak}};
use usi::{Code, Error, ExitStatus, Fd, Grant, Req, Result, SpawnArgs, Val};
use wasm_bindgen::{JsCast, JsValue, prelude::*};
use wasm_bindgen_futures::spawn_local;
use web_sys::{Element, Event, HtmlElement, MouseEvent};
use wm::{Positions, Wm};

const CONFIG: &str = "/home/user/.config/ure/desktop.json";
/// Where programs are found by name.
pub const PATH: &str = "/usr/local/bin:/usr/bin:/system/bin";
/// What programs started by the user may reach: everything readable, and their usual places writable.
pub fn shell_grants() -> Vec<Grant> { [Grant::ro("/")].into_iter().chain(["/home", "/tmp", "/usr", "/opt", "/apps", "/var"].map(Grant::rw)).collect() }
pub fn shell_env() -> Vec<(String, String)> { [("HOME", "/home/user"), ("USER", "user"), ("PATH", PATH), ("TERM", "xterm-256color"), ("LANG", "C.UTF-8"), ("TMPDIR", "/tmp"), ("DISPLAY", ":0"), ("CONFIG_SITE", "/etc/config.site")].map(|(k, v)| (k.into(), v.into())).into() }
/// Links /etc/localtime to the browser's time zone, once for each zone that the browser has: who sets another keeps it.
async fn time_zone(c: &Client) -> Result<()> {
    const NOTED: &str = "/var/state/timezone";
    let zone = js::time_zone().filter(|z| z.split('/').all(|p| !matches!(p, "" | "." | ".."))).unwrap_or_else(|| "UTC".into());
    if c.read_file(NOTED).await.is_ok_and(|b| b == zone.as_bytes()) { return Ok(()); }
    c.call(Req::Unlink { at: "/etc/localtime".into() }).await.ok();
    c.call(Req::LinkMake { target: format!("../usr/share/zoneinfo/{zone}"), at: "/etc/localtime".into() }).await?;
    c.call(Req::Mkdir { at: "/var/state".into() }).await.ok();
    c.write_file(NOTED, zone.as_bytes()).await
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme { #[default] System, Light, Dark }
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Config {
    theme: Theme, windows: Positions,
    /// Places of the desktop's icons.
    icons: shelf::grid::Places,
    /// The first shortcuts were put on the desktop. Whoever deletes them does not get them back.
    seeded: bool,
    /// Programs the user chose, by ending (`.txt`) or type.
    open_with: BTreeMap<String, String>,
    files: files::Look,
    /// Folders added to the places in Files.
    places: Vec<String>,
}

/// Where this session's files live.
pub enum Root { Folder(js::DirHandle), /** The browser's private storage for this site. */ Private, Memory }
pub struct Desktop { pub client: Rc<Client>, pub wm: Rc<Wm>, pub root: Root, config: RefCell<Config>, toasts: HtmlElement, banner: HtmlElement, scope: Scope,
    desk: OnceCell<Rc<desk::Desk>>, known: info::Cache, clip: ops::Clip, text: clipboard::Text, dragging: RefCell<Option<drop::Drag>>, on_files: RefCell<Vec<Weak<dyn Fn()>>>,
}
/// A repeating timer. Stops when dropped.
pub struct Timer(JsValue, #[allow(dead_code)] Closure<dyn FnMut()>);
impl Drop for Timer { fn drop(&mut self) { js::clear_interval(&self.0); } }

#[wasm_bindgen]
pub fn start_desktop(worker: web_sys::Worker, image: JsValue, packages: JsValue) { let c = Client::new(worker); spawn_local(boot::run(c, image, packages)); }

impl Desktop {
    async fn start(client: Rc<Client>, root: Root, opened: Opened) {
        let config: Config = match client.read_file(CONFIG).await { Ok(b) => serde_json::from_slice(&b).unwrap_or_default(), Err(_) => Config::default() };
        let (area, tasks, toasts, banner) = (el("main", "area"), el("div", "tasks"), el("div", "toasts").attr("role", "status"), el("div", "banner").attr("role", "alert").attr("hidden", ""));
        let (saving, clock) = (el("span", "saving").attr("role", "status"), el("span", "clock"));
        let wm = Wm::new(area.clone(), tasks.clone());
        *wm.positions.borrow_mut() = config.windows.clone();
        let d = Rc::new(Desktop { client, wm, root, config: RefCell::new(config), toasts, banner, scope: Scope::default(), desk: OnceCell::new(), known: Default::default(), clip: Default::default(), text: Default::default(), dragging: Default::default(), on_files: Default::default() });
        d.set_theme(d.config.borrow().theme, false);
        let (launcher, menu) = start::new(&d);
        let bar = el("nav", "taskbar").attr("aria-label", "Taskbar").with(&[&launcher, &fullscreen::button(&d), &tasks, &saving, &clock]);
        let body = dom::body();
        dom::empty(&body);
        body.with(&[&d.banner, &area, &menu, &d.toasts, &bar]);
        { let w = Rc::downgrade(&d); *d.wm.on_moved.borrow_mut() = Some(Box::new(move || if let Some(d) = w.upgrade() { d.config.borrow_mut().windows = d.wm.positions.borrow().clone(); d.save_config(); })); }
        let desk = desk::Desk::new(&d);
        area.prepend_with_node_1(&desk.view.root).ok();
        d.desk.set(desk.clone()).ok();
        time_zone(&d.client).await.ok();
        desk.start().await;
        { let k = desk.clone(); std::mem::forget(d.every(2500.0, move || if !dom::doc().hidden() { k.reload() })); }
        std::mem::forget(d.on_files(move || desk.reload()));
        drop::listen(&d);
        // The browser's own menu is only useful where text can be edited.
        d.scope.on(&dom::window(), "contextmenu", |e: MouseEvent| if e.target().and_then(|t| t.dyn_into::<Element>().ok()).is_none_or(|t| t.closest("input, textarea, .selectable").ok().flatten().is_none()) { e.prevent_default() });
        { let d2 = d.clone(); d.scope.on(&dom::window(), "beforeunload", move |e: Event| if matches!(d2.root, Root::Memory) || d2.client.unsaved.borrow().files > 0 { e.prevent_default(); }); }
        let tick = { let c = clock; move || { let t: String = js_sys::Date::new_0().to_locale_time_string_with_options("default", &js::object(&[("hour", "2-digit".into()), ("minute", "2-digit".into())])).into(); c.set_text_content(Some(&t)); } };
        tick();
        std::mem::forget(d.every(5000.0, tick));
        { let d2 = d.clone(); let s = saving; let f = move || d2.show_saving(&s); f(); std::mem::forget(d.client.subscribe(f)); }
        { let d2 = Rc::downgrade(&d); d.client.on_problem(move |p| if let Some(d) = d2.upgrade() { d.notify(&p, true) }); }
        clipboard::listen(&d);
        program::listen(&d);
        sound::listen(&d);
        d.greet(opened);
    }
    /// Reports anything unusual that happened while opening the folder.
    fn greet(&self, o: Opened) {
        if o.upgraded { self.notify("The system files in this folder were updated to this version.", false); }
        if !o.restored.is_empty() { self.notify(&format!("URE closed before everything was saved. Restored: {}.", o.restored.join(", ")), false); }
        for (path, copy) in &o.conflicts { self.notify(&format!("{path} was changed outside URE while it had unsaved changes. The outside version was kept, and yours is in {copy}."), true); }
        if let Some(e) = o.no_packages { self.notify(&crate::builtin::failed(&e), true); }
        if let Some(e) = o.no_journal { self.notify(&format!("Changes are not protected if the browser crashes: {e}"), true); }
        if !js::jspi() && !(cfg!(feature = "threads") && js::isolated()) { self.notify(boot::NO_PROGRAMS, true); }
    }
    fn show_saving(self: &Rc<Self>, label: &HtmlElement) {
        let u = self.client.unsaved.borrow().clone();
        if let Some(p) = self.client.setting_up.get() { label.set_text_content(Some(&format!("Setting up programs: {p}%"))); return; }
        label.set_text_content(Some(&match self.root { Root::Memory => "Not saved anywhere".into(), _ if u.files == 0 => "Saved".into(), _ => format!("Saving {}…", dom::size_text(u.bytes)) }));
        set_class(label, "warn", u.blocked.is_some() || matches!(self.root, Root::Memory));
        let Some(why) = u.blocked else { self.banner.set_attribute("hidden", "").ok(); return };
        let text = format!("{} file{} cannot be saved to your folder: {why}", u.files, if u.files == 1 { "" } else { "s" });
        self.banner.remove_attribute("hidden").ok();
        // Rebuilding on every update would take the button away while it is being clicked.
        if let Some(t) = self.banner.first_element_child() { t.set_text_content(Some(&text)); return; }
        let retry = button("primary", "Reconnect");
        self.banner.clone().with(&[&el("span", "").text(&text), &retry]);
        let d = self.clone();
        self.scope.click(&retry, move || { let d = d.clone(); spawn_local(async move {
            if let Root::Folder(h) = &d.root { h.request_permission(&js::readwrite()).await.ok(); }
            match d.client.call(Req::Sync { fd: None }).await { Ok(_) => d.notify("Everything is saved.", false), Err(e) => d.notify(&format!("Still not saved: {e}"), true) }
        }); });
    }
    fn desk(&self) -> Rc<desk::Desk> { self.desk.get().expect("set while starting").clone() }
    /// Calls `f` when URE itself has changed files, for as long as the result is kept.
    fn on_files(&self, f: impl Fn() + 'static) -> Rc<dyn Fn()> { let f: Rc<dyn Fn()> = Rc::new(f); self.on_files.borrow_mut().push(Rc::downgrade(&f)); f }
    fn files_changed(&self) { let l: Vec<_> = { let mut l = self.on_files.borrow_mut(); l.retain(|f| f.strong_count() > 0); l.iter().filter_map(Weak::upgrade).collect() }; for f in l { f() } }
    pub fn every(&self, ms: f64, f: impl FnMut() + 'static) -> Timer { let c = Closure::<dyn FnMut()>::new(f); Timer(js::set_interval(c.as_ref().unchecked_ref(), ms), c) }
    pub fn notify(&self, text: &str, important: bool) {
        let close = el("button", "control").attr("type", "button").attr("aria-label", "Dismiss").with(&[&icon("close")]);
        let t = el("div", if important { "toast important" } else { "toast" }).with(&[&el("span", "").text(text), &close]);
        let t2 = t.clone();
        close.add_event_listener_with_callback("click", Closure::once_into_js(move || t2.remove()).unchecked_ref()).ok();
        self.toasts.append_child(&t).ok();
        if !important { js::after(6000.0, move || t.remove()); }
    }
    fn theme(&self) -> Theme { self.config.borrow().theme }
    fn set_theme(&self, t: Theme, save: bool) {
        let r = dom::doc().document_element().expect("a page has a root element");
        match t { Theme::System => r.remove_attribute("data-theme"), Theme::Light => r.set_attribute("data-theme", "light"), Theme::Dark => r.set_attribute("data-theme", "dark") }.ok();
        if save { self.config.borrow_mut().theme = t; self.save_config(); }
    }
    fn save_config(&self) {
        let Ok(json) = serde_json::to_vec_pretty(&*self.config.borrow()) else { return };
        let c = self.client.clone();
        spawn_local(async move { c.write_file(CONFIG, &json).await.ok(); });
    }
    /// Runs a program without a terminal. Returns its status and error output.
    async fn run(&self, argv: Vec<String>, grants: Vec<Grant>, cwd: &str) -> Result<(ExitStatus, String)> {
        let c = &self.client;
        let null: Fd = c.open("/dev/null", usi::OpenFlags { read: true, write: true, ..Default::default() }).await?;
        let Val::Fds(r, w) = c.call(Req::Pipe).await? else { return Err(Error::from(Code::EIO)) };
        let pid = c.call(Req::Spawn(SpawnArgs { argv, env: Some(shell_env()), cwd: Some(cwd.into()), stdio: Some([null, null, w]), grants: Some(grants), preopens: None })).await;
        for fd in [null, w] { c.call(Req::Close { fd }).await.ok(); }
        let mut out = vec![];
        let status = async {
            let pid = pid?.num()? as u32;
            while let Ok(b) = c.call(Req::Read { fd: r, len: 65536, at: None }).await.and_then(Val::data) { if b.is_empty() { break; }
                // It may run for long and say much.
                if out.len() < 1 << 16 { out.extend(b); }
            }
            c.call(Req::Wait { pid }).await?.status()
        }.await;
        c.call(Req::Close { fd: r }).await.ok();
        Ok((status?, String::from_utf8_lossy(&out).trim().to_string()))
    }
}
