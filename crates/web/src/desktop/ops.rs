//! Copying, moving, deleting and restoring files, with questions and progress. All paths are checked here, because the
//! desktop itself may write everywhere.
use super::{Desktop, info::join};
use crate::{archive, dom::{self, Build, button, el}, js};
use futures::future::LocalBoxFuture;
use shelf::{names, trash};
use std::{cell::{Cell, RefCell}, rc::Rc};
use usi::{Code, Error, NodeKind, OpenFlags, Req, Result, Stat, Val};
use vfs::path::{basename, dirname, within};
use web_sys::HtmlElement;

/// Places that URE needs and that cannot be moved or deleted.
const FIXED: [&str; 10] = ["/", "/.ure", "/system", "/usr", "/home", "/tmp", "/var", "/home/user", "/home/user/Desktop", "/home/user/.config"];
pub fn is_fixed(p: &str) -> bool { FIXED.contains(&p) || within(p, "/system") || within(p, "/.ure") }
fn refuse(p: &str) -> Result<()> { if is_fixed(p) { Err(Error::new(Code::EPERM, format!("“{p}” belongs to URE and stays where it is"))) } else { Ok(()) } }

pub async fn stat(d: &Desktop, p: &str) -> Option<Stat> { d.client.call(Req::Stat { at: p.into() }).await.and_then(Val::stat).ok() }
/// Of a symbolic link: of itself.
pub async fn stat_itself(d: &Desktop, p: &str) -> Option<Stat> { d.client.call(Req::LinkStat { at: p.into() }).await.and_then(Val::stat).ok() }
pub async fn exists(d: &Desktop, p: &str) -> bool { stat(d, p).await.is_some() }
pub async fn mkdirs(d: &Desktop, dir: &str) -> Result<()> {
    let mut at = String::new();
    for part in dir.split('/').filter(|s| !s.is_empty()) { at = format!("{at}/{part}"); match d.client.call(Req::Mkdir { at: at.as_str().into() }).await { Err(e) if e.code != Code::EEXIST => return Err(e), _ => {} } }
    Ok(())
}
/// Names in a folder, for finding free ones.
async fn names_in(d: &Desktop, dir: &str) -> Vec<String> { d.client.list(dir).await.map(|l| l.into_iter().map(|e| e.name).collect()).unwrap_or_default() }
pub async fn free_copy(d: &Desktop, dir: &str, name: &str) -> String { let n = names_in(d, dir).await; names::copy_of(name, |x| n.iter().any(|n| n == x)) }
pub async fn free_number(d: &Desktop, dir: &str, name: &str) -> String { let n = names_in(d, dir).await; names::numbered(name, |x| n.iter().any(|n| n == x)) }

/// A note in the corner about something that takes time. It appears only when that takes longer than a moment.
pub struct Progress { note: HtmlElement, text: HtmlElement, stop: Rc<Cell<bool>>, done: Rc<Cell<bool>>, _scope: dom::Scope }
impl Progress {
    pub fn new(d: &Desktop, what: &str) -> Progress {
        let (text, cancel) = (el("span", "").text(what), button("", "Cancel"));
        let note = el("div", "toast progress").with(&[&text, &cancel]);
        let (stop, done, scope) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(false)), dom::Scope::default());
        { let s = stop.clone(); scope.click(&cancel, move || s.set(true)); }
        { let (n, t, done) = (note.clone(), d.toasts.clone(), done.clone()); js::after(500.0, move || if !done.get() { t.append_child(&n).ok(); }); }
        Progress { note, text, stop, done, _scope: scope }
    }
    pub fn say(&self, text: &str) -> Result<()> { self.text.set_text_content(Some(text)); self.check() }
    fn check(&self) -> Result<()> { if self.stop.get() { Err(Error::new(Code::ECANCELED, "cancelled")) } else { Ok(()) } }
}
impl Drop for Progress { fn drop(&mut self) { self.done.set(true); self.note.remove(); } }

