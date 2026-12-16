use rust::{Plan, link_line, plan};

fn args(s: &str) -> Vec<String> { s.split_whitespace().map(String::from).collect() }
fn of(s: &str, source: &str) -> Plan { plan(&args(s), "/home/user/w", &|_| Some(source.into())).unwrap() }
const BASE: &str = "--sysroot /usr/lib/rust --target wasm32-wasip1";

#[test]
fn a_program_is_compiled_to_an_object_and_linked() {
    let Plan::Program(p) = of("-O src/my-app.rs", "fn main() {}") else { panic!() };
    assert_eq!((p.output.as_str(), p.name.as_str()), ("my-app", "my_app"));
    assert_eq!(p.compile("/tmp/x"), args(&format!("{BASE} -O src/my-app.rs -C save-temps --emit=obj -o /tmp/x/out.o")));
    let Plan::Program(p) = of("--crate-name tool --out-dir bin main.rs", "fn main() {}") else { panic!() };
    assert_eq!(p.output, "bin/tool"); assert!(!p.compile("/tmp/x").contains(&"bin".to_string()));
    let Plan::Program(p) = of("main.rs -o out/a --emit=link --crate-type=bin", "") else { panic!() };
    assert_eq!((p.output.as_str(), p.compile("/t")), ("out/a", args(&format!("{BASE} main.rs --crate-type=bin -C save-temps --emit=obj -o /t/out.o"))));
}
#[test]
fn libraries_checks_and_questions_go_to_the_compiler() {
    for (s, source) in [("--crate-type lib a.rs", ""), ("--crate-type=rlib a.rs", ""), ("a.rs", "//! Docs\n#![crate_type = \"lib\"]\n"), ("--emit=metadata a.rs", "fn main() {}"), ("--emit asm a.rs", "fn main() {}"), ("--version", ""), ("-vV", ""), ("--print cfg", ""), ("--explain E0308", ""), ("", "")] {
        let Plan::Compiler(a) = of(s, source) else { panic!("{s}") };
        assert_eq!(a, args(&format!("{BASE} {s}")), "{s}");
    }
    // Tests of a library are a program.
    assert!(matches!(of("--test a.rs", "#![crate_type = \"lib\"]"), Plan::Program(_)));
}
#[test]
fn the_users_target_and_paths_outside_this_folder() {
    let Plan::Compiler(a) = of("--target=x86_64-unknown-linux-gnu --crate-type lib ../lib/a.rs -L ../out -Lnative=../n --extern b=../out/libb.rlib -o ../liba.rlib", "") else { panic!() };
    assert_eq!(a, args("--sysroot /usr/lib/rust --target=x86_64-unknown-linux-gnu --crate-type lib /home/user/lib/a.rs -L /home/user/out -Lnative=/home/user/n --extern b=/home/user/out/libb.rlib -o /home/user/liba.rlib"));
}
#[test]
fn what_cannot_work_says_so() {
    for s in ["--crate-type cdylib a.rs", "--crate-type=proc-macro a.rs", "--crate-type dylib a.rs", "--emit=link,asm a.rs"] { let e = plan(&args(s), "/", &|_| None).unwrap_err(); assert!(e.contains("not available"), "{s}: {e}"); }
}
#[test]
fn linking() {
    let Plan::Program(p) = of("a.rs -L deps -L native=n --extern b=x/libb.rlib -l png -lstatic=z -C link-arg=--export=f -Clink-args=-s", "") else { panic!() };
    let line = link_line(&p, &["/t/a.o".into(), "/t/shim.bc".into()], &|d| match d { "deps" => vec!["libd.rlib".into(), "libd.rmeta".into()], _ if d.starts_with("/usr/lib/rust/") => vec!["libstd-1.rlib".into(), "libpanic_abort-1.rlib".into(), "libpanic_unwind-1.rlib".into()], _ => vec![] }).join(" ");
    let at = |s: &str| line.find(s).unwrap_or_else(|| panic!("{s} in {line}"));
    assert!(at("crt1-command.o") < at("/t/a.o") && at("/t/a.o") < at("/t/shim.bc") && at("/t/shim.bc") < at("x/libb.rlib") && at("x/libb.rlib") < at("deps/libd.rlib") && at("deps/libd.rlib") < at("libstd-1.rlib") && at("-lpng") < at("libc.a"), "{line}");
    assert!(line.contains("-L n ") && line.contains("-lz") && line.contains("--export=f") && line.contains(" -s") && line.ends_with("-o a"), "{line}");
    assert!(!line.contains("panic_unwind") && !line.contains("rmeta"), "{line}");
}
