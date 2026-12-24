//! Functions called through pointers of other types, run by this computer's Node.
use casts::{library, program};
use std::process::Command;

// Functions of several types in a table, called through pointers of other types; `got` notes what each was given.
const MODULE: &str = r#"(module
    (import "t" "got" (func $got (param i32)))
    (table 8 funcref)
    (elem (i32.const 0) $one $two $answer $nothing $three $f64)
    (type $two (func (param i32 i32)))
    (type $two_r (func (param i32 i32) (result i32)))
    (type $none_r (func (result i32)))
    (type $one_r (func (param i32) (result i32)))
    (func $one (param i32) (call $got (local.get 0)))
    (func $two (param i32 i32) (call $got (i32.add (local.get 0) (local.get 1))))
    (func $answer (result i32) (i32.const 42))
    (func $nothing)
    (func $three (param i32 i32 i32) (call $got (i32.add (local.get 2) (i32.const 1000))))
    (func $f64 (param f64))
    (func (export "as_two") (param i32 i32 i32) (call_indirect (type $two) (local.get 1) (local.get 2) (local.get 0)))
    (func (export "as_two_r") (param i32 i32 i32) (result i32) (call_indirect (type $two_r) (local.get 1) (local.get 2) (local.get 0)))
    (func (export "as_none_r") (param i32) (result i32) (call_indirect (type $none_r) (local.get 0)))
    (func (export "as_one_r") (param i32 i32) (result i32) (call_indirect (type $one_r) (local.get 1) (local.get 0))))"#;

type Way = fn(&[u8]) -> Result<Vec<u8>, casts::Error>;
fn run(script: &str) -> String { let (a, b) = (run_as(library, MODULE, script), run_as(program, MODULE, script)); assert_eq!(a, b); a }
fn run_as(way: Way, module: &str, script: &str) -> String {
    let wasm = way(&wat::parse_str(module).unwrap()).unwrap();
    wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::all()).validate_all(&wasm).unwrap();
    // Tests run at once, in one process: each run has a folder of its own.
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("ure-casts-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("m.wasm"), &wasm).unwrap();
    let js = format!("const got = []; const m = new WebAssembly.Instance(new WebAssembly.Module(require('fs').readFileSync({:?})), {{ t: {{ got: v => got.push(v) }} }}).exports;\n\
        const r = []; const t = f => {{ try {{ r.push(String(f())); }} catch (e) {{ r.push(e.constructor.name); }} }};\n{script}\nconsole.log(r.join(' ') + ' | ' + got.join(' '));", dir.join("m.wasm"));
    let out = Command::new("node").arg("-e").arg(js).output().expect("node runs the test");
    std::fs::remove_dir_all(&dir).ok();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

#[test]
fn calls_of_the_right_type_are_as_before() {
    assert_eq!(run("t(() => m.as_two(1, 3, 4)); t(() => m.as_none_r(2));"), "undefined 42 | 7");
}
#[test]
fn extra_arguments_are_left_out_and_missing_ones_are_zero() {
    // GLib's instance and class initializers, and (GFunc) g_object_unref: one argument too many. And one too few.
    assert_eq!(run("t(() => m.as_two(0, 5, 6)); t(() => m.as_two(4, 7, 8));"), "undefined undefined | 5 1000");
}
#[test]
fn results_are_dropped_or_zero() {
    assert_eq!(run("t(() => m.as_two_r(0, 9, 9)); t(() => m.as_one_r(3, 1)); t(() => m.as_two(2, 0, 0));"), "0 0 undefined | 9");
}
#[test]
fn what_fits_nothing_still_traps() {
    assert_eq!(run("t(() => m.as_two(5, 1, 1)); t(() => m.as_two(7, 1, 1));"), "RuntimeError RuntimeError |");
}
#[test]
fn modules_without_calls_through_pointers_are_unchanged() {
    let wasm = wat::parse_str("(module (func (export \"f\")))").unwrap();
    assert_eq!(library(&wasm).unwrap(), wasm); assert_eq!(program(&wasm).unwrap(), wasm);
}

#[test]
fn a_program_pays_only_for_calls_that_can_find_another_type() {
    // Nothing whose address is taken has a type that would do instead.
    let wasm = wat::parse_str("(module (table 1 funcref) (elem (i32.const 0) $f) (type $t (func (param i32))) (func $f (param i32)) (func $other (param i32 i32)) (func (export \"go\") (call_indirect (type $t) (i32.const 1) (i32.const 0))))").unwrap();
    assert_eq!(program(&wasm).unwrap(), wasm);
}
#[test]
fn what_debuggers_know_stays_when_calls_are_changed_in_place() {
    let source = r#"(module (table 2 funcref) (elem (i32.const 0) $a $b) (type $t (func (param i32 i32))) (func $a (param i32)) (func $b (param i32 i32))
        (func (export "go") (call_indirect (type $t) (i32.const 1) (i32.const 2) (i32.const 0))) (@custom ".debug_info" "known"))"#;
    let (wasm, new) = (wat::parse_str(source).unwrap(), program(&wat::parse_str(source).unwrap()).unwrap());
    assert_ne!(new, wasm); assert!(new.windows(5).any(|w| w == b"known"));
}
#[test]
fn a_function_that_was_declared_differently_is_called() {
    // What wasm-ld makes of `void put(); put(5);`, `int none(void)` called as `void none(int)`, and types that nothing can bring together.
    let module = r#"(module (import "t" "got" (func $got (param i32)))
        (func $"signature_mismatch:put" (param i32) (unreachable)) (func $put (param i32 i32) (call $got (i32.add (local.get 0) (local.get 1))))
        (func $"signature_mismatch:none" (param i32) (unreachable)) (func $none (result i32) (call $got (i32.const 9)) (i32.const 3))
        (func $"signature_mismatch:bad" (param f64) (unreachable)) (func $bad (param i32))
        (func (export "as_two") (call $"signature_mismatch:put" (i32.const 5))) (func (export "as_none") (call $"signature_mismatch:none" (i32.const 1))) (func (export "as_bad") (call $"signature_mismatch:bad" (f64.const 1))))"#;
    assert_eq!(run_as(program, module, "t(m.as_two); t(m.as_none); t(m.as_bad);"), "undefined undefined RuntimeError | 5 9");
}