/// What to do about names that are taken. Asks once per name, or once for all.
pub struct Conflicts { many: bool, all: Cell<Option<usize>> }
impl Conflicts {
    pub fn new(count: usize) -> Conflicts { Conflicts { many: count > 1, all: Cell::new(None) } }
    /// The path to write to, or None to leave this one out.
    pub async fn settle(&self, d: &Desktop, dir: &str, name: &str, is_dir: bool) -> Option<String> {
        let to = join(dir, name);
        let Some(there) = stat_itself(d, &to).await else { return Some(to) };
        let both = is_dir && there.kind == NodeKind::Dir;
        let same_kind = is_dir == (there.kind == NodeKind::Dir);
        let answer = match self.all.get() { Some(a) if a != 1 || same_kind => a, _ => {
            let text = match (both, same_kind) { (true, _) => format!("A folder called “{name}” is already here. Merging puts the contents of both into it; files with the same name are replaced."), (_, true) => format!("“{name}” is already here."), _ => format!("“{name}” is already here, as something else.") };
            let same: web_sys::HtmlInputElement = wasm_bindgen::JsCast::unchecked_into(el("input", "").attr("type", "checkbox"));
            let label = el("label", "check").with(&[&same, &el("span", "").text("Do this for all of them")]);
            let p = el("p", "").text(&text);
            let content: Vec<&HtmlElement> = if self.many { vec![&p, &label] } else { vec![&p] };
            let buttons: &[&str] = if same_kind { &["Skip", if both { "Merge" } else { "Replace" }, "Keep both"] } else { &["Skip", "Keep both"] };
            let a = match dom::dialog("This name is taken", &content, buttons).await { Some(1) if !same_kind => 2, Some(a) => a, None => 0 };
            if same.checked() { self.all.set(Some(a)); }
            a
        } };
        match answer { 1 => Some(to), 2 => Some(join(dir, &free_copy(d, dir, name).await)), _ => None }
    }
}

async fn copy_file(d: &Desktop, from: &str, to: &str, p: &Progress) -> Result<()> {
    let c = &d.client;
    let src = c.open(from, OpenFlags { read: true, ..Default::default() }).await?;
    let r = async {
        let dst = c.open(to, OpenFlags { write: true, create: true, truncate: true, ..Default::default() }).await?;
        let r = async { loop { p.check()?; let b = c.call(Req::Read { fd: src, len: usi::MAX_IO as u32, at: None }).await?.data()?; if b.is_empty() { return Ok(()); } c.call(Req::Write { fd: dst, data: b, at: None }).await?; } }.await;
        c.call(Req::Close { fd: dst }).await.ok();
        r
    }.await;
    c.call(Req::Close { fd: src }).await.ok();
    if r.is_err() { c.call(Req::Unlink { at: to.into() }).await.ok(); }
    r
}
fn copy_tree<'a>(d: &'a Desktop, from: String, to: String, p: &'a Progress) -> LocalBoxFuture<'a, Result<()>> {
    Box::pin(async move {
        p.say(&format!("Copying {}…", basename(&from)))?;
        let s = d.client.call(Req::LinkStat { at: from.as_str().into() }).await?.stat()?;
        // What a link in the way leads to is not what is replaced.
        if s.kind != NodeKind::Dir && stat_itself(d, &to).await.is_some_and(|t| t.kind == NodeKind::Link || s.kind == NodeKind::Link && t.kind == NodeKind::File) { d.client.call(Req::Unlink { at: to.as_str().into() }).await?; }
        if s.kind == NodeKind::Link { let target = d.client.call(Req::LinkRead { at: from.as_str().into() }).await?.text()?; return d.client.call(Req::LinkMake { target, at: to.as_str().into() }).await.map(|_| ()); }
        if s.kind == NodeKind::File { return copy_file(d, &from, &to, p).await; }
        match d.client.call(Req::Mkdir { at: to.as_str().into() }).await { Err(e) if e.code != Code::EEXIST => return Err(e), _ => {} }
        for e in d.client.list(&from).await? { copy_tree(d, join(&from, &e.name), join(&to, &e.name), p).await?; }
        Ok(())
    })
}
pub fn delete_tree<'a>(d: &'a Desktop, path: String) -> LocalBoxFuture<'a, Result<()>> {
    Box::pin(async move {
        refuse(&path)?;
        let s = d.client.call(Req::LinkStat { at: path.as_str().into() }).await?.stat()?;
        if s.kind != NodeKind::Dir { return d.client.call(Req::Unlink { at: path.as_str().into() }).await.map(|_| ()); }
        for e in d.client.list(&path).await? { delete_tree(d, join(&path, &e.name)).await?; }
        d.client.call(Req::Rmdir { at: path.as_str().into() }).await.map(|_| ())
    })
}
async fn rename(d: &Desktop, from: &str, to: &str) -> Result<()> { refuse(from)?; d.client.call(Req::Rename { from: from.into(), to: to.into() }).await.map(|_| ()) }

