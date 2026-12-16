use pkg::{Manifest, Store, pack, read_manifest};
use std::{collections::BTreeMap, fs, io::{Cursor, Write}, path::{Path, PathBuf}};

/// A folder that looks like a URE root, removed afterwards.
struct Root(PathBuf);
impl Root {
    fn new(name: &str) -> Root { let d = std::env::temp_dir().join(format!("ure-pkg-{}-{name}", std::process::id())); fs::remove_dir_all(&d).ok(); for p in ["usr/bin", "var/packages", "opt", "apps", "system/bin"] { fs::create_dir_all(d.join(p)).unwrap(); } Root(d) }
    fn store(&self) -> Store { Store::new(&self.0) }
    fn text(&self, p: &str) -> String { fs::read_to_string(self.0.join(p)).unwrap() }
    fn has(&self, p: &str) -> bool { self.0.join(p).exists() }
    fn put(&self, p: &str, s: &str) { fs::write(self.0.join(p), s).unwrap(); }
}
impl Drop for Root { fn drop(&mut self) { fs::remove_dir_all(&self.0).ok(); } }
fn about(name: &str, version: &str) -> Manifest { Manifest { name: name.into(), version: version.into(), title: "Hello".into(), description: "Says hello.".into(), license: "MIT".into(), ..Manifest::default() } }
fn package(name: &str, version: &str, files: &[(&str, &str)]) -> Vec<u8> { pack(about(name, version), files.iter().map(|(p, d)| (p.to_string(), d.as_bytes().to_vec())).collect()).unwrap() }
fn install(r: &Root, b: &[u8]) -> Result<Manifest, String> { r.store().install(Cursor::new(b), &mut |_, _| {}) }
/// A package whose manifest does not match its contents.
fn forged(manifest: &Manifest, files: &[(&str, &str)]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(vec![])); let o = zip::write::SimpleFileOptions::default();
    z.start_file("manifest.json", o).unwrap(); z.write_all(&serde_json::to_vec(manifest).unwrap()).unwrap();
    for (p, d) in files { z.start_file(format!("files{p}"), o).unwrap(); z.write_all(d.as_bytes()).unwrap(); }
    z.finish().unwrap().into_inner()
}

