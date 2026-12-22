//! The properties window: what a file is, its name and ending, what opens it, and for shortcuts what they start.
use super::{Desktop, files, info::{self, language}, launch, ops};
use crate::dom::{self, Build, button, el};
use futures::future::LocalBoxFuture;
use shelf::{entry::Entry, names, types};
use std::{cell::RefCell, rc::Rc};
use usi::NodeKind;
use vfs::path::{basename, dirname};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlElement, HtmlInputElement, HtmlSelectElement};

fn text_field(label: &str, value: &str) -> (HtmlElement, HtmlInputElement) { let i: HtmlInputElement = el("input", "").attr("type", "text").attr("spellcheck", "false").unchecked_into(); i.set_value(value); (el("label", "field").with(&[&el("span", "").text(label), &i]), i) }
fn fact(label: &str, value: &str) -> (HtmlElement, HtmlElement) { let v = el("span", "value").text(value); (el("div", "fact").with(&[&el("span", "").text(label), &v]), v) }
/// Adds the row of buttons. `save` returns whether the window may close.
fn buttons(d: &Rc<Desktop>, win: &Rc<super::wm::Win>, save: impl Fn() -> LocalBoxFuture<'static, bool> + 'static) -> HtmlElement {
    let (cancel, ok) = (button("", "Cancel"), button("primary", "OK"));
    let _ = d;
    { let w = win.clone(); win.scope.click(&cancel, move || w.close_now()); }
    let (w, busy) = (win.clone(), Rc::new(std::cell::Cell::new(false)));
    let go = Rc::new(move || { if busy.replace(true) { return; } let (w, b, f) = (w.clone(), busy.clone(), save()); spawn_local(async move { if f.await { w.close_now(); } b.set(false); }) });
    { let g = go.clone(); win.scope.click(&ok, move || g()); }
    { let w = win.clone(); win.scope.on(&win.body, "keydown", move |e: web_sys::KeyboardEvent| { let on_field = e.target().is_some_and(|t| t.dyn_ref::<HtmlInputElement>().is_some()); match e.key().as_str() { "Enter" if on_field => { e.prevent_default(); go() } "Escape" => w.close_now(), _ => {} } }); }
    el("div", "dialog-buttons").with(&[&cancel, &ok])
}

pub fn open(d: &Rc<Desktop>, paths: Vec<String>) {
    let d = d.clone();
    spawn_local(async move {
        match &paths[..] { [] => {} [p] if p.ends_with(".desktop") && launch::read_entry(&d, p).await.is_ok() => { let e = launch::read_entry(&d, p).await.expect("read just before"); shortcut(&d, e, Some(p.clone()), dirname(p).into()) } [p] => one(&d, p.clone()).await, _ => many(&d, paths) }
    });
}
pub fn new_shortcut(d: &Rc<Desktop>, dir: &str) { let mut e = Entry::new("New shortcut", ""); e.set("Terminal", Some("true")); e.set("Icon", Some("program")); shortcut(d, e, None, dir.into()); }

