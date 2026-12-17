//! The menu for files and folders, the same on the desktop and in Files.
use super::{Desktop, drop, files, info, launch, menu::{self, Item, item, line, sub}, ops, properties, term, view::View};
use std::{collections::BTreeSet, rc::Rc};
use wasm_bindgen_futures::spawn_local;

pub type Target = Rc<View>;
/// Opens the menu for what is selected, or for the folder `dir` itself. `more` is added for the folder.
pub fn show(d: &Rc<Desktop>, v: &Target, dir: &str, at: (f64, f64), more: Vec<Item>) {
    let (d, v, dir) = (d.clone(), v.clone(), dir.to_string());
    spawn_local(async move {
        let items = if v.chosen().is_empty() { for_folder(&d, &v, &dir, more) } else { for_items(&d, &v, &dir).await };
        menu::open(at, items);
    });
}
/// Runs an async action with clones of what it needs.
fn act<F: Future<Output = ()> + 'static>(d: &Rc<Desktop>, v: &Target, f: impl Fn(Rc<Desktop>, Target, Vec<String>) -> F + 'static) -> impl Fn() + 'static { let (d, v) = (d.clone(), v.clone()); move || spawn_local(f(d.clone(), v.clone(), v.paths())) }

async fn for_items(d: &Rc<Desktop>, v: &Target, dir: &str) -> Vec<Item> {
    let chosen = v.chosen();
    let one = (chosen.len() == 1).then(|| chosen[0].clone());
    if dir == launch::TRASH {
        return vec![item("up", "Restore", "", act(d, v, |d, _, p| async move { ops::restore(&d, p).await })), item("cut", "Cut", "Ctrl+X", act(d, v, |d, _, p| async move { d.clip(p, true) })), line(), item("trash", "Delete for good", "Del", act(d, v, |d, _, p| async move { ops::delete(&d, p).await })), line(), item("info", "Properties", "", act(d, v, |d, _, p| async move { properties::open(&d, p) }))];
    }
    let fixed = chosen.iter().any(|s| ops::is_fixed(&s.path));
    let mut m = vec![item("", "Open", "Enter", { let v = v.clone(); move || v.activate() })];
    if let Some(s) = &one && !s.item.dir {
        let apps: Vec<Item> = launch::apps(d).await.into_iter().filter(|a| a.opens_files() || !a.path.starts_with("/system/")).filter(|a| a.id != "files").map(|a| {
            let label = a.name.clone();
            item("", &label, "", act(d, v, move |d, _, p| { let a = a.clone(); async move { launch::run(&d, &a.entry, &a.path, p).await } }))
        }).collect();
        m.push(sub("", "Open with", apps));
        if s.known.runs && !s.known.shortcut { m.push(item("terminal", "Run in a terminal", "", act(d, v, |d, _, p| async move { for p in p { launch::run_with(&d, &p, vec![]).await } }))); }
    }
    if let Some(s) = &one && s.item.dir {
        m.push(item("files", "Open in a new window", "", act(d, v, |d, _, p| async move { for p in p { files::open(&d, &p) } })));
        m.push(item("terminal", "Open a terminal here", "", act(d, v, |d, _, p| async move { for p in p { term::open(&d, &p, None) } })));
    }
    m.extend([line(), item("cut", "Cut", "Ctrl+X", act(d, v, |d, _, p| async move { d.clip(p, true) })).off(fixed), item("copy", "Copy", "Ctrl+C", act(d, v, |d, _, p| async move { d.clip(p, false) }))]);
    if let Some(s) = &one && s.item.dir { m.push(item("paste", "Paste into folder", "", act(d, v, |d, _, p| async move { for p in p { d.paste(&p).await; } })).off(d.clip.paths.borrow().is_empty())); }
    m.extend([line(), item("rename", "Rename", "F2", { let v = v.clone(); move || v.rename() }).off(one.is_none() || fixed), item("trash", "Move to trash", "Del", act(d, v, |d, _, p| async move { ops::to_trash(&d, p).await })).off(fixed), line()]);
    if !one.as_ref().is_some_and(|s| s.known.shortcut) {
        m.push(item("shortcut", "Create shortcut on desktop", "", act(d, v, |d, _, p| async move { for p in p { shortcut(&d, &p, files::DESKTOP).await } })));
        if one.as_ref().is_some_and(|s| s.known.runs) { m.push(item("menu", "Add to the programs menu", "", act(d, v, |d, _, p| async move { for p in p { shortcut(&d, &p, launch::PLACES[2]).await } }))); }
    } else { m.push(item("menu", "Add to the programs menu", "", act(d, v, |d, _, p| async move { ops::mkdirs(&d, launch::PLACES[2]).await.ok(); ops::transfer(&d, p, launch::PLACES[2], true).await; }))); }
    if let Some(s) = &one && s.item.dir && !d.config.borrow().places.contains(&s.path) { m.push(item("star", "Add to places", "", act(d, v, |d, _, p| async move { d.config.borrow_mut().places.extend(p); d.save_config(); d.files_changed(); }))); }
    if one.as_ref().is_some_and(|s| s.known.ty.mime == "application/zip") { m.push(item("archive", "Extract here", "", act(d, v, |d, _, p| async move { for p in p { ops::extract(&d, p).await } }))); }
    m.push(item("archive", "Compress to ZIP", "", act(d, v, |d, _, p| async move { ops::compress(&d, p).await })));
    m.push(item("export", "Save to the computer", "", act(d, v, |d, _, p| async move { ops::export(&d, p).await })));
    m.extend([line(), item("info", "Properties", "Alt+Enter", act(d, v, |d, _, p| async move { properties::open(&d, p) }))]);
    m
}
async fn shortcut(d: &Rc<Desktop>, path: &str, dir: &str) { let e = launch::entry_for(d, path).await; if launch::save_entry(d, &e, dir, &e.name("")).await.is_some() && dir == launch::PLACES[2] { d.notify(&format!("“{}” is in the programs menu now.", e.name("")), false); } }

