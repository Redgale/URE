//! What functions of a library hold while they call others is on the C stack, where a garbage collector looks. Run by this computer's Node.
use casts::spill;
use std::process::Command;

// `gc` is where the collector would run: the test notes which of the objects 1111, 2222, 3333 it sees on the stack, and where the stack is.
const MODULE: &str = r#"(module
    (import "env" "memory" (memory 1))
    (import "env" "make" (func $make (param i32) (result i32)))
    (import "env" "gc" (func $gc))
    (import "env" "use" (func $use (param i32 i32) (result i32)))
    (type $r (func (param i32) (result i32)))
    (table 1 funcref) (elem (i32.const 0) $made)
    (func $made (param i32) (result i32) (call $make (local.get 0)))
    (func (export "param") (param i32) (result i32) (call $gc) (local.get 0))
    (func (export "local") (result i32) (local i32) (local.set 0 (call $make (i32.const 1111))) (call $gc) (local.get 0))
    (func (export "operand") (result i32) (call $use (call $make (i32.const 1111)) (call $make (i32.const 2222))))
    (func (export "indirect") (result i32) (call $use (call_indirect (type $r) (i32.const 1111) (i32.const 0)) (call $make (i32.const 2222))))
    (func (export "loaded") (param i32) (result i32) (call $use (i32.load (local.get 0)) (call $make (i32.const 2222))))
    (func (export "replaced") (param i32) (result i32) (call $use (local.get 0) (local.tee 0 (call $make (i32.const 2222)))))
    (func (export "early") (param i32) (result i32) (block (br_if 0 (local.get 0)) (call $gc) (return (i32.const 5))) (call $gc) (i32.const 6))
    (func (export "branch") (param i32) (result i32) (call $gc) (br 0 (i32.const 7)))
    (func (export "leaf") (param i32) (result i32) (i32.add (local.get 0) (i32.const 1)))
    (func (export "wide") (param i64 f64) (result f64) (call $gc) (local.get 1)))"#;

fn run(module: &str, script: &str) -> String {
    let wasm = spill(&wat::parse_str(module).unwrap()).unwrap();
    wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::all()).validate_all(&wasm).unwrap();
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let file = std::env::temp_dir().join(format!("ure-spill-{}-{}.wasm", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::write(&file, &wasm).unwrap();
    let js = format!("const memory = new WebAssembly.Memory({{ initial: 1 }}), sp = new WebAssembly.Global({{ value: 'i32', mutable: true }}, 65536), seen = [];\n\
        const gc = () => {{ const s = new Int32Array(memory.buffer, sp.value, (65536 - sp.value) / 4); seen.push([1111, 2222, 3333].filter(v => s.includes(v)).join('+') || 'none'); if (sp.value % 16) seen.push('crooked'); }};\n\
        const env = {{ memory, gc, make: v => {{ gc(); return v; }}, use: (a, b) => {{ gc(); return a + b; }}, __stack_pointer: sp }};\n\
        const m = new WebAssembly.Instance(new WebAssembly.Module(require('fs').readFileSync({file:?})), {{ env }}).exports;\n\
        new Int32Array(memory.buffer)[2] = 3333;\nconst r = {script};\nconsole.log(r + ' | ' + seen.join(' ') + ' | ' + sp.value);");
    let out = Command::new("node").arg("-e").arg(js).output().expect("node runs the test");
    std::fs::remove_file(&file).ok();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

#[test] fn parameters_and_variables_are_on_the_stack() {
    assert_eq!(run(MODULE, "m.param(1111)"), "1111 | 1111 | 65536");
    assert_eq!(run(MODULE, "m.local()"), "1111 | none 1111 | 65536");
}
#[test] fn what_only_waits_to_be_an_argument_is_too() {
    assert_eq!(run(MODULE, "m.operand()"), "3333 | none 1111 1111 | 65536");
    assert_eq!(run(MODULE, "m.indirect()"), "3333 | 1111 1111 1111 | 65536");
    assert_eq!(run(MODULE, "m.loaded(8)"), "5555 | 3333 3333 | 65536");
    // The variable has another value by then.
    assert_eq!(run(MODULE, "m.replaced(1111)"), "3333 | 1111 1111+2222 | 65536");
}
#[test] fn every_way_out_puts_the_stack_back() {
    assert_eq!(run(MODULE, "[m.early(0), m.early(1111), m.branch(1111)]"), "5,6,7 | none 1111 1111 | 65536");
    assert_eq!(run(MODULE, "m.wide(1n, 2.5)"), "2.5 | none | 65536");
}
#[test] fn functions_that_call_nothing_stay_as_they_are() {
    let leaf = wat::parse_str(r#"(module (func (export "leaf") (param i32) (result i32) (i32.add (local.get 0) (i32.const 1))))"#).unwrap();
    assert_eq!(spill(&leaf).unwrap(), leaf);
}
#[test] fn a_library_that_has_the_stack_pointer_keeps_it_and_its_other_variables() {
    let module = r#"(module (import "env" "memory" (memory 1)) (import "env" "gc" (func $gc)) (import "env" "__stack_pointer" (global $sp (mut i32))) (global $own (mut i32) (i32.const 40)) (export "own" (global $own))
        (func (export "f") (param i32) (result i32) (local i32) (global.set $sp (local.tee 1 (i32.sub (global.get $sp) (i32.const 32)))) (call $gc) (global.set $own (i32.add (global.get $own) (i32.const 2))) (global.set $sp (i32.add (local.get 1) (i32.const 32))) (global.get $own)))"#;
    assert_eq!(run(module, "[m.f(1111), m.own.value]"), "42,42 | 1111 | 65536");
    // One that lacks it gets it, before the variables of its own.
    let without = r#"(module (import "env" "memory" (memory 1)) (import "env" "gc" (func $gc)) (global $own (mut i32) (i32.const 40)) (export "own" (global $own)) (func (export "f") (param i32) (result i32) (call $gc) (global.set $own (i32.const 41)) (global.get $own)))"#;
    assert_eq!(run(without, "[m.f(2222), m.own.value]"), "41,41 | 2222 | 65536");
}
/// A program has the stack pointer itself, and shows it.
#[test] fn programs_are_treated_as_libraries_are() {
    let m = MODULE.replace("(import \"env\" \"memory\" (memory 1))", "").replace("(table 1 funcref)", "(memory (export \"memory\") 1) (global $sp (export \"__stack_pointer\") (mut i32) (i32.const 65536)) (table 1 funcref)");
    let wasm = spill(&wat::parse_str(&m).unwrap()).unwrap(); wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::all()).validate_all(&wasm).unwrap();
    assert!(!wasm.windows(3).any(|w| w == b"env") || wasmparser::Parser::new(0).parse_all(&wasm).all(|p| match p.unwrap() { wasmparser::Payload::ImportSection(s) => s.into_imports().all(|i| i.unwrap().name != "__stack_pointer"), _ => true }));
    assert!(wasm.len() > wat::parse_str(&m).unwrap().len() + 50);
}