#[derive(Default)]
struct Sum { files: u64, folders: u64, bytes: u64 }
/// Adds up everything, showing the result as it grows.
fn measure(d: &Rc<Desktop>, paths: Vec<String>, alive: std::rc::Weak<super::wm::Win>, show: impl Fn(&Sum) + 'static) {
    let d = d.clone();
    spawn_local(async move {
        let (mut s, mut todo) = (Sum::default(), vec![]);
        for p in paths { match ops::stat_itself(&d, &p).await { Some(x) if x.kind == NodeKind::Dir => todo.push(p), Some(x) => { s.files += 1; s.bytes += x.size; } None => {} } }
        while let Some(dir) = todo.pop() {
            if alive.upgrade().is_none_or(|w| !w.is_open()) { return; }
            for i in info::read(&d, &dir).await.unwrap_or_default() { if i.item.dir && !i.item.link { s.folders += 1; todo.push(i.path); } else { s.files += 1; s.bytes += i.item.size; } }
            show(&s);
        }
        show(&s);
    });
}
fn sum_text(s: &Sum) -> String { let n = |n: u64, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" }); format!("{} ({} bytes) in {}, {}", dom::size_text(s.bytes), s.bytes, n(s.files, "file"), n(s.folders, "folder")) }

fn many(d: &Rc<Desktop>, paths: Vec<String>) {
    let win = d.wm.open("properties", &format!("{} items — Properties", paths.len()), (420.0, 260.0));
    let (total, value) = fact("Together", "…");
    win.body.clone().with(&[&el("div", "properties").with(&[&fact("Selected", &paths.iter().map(|p| basename(p)).collect::<Vec<_>>().join(", ")).0, &fact("Place", dirname(&paths[0])).0, &total]), &buttons(d, &win, || Box::pin(async { true }))]);
    measure(d, paths, Rc::downgrade(&win), move |s| value.set_text_content(Some(&sum_text(s))));
}
async fn one(d: &Rc<Desktop>, path: String) {
    let leads = d.client.call(usi::Req::LinkRead { at: path.as_str().into() }).await.and_then(usi::Val::text).ok();
    // Of a link that leads nowhere, only itself can be told.
    let found = match ops::stat(d, &path).await { None if leads.is_some() => ops::stat_itself(d, &path).await, s => s };
    let Some(s) = found else { return d.notify(&format!("“{path}” is gone."), true) };
    let (name, dir) = (basename(&path).to_string(), s.kind == NodeKind::Dir);
    let t = if dir { types::FOLDER } else { info::type_of(d, &path).await };
    let apps = launch::apps(d).await;
    let win = d.wm.open("properties", &format!("{} — Properties", if path == "/" { "Whole system" } else { &name }), (440.0, 430.0));
    let fixed = ops::is_fixed(&path);
    let cut = if dir { name.len() } else { name.len() - if types::extension(&name).is_empty() { 0 } else { types::extension(&name).len() + 1 } };
    let ((name_row, name_input), (end_row, end_input)) = (text_field("Name", &name[..cut]), text_field("Ending", name.get(cut + 1..).unwrap_or_default()));
    if fixed { for i in [&name_input, &end_input] { i.set_disabled(true); } }
    let (size_row, size_value) = fact(if dir { "Contents" } else { "Size" }, &if dir { "…".into() } else { format!("{} ({} bytes)", dom::size_text(s.size), s.size) });
    let key = launch::kind_key(&name, &t);
    let chosen = d.config.borrow().open_with.get(&key).cloned();
    let select: HtmlSelectElement = el("select", "").unchecked_into();
    let standard = launch::default_app(&t).and_then(|id| apps.iter().find(|a| a.id == id)).map_or(match t.icon { "program" | "script" => "Runs in a terminal".to_string(), "package" => "Is installed".into(), "archive" if t.mime == "application/zip" => "Is unpacked".into(), _ => "Nothing".into() }, |a| a.name.clone());
    select.append_child(&el("option", "").attr("value", "").text(&format!("{standard} (standard)"))).ok();
    for a in apps.iter().filter(|a| a.id != "files" && (a.opens_files() || !a.path.starts_with("/system/"))) { let o = el("option", "").attr("value", &a.id).text(&a.name); if chosen.as_ref() == Some(&a.id) { o.set_attribute("selected", "").ok(); } select.append_child(&o).ok(); }
    let what = if key.starts_with('.') { format!("for all files ending in {key}") } else { "for all files of this type".into() };
    let opens = el("div", "field").with(&[&el("label", "field").with(&[&el("span", "").text("Opens with"), &select]), &el("small", "").text(&what)]);
    let form = el("div", "properties").with(&[&el("div", "head").with(&[&dom::icon(t.icon), &el("div", "names").with(&if dir { vec![&name_row] } else { vec![&name_row, &end_row] })]), &fact("Type", t.label).0, &fact("Place", dirname(&path)).0, &size_row, &fact("Changed", &dom::time_text(s.mtime_ms)).0]);
    if let Some(to) = &leads { form.append_child(&fact("Link to", to).0).ok(); }
    if !dir { form.append_child(&opens).ok(); }
    if dir { let v = size_value; measure(d, vec![if leads.is_some() { format!("{path}/") } else { path.clone() }], Rc::downgrade(&win), move |s| v.set_text_content(Some(&sum_text(s)))); }
    let save = { let (d, path) = (d.clone(), path.clone()); move || -> LocalBoxFuture<'static, bool> {
        let (d, path, key, ending) = (d.clone(), path.clone(), key.clone(), end_input.value().trim().trim_start_matches('.').to_string());
        let (new, app) = (if ending.is_empty() { name_input.value().trim().to_string() } else { format!("{}.{ending}", name_input.value().trim()) }, select.value());
        Box::pin(async move {
            { let mut c = d.config.borrow_mut(); if app.is_empty() { c.open_with.remove(&key); } else { c.open_with.insert(key, app); } }
            d.save_config();
            let was = basename(&path).to_string();
            if fixed || new == was { return true; }
            if dirname(&path) == files::DESKTOP { d.desk().view.forget_places_of(&was, &new); }
            ops::rename_to(&d, &path, &new).await
        })
    } };
    win.body.clone().with(&[&form, &buttons(d, &win, save)]);
    if !fixed { win.focus_on(&form.query_selector("input").ok().flatten().expect("the form has fields").unchecked_into()); }
}

