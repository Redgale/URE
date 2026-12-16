use sh::{arith, edit::{Action, Editor}, expand::{Scope, expand}, parse::{Error, Join, Kind, List, Redirect, Simple, parse}};
use std::collections::HashMap;

struct Env(HashMap<String, String>, &'static [&'static str], &'static str);
impl Scope for Env {
    fn var(&self, n: &str) -> Option<String> { match n.parse::<usize>() { Ok(i) => self.1.get(i - 1).map(|s| s.to_string()), _ => self.0.get(n).cloned() } }
    fn set(&mut self, n: &str, v: String) -> Result<(), String> { if n == "ro" { return Err("ro: read only".into()); } self.0.insert(n.into(), v); Ok(()) }
    fn args(&self) -> Vec<String> { self.1.iter().map(|s| s.to_string()).collect() }
    fn list(&self, dir: &str) -> Vec<(String, bool)> { match dir { "." => vec![("a.rs", false), ("b.rs", false), ("src", true), (".hid", false), ("it's", false)], "src" | "src/" => vec![("m.rs", false), ("n.txt", false)], "/" => vec![("tmp", true)], _ => vec![] }.into_iter().map(|(s, d)| (s.to_string(), d)).collect() }
    fn output_of(&mut self, l: &List) -> Result<String, String> { Ok(format!("ran {}", l[0].text)) }
    fn option(&self, f: char) -> bool { self.2.contains(f) }
}
fn env() -> Env { Env([("HOME", "/home/user"), ("X", "one two"), ("?", "3"), ("E", ""), ("G", "*.rs"), ("P", "/a/b.tar.gz"), ("C", ":a::b c:")].map(|(k, v)| (k.into(), v.into())).into(), &["arg", "x y", ""], "") }
fn simple(s: &str) -> (Simple, Vec<Redirect>) { let c = parse(s).unwrap()[0].pipelines[0].1.stages[0].clone(); match c.kind { Kind::Simple(s) => (s, c.redirects), k => panic!("{k:?}") } }
fn words_in(e: &mut Env, s: &str) -> Result<Vec<String>, String> { let mut v = vec![]; for w in &simple(s).0.words { v.extend(expand(w, e)?); } Ok(v) }
fn words(s: &str) -> Vec<String> { words_in(&mut env(), s).unwrap() }