fn report(d: &Desktop, what: &str, e: &Error) { if e.code != Code::ECANCELED { d.notify(&format!("{what} failed: {e}"), true); } }
/// Copies or moves into a folder. Returns the names that the things have there.
pub async fn transfer(d: &Desktop, from: Vec<String>, dir: &str, copy: bool) -> Vec<String> {
    let (asks, p, mut out) = (Conflicts::new(from.len()), Progress::new(d, if copy { "Copying…" } else { "Moving…" }), vec![]);
    for f in from {
        let name = basename(&f).to_string();
        if dirname(&f) == dir && !copy { continue; }
        let r = async {
            if within(dir, &f) { return Err(Error::new(Code::EINVAL, format!("“{name}” cannot be put into itself"))); }
            if !copy { refuse(&f)?; }
            let kind = d.client.call(Req::LinkStat { at: f.as_str().into() }).await?.stat()?.kind;
            let to = if dirname(&f) == dir { Some(join(dir, &free_copy(d, dir, &name).await)) } else { asks.settle(d, dir, &name, kind == NodeKind::Dir).await };
            let Some(to) = to else { return Ok(None) };
            p.say(&format!("{} {name}…", if copy { "Copying" } else { "Moving" }))?;
            let merge = kind == NodeKind::Dir && stat_itself(d, &to).await.is_some();
            if copy || merge { copy_tree(d, f.clone(), to.clone(), &p).await?; if !copy { delete_tree(d, f.clone()).await?; } } else { rename(d, &f, &to).await?; }
            Ok(Some(basename(&to).to_string()))
        }.await;
        match r { Ok(n) => out.extend(n), Err(e) => { report(d, &format!("{} “{name}”", if copy { "Copying" } else { "Moving" }), &e); if e.code == Code::ECANCELED { break; } } }
    }
    d.files_changed();
    out
}

pub async fn to_trash(d: &Desktop, paths: Vec<String>) {
    let p = Progress::new(d, "Moving to the trash…");
    let (files, info) = (format!("{}/files", trash::DIR), format!("{}/info", trash::DIR));
    for path in paths {
        let name = basename(&path).to_string();
        let r = async {
            refuse(&path)?;
            if within(trash::DIR, &path) || within(&path, trash::DIR) { return Err(Error::new(Code::EINVAL, "this is the trash")); }
            mkdirs(d, &files).await?; mkdirs(d, &info).await?;
            p.say(&format!("Moving {name} to the trash…"))?;
            let kept = free_number(d, &files, &name).await;
            let note = format!("{info}/{kept}.trashinfo");
            d.client.write_file(&note, trash::Info { path: path.clone(), date: dom::local_time(js_sys::Date::now()) }.to_string().as_bytes()).await?;
            if let Err(e) = rename(d, &path, &join(&files, &kept)).await { d.client.call(Req::Unlink { at: note.as_str().into() }).await.ok(); return Err(e); }
            Ok(())
        }.await;
        if let Err(e) = r { report(d, &format!("Moving “{name}” to the trash"), &e); if e.code == Code::ECANCELED { break; } }
    }
    d.files_changed();
}
pub async fn restore(d: &Desktop, paths: Vec<String>) {
    for path in paths {
        let name = basename(&path).to_string();
        let r = async {
            let note = format!("{}/info/{name}.trashinfo", trash::DIR);
            let i = d.client.read_file(&note).await.ok().and_then(|b| trash::Info::parse(&String::from_utf8_lossy(&b))).ok_or(Error::new(Code::ENOENT, "nothing is noted about where it was. Drag it to where you want it"))?;
            let dir = dirname(&i.path).to_string();
            mkdirs(d, &dir).await?;
            let to = join(&dir, &free_copy(d, &dir, basename(&i.path)).await);
            rename(d, &path, &to).await?;
            d.client.call(Req::Unlink { at: note.as_str().into() }).await.map(|_| ())
        }.await;
        if let Err(e) = r { report(d, &format!("Restoring “{name}”"), &e); }
    }
    d.files_changed();
}
/// Deletes for good, after asking.
pub async fn delete(d: &Desktop, paths: Vec<String>) {
    let [first, ..] = &paths[..] else { return };
    let what = if paths.len() == 1 { format!("“{}”", basename(first)) } else { format!("{} items", paths.len()) };
    if !dom::confirm("Delete for good?", &format!("{what} will be removed from your folder. This cannot be undone."), "Delete").await { return; }
    let p = Progress::new(d, "Deleting…");
    let files = format!("{}/files", trash::DIR);
    for path in paths {
        let name = basename(&path).to_string();
        if p.say(&format!("Deleting {name}…")).is_err() { break; }
        match delete_tree(d, path.clone()).await { Err(e) => report(d, &format!("Deleting “{name}”"), &e), Ok(()) if dirname(&path) == files => { d.client.call(Req::Unlink { at: format!("{}/info/{name}.trashinfo", trash::DIR).as_str().into() }).await.ok(); } _ => {} }
    }
    d.files_changed();
}
pub async fn empty_trash(d: &Desktop) {
    let n = names_in(d, &format!("{}/files", trash::DIR)).await.len();
    if n == 0 { return d.notify("The trash is empty.", false); }
    if !dom::confirm("Empty the trash?", &format!("{n} item{} will be deleted for good.", if n == 1 { "" } else { "s" }), "Empty").await { return; }
    let _p = Progress::new(d, "Emptying the trash…");
    for part in ["files", "info"] { let dir = format!("{}/{part}", trash::DIR); for n in names_in(d, &dir).await { if let Err(e) = delete_tree(d, join(&dir, &n)).await { report(d, "Emptying the trash", &e); } } }
    d.files_changed();
}
/// Gives something a new name in its folder.
pub async fn rename_to(d: &Desktop, path: &str, name: &str) -> bool {
    if let Err(e) = names::check(name) { d.notify(e, true); return false; }
    let dir = dirname(path).to_string();
    let to = join(&dir, name);
    if to == path { return true; }
    let r = async {
        refuse(path)?;
        if stat_itself(d, &to).await.is_some() { return Err(Error::new(Code::EEXIST, format!("“{name}” is already here"))); }
        rename(d, path, &to).await
    }.await;
    if let Err(e) = &r { report(d, "Renaming", e); }
    d.files_changed();
    r.is_ok()
}
pub async fn make(d: &Desktop, dir: &str, folder: bool) -> Option<String> {
    let title = if folder { "New folder" } else { "New text file" };
    let initial = free_number(d, dir, if folder { "New folder" } else { "New file.txt" }).await;
    let name = dom::ask(title, "Name", &initial, "Create").await?;
    if let Err(e) = names::check(&name) { d.notify(e, true); return None; }
    let path = join(dir, &name);
    let r = if folder { d.client.call(Req::Mkdir { at: path.as_str().into() }).await.map(|_| ()) } else { async { let fd = d.client.open(&path, OpenFlags { write: true, create: true, exclusive: true, ..Default::default() }).await?; d.client.call(Req::Close { fd }).await.map(|_| ()) }.await };
    if let Err(e) = &r { report(d, title, e); }
    d.files_changed();
    r.ok().map(|_| name)
}

