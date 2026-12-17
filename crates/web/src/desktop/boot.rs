//! Start screen: choosing, creating and reopening the URE folder.
use super::{Desktop, Root, settings};
use crate::{builtin, client::Client, dom::{self, Build, Scope, button, el, set_class}, idb, js::{self, DirHandle}, proto::RootState};
use futures::{StreamExt, channel::mpsc};
use std::rc::Rc;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{DragEvent, Event, HtmlElement};

pub const NO_PROGRAMS: &str = if cfg!(feature = "threads") {
    "This page cannot run programs here: it needs a server that sends isolation headers (cargo xtask serve), or a browser with JSPI. Files and settings still work."
} else { "This browser cannot run programs in the single-threaded build: it lacks JSPI. Use a recent Chrome or Edge, or the multithreaded build from a server. Files and settings still work." };

enum Choice { Folder(DirHandle), Pick, Private, Memory }
struct Screen { status: HtmlElement, buttons: Vec<HtmlElement> }
impl Screen {
    fn say(&self, text: &str, problem: bool) { self.status.set_text_content(Some(text)); set_class(&self.status, "problem", problem); }
    fn busy(&self, on: bool) { for b in &self.buttons { if on { b.set_attribute("disabled", "").ok(); } else { b.remove_attribute("disabled").ok(); } } }
}

