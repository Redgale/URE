//! Settings: where files are, what this browser can do, appearance, licences.
use super::{Desktop, Root, Theme, editor};
use crate::{archive, dom::{self, Build, button, el}, js};
use std::{cell::RefCell, rc::Rc};
use usi::Req;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{Event, HtmlElement, HtmlInputElement, HtmlSelectElement};

/// Browser features that URE uses, and what they decide.
pub fn capabilities() -> Vec<(&'static str, bool, &'static str)> {
    let has = |k: &str| !js::global(k).is_undefined();
    vec![
        ("Folder access", has("showDirectoryPicker"), "keeping files in a folder you choose"),
        ("Suspending WebAssembly (JSPI)", js::jspi(), "running programs in the single-threaded build"),
        ("Shared memory", js::isolated(), "faster system calls and threads, in the multithreaded build"),
        ("IndexedDB", has("indexedDB"), "restoring unsaved changes after a crash"),
    ]
}
pub fn capability_list() -> HtmlElement {
    let l = el("ul", "capabilities");
    for (name, ok, why) in capabilities() { l.append_child(&el("li", if ok { "yes" } else { "no" }).text(&format!("{name}: {}. Used for {why}.", if ok { "available" } else { "not available" }))).ok(); }
    l
}
pub fn open(d: &Rc<Desktop>) {
    let win = d.wm.open("settings", "Settings", (540.0, 520.0));
    let section = |title: &str, parts: &[&HtmlElement]| el("section", "").with(&[&el("h2", "").text(title)]).with(parts);
    let place = match &d.root { Root::Folder(h) => format!("Your files are in the folder “{}” on this computer.", h.name()), Root::Private => "Your files are in this browser’s private storage for this site. Clearing site data deletes them, so export a copy regularly.".into(), Root::Memory => "Your files are only in memory. They are lost when this page closes, unless you export them.".into() };
    let (sync, export, import) = (button("", "Save everything now"), button("", "Export as ZIP"), button("", "Import a ZIP"));
    let theme: HtmlSelectElement = el("select", "").attr("aria-label", "Theme").unchecked_into();
    for (t, name) in [(Theme::System, "Same as the system"), (Theme::Light, "Light"), (Theme::Dark, "Dark")] { let o = el("option", "").attr("value", name).text(name); if d.theme() == t { o.set_attribute("selected", "").ok(); } theme.append_child(&o).ok(); }
    let licences = button("", "Show licences");
    let online: HtmlInputElement = el("input", "").attr("type", "checkbox").unchecked_into();
    let server: HtmlInputElement = el("input", "").attr("type", "text").attr("spellcheck", "false").unchecked_into();
    let secret: HtmlInputElement = el("input", "").attr("type", "password").attr("autocomplete", "off").attr("spellcheck", "false").unchecked_into();
    let complaint = el("p", "complaint").attr("role", "status");
    network(d, &win.scope, [&online, &server, &secret], &complaint);
    let build = if cfg!(feature = "threads") { "multithreaded" } else { "single-threaded" };
    let back = button("", "Put back at the next start");
    let keys = el("ul", "").with(&[("Alt+Shift+← / →", "fill the left or right half"), ("Alt+Shift+↑", "maximize or restore"), ("Alt+Shift+↓", "minimize"), ("Alt+Shift+N / P", "next or previous window"), ("Alt+Shift+W", "close"), ("Hold Esc", "leave full screen, where every other key belongs to URE")].map(|(k, t)| el("li", "").with(&[&el("kbd", "").text(k), &el("span", "").text(&format!(" {t}"))])).each_ref().map(|e| e as &HtmlElement));
    win.body.class_list().add_1("settings").ok();
    win.body.clone().with(&[
        &section("Files", &[&el("p", "").text(&place), &el("div", "toolbar").with(&[&sync, &export, &import])]),
        &section("Built-in programs", &[&el("p", "").text("C, C++, make and JavaScript come with URE, and the terminal’s pkg command can remove them. URE can put them back as they were."), &el("div", "toolbar").with(&[&back])]),
        &section("Network", &[
            &el("p", "").text("Programs reach the internet through a wisp server, which sees where they connect, but not what is inside encrypted connections. URE connects to it when a program first needs the network."),
            &el("label", "field").with(&[&el("span", "").text("Let programs use the network"), &online]), &el("label", "field").with(&[&el("span", "").text("Wisp server"), &server]), &el("label", "field").with(&[&el("span", "").text("Secret, if the server asks for one"), &secret]), &complaint,
        ]),
        &section("Appearance", &[&el("label", "field").with(&[&el("span", "").text("Theme"), &theme])]),
        &section("Shortcuts", &[&keys]),
        &section("This browser", &[&capability_list()]),
        &section("About", &[&el("p", "").text(&format!("URE {} ({build} build). Everything runs on this computer; only programs that use the network send anything elsewhere. URE itself is open source, under the MIT or Apache 2.0 licence.", env!("CARGO_PKG_VERSION"))), &licences]),
    ]);
    win.focus_on(theme.unchecked_ref());
    { let d = d.clone(); let t = theme.clone(); win.scope.on(&theme, "change", move |_: Event| d.set_theme([Theme::System, Theme::Light, Theme::Dark][t.selected_index().clamp(0, 2) as usize], true)); }
    { let d = d.clone(); win.scope.click(&licences, move || editor::open(&d, "/system/share/licenses/THIRD_PARTY.txt")); }
    { let d = d.clone(); win.scope.click(&sync, move || { let d = d.clone(); spawn_local(async move { match d.client.call(Req::Sync { fd: None }).await { Ok(_) => d.notify("Everything is saved.", false), Err(e) => d.notify(&format!("Saving failed: {e}"), true) } }) }); }
    if matches!(d.root, Root::Memory) { back.set_attribute("disabled", "").ok(); }
    { let d = d.clone(); win.scope.click(&back, move || { let d = d.clone(); spawn_local(async move { match d.client.call(Req::Unlink { at: kernel::builtin::STATE.into() }).await { Ok(_) => d.notify("Reload this page to put them back.", false), Err(e) if e.code == usi::Code::ENOENT => d.notify("Reload this page to put them back.", false), Err(e) => d.notify(&e.to_string(), true) } }) }); }
    { let d = d.clone(); win.scope.click(&export, move || { let d = d.clone(); spawn_local(async move { match archive::export(&d.client, "/").await { Ok(b) => dom::download("ure.zip", &b), Err(e) => d.notify(&format!("Export failed: {e}"), true) } }) }); }
    { let d = d.clone(); win.scope.click(&import, move || {
        let i: HtmlInputElement = el("input", "").attr("type", "file").attr("accept", ".zip").unchecked_into();
        let (d, j) = (d.clone(), i.clone());
        let f = wasm_bindgen::prelude::Closure::once_into_js(move || spawn_local(async move {
            let Some(file) = j.files().and_then(|l| l.get(0)) else { return };
            if !dom::confirm("Import this ZIP?", "Files with the same names will be replaced.", "Import").await { return; }
            let r = async { let b = JsFuture::from(file.array_buffer()).await.map_err(js::io_error)?; archive::import(&d.client, js_sys::Uint8Array::new(&b).to_vec(), "/", false).await }.await;
            match r { Ok(n) => d.notify(&format!("Imported {n} files."), false), Err(e) => d.notify(&format!("Import failed: {e}"), true) }
        }));
        i.set_onchange(Some(f.unchecked_ref()));
        i.click();
    }); }
}
/// The part about the wisp server: whether, which, and its secret, as `/etc/wisp.conf` keeps them.
fn network(d: &Rc<Desktop>, scope: &dom::Scope, inputs: [&HtmlInputElement; 3], complaint: &HtmlElement) {
    let [online, server, secret] = inputs.map(Clone::clone);
    server.set_value(kernel::SERVER);
    online.set_checked(true);
    // Until the choice is known: what somebody clicked before would be lost.
    for i in inputs { i.set_disabled(true); }
    // The host that the secret is for.
    let whose = Rc::new(RefCell::new(String::new()));
    { let (d, online, server, secret, whose) = (d.clone(), online.clone(), server.clone(), secret.clone(), whose.clone()); spawn_local(async move {
        let c = kernel::Choice::read(&String::from_utf8_lossy(&d.client.read_file(kernel::CHOICE).await.unwrap_or_default()));
        for i in [&online, &server, &secret] { i.set_disabled(false); }
        online.set_checked(c.on); server.set_value(&c.server); secret.set_value(&c.secret);
        *whose.borrow_mut() = host(&c.server);
    }); }
    for input in inputs {
        let (d, online, server, secret, complaint, whose) = (d.clone(), online.clone(), server.clone(), secret.clone(), complaint.clone(), whose.clone());
        scope.on(input, "change", move |_: Event| {
            let url = server.value().trim().to_string();
            if !is_server(&url) { complaint.set_text_content(Some("The address of a wisp server starts with wss:// or ws:// (ws:// only on this computer).")); return; }
            complaint.set_text_content(None);
            // Another server must not hear it.
            if whose.replace(host(&url)) != host(&url) { secret.set_value(""); }
            let text = kernel::Choice { on: online.checked(), server: url, secret: secret.value().trim().into() }.text();
            let d = d.clone();
            spawn_local(async move { if let Err(e) = d.client.write_file(kernel::CHOICE, text.as_bytes()).await { d.notify(&format!("The choice could not be kept: {e}"), true); } });
        });
    }
}
fn host(url: &str) -> String { url.split("://").nth(1).unwrap_or(url).split(['/', '?', '#']).next().unwrap_or_default().to_lowercase() }
/// Whether the page may connect to it, by its content security policy.
fn is_server(url: &str) -> bool { url.strip_prefix("wss://").or_else(|| url.strip_prefix("ws://").filter(|h| ["localhost", "127.0.0.1"].iter().any(|l| h.strip_prefix(l).is_some_and(|r| r.is_empty() || r.starts_with([':', '/']))))).is_some_and(|h| !h.is_empty() && !h.contains(char::is_whitespace)) }