/// Functions that make sure themselves what they call keep their calls; what is only for debuggers can go afterwards.
#[test]
fn calls_in_functions_that_are_named_stay_strict() {
    let named = r#"(module
        (table 1 funcref) (elem (i32.const 0) $nothing) (type $one_r (func (param i32) (result i32)))
        (func $nothing)
        (func $vm_call (export "strict") (result i32) (call_indirect (type $one_r) (i32.const 7) (i32.const 0)))
        (func $other (export "kind") (result i32) (call_indirect (type $one_r) (i32.const 7) (i32.const 0))))"#;
    let way: Way = |b| casts::program_but(b, &|n| n.starts_with("vm_")).and_then(|b| casts::without_names(&b));
    assert_eq!(run_as(way, named, "t(() => m.strict()); t(() => m.kind());"), "RuntimeError 0 |");
    let wasm = wat::parse_str(named).unwrap();
    assert!(!casts::without_names(&wasm).unwrap().windows(7).any(|w| w == b"vm_call"));
}
/// With tens of thousands of functions, the number of a new one is longer than the call it takes the place of.
#[test]
fn a_program_of_many_functions_is_treated_as_a_small_one() {
    let many = "(func)".repeat(17000);
    let module = format!(r#"(module
        (table 2 funcref) (elem (i32.const 0) $nothing $one) (type $one_r (func (param i32) (result i32))) (type $f (func (param f64)))
        (func $nothing) (func $one (param f64)) {many}
        (func $vm_call (export "strict") (result i32) (call_indirect (type $one_r) (i32.const 7) (i32.const 0)))
        (func $right (export "right") (call_indirect (type $f) (f64.const 7) (i32.const 1)))
        (func $other (export "kind") (param i32) (result i32) (local i64) (if (local.get 0) (then (drop (call_indirect (type $one_r) (i32.const 7) (i32.const 0))))) (i32.add (i32.const 5) (call_indirect (type $one_r) (i32.const 7) (i32.const 0)))))"#);
    let way: Way = |b| casts::program_but(b, &|n| n.starts_with("vm_"));
    assert_eq!(run_as(way, &module, "t(() => m.strict()); t(() => m.right()); t(() => m.kind(1));"), "RuntimeError undefined 5 |");
}
/// Whoever asks for 32 bits of a result of 64 gets the lower ones; the upper ones of a shorter result are zero, as on x86-64.
#[test]
fn whole_numbers_of_another_size_are_converted() {
    let module = r#"(module
        (table 2 funcref) (elem (i32.const 0) $long $short) (type $to_int (func (param i32) (result i32))) (type $to_long (func (param i32) (result i64)))
        (func $long (param i32) (result i64) (i64.add (i64.const 0x700000000) (i64.extend_i32_u (local.get 0)))) (func $short (param i32) (result i32) (i32.sub (i32.const 0) (local.get 0)))
        (func (export "int") (result i32) (call_indirect (type $to_int) (i32.const 5) (i32.const 0)))
        (func (export "long") (result i64) (call_indirect (type $to_long) (i32.const 1) (i32.const 1))))"#;
    assert_eq!(run_as(program, module, "t(() => m.int()); t(() => m.long());"), "5 4294967295 |");
}
/// Only where it is asked for: everything else stays as fast as it was.
#[test]
fn only_functions_that_are_named_can_be_forgiving() {
    let module = r#"(module (table 1 funcref) (elem (i32.const 0) $nothing) (type $one_r (func (param i32) (result i32))) (func $nothing)
        (func $native_call (export "kind") (result i32) (call_indirect (type $one_r) (i32.const 7) (i32.const 0)))
        (func $other (export "strict") (result i32) (call_indirect (type $one_r) (i32.const 7) (i32.const 0))) (func (export "unnamed") (result i32) (call_indirect (type $one_r) (i32.const 7) (i32.const 0))))"#;
    let way: Way = |b| casts::program_only(b, &|n| n.starts_with("native_"));
    assert_eq!(run_as(way, module, "t(() => m.kind()); t(() => m.strict()); t(() => m.unnamed());"), "0 RuntimeError RuntimeError |");
}