pub async fn run(client: Rc<Client>, image: JsValue, packages: JsValue) {
    let known: Option<DirHandle> = idb::load_setting("folder").await.ok().filter(|v| v.is_object()).map(|v| v.unchecked_into());
    let picker = !js::global("showDirectoryPicker").is_undefined();
    let private = !js::get(&js::get(&js::global("navigator"), "storage"), "getDirectory").is_undefined() && js::global("isSecureContext").is_truthy() && js::get(&js::global("location"), "protocol").as_string().as_deref() != Some("file:");
    // Without asking, when the browser still allows it.
    let mut first = None;
    if let Some(h) = &known && h.query_permission(&js::readwrite()).await.ok().and_then(|v| v.as_string()).as_deref() == Some("granted") { first = Some(Choice::Folder(h.clone())); }

    let (tx, mut rx) = mpsc::unbounded::<Choice>();
    let scope = Scope::default();
    let card = el("main", "boot");
    let status = el("p", "boot-status").attr("role", "status");
    let mut buttons = vec![];
    let actions = el("div", "boot-actions");
    let mut add = |label: &str, class: &str, make: Rc<dyn Fn() -> Choice>| { let b = button(class, label); let tx = tx.clone(); scope.click(&b, move || { tx.unbounded_send(make()).ok(); }); actions.append_child(&b).ok(); buttons.push(b); };
    if let Some(h) = &known { let h = h.clone(); add(&format!("Open “{}”", h.name()), "primary", Rc::new(move || Choice::Folder(h.clone()))); }
    if picker { add(if known.is_some() { "Choose another folder" } else { "Choose a folder" }, if known.is_some() { "" } else { "primary" }, Rc::new(|| Choice::Pick)); }
    if !picker && private { add("Use this browser’s storage", "primary", Rc::new(|| Choice::Private)); }
    add("Try without saving", "", Rc::new(|| Choice::Memory));
    let intro = if picker { "URE keeps your whole system — programs, settings and files — in one folder on this computer. Choose an empty folder to start a new one, or a folder that already has URE in it. You can also drop a folder here." } else { "This browser cannot open folders on this computer. URE can keep files in the browser’s own storage instead; export them from Settings to have your own copy." };
    let details = el("details", "").with(&[&el("summary", "").text("What this browser supports"), &settings::capability_list()]);
    card.clone().with(&[&el("h1", "").text("URE"), &el("p", "").text(intro), &actions, &status, &details]);
    let body = dom::body();
    dom::empty(&body);
    body.append_child(&card).ok();
    { let c = card.clone(); scope.on(&dom::window(), "dragover", move |e: DragEvent| { e.prevent_default(); set_class(&c, "drop", true); }); }
    { let c = card.clone(); scope.on(&dom::window(), "dragleave", move |_: Event| set_class(&c, "drop", false)); }
    { let (c, tx) = (card, tx.clone()); scope.on(&dom::window(), "drop", move |e: DragEvent| {
        e.prevent_default(); set_class(&c, "drop", false);
        // The item is only readable during this event, so the request starts before anything is awaited.
        let Some(p) = e.data_transfer().and_then(|d| d.items().get(0)).and_then(|i| js::get(&i, "getAsFileSystemHandle").dyn_into::<js_sys::Function>().ok().and_then(|f| f.call0(&i).ok())) else { return };
        let tx = tx.clone();
        spawn_local(async move { if let Ok(h) = JsFuture::from(p.unchecked_into::<js_sys::Promise>()).await && js::get(&h, "kind").as_string().as_deref() == Some("directory") { tx.unbounded_send(Choice::Folder(h.unchecked_into())).ok(); } });
    }); }

    let s = Rc::new(Screen { status, buttons });
    if !js::jspi() && !(cfg!(feature = "threads") && js::isolated()) { s.say(NO_PROGRAMS, true); }
    loop {
        let choice = match first.take() { Some(c) => c, None => match rx.next().await { Some(c) => c, None => return } };
        s.busy(true);
        match open(&client, &image, &packages, choice, &s).await {
            Ok(Some((root, opened))) => { scope.clear(); Desktop::start(client, root, opened).await; return; }
            Ok(None) => s.say("", false),
            Err(e) => s.say(&e, true),
        }
        s.busy(false);
    }
}
/// None when the user changed their mind.
async fn open(client: &Rc<Client>, image: &JsValue, packages: &JsValue, choice: Choice, s: &Rc<Screen>) -> Result<Option<(Root, crate::proto::Opened)>, String> {
    let text = |e: JsValue| js::describe(&e);
    let (root, handle): (Root, JsValue) = match choice {
        Choice::Memory => (Root::Memory, JsValue::UNDEFINED),
        Choice::Private => { let storage = js::get(&js::global("navigator"), "storage"); let f: js_sys::Function = js::get(&storage, "getDirectory").unchecked_into(); let h = JsFuture::from(f.call0(&storage).map_err(text)?.unchecked_into::<js_sys::Promise>()).await.map_err(text)?; (Root::Private, h) }
        c => {
            let h = match c { Choice::Folder(h) => h, _ => match js::show_directory_picker(&js::readwrite()).await { Ok(h) => h.unchecked_into(), Err(e) if js::get(&e, "name").as_string().as_deref() == Some("AbortError") => return Ok(None), Err(e) => return Err(text(e)) } };
            if h.request_permission(&js::readwrite()).await.map_err(text)?.as_string().as_deref() != Some("granted") { return Err(format!("URE needs permission to change files in “{}”.", h.name())); }
            (Root::Folder(h.clone()), h.into())
        }
    };
    let name = match &root { Root::Folder(h) => format!("“{}”", h.name()), _ => "This storage".into() };
    s.say("Looking at the folder…", false);
    match client.inspect(&handle).await.map_err(|e| format!("{name} cannot be read: {e}"))? {
        RootState::Empty | RootState::Ready { .. } | RootState::Incomplete => {}
        RootState::Foreign { files } => if !dom::confirm("Set up URE in this folder?", &format!("{name} is not empty ({files} item{}). URE will add its own folders next to what is there and will not change existing files, but its programs will be able to read them.", if files == 1 { "" } else { "s" }), "Set up here").await { return Ok(None); },
        RootState::Newer { format } => return Err(format!("{name} was set up by a newer version of URE (format {format}). Use that version to open it.")),
        RootState::Damaged => if !dom::confirm("Repair this folder?", &format!("{name} has URE’s files, but its description (.ure/install.json) cannot be read. Repairing writes the system files again and leaves your own files as they are."), "Repair").await { return Ok(None); },
    }
    s.say("Opening…", false);
    let mut opened = client.open_root(image).await.map_err(|e| format!("{name} could not be opened: {e}"))?;
    let shown = s.clone();
    opened.no_packages = builtin::ensure(client, &handle, packages, move |percent| shown.say(&format!("Setting up C, C++, make and JavaScript: {percent}%"), false)).await.err();
    if let Root::Folder(h) = &root { idb::save_setting("folder", h).await.ok(); }
    Ok(Some((root, opened)))
}