#[test] fn quoting_and_variables() {
    for (src, want) in [
        ("a 'b c' \"d e\" f\\ g", vec!["a", "b c", "d e", "f g"]), ("$X \"$X\" ${X}y '$X'", vec!["one", "two", "one two", "one", "twoy", "$X"]), ("a$E \"$E\" $E $NONE", vec!["a", ""]),
        ("$? $1 \\$X \"\\$X\" $", vec!["3", "arg", "$X", "$X", "$"]), ("~ ~/x '~' a~", vec!["/home/user", "/home/user/x", "~", "a~"]), ("a#b # comment", vec!["a#b"]), ("a\\\nb", vec!["ab"]), ("\"a\\nb\"", vec!["a\\nb"]), ("\"\" ''", vec!["", ""]), ("\"${X}\"'$'", vec!["one two$"]), ("a{b}", vec!["a{b}"]),
    ] { assert_eq!(words(src), want, "{src}"); }
}
#[test] fn arguments_keep_their_boundaries_only_in_quotes() {
    assert_eq!(words("\"$@\""), ["arg", "x y", ""]); assert_eq!(words("$@"), ["arg", "x", "y"]); assert_eq!(words("\"<$@>\""), ["<arg", "x y", ">"]); assert_eq!(words("\"$*\""), ["arg x y "]); let mut none = env(); none.1 = &[]; assert!(words_in(&mut none, "\"$@\" $@ $*").unwrap().is_empty()); assert_eq!(words_in(&mut none, "\"$*\" ${#@}").unwrap(), ["", "0"]);
}
#[test] fn parameter_operators() {
    for (src, want) in [("${N-a b} ${N:-c} ${E-d} ${E:-e}", vec!["a", "b", "c", "e"]), ("\"${N-a  b}\" ${N:-\"c  d\"}", vec!["a  b", "c  d"]), ("${X+yes} ${N+no} ${E:+no}", vec!["yes"]), ("${N:=new} $N ${#N} ${#X}", vec!["new", "new", "3", "7"]), ("${P##*/} ${P#*/} ${P%.*} ${P%%.*}", vec!["b.tar.gz", "a/b.tar.gz", "/a/b.tar", "/a/b"]), ("\"${G#'*'}\" ${P%\"$N\"}", vec![".rs", "/a/b.tar.gz"]), ("${N-${X#one }}", vec!["two"]), ("\"${N-}\" ${N-\\}}", vec!["", "}"])] { assert_eq!(words(src), want, "{src}"); }
    assert_eq!(words_in(&mut env(), "${N:?gone $?}").unwrap_err(), "N: gone 3"); assert!(words_in(&mut env(), "${ro:=1}").is_err()); let mut u = env(); u.2 = "u"; assert!(words_in(&mut u, "$N").is_err()); assert!(words_in(&mut u, "${N-}$X$@").is_ok());
}
#[test] fn splitting_at_other_separators() { let mut e = env(); let mut split = |ifs: &str, src: &str| { e.0.insert("IFS".into(), ifs.into()); words_in(&mut e, src).unwrap() }; assert_eq!(split(":", "$C"), ["", "a", "", "b c"]); assert_eq!(split(": ", "$C"), ["", "a", "", "b", "c"]); assert_eq!(split("", "$X"), ["one two"]); assert_eq!(split(",", "\"$*\""), ["arg,x y,"]); }
#[test] fn substitution_and_arithmetic() {
    assert_eq!(words("$(ls -l | wc) \"$(a)\" `b`"), ["ran", "ls", "-l", "|", "wc", "ran a", "ran", "b"]); assert_eq!(words("$((1 + 2))x $(( (3) )) $( (a) )"), ["3x", "3", "ran", "(a)"]);
    let mut e = env(); let mut a = |s: &str| arith::eval(s, &mut e); for (s, n) in [("", 0), ("2+3*4", 14), ("(2+3)*4", 20), ("-7/2", -3), ("-7%3", -1), ("1<<3|1", 9), ("2>1&&0||1", 1), ("0x10+010", 24), ("!5+~0", -1), ("1?2:0?3:4", 2), ("a=5", 5), ("a*=2, a+1", 11), ("a", 10), ("a==10", 1), ("0&&(b=1)", 0), ("b", 0), ("0&&1/0", 0), ("10-3-2", 5), ("9223372036854775807+1", i64::MIN), ("- -3", 3), ("1 < 2", 1), ("5 & 3 ^ 1", 0)] { assert_eq!(a(s), Ok(n), "{s}"); }
    for s in ["1/0", "1+", "(1", "1 2", "09", "2x", "X", "1?2", "ro=1", "$"] { assert!(a(s).is_err(), "{s}"); } assert!(a(&"(".repeat(5000)).is_err()); assert!(a(&"-".repeat(50000)).is_err());
}
#[test] fn globs() {
    for (src, want) in [("*.rs", vec!["a.rs", "b.rs"]), ("?.rs", vec!["a.rs", "b.rs"]), ("'*.rs'", vec!["*.rs"]), ("src/*.rs", vec!["src/m.rs"]), ("*/n*", vec!["src/n.txt"]), ("*.zip", vec!["*.zip"]), (".h*", vec![".hid"]), ("[ab].rs", vec!["a.rs", "b.rs"]), ("[!a].rs", vec!["b.rs"]), ("$G", vec!["a.rs", "b.rs"]), ("\"$G\"", vec!["*.rs"]), ("/t*", vec!["/tmp"]), ("s*/", vec!["src/"]), ("*", vec!["a.rs", "b.rs", "it's", "src"])] { assert_eq!(words(src), want, "{src}"); }
    let p: Vec<(char, bool)> = "*a".repeat(40).chars().map(|c| (c, false)).collect(); assert!(!sh::expand::matches(&p, &['a'; 39])); assert!(sh::expand::matches(&p, &['a'; 60])); let mut f = env(); f.2 = "f"; assert_eq!(words_in(&mut f, "*.rs").unwrap(), ["*.rs"]);
}
#[test] fn structure() {
    let l = parse("a | b && c || d; e &\nf").unwrap(); assert_eq!(l.iter().map(|i| (i.pipelines.iter().map(|(j, p)| (*j, p.stages.len())).collect(), i.background, &i.text[..])).collect::<Vec<(Vec<_>, _, _)>>(), [(vec![(Join::First, 2), (Join::And, 1), (Join::Or, 1)], false, "a | b && c || d"), (vec![(Join::First, 1)], true, "e"), (vec![(Join::First, 1)], false, "f")]);
    let (c, r) = simple("A=1 B='x y' cmd <in >out 2>>err 2>&1 arg"); assert_eq!(c.assigns.len(), 2); assert_eq!(c.assigns[1].0, "B"); assert_eq!(c.words.len(), 2); assert!(matches!(&r[..], [Redirect::Read(0, _), Redirect::Write(1, _), Redirect::Append(2, _), Redirect::Dup(2, 1)]));
    assert!(matches!(&simple("x &>f 2>&- <>g").1[..], [Redirect::Write(1, _), Redirect::Dup(2, 1), Redirect::Close(2), Redirect::ReadWrite(0, _)])); assert_eq!(simple("echo 2 > f").0.words.len(), 2); assert!(parse("").unwrap().is_empty()); assert!(parse("  # only").unwrap().is_empty()); assert_eq!(simple("echo if then { }").0.words.len(), 5);
    let kind = |s: &str| match parse(s).unwrap()[0].pipelines[0].1.stages[0].kind { Kind::If { .. } => "if", Kind::For { .. } => "for", Kind::While { .. } => "while", Kind::Case { .. } => "case", Kind::Function { .. } => "function", Kind::Subshell(_) => "subshell", Kind::Brace(_) => "brace", Kind::Simple(_) => "simple" };
    for (k, s) in [("if", "if a; then b; elif c; then d; else e; fi"), ("if", "if a\nthen\nb\nfi"), ("for", "for x in 1 2; do a; done"), ("for", "for x\ndo a\ndone"), ("for", "for x do a; done"), ("while", "while a; do b; done >f"), ("while", "until a; do b; done"), ("case", "case x in a) b;; (c|d) ;; esac"), ("case", "case x in\na)\nb\n;;\nesac"), ("function", "f() { a; }"), ("function", "f ()\n{\na\n}"), ("function", "function f { a; }"), ("function", "f() (a)"), ("subshell", "(a; b)"), ("brace", "{ a; }")] { assert_eq!(kind(s), k, "{s}"); }
}
#[test] fn here_documents() {
    let body = |r: &Redirect| match r { Redirect::Here(_, w) => sh::expand::expand_one(w, &mut env()).unwrap(), r => panic!("{r:?}") };
    let l = parse("cat <<A <<'B' | x\n$E$1 \\$X \"q\"\nA\n$X\\\nB\nnext").unwrap(); let r = &l[0].pipelines[0].1.stages[0].redirects; assert_eq!(body(&r[0]), "arg $X \"q\"\n"); assert_eq!(body(&r[1]), "$X\\\n"); assert_eq!(l[1].text, "next");
    assert_eq!(body(&simple("cat <<-E\n\t\ta\n\tE\n").1[0]), "a\n"); assert_eq!(parse("if a; then cat <<E\nfi\nE\nfi").unwrap().len(), 1); assert_eq!(body(&simple("cat <<E\n$(echo \"a)b\")\nE").1[0]), "ran echo \"a)b\"\n");
}
#[test] fn unfinished_and_wrong_commands_are_told_apart() {
    for s in ["a |", "a && ", "'open", "\"open", "a >", "if a; then", "if a", "for x in 1; do b", "while", "case x in", "case x in a) b", "f() {", "(a", "$(x", "`x", "${X", "cat <<E\nx", "cat <<E", "a \\", "{ a;", "!"] { assert!(matches!(parse(s), Err(Error::Incomplete(_))), "{s}: {:?}", parse(s)); }
    for s in ["| a", "&& b", "a ;; b", "a 3>&x", ")", "fi", "a; done", "if; then a; fi", "if a; then fi", "for 1 in a; do b; done", "(a) b", "f() a", "[[ a ]]", "${X/a/b}", "${}", "$(a;;)", "; a", "case x in a b) c;; esac", "{ a; } }"] { assert!(matches!(parse(s), Err(Error::Syntax(_))), "{s}: {:?}", parse(s)); }
    for deep in ["(", "$(", "\"${a-", "if "] { assert!(parse(&deep.repeat(20000)).is_err()); }
}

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
