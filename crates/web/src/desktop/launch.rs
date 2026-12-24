//! Programs of the menu, what opens which file, and starting things.
use super::{browser, Desktop, editor, files, info::{self, join, language}, monitor, ops, settings, term, viewer};
use crate::dom::{self, Build, el};
use shelf::{entry::{Entry, quote}, types::{self, FileType}};
use std::{collections::BTreeMap, rc::Rc};
use usi::{OpenFlags, Signal};
use vfs::path::{basename, dirname};

/// Where shortcuts for the menu are. Later places win over earlier ones with the same file name.
pub const PLACES: [&str; 3] = ["/system/share/applications", "/usr/share/applications", "/home/user/.local/share/applications"];
/// Programs that are part of the desktop are written as `ure-app:NAME` in a shortcut.
const BUILT_IN: &str = "ure-app:";
#[derive(Clone)]
pub struct App { pub id: String, pub path: String, pub entry: Entry, pub name: String }

pub async fn apps(d: &Desktop) -> Vec<App> {
    let mut all = BTreeMap::new();
    for dir in PLACES {
        for e in d.client.list(dir).await.unwrap_or_default() {
            let Some(id) = e.name.strip_suffix(".desktop") else { continue };
            let path = join(dir, &e.name);
            let Some(entry) = read_entry(d, &path).await.ok() else { continue };
            if entry.flag("Hidden") { all.remove(id); continue; }
            all.insert(id.to_string(), App { id: id.into(), path, name: entry.name(&language()), entry });
        }
    }
    let mut v: Vec<App> = all.into_values().collect();
    v.sort_by(|a, b| shelf::names::natural(&a.name, &b.name));
    v
}
pub async fn read_entry(d: &Desktop, path: &str) -> Result<Entry, String> { Entry::parse(&String::from_utf8_lossy(&d.client.read_file(path).await.map_err(|e| e.to_string())?)) }
impl App { pub fn shown(&self) -> bool { !self.entry.flag("NoDisplay") } pub fn opens_files(&self) -> bool { self.entry.get("Exec").is_some_and(|e| ["%f", "%F", "%u", "%U"].iter().any(|c| e.contains(c))) }
    /// Offered for opening files: what says that it takes them, and programs from elsewhere, which may do so without saying it.
    pub fn offered(&self) -> bool { self.id != "files" && (self.opens_files() || !self.entry.get("Exec").is_some_and(|e| e.starts_with(BUILT_IN))) } }

/// How the user's choice for a kind of file is remembered: by its ending, or by its type when it has none.
pub fn kind_key(name: &str, t: &FileType) -> String { let e = types::extension(name).to_lowercase(); if e.is_empty() { t.mime.into() } else { format!(".{e}") } }
/// What opens this file by default: the id of a program in the menu, or None when it is started or handled by itself.
pub fn default_app(t: &FileType) -> Option<&'static str> { match t.icon { "image" => Some("viewer"), "program" | "script" | "package" | "shortcut" | "folder" => None, _ if t.text => Some("editor"), _ => None } }

