use cc::shared::{CALLS, NEEDED, names, take};
use wasmparser::{ExternalKind, Parser, Payload, Validator};
fn v(s: &str) -> Vec<String> { s.split(' ').map(String::from).collect() }
/// As LLD writes one: `count` has 4 bytes, `name` with its alias the 20 up to the end.
fn library() -> Vec<u8> {
    wat::parse_str(r#"(module $libfoo.so.1 (@dylink.0 (mem-info (memory 24 2))) (import "env" "__memory_base" (global i32)) (memory 1)
        (global $count i32 (i32.const 0)) (global $name i32 (i32.const 4)) (global $tls i32 (i32.const 4))
        (func (export "foo") (param i32) (result i32) local.get 0) (func (export "__wasm_call_ctors"))
        (export "count" (global $count)) (export "name" (global $name)) (export "alias" (global $name)) (export "__tls_ours" (global $tls)))"#).unwrap()
}
fn line(l: &str) -> (Vec<String>, cc::shared::Shared, usize) {
    let mut l = v(l);
    let (s, at) = take(&mut l, &|f| match f { "/a/libfoo.so" | "./libfoo.so" | "/b/libboth.so" => Some(library()), "/b/libelf.so" => Some(b"\x7fELF".to_vec()), _ => None }, &|f| matches!(f, "/a/libboth.a" | "/b/libelf.a"));
    (l, s, at)
}
#[test] fn finds_libraries_as_linkers_for_linux_do() {
    let (l, s, at) = line("wasm-ld -L/a -L /b main.o -lfoo -lboth -lelf -lnone -rpath /x:/y --rpath=$ORIGIN -o p");
    assert_eq!(l.join(" "), "wasm-ld -L/a -L /b main.o -lboth -lelf -lnone -o p", "an archive in an earlier folder wins, and what is not for WebAssembly is no library");
    assert_eq!((at, s.libraries.len(), s.libraries[0].name.as_str()), (5, 1, "libfoo.so.1")); assert_eq!(s.folders, ["/x", "/y", "$ORIGIN"]);
    let (l, s, _) = line("wasm-ld main.o ./libfoo.so -o ./libfoo.so"); assert_eq!((l.join(" ").as_str(), s.libraries.len()), ("wasm-ld main.o -o ./libfoo.so", 1), "what it makes is not what it reads");
    assert!(line("wasm-ld -static -L/a main.o -lfoo").1.is_empty()); assert!(line("wasm-ld -L/a main.o -Bstatic -lfoo -Bdynamic").1.is_empty()); assert!(!line("wasm-ld -L/a -Bstatic -lc -Bdynamic -lfoo").1.is_empty());
}
#[test] fn offers_functions_and_room_for_variables() {
    let (_, s, _) = line("wasm-ld -L/a main.o -lfoo");
    assert_eq!(s.functions(), "#STUB\nfoo\n");
    let a = s.variables(); assert!(a.starts_with(b"!<arch>\n/ "));
    // The index names each variable with the place of its member.
    let word = |i: usize| u32::from_be_bytes(a[i..i + 4].try_into().unwrap()) as usize;
    assert_eq!(word(68), 3); let ends = |i: usize| (a[i..i + 2].to_vec(), a[i + 58..i + 64].to_vec());
    for i in 0..3 { assert_eq!(ends(word(72 + 4 * i)), (if i == 0 { b"0." } else { b"1." }.to_vec(), b"`\n\0asm".to_vec())); }
    assert_eq!(word(76), word(80), "two names of one variable stay one");
    let text = String::from_utf8_lossy(&a); for n in ["__ure_copy.4.count", "__ure_copy.20.name", "__ure_copy.20.alias"] { assert!(text.contains(n), "{n}"); } assert!(!text.contains("tls"));
}
#[test] fn the_program_says_what_it_needs_and_calls_through_a_table() {
    let program = wat::parse_str(r#"(module (type (func)) (type $f (func (param i32 f64) (result i64))) (import "linux" "syscall" (func)) (import "env" "foo" (func (type $f))) (import "env" "bar" (func)) (func (export "_start")))"#).unwrap();
    let (_, s, _) = line("wasm-ld -L/a main.o -lfoo -rpath /x"); let done = s.finish(&program).unwrap();
    Validator::new().validate_all(&done).unwrap(); assert!(done.starts_with(&program));
    let section = |n: &str| Parser::new(0).parse_all(&done).find_map(|p| match p.unwrap() { Payload::CustomSection(c) if c.name() == n => Some(c.data().to_vec()), _ => None }).unwrap();
    assert_eq!(names(&section(NEEDED)).unwrap(), (vec!["libfoo.so.1".to_string()], vec!["/x".to_string()]));
    let calls = section(CALLS); Validator::new().validate_all(&calls).unwrap();
    let exports: Vec<(String, ExternalKind)> = Parser::new(0).parse_all(&calls).filter_map(|p| match p.unwrap() { Payload::ExportSection(s) => Some(s), _ => None }).flatten().map(|e| { let e = e.unwrap(); (e.name.to_string(), e.kind) }).collect();
    assert_eq!(exports, [("table".to_string(), ExternalKind::Table), ("foo".to_string(), ExternalKind::Func), ("bar".to_string(), ExternalKind::Func)]);
}
