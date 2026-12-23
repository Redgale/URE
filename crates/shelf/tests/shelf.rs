use shelf::{entry::{Entry, quote, split}, grid, names::{self, Item, SortKey}, trash, types};

const SQLITE: &str = "# made by hand\n[Desktop Entry]\nType=Application\nName=SQLite\nName[de]=Datenbank\nComment=A small\\sdatabase\nExec=\"/home/user/my tools/sqlite3\" --readonly %f\nIcon=database\nPath=/home/user\nTerminal=true\nMimeType=application/vnd.sqlite3;\nX-Other=kept\n\n[Desktop Action New]\nName=Not this one\n";

#[test]
fn shortcuts_are_read_like_the_standard_says() {
    let e = Entry::parse(SQLITE).unwrap();
    assert_eq!((e.name("en"), e.name("de-AT"), e.get("Comment").as_deref()), ("SQLite".into(), "Datenbank".into(), Some("A small database")));
    assert!(e.flag("Terminal") && !e.flag("NoDisplay"));
    assert_eq!(e.list("MimeType"), ["application/vnd.sqlite3"]);
    assert_eq!(e.command(&["/home/user/a b.db"], "/x.desktop").unwrap(), ["/home/user/my tools/sqlite3", "--readonly", "/home/user/a b.db"]);
    assert_eq!(e.command(&[], "/x.desktop").unwrap(), ["/home/user/my tools/sqlite3", "--readonly"]);
}
#[test]
fn editing_a_shortcut_keeps_everything_else() {
    let mut e = Entry::parse(SQLITE).unwrap();
    e.set("Name", Some("My\nDB \\ 1")); e.set("Icon", None); e.set("StartupNotify", Some("false"));
    let t = e.to_string();
    assert!(t.starts_with("# made by hand\n[Desktop Entry]\nType=Application\nName=My\\nDB \\\\ 1\n"), "{t}");
    assert!(t.contains("X-Other=kept\nStartupNotify=false\n\n[Desktop Action New]\nName=Not this one\n") && !t.contains("Icon="), "{t}");
    assert_eq!(Entry::parse(&t).unwrap().name("en"), "My\nDB \\ 1");
}
#[test]
fn damaged_shortcuts_are_refused_with_a_reason() {
    for (text, why) in [("", "Desktop Entry"), ("[Other]\nName=x\n", "Desktop Entry"), ("[Desktop Entry]\nType=Application\nExec=x\n", "Name"), ("[Desktop Entry]\nname\n", "line 2"), ("[Desktop Entry]\nName=x\nType=Directory\n", "Directory")] { let e = Entry::parse(text).unwrap_err(); assert!(e.contains(why), "{text:?}: {e}"); }
    assert!(Entry::parse("[Desktop Entry]\nType=Application\nName=x\n").unwrap().command(&[], "").unwrap_err().contains("Exec"));
    assert!(Entry::parse("[Desktop Entry]\nType=Application\nName=x\nExec=\"open\n").unwrap().command(&[], "").is_err());
}
#[test]
fn commands_that_need_a_shell_get_one() {
    let run = |exec: &str, files: &[&str]| Entry::new("x", exec).command(files, "/d/x.desktop").unwrap(); let shell = |line: &str| vec!["sh".to_string(), "-c".into(), line.into()];
    // As in KDE: what a shell would treat specially goes to one, and the rest is started as it is.
    for line in ["cd /home/user/a && java -jar b.jar", "java -jar ~/b.jar", "echo $HOME", "echo \"$HOME\"", "MODE=x tool", "tool > /tmp/log 2>&1", "a; b", "ls *.txt", "(a)", "a | b"] { assert_eq!(run(line, &[]), shell(line)); }
    for (line, words) in [("sh -c 'a && b > c'", &["sh", "-c", "a && b > c"][..]), (r"tool a\ b \$x", &["tool", "a b", "$x"]), ("tool --a=b x~ c#d", &["tool", "--a=b", "x~", "c#d"]), (r#"tool "a & b" "\$x""#, &["tool", "a & b", "$x"])] { assert_eq!(run(line, &[]), words); }
    // Names of files stay one word each, whatever is in them.
    assert_eq!(run("cd /a && tool %F", &["b c", "it's $x"]), shell(r#"cd /a && tool 'b c' 'it'\''s $x'"#));
    assert_eq!(run("tool --in=%f > /tmp/log", &["b c"]), shell("tool --in='b c' > /tmp/log")); assert_eq!(run("~/tool", &["b c"]), shell("~/tool 'b c'")); assert_eq!(run("~/tool %f", &[]), shell("~/tool ")); assert_eq!(run("a 100%% && b", &[]), shell("a 100% && b"));
    // The desktop's own programs are not started by a shell.
    assert_eq!(run("ure-app:open /a/*", &[]), ["ure-app:open", "/a/*"]);
}
#[test]
fn field_codes_and_quotes() {
    let run = |exec: &str, files: &[&str]| { let mut e = Entry::new("Name of it", exec); e.set("Icon", Some("star")); e.command(files, "/d/x.desktop").unwrap() };
    assert_eq!(run("a %F b", &["1", "2 3"]), ["a", "1", "2 3", "b"]);
    assert_eq!(run("a %f", &["1", "2"]), ["a", "1"]);
    assert_eq!(run("a 100%% %i %c %k %d", &[]), ["a", "100%", "--icon", "star", "Name of it", "/d/x.desktop"]);
    assert_eq!(run("a --in=%f", &["x"]), ["a", "--in=x"]);
    // Programs of one's own often say nothing about files. They still get what is dropped on them.
    assert_eq!(run("a", &["x y"]), ["a", "x y"]);
    assert_eq!(split(r#"a "b c" "" "say \"hi\" \$x" d"#).unwrap(), ["a", "b c", "", "say \"hi\" $x", "d"]);
    for hard in ["plain", "two words", "", "q\"uo`te$ \\ end", "100%", "ünï", "a;b"] { assert_eq!(Entry::new("n", &format!("x {}", quote(hard))).command(&[], "").unwrap(), ["x", hard]); }
}
#[test]
fn types_come_from_the_ending_and_then_from_the_contents() {
    let of = |n: &str, head: &[u8]| types::of(n, head);
    assert_eq!((of("a.C", b"").label, of("notes.md", b"").icon, of("x.tar.gz", b"").mime), ("C source", "text", "application/gzip"));
    assert_eq!(of("sqlite3", b"\0asm\x01\0\0\0").icon, "program"); assert_eq!(of("run", b"#!/bin/bash\n").icon, "script");
    assert_eq!(of("photo", b"\x89PNG\r\n\x1a\n").mime, "image/png"); assert_eq!(of("readme", b"hello").mime, "text/plain"); assert_eq!(of("data", b"a\0b").mime, "application/octet-stream");
    assert_eq!(of("My App.desktop", b"").icon, "shortcut");
    assert!(of("tool.py", b"").runs() && of("a.mjs", b"").runs() && of("run", b"#!/bin/sh\n").runs() && !of("a.c", b"").runs()); assert_eq!((of("a.py", b"").interpreter(), of("run", b"#!/bin/sh\n").interpreter()), (&["/usr/bin/python3"][..], &[][..]));
    // A jar is a ZIP archive, and a program.
    let jar = of("app.jar", b"PK\x03\x04"); assert_eq!((jar.icon, jar.runs(), jar.interpreter(), jar.unpacks()), ("program", true, &["/usr/bin/java", "-jar"][..], true)); assert!(of("a.zip", b"").unpacks() && !of("a.zip", b"").runs());
    // What is inside decides whether something is a program, whatever it is called.
    assert_eq!(of("tool.txt", b"\0asm\x01\0\0\0").icon, "program"); assert!(of("a.txt", b"").text && !of("a.png", b"").text);
    assert_eq!((types::extension("a.tar.gz"), types::extension(".bashrc"), types::extension("x."), types::extension("Makefile")), ("gz", "", "", ""));
}
#[test]
fn names_for_copies_are_free_and_keep_the_ending() {
    let taken = ["a.txt", "a (copy).txt", "dir", ".bashrc", "b.tar.gz"]; let free = |n: &str| names::copy_of(n, |x| taken.contains(&x));
    assert_eq!([free("a.txt"), free("dir"), free(".bashrc"), free("b.tar.gz"), free("new")], ["a (copy 2).txt", "dir (copy)", ".bashrc (copy)", "b (copy).tar.gz", "new"]);
    assert_eq!(names::numbered("New folder", |x| x == "New folder" || x == "New folder 2"), "New folder 3");
    assert_eq!(names::numbered("File.txt", |x| x == "File.txt"), "File 2.txt");
    for bad in ["", ".", "..", "a/b", "a\0b"] { assert!(names::check(bad).is_err(), "{bad:?}"); } assert!(names::check("ok name.txt").is_ok());
    assert!(names::check(&"x".repeat(256)).is_err());
}
#[test]
fn sorting_is_natural_and_puts_folders_first() {
    let item = |name: &str, dir, size, mtime| Item { name: name.into(), dir, link: false, size, mtime_ms: mtime };
    let all = [item("file10", false, 1, 5.0), item("File2", false, 9, 1.0), item("zoo", true, 0, 2.0), item("file1.c", false, 5, 9.0), item("Alpha", true, 0, 3.0)];
    let by = |k, down| { let mut v = all.to_vec(); names::sort(&mut v, k, down); v.into_iter().map(|i| i.name).collect::<Vec<_>>().join(" ") };
    assert_eq!(by(SortKey::Name, false), "Alpha zoo file1.c File2 file10"); assert_eq!(by(SortKey::Name, true), "zoo Alpha file10 File2 file1.c");
    assert_eq!(by(SortKey::Size, true), "zoo Alpha File2 file1.c file10"); assert_eq!(by(SortKey::Modified, false), "zoo Alpha File2 file10 file1.c"); assert_eq!(by(SortKey::Type, false), "Alpha zoo File2 file10 file1.c");
}
#[test]
fn icons_keep_their_places_and_never_overlap() {
    let saved = [("b", (2, 1)), ("gone", (0, 0)), ("far", (40, 40)), ("twin", (2, 1))].map(|(n, p)| (n.to_string(), p)).into();
    let at = grid::arrange(&["a", "b", "c", "far", "twin"].map(String::from), &saved, (3, 4));
    assert_eq!((at["b"], at["a"], at["c"]), ((2, 1), (0, 0), (0, 1)));
    let all: std::collections::BTreeSet<_> = at.values().collect(); assert_eq!(all.len(), 5); assert!(all.iter().all(|p| p.0 < 4 && p.1 < 3), "{at:?}");
    // More than fit: the rest continue to the right, where the desktop scrolls.
    let many: Vec<String> = (0..14).map(|i| format!("{i:02}")).collect(); let at = grid::arrange(&many, &Default::default(), (3, 4)); assert_eq!((at["03"], at["13"]), ((1, 0), (4, 1)));
    assert_eq!(grid::drop_at(&[((0, 0), "x"), ((1, 1), "y")].map(|(p, n)| (n.to_string(), p)).into(), &["y".into()], (1, 0), (3, 4))["y"], (2, 1));
    assert_eq!(grid::drop_at(&[((0, 0), "x"), ((1, 1), "y")].map(|(p, n)| (n.to_string(), p)).into(), &["y".into()], (-1, -1), (3, 4))["y"], (0, 1), "taken places are avoided");
}
#[test]
fn the_trash_remembers_where_things_were() {
    let i = trash::Info { path: "/home/user/ä b%.txt".into(), date: "2026-12-16T18:49:05".into() };
    assert_eq!(i.to_string(), "[Trash Info]\nPath=/home/user/%C3%A4%20b%25.txt\nDeletionDate=2026-12-16T18:49:05\n");
    assert_eq!(trash::Info::parse(&i.to_string()), Some(i)); assert_eq!(trash::Info::parse("nonsense"), None); assert_eq!(trash::Info::parse("[Trash Info]\nPath=relative\n"), None);
}