/// Opens anything the way a double-click does.
pub async fn open_path(d: &Rc<Desktop>, path: &str) {
    let s = match d.client.call(usi::Req::Stat { at: path.into() }).await.and_then(usi::Val::stat) { Ok(s) => s, Err(e) => return d.notify(&format!("“{}” cannot be opened: {e}", basename(path)), true) };
    if s.kind == usi::NodeKind::Dir { return files::open(d, path); }
    let t = info::type_of(d, path).await;
    let chosen = d.config.borrow().open_with.get(&kind_key(basename(path), &t)).cloned();
    if let Some(id) = chosen.as_deref().or(default_app(&t)) {
        if let Some(a) = apps(d).await.into_iter().find(|a| a.id == id) { return run(d, &a.entry, &a.path, vec![path.into()]).await; }
        if let Some(id) = default_app(&t) { return Box::pin(built_in(d, id, &[path.into()])).await; }
    }
    match t.icon {
        "shortcut" => run_with(d, path, vec![]).await,
        "package" => install(d, path).await,
        "program" | "script" => run_with(d, path, vec![]).await,
        "archive" if t.mime == "application/zip" => if dom::confirm("Unpack this archive?", &format!("The contents of “{}” will be put beside it.", basename(path)), "Unpack").await { ops::extract(d, path.into()).await },
        _ => d.notify(&format!("No program here opens “{}” ({}). Right-click it and choose “Open with”.", basename(path), t.label), true),
    }
}
/// Starts a shortcut or a program with files.
pub async fn run_with(d: &Rc<Desktop>, path: &str, files: Vec<String>) {
    if !path.ends_with(".desktop") {
        let mut argv: Vec<String> = info::type_of(d, path).await.interpreter().iter().map(|a| a.to_string()).collect();
        if let Some(p) = argv.first() && !ops::exists(d, p).await { let (file, program) = (basename(path), basename(p)); return d.notify(&format!("“{file}” needs {program}, which is not installed.{}", if program == "java" { " Install the package java.urepkg first." } else { "" }), true); }
        argv.push(path.into()); argv.extend(files);
        return term::open(d, dirname(path), Some(argv));
    }
    match read_entry(d, path).await { Ok(e) => run(d, &e, path, files).await, Err(e) => d.notify(&format!("The shortcut “{}” does not work: {e}.", basename(path)), true) }
}
pub async fn run(d: &Rc<Desktop>, e: &Entry, location: &str, files: Vec<String>) {
    if let Some(u) = e.get("URL") { return browser::open(d, Some(&u)); }
    let argv = match e.command(&files.iter().map(String::as_str).collect::<Vec<_>>(), location) { Ok(a) => a, Err(why) => return d.notify(&format!("“{}” cannot be started: {why}.", e.name(&language())), true) };
    if let Some(name) = argv[0].strip_prefix(BUILT_IN) { return Box::pin(built_in(d, name, &argv[1..])).await; }
    let cwd = e.get("Path").unwrap_or_else(|| "/home/user".into());
    let Some(program) = find(d, &argv[0], &cwd).await else { return d.notify(&format!("“{}” cannot be started: there is no program “{}”.", e.name(&language()), argv[0]), true) };
    let argv: Vec<String> = [program].into_iter().chain(argv.into_iter().skip(1)).collect();
    if e.flag("Terminal") { return term::open(d, &cwd, Some(argv)); }
    let name = e.name(&language());
    match d.run(argv, super::shell_grants(), &cwd).await {
        Ok((s, _)) if s.code == 0 => {}
        // Closing a window ends its program, which is nothing to report.
        Ok((s, _)) if matches!(s.signal, Some(Signal::Term | Signal::Hup | Signal::Int)) => {}
        Ok((s, text)) => d.notify(&format!("{name} ended with {}{}", s.signal.map_or(format!("code {}", s.code), |s| s.name().into()), if text.is_empty() { ".".into() } else { format!(": {}", text.chars().take(400).collect::<String>()) }), true),
        Err(e) => d.notify(&format!("{name} cannot be started: {e}"), true),
    }
}
async fn find(d: &Desktop, program: &str, cwd: &str) -> Option<String> {
    if program.contains('/') { let p = vfs::path::resolve(cwd, program).ok()?; return (ops::exists(d, &p).await || p.starts_with("/bin/")).then_some(p); }
    for dir in super::PATH.split(':') { let p = join(dir, program); if ops::exists(d, &p).await { return Some(p); } }
    None
}
async fn built_in(d: &Rc<Desktop>, name: &str, args: &[String]) {
    let first = args.first().map(String::as_str);
    match (name, first) {
        ("terminal", at) => term::open(d, at.unwrap_or("/home/user"), None),
        ("files", at) => files::open(d, at.unwrap_or("/home/user")),
        ("trash", _) => { ops::mkdirs(d, TRASH).await.ok(); files::open(d, TRASH) }
        ("editor", None) => editor::open_new(d),
        ("editor", _) => for a in args { editor::open(d, a) },
        ("viewer", Some(_)) => for a in args { viewer::open(d, a) },
        ("viewer", None) => files::open(d, "/home/user/Pictures"),
        ("monitor", _) => monitor::open(d),
        ("settings", _) => settings::open(d),
        ("browser", None) => browser::open(d, None),
        ("browser", _) => for a in args { browser::open(d, Some(a)) },
        ("open", Some(p)) => Box::pin(open_path(d, p)).await,
        _ => d.notify(&format!("URE has no program “{name}”."), true),
    }
}
pub const TRASH: &str = "/home/user/.local/share/Trash/files";

/// Shows what a package is, then lets `pkg` install it where its progress can be seen.
async fn install(d: &Rc<Desktop>, path: &str) {
    let m = match d.client.read_file(path).await { Ok(b) => pkg::read_manifest(std::io::Cursor::new(b)), Err(e) => Err(e.to_string()) };
    let m = match m { Ok(m) => m, Err(e) => return d.notify(&format!("{} cannot be installed: {e}", basename(path)), true) };
    let text = |t: &str| el("p", "").text(t);
    let content = [text(&m.description), text(&format!("{} {}, {} files. Licence: {}.", m.name, m.version, m.files.len(), m.license)), text("Nobody has reviewed this package. Its programs can read and change your files in this URE folder, so install it only if you trust where it came from.")];
    if dom::dialog(&format!("Install {}?", m.title), &content.each_ref(), &["Cancel", "Install"]).await == Some(1) { term::open(d, "/", Some(["/system/bin/pkg", "install", path].map(String::from).into())); }
}

/// A shortcut that opens `path`.
pub async fn entry_for(d: &Desktop, path: &str) -> Entry {
    let name = basename(path);
    let t = if ops::stat(d, path).await.is_some_and(|s| s.kind == usi::NodeKind::Dir) { types::FOLDER } else { info::type_of(d, path).await };
    let mut e;
    if t.runs() {
        e = Entry::new(&name[..shelf::names::stem(name)], &t.interpreter().iter().copied().chain([path]).map(quote).collect::<Vec<_>>().join(" "));
        e.set("Path", Some(dirname(path)));
        e.set("Terminal", Some("true"));
    } else { e = Entry::new(name, &format!("{BUILT_IN}{} {}", if t.icon == "folder" { "files" } else { "open" }, quote(path))); }
    e.set("Icon", Some(if t.icon == "file" { "shortcut" } else { t.icon }));
    e
}
/// Writes a shortcut under a free name. Returns the name.
pub async fn save_entry(d: &Desktop, e: &Entry, dir: &str, name: &str) -> Option<String> {
    let name = ops::free_number(d, dir, &format!("{}.desktop", name.replace('/', "-"))).await;
    let r = async { ops::mkdirs(d, dir).await?; let fd = d.client.open(&join(dir, &name), OpenFlags { write: true, create: true, exclusive: true, ..Default::default() }).await?; d.client.call(usi::Req::Close { fd }).await?; d.client.write_file(&join(dir, &name), e.to_string().as_bytes()).await }.await;
    if let Err(e) = &r { d.notify(&format!("The shortcut could not be saved: {e}"), true); }
    d.files_changed();
    r.ok().map(|_| name)
}