#[test] fn installs_lists_checks_and_removes() {
    let r = Root::new("basic"); r.put("usr/bin/other", "mine");
    let b = package("hello", "1.0", &[("/usr/bin/hello", "#!x"), ("/usr/share/hello/a/b.txt", "deep")]);
    assert_eq!(read_manifest(Cursor::new(&b)).unwrap().title, "Hello");
    let mut seen = 0; assert_eq!(r.store().install(Cursor::new(&b), &mut |done, total| { seen = done; assert_eq!(total, 2); }).unwrap().version, "1.0"); assert_eq!(seen, 2);
    assert_eq!((r.text("usr/bin/hello"), r.text("usr/share/hello/a/b.txt")), ("#!x".into(), "deep".into()));
    let l = r.store().list().unwrap(); assert_eq!((l.len(), l[0].manifest.name.as_str(), l[0].complete), (1, "hello", true)); assert_eq!(r.store().check("hello").unwrap(), Vec::<String>::new());
    r.put("usr/share/hello/a/b.txt", "edited"); assert_eq!(r.store().check("hello").unwrap(), ["/usr/share/hello/a/b.txt was changed"]);
    let kept = r.store().remove("hello").unwrap(); assert_eq!(kept, ["/usr/share/hello/a/b.txt"], "changed files are the user's now");
    assert!(!r.has("usr/bin/hello") && r.has("usr/share/hello/a/b.txt") && r.has("usr/bin/other") && r.has("usr/bin")); assert!(r.store().list().unwrap().is_empty()); assert!(r.store().remove("hello").unwrap_err().contains("not installed"));
}
#[test] fn removing_takes_empty_directories_along() { let r = Root::new("dirs"); install(&r, &package("a", "1", &[("/opt/a/x/y", "1")])).unwrap(); r.store().remove("a").unwrap(); assert!(!r.has("opt/a") && r.has("opt")); }
#[test] fn upgrades_drop_old_files_and_keep_edited_ones() {
    let r = Root::new("upgrade"); install(&r, &package("a", "1", &[("/opt/a/same", "s"), ("/opt/a/gone", "g"), ("/opt/a/conf", "default")])).unwrap(); r.put("opt/a/conf", "mine");
    install(&r, &package("a", "2", &[("/opt/a/same", "S"), ("/opt/a/conf", "default 2"), ("/opt/a/new", "n")])).unwrap();
    assert_eq!((r.text("opt/a/same"), r.text("opt/a/conf"), r.text("opt/a/conf.yours"), r.has("opt/a/gone"), r.text("opt/a/new")), ("S".into(), "default 2".into(), "mine".into(), false, "n".into())); assert_eq!(r.store().list().unwrap()[0].manifest.version, "2");
}
#[test] fn never_overwrites_files_of_others() {
    let r = Root::new("conflict"); r.put("usr/bin/tool", "handmade"); let e = install(&r, &package("a", "1", &[("/opt/a/x", "1"), ("/usr/bin/tool", "theirs")])).unwrap_err(); assert!(e.contains("/usr/bin/tool"), "{e}"); assert!(!r.has("opt/a/x")); assert_eq!(r.text("usr/bin/tool"), "handmade");
    install(&r, &package("b", "1", &[("/opt/b", "1")])).unwrap(); let e = install(&r, &package("c", "1", &[("/opt/b", "2")])).unwrap_err(); assert!(e.contains("belongs to b"), "{e}");
}
#[test] fn refuses_bad_packages_without_leaving_anything() {
    let r = Root::new("bad"); let nothing = |r: &Root| r.store().list().unwrap().is_empty();
    let hash = |s: &str| pkg::hash(s.as_bytes());
    for (path, why) in [("/system/bin/ls", "outside"), ("/home/user/x", "outside"), ("/usr/../system/x", "outside"), ("/usr/a//b", "outside"), ("usr/x", "outside"), ("/var/packages/x", "outside"), ("/usr/a\\b", "outside")] {
        let m = Manifest { files: BTreeMap::from([(path.to_string(), hash("x"))]), ..about("a", "1") }; let e = install(&r, &forged(&m, &[(path, "x")])).unwrap_err(); assert!(e.contains(why), "{path}: {e}");
    }
    let m = Manifest { files: BTreeMap::from([("/opt/x".to_string(), hash("good"))]), ..about("a", "1") };
    assert!(install(&r, &forged(&m, &[("/opt/x", "evil")])).unwrap_err().contains("damaged")); assert!(install(&r, &forged(&m, &[])).unwrap_err().contains("missing")); assert!(install(&r, &forged(&m, &[("/opt/x", "good"), ("/opt/y", "extra")])).unwrap_err().contains("not listed"));
    for name in ["", "../x", "A b", "a/b"] { assert!(install(&r, &forged(&Manifest { files: m.files.clone(), ..about(name, "1") }, &[("/opt/x", "good")])).unwrap_err().contains("name"), "{name:?}"); }
    let newer = Manifest { format: 99, ..about("a", "1") }; assert!(install(&r, &forged(&newer, &[])).unwrap_err().contains("newer version of URE")); assert!(install(&r, b"not a zip").is_err()); assert!(nothing(&r) && !r.has("opt/x"));
}
#[test] fn an_interrupted_install_is_visible_and_can_be_repeated_or_removed() {
    let r = Root::new("interrupted"); let b = package("a", "1", &[("/opt/a/1", "1"), ("/opt/a/2", "2"), ("/opt/a/3", "3")]);
    let stop = std::panic::catch_unwind(|| Store::new(&r.0).install(Cursor::new(&b), &mut |done, _| if done == 2 { panic!("tab closed") })); assert!(stop.is_err());
    assert!(!r.store().list().unwrap()[0].complete); assert_eq!(r.store().check("a").unwrap(), ["/opt/a/3 is missing"]); install(&r, &b).unwrap(); assert!(r.store().list().unwrap()[0].complete); assert_eq!(r.text("opt/a/3"), "3"); r.store().remove("a").unwrap(); assert!(!r.has("opt/a"));
}
#[test] fn packing_is_reproducible() { let f: &[(&str, &str)] = &[("/opt/b", "2"), ("/opt/a", "1")]; assert_eq!(package("a", "1", f), package("a", "1", f)); assert!(pack(about("a", "1"), vec![("/etc/x".into(), vec![])]).is_err()); let _: &Path = Path::new(""); }
