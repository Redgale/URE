use sh::{edit::{Action, Editor}, expand::{Scope, expand}, parse::{Join, Redirect, parse}};
use std::collections::HashMap;

struct Env(HashMap<&'static str, &'static str>);
impl Scope for Env {
    fn var(&self, n: &str) -> Option<String> { self.0.get(n).map(|s| s.to_string()) }
    fn list(&self, dir: &str) -> Vec<(String, bool)> { match dir { "." => vec![("a.rs", false), ("b.rs", false), ("src", true), (".hid", false), ("it's", false)], "src" | "src/" => vec![("m.rs", false), ("n.txt", false)], "/" => vec![("tmp", true)], _ => vec![] }.into_iter().map(|(s, d)| (s.to_string(), d)).collect() }
}
fn env() -> Env { Env([("HOME", "/home/user"), ("X", "one two"), ("?", "3"), ("E", ""), ("G", "*.rs"), ("1", "arg")].into()) }
fn words(s: &str) -> Vec<String> { parse(s).unwrap()[0].0[0].words.iter().flat_map(|w| expand(w, &env())).collect() }

#[test] fn quoting_and_variables() {
    for (src, want) in [
        ("a 'b c' \"d e\" f\\ g", vec!["a", "b c", "d e", "f g"]), ("$X \"$X\" ${X}y '$X'", vec!["one", "two", "one two", "one", "twoy", "$X"]), ("a$E \"$E\" $E $NONE", vec!["a", ""]),
        ("$? $1 \\$X \"\\$X\" $", vec!["3", "arg", "$X", "$X", "$"]), ("~ ~/x '~' a~", vec!["/home/user", "/home/user/x", "~", "a~"]), ("a#b # comment", vec!["a#b"]), ("a\\\nb", vec!["ab"]), ("\"a\\nb\"", vec!["a\\nb"]),
    ] { assert_eq!(words(src), want, "{src}"); }
}
#[test] fn globs() {
    for (src, want) in [("*.rs", vec!["a.rs", "b.rs"]), ("?.rs", vec!["a.rs", "b.rs"]), ("'*.rs'", vec!["*.rs"]), ("src/*.rs", vec!["src/m.rs"]), ("*/n*", vec!["src/n.txt"]), ("*.zip", vec!["*.zip"]), (".h*", vec![".hid"]), ("[ab].rs", vec!["a.rs", "b.rs"]), ("[!a].rs", vec!["b.rs"]), ("$G", vec!["a.rs", "b.rs"]), ("\"$G\"", vec!["*.rs"]), ("/t*", vec!["/tmp"]), ("s*/", vec!["src/"])] { assert_eq!(words(src), want, "{src}"); }
}
#[test] fn structure() {
    let l = parse("a | b && c || d; e &\nf").unwrap(); assert_eq!(l.iter().map(|(p, j)| (p.len(), *j)).collect::<Vec<_>>(), [(2, Join::And), (1, Join::Or), (1, Join::Then), (1, Join::Background), (1, Join::Then)]);
    let c = parse("A=1 B='x y' cmd <in >out 2>>err 2>&1 arg").unwrap()[0].0[0].clone(); assert_eq!(c.assigns.len(), 2); assert_eq!(c.assigns[1].0, "B"); assert_eq!(c.words.len(), 2);
    assert!(matches!(&c.redirects[..], [Redirect::Read(0, _), Redirect::Write(1, _), Redirect::Append(2, _), Redirect::Dup(2, 1)]));
    assert_eq!(parse("echo 2 > f").unwrap()[0].0[0].words.len(), 2); assert!(parse("").unwrap().is_empty()); assert!(parse("  # only").unwrap().is_empty());
}
#[test] fn syntax_errors_are_reported() { for s in ["a |", "| a", "a && ", "'open", "\"open", "a >", "&& b", "a ;; b", "$(x)", "`x`", "${X", "(a)", "a 3>&x"] { assert!(parse(s).is_err(), "{s} should be an error"); } }

fn typed(e: &mut Editor, s: &str) -> Vec<Action> { e.feed(s.as_bytes()) }
#[test] fn editing() {
    let mut e = Editor::new(vec!["old one".into(), "older".into()]); typed(&mut e, "hallo\x1b[D\x1b[D\x1b[D\x7fe"); assert_eq!(e.text(), "hello"); typed(&mut e, "\x01X\x05Y"); assert_eq!(e.text(), "XhelloY"); typed(&mut e, "\x17ab cd\x1bb\x0b"); assert_eq!(e.text(), "ab "); typed(&mut e, "\x15"); assert_eq!(e.text(), "");
    typed(&mut e, "dra\x1b[A"); assert_eq!(e.text(), "older"); typed(&mut e, "\x1b[A\x1b[A"); assert_eq!(e.text(), "old one"); typed(&mut e, "\x1b[B\x1b[B"); assert_eq!(e.text(), "dra"); typed(&mut e, "\x1b[H\x1b[3~"); assert_eq!(e.text(), "ra");
    assert!(matches!(&typed(&mut e, "é\r")[..], [.., Action::Submit(s)] if s == "raé" || s == "éra")); assert_eq!(e.text(), "");
    assert!(matches!(typed(&mut e, "x\x03").last(), Some(Action::Cancel))); assert!(matches!(typed(&mut e, "\x04").last(), Some(Action::Eof))); let b = "ü".as_bytes(); e.feed(&b[..1]); e.feed(&b[1..]); assert_eq!(e.text(), "ü"); e.feed(b"\x1b"); e.feed(b"[D"); e.feed(b"a"); assert_eq!(e.text(), "aü");
}
#[test] fn completion() {
    let mut e = Editor::new(vec![]); typed(&mut e, "cat fi"); assert_eq!(e.word(), ("fi".into(), false)); e.complete(&["file one".into(), "file two".into()]); assert_eq!(e.text(), "cat file\\ "); typed(&mut e, "o"); e.complete(&["file one".into()]); assert_eq!(e.text(), "cat file\\ one "); let mut e = Editor::new(vec![]); typed(&mut e, "ls | gr"); assert_eq!(e.word(), ("gr".into(), true)); e.complete(&["src/".into()]); assert_eq!(e.text(), "ls | src/");
}
#[test] fn drawing_tracks_wrapped_lines() { let mut e = Editor::new(vec![]); typed(&mut e, "0123456789"); let s = e.draw("$ ", 2, 8); assert!(s.contains("$ 0123456789")); typed(&mut e, "\x01"); let s = e.draw("$ ", 2, 8); assert!(s.starts_with("\x1b[1A\r\x1b[J"), "{s:?}"); assert!(s.ends_with("\x1b[1A\r\x1b[2C"), "{s:?}"); }
