use vfs::names::{on_disk, otherwise, shown};
#[test]
fn every_name_can_be_stored_and_comes_back() {
    for n in ["a*b", "what?", "a:b", "x\ny", "a|b<c>\"d\\", "end.", "end ", " start", "~old", "CON", "aux.c", "Com1.txt", "x.lnk", "a.SCF", "desktop.ini", "*", ".", "a\u{80}b", "soft\u{ad}hyphen", "...", "..bar", "..\\bar", "...x", "a~", "Hello.java~", "~"] {
        let d = on_disk(n);
        assert!(!d.chars().any(|c| c < ' ' || "\"*:<>?\\|~".contains(c) || ('\u{7f}'..'\u{a0}').contains(&c) || c == '\u{ad}'), "{d:?}");
        assert!(!d.ends_with(['.', ' ', '~']) && !d.starts_with(' ') && !d.starts_with(".."), "{d:?}"); assert_ne!(d, n); assert_eq!(shown(&d), n);
    }
    assert_eq!(on_disk("a*b"), "a\u{f02a}b", "the same characters as Cygwin and WSL use");
}
#[test]
fn ordinary_names_are_left_alone() {
    for n in ["a.txt", "a..b", ".bashrc", "console.c", "auxiliary", "a~b", "é日", "a b", "com", "com10.txt", "lnk", "\u{f02a}", "\u{f061}b"] { assert_eq!(on_disk(n), n); }
    // Characters that look like ours but that we would not have written.
    for n in ["\u{f061}b", "a\u{f701}"] { assert_eq!(shown(n), n); }
}
#[test]
fn a_name_the_browser_refuses_anyway_has_a_second_form_without_its_ending() {
    // Chrome on Windows refuses names whose ending it counts as dangerous, such as Python's mypy.ini.
    for (n, d) in [("mypy.ini", "mypy\u{f02e}ini"), ("a.b.reg", "a.b\u{f02e}reg"), (".git", ".gi\u{f074}"), (".bashrc", ".bashr\u{f063}"), ("Makefile", "Makefil\u{f065}"), ("a*b.ini", "a\u{f02a}b\u{f02e}ini")] {
        assert_eq!(otherwise(n), d); assert_eq!(shown(&otherwise(n)), n); assert_ne!(otherwise(n), on_disk(n));
    }
    // Written by hand, it is a name of its own.
    assert_eq!(shown("mypy\u{f02e}txt\u{f02e}ini"), "mypy\u{f02e}txt\u{f02e}ini");
}