/// Edits a shortcut, or a new one when there is no path yet.
fn shortcut(d: &Rc<Desktop>, e: Entry, path: Option<String>, dir: String) {
    let win = d.wm.open("properties", &format!("{} — Properties", e.name(&language())), (460.0, 470.0));
    let get = |k: &str| e.get(k).unwrap_or_default();
    let ((name_row, name), (command_row, command), (start_row, start), (note_row, note)) = (text_field("Name", &e.name(&language())), text_field("Command", &get("Exec")), text_field("Start in", &get("Path")), text_field("Comment", &get("Comment")));
    let browse = button("", "Choose a program…");
    command.set_placeholder("/home/user/Projects/tool");
    let terminal: HtmlInputElement = el("input", "").attr("type", "checkbox").unchecked_into();
    terminal.set_checked(e.flag("Terminal"));
    let check = el("label", "check").with(&[&terminal, &el("span", "").text("Run in a terminal")]);
    let chosen_icon = Rc::new(RefCell::new(get("Icon")));
    let face = button("face", "").attr("aria-label", "Change icon").attr("title", "Change icon");
    let draw = { let (f, i, d) = (face.clone(), chosen_icon.clone(), d.clone()); move || { let (f, i, d) = (f.clone(), i.borrow().clone(), d.clone()); spawn_local(async move {
        let url = if i.starts_with('/') { d.client.read_file(&i).await.ok().and_then(|b| info::picture_url(&b, types::of(&i, b"").mime)) } else { None };
        f.set_inner_html(&url.map_or_else(|| dom::icon_html(if dom::ICONS.contains(&i.as_str()) { &i } else { "program" }), |u| format!("<img src=\"{u}\" alt=\"\">")));
    }) } };
    draw();
    { let (d, i) = (d.clone(), chosen_icon.clone()); win.scope.click(&face, move || { let (d, i, draw) = (d.clone(), i.clone(), draw.clone()); spawn_local(async move { if let Some(n) = choose_icon(&d).await { *i.borrow_mut() = n; draw(); } }) }); }
    { let (d, c, s) = (d.clone(), command.clone(), start.clone()); win.scope.click(&browse, move || { let (d, c, s) = (d.clone(), c.clone(), s.clone()); spawn_local(async move { if let Some(p) = files::pick(&d, files::HOME).await { let e = launch::entry_for(&d, &p).await; c.set_value(&e.get("Exec").unwrap_or_default()); if s.value().is_empty() { s.set_value(dirname(&p)); } } }) }); }
    let mut rows = vec![el("div", "head").with(&[&face, &el("div", "names").with(&[&name_row])]), command_row, browse, start_row, check, note_row];
    if let Some(p) = &path { rows.push(fact("File", p).0); }
    let form = el("div", "properties").with(&rows.iter().collect::<Vec<_>>());
    let save = { let d = d.clone(); let name = name.clone(); move || -> LocalBoxFuture<'static, bool> {
        let (d, dir, path, mut e) = (d.clone(), dir.clone(), path.clone(), e.clone());
        let title = name.value().trim().to_string();
        if title != e.name(&language()) { let l = language().replace('-', "_"); for k in [format!("Name[{l}]"), format!("Name[{}]", l.split('_').next().unwrap_or_default())] { e.set(&k, None); } e.set("Name", Some(&title)); }
        for (k, v) in [("Exec", command.value()), ("Path", start.value()), ("Comment", note.value()), ("Icon", chosen_icon.borrow().clone()), ("Terminal", if terminal.checked() { "true" } else { "" }.into())] { let v = v.trim(); if v != e.get(k).unwrap_or_default() { e.set(k, Some(v).filter(|v| !v.is_empty())); } }
        Box::pin(async move {
            if let Err(why) = names::check(&title.replace('/', "-")) { d.notify(why, true); return false; }
            if e.get("URL").is_none() && let Err(why) = e.command(&[], "") { d.notify(&format!("This shortcut would not work: {why}."), true); return false; }
            let Some(path) = path else { return launch::save_entry(&d, &e, &dir, &title).await.is_some() };
            let r = d.client.write_file(&path, e.to_string().as_bytes()).await;
            if let Err(x) = &r { d.notify(&format!("The shortcut could not be saved: {x}"), true); }
            info::forget(&d, &path);
            d.files_changed();
            r.is_ok()
        })
    } };
    win.body.clone().with(&[&form, &buttons(d, &win, save)]);
    win.focus_on(&name);
    name.select();
}
async fn choose_icon(d: &Rc<Desktop>) -> Option<String> {
    let scope = dom::Scope::default();
    let picked = dom::dialog_with("Choose an icon", |end| { let grid = el("div", "icon-grid"); for (n, i) in dom::ICONS.iter().enumerate() { let b = button("", "").attr("aria-label", i).attr("title", i).with(&[&dom::icon(i)]); let end = end.clone(); scope.click(&b, move || end(10 + n)); grid.append_child(&b).ok(); } vec![grid] }, &["Cancel", "Use a picture…"]).await?;
    match picked { 1 => { let p = files::pick(d, "/home/user/Pictures").await?; if info::type_of(d, &p).await.icon == "image" { Some(p) } else { d.notify(&format!("“{}” is not a picture.", basename(&p)), true); None } } n if n >= 10 => Some(dom::ICONS[n - 10].into()), _ => None }
}
