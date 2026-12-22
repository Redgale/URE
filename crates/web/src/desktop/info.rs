//! What is known about files beyond their names: types, the names and icons in shortcuts, and small pictures.
use super::{Desktop, view::Shown};
use crate::dom::{self, icon_html};
use shelf::{entry::Entry, names::Item, types::{self, FileType}};
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use usi::{NodeKind, OpenFlags, Req, Result, Val};

/// Pictures larger than this are not shown as their own icon.
const SMALL: u64 = 8 << 20;
#[derive(Clone, Debug, PartialEq)]
pub struct Known { pub label: String, pub ty: FileType, icon: String, /** URL of a picture to show instead of the icon. */ image: Option<String>, pub shortcut: bool, /** A symbolic link. */ link: bool, /** Files can be dropped on it. */ pub runs: bool, /** Nothing more can be found out. */ done: bool }
impl Known {
    pub fn picture(&self) -> String {
        let mark = if self.shortcut || self.link { format!("<span class=\"mark\">{}</span>", icon_html("link")) } else { String::new() };
        match &self.image { Some(u) => format!("<img src=\"{u}\" alt=\"\" draggable=\"false\">{mark}"), None => icon_html(&self.icon) + &mark }
    }
}
#[derive(Default)]
pub struct Cache(RefCell<HashMap<String, (f64, u64, Known)>>);

pub fn join(dir: &str, name: &str) -> String { if dir == "/" { format!("/{name}") } else { format!("{dir}/{name}") } }
pub fn language() -> String { dom::window().navigator().language().unwrap_or_default() }
pub fn picture_url(bytes: &[u8], mime: &str) -> Option<String> {
    let o = web_sys::BlobPropertyBag::new(); o.set_type(mime);
    let b = web_sys::Blob::new_with_u8_array_sequence_and_options(&js_sys::Array::of1(&js_sys::Uint8Array::from(bytes)), &o).ok()?;
    web_sys::Url::create_object_url_with_blob(&b).ok()
}
fn guess(i: &Item) -> Known {
    let ty = if i.dir { types::FOLDER } else { types::of(&i.name, b"") };
    let (shortcut, picture) = (ty.icon == "shortcut", ty.icon == "image" && i.size <= SMALL && i.size > 0);
    // Without an ending, only the contents can tell. Files named as programs or scripts are trusted.
    let done = i.dir || !(shortcut || picture || types::extension(&i.name).is_empty());
    Known { label: i.name.clone(), ty, icon: ty.icon.into(), image: None, shortcut, link: i.link, runs: shortcut || ty.runs(), done }
}
pub async fn head(d: &Desktop, path: &str) -> Result<Vec<u8>> {
    let fd = d.client.open(path, OpenFlags { read: true, ..Default::default() }).await?;
    let r = d.client.call(Req::Read { fd, len: 512, at: None }).await;
    d.client.call(Req::Close { fd }).await.ok();
    r?.data()
}
pub async fn type_of(d: &Desktop, path: &str) -> FileType { types::of(vfs::path::basename(path), &head(d, path).await.unwrap_or_default()) }
async fn learn(d: &Desktop, path: &str, i: &Item) -> Known {
    let mut k = guess(i);
    k.done = true;
    if k.shortcut {
        let Some(e) = d.client.read_file(path).await.ok().and_then(|b| Entry::parse(&String::from_utf8_lossy(&b)).ok()) else { k.runs = false; return k };
        k.label = e.name(&language());
        let icon = e.get("Icon").unwrap_or_default();
        if icon.starts_with('/') { k.image = image(d, &icon).await; }
        k.icon = if dom::ICONS.contains(&icon.as_str()) { icon } else { "program".into() };
    } else if k.ty.icon == "image" { k.image = image(d, path).await; }
    else { k.ty = types::of(&i.name, &head(d, path).await.unwrap_or_default()); k.icon = k.ty.icon.into(); k.runs = k.ty.runs(); }
    k
}
async fn image(d: &Desktop, path: &str) -> Option<String> {
    let size = d.client.call(Req::Stat { at: path.into() }).await.and_then(Val::stat).ok()?.size;
    if size > SMALL { return None; }
    picture_url(&d.client.read_file(path).await.ok()?, types::of(path, b"").mime)
}

/// A folder's contents with everything known so far.
pub async fn read(d: &Rc<Desktop>, dir: &str) -> Result<Vec<Shown>> {
    let l = d.client.list(dir).await?;
    let items = futures::future::join_all(l.into_iter().map(|e| async move {
        let path = join(dir, &e.name);
        // Folders are asked as well: it costs little, and they can be sorted by time.
        let s = d.client.call(Req::Stat { at: path.as_str().into() }).await.and_then(Val::stat).ok();
        let item = Item { name: e.name, dir: s.map_or(e.kind, |s| s.kind) == NodeKind::Dir, link: e.kind == NodeKind::Link, size: s.map_or(0, |s| if s.kind == NodeKind::Dir { 0 } else { s.size }), mtime_ms: s.map_or(0.0, |s| s.mtime_ms) };
        (path, item)
    })).await;
    let cache = d.known.0.borrow();
    Ok(items.into_iter().map(|(path, item)| { let known = cache.get(&path).filter(|c| c.0 == item.mtime_ms && c.1 == item.size).map_or_else(|| guess(&item), |c| c.2.clone()); Shown { item, path, known } }).collect())
}
/// Finds out the rest. Returns whether anything changed. `fast` leaves pictures out.
pub async fn complete(d: &Rc<Desktop>, items: &mut [Shown], fast: bool) -> bool {
    let wanted = |s: &&mut Shown| !s.known.done && !(fast && s.known.ty.icon == "image");
    let mut changed = false;
    for group in items.iter_mut().filter(wanted).collect::<Vec<_>>().chunks_mut(16) {
        let found = futures::future::join_all(group.iter().map(|s| learn(d, &s.path, &s.item))).await;
        for (s, k) in group.iter_mut().zip(found) {
            let old = d.known.0.borrow_mut().insert(s.path.clone(), (s.item.mtime_ms, s.item.size, k.clone()));
            // Freed later, because another window may still be showing it.
            if let Some(u) = old.and_then(|o| o.2.image) { crate::js::after(10_000.0, move || { web_sys::Url::revoke_object_url(&u).ok(); }); }
            s.known = k;
            changed = true;
        }
    }
    changed
}
/// Forgets what was known about a file whose new contents may have the same size and time.
pub fn forget(d: &Desktop, path: &str) { d.known.0.borrow_mut().remove(path); }