fn for_folder(d: &Rc<Desktop>, v: &Target, dir: &str, more: Vec<Item>) -> Vec<Item> {
    let here = Rc::new(dir.to_string());
    if dir == launch::TRASH { return vec![item("trash", "Empty trash", "", act(d, v, |d, _, _| async move { ops::empty_trash(&d).await }))].into_iter().chain(more).collect(); }
    let new = vec![
        item("folder", "Folder…", "F10", act(d, v, { let h = here.clone(); move |d, v, _| make(d, v, h.clone(), true) })),
        item("text", "Text file…", "", act(d, v, { let h = here.clone(); move |d, v, _| make(d, v, h.clone(), false) })),
        item("shortcut", "Shortcut…", "", act(d, v, { let h = here.clone(); move |d, _, _| { let h = h.clone(); async move { properties::new_shortcut(&d, &h) } } })),
    ];
    let mut m = vec![sub("new", "Create new", new), item("paste", "Paste", "Ctrl+V", act(d, v, { let h = here.clone(); move |d, v, _| paste(d, v, h.clone()) })).off(d.clip.paths.borrow().is_empty()), item("export", "Bring in files…", "", { let (d, h) = (d.clone(), here.clone()); move || drop::choose_files(&d, h.to_string()) }), line()];
    m.extend(more);
    m.extend([item("", "Select all", "Ctrl+A", { let v = v.clone(); move || v.select(v.all().into_iter().map(|s| s.item.name).collect::<BTreeSet<_>>()) }), line(), item("terminal", "Open a terminal here", "", { let (d, h) = (d.clone(), here.clone()); move || term::open(&d, &h, None) }), line(), item("info", "Properties", "", { let d = d.clone(); move || properties::open(&d, vec![here.to_string()]) })]);
    m
}
pub async fn make(d: Rc<Desktop>, v: Target, dir: Rc<String>, folder: bool) { if let Some(n) = ops::make(&d, &dir, folder).await { v.select_new(vec![n]); d.files_changed(); } }
pub async fn paste(d: Rc<Desktop>, v: Target, dir: Rc<String>) { let n = d.paste(&dir).await; v.select_new(n); d.files_changed(); }
/// Gives something a new name. For a shortcut that is the name written in it, not its file's.
pub async fn renamed(d: &Desktop, s: &super::view::Shown, name: String) -> bool {
    if !s.known.shortcut || s.known.label == s.item.name { return ops::rename_to(d, &s.path, &name).await; }
    let r = async { let mut e = launch::read_entry(d, &s.path).await?; e.set("Name", Some(&name)); e.set(&format!("Name[{}]", info::language().split('-').next().unwrap_or_default()), None); d.client.write_file(&s.path, e.to_string().as_bytes()).await.map_err(|e| e.to_string()) }.await;
    if let Err(e) = &r { d.notify(&format!("Renaming failed: {e}"), true); }
    info::forget(d, &s.path);
    d.files_changed();
    r.is_ok()
}
/// Keys that mean the same on the desktop and in Files.
pub fn key(d: &Rc<Desktop>, v: &Target, dir: &str, e: &web_sys::KeyboardEvent) -> bool {
    let (ctrl, paths, trash) = (e.ctrl_key() || e.meta_key(), v.paths(), dir == launch::TRASH);
    let d = d.clone();
    match e.key().to_lowercase().as_str() {
        "delete" if !paths.is_empty() => { let forever = e.shift_key() || trash; spawn_local(async move { if forever { ops::delete(&d, paths).await } else { ops::to_trash(&d, paths).await } }); }
        k @ ("c" | "x") if ctrl && !e.shift_key() => d.clip(paths, k == "x"),
        // Without files of our own on the clipboard, the browser may have some: see the paste event.
        "v" if ctrl && !d.clip.paths.borrow().is_empty() => spawn_local(paste(d.clone(), v.clone(), Rc::new(dir.into()))),
        "f10" if !e.shift_key() && !trash => spawn_local(make(d, v.clone(), Rc::new(dir.into()), true)),
        "enter" if e.alt_key() => if !paths.is_empty() { properties::open(&d, paths) },
        _ => return false,
    }
    true
}