pub async fn compress(d: &Desktop, paths: Vec<String>) {
    let [first, ..] = &paths[..] else { return };
    let dir = dirname(first).to_string();
    let base = if paths.len() == 1 { basename(first).to_string() } else { "Archive".into() };
    let _p = Progress::new(d, "Compressing…");
    let r = async { let z = archive::pack(&d.client, &paths).await?; let name = free_number(d, &dir, &format!("{base}.zip")).await; d.client.write_file(&join(&dir, &name), &z).await }.await;
    if let Err(e) = r { report(d, "Compressing", &e); }
    d.files_changed();
}
/// Unpacks beside the archive: into a folder of its own, unless everything in it is in one folder already.
pub async fn extract(d: &Desktop, path: String) {
    let dir = dirname(&path).to_string();
    let _p = Progress::new(d, &format!("Unpacking {}…", basename(&path)));
    let r = async {
        let z = d.client.read_file(&path).await?;
        let only = archive::only_folder(&z)?;
        let name = basename(&path);
        let to = join(&dir, &free_number(d, &dir, only.as_deref().unwrap_or(&name[..names::stem(name)])).await);
        archive::import(&d.client, z, &to, only.is_some()).await
    }.await;
    if let Err(e) = r { report(d, "Unpacking", &e); }
    d.files_changed();
}
pub async fn export(d: &Desktop, paths: Vec<String>) {
    let [first, ..] = &paths[..] else { return };
    let folder = paths.len() > 1 || stat(d, first).await.is_some_and(|s| s.kind == NodeKind::Dir);
    let r = if folder { archive::pack(&d.client, &paths).await } else { d.client.read_file(first).await };
    let name = if paths.len() > 1 { "URE files".into() } else { basename(first).to_string() };
    match r { Ok(b) => dom::download(&if folder { format!("{name}.zip") } else { name }, &b), Err(e) => report(d, "Saving to the computer", &e) }
}

// ---- The clipboard for files ----
#[derive(Default)]
pub struct Clip { pub paths: RefCell<Vec<String>>, pub cut: Cell<bool> }
impl Desktop {
    pub fn is_cut(&self, path: &str) -> bool { self.clip.cut.get() && self.clip.paths.borrow().iter().any(|p| p == path) }
    pub fn clip(self: &Rc<Self>, paths: Vec<String>, cut: bool) {
        if paths.is_empty() { return; }
        // Also as text, for pasting into a terminal or an editor.
        self.copy(&paths.join("\n"));
        *self.clip.paths.borrow_mut() = paths; self.clip.cut.set(cut);
        self.files_changed();
    }
    pub async fn paste(&self, dir: &str) -> Vec<String> {
        let (paths, cut) = (self.clip.paths.borrow().clone(), self.clip.cut.get());
        if cut { self.clip.paths.borrow_mut().clear(); self.clip.cut.set(false); }
        transfer(self, paths, dir, !cut).await
    }
}
