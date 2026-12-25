//! Programs leave their functions at `fork` and enter them again, once for each process. Run by this computer's Node, which plays the runtime's part.
use casts::forkable;
use std::process::Command;

fn run(module: &str, script: &str) -> String {
    let wasm = forkable(&wat::parse_str(module).unwrap()).unwrap();
    wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::all()).validate_all(&wasm).unwrap_or_else(|e| panic!("{e}\n{}", module));
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let file = std::env::temp_dir().join(format!("ure-fork-{}-{}.wasm", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::write(&file, &wasm).unwrap();
    // Each process goes on from the same memory: first the parent (its children are 1, 2, …), then the child (0).
    let js = format!("let x, at = 0, answer, children = 0, said = [], blocked = 0;\n\
        const fork = () => {{ if (x.asyncify_get_state() === 2) {{ x.asyncify_stop_rewind(); return answer; }} if (x.__ure_unforkable.value && x.__stack_pointer && x.__ure_unforkable.value >= x.__stack_pointer.value) {{ blocked++; return -38; }}\n\
          at = 1024; new Uint32Array(x.memory.buffer, at, 2).set([at + 8, 32768]); x.asyncify_start_unwind(at); return 99; }};\n\
        const env = {{ say: v => {{ said.push(v); }} }};\n\
        x = new WebAssembly.Instance(new WebAssembly.Module(require('fs').readFileSync({file:?})), {{ env, ure_v0: {{ fork }} }}).exports;\n\
        const run = f => {{ at = 0; const r = f(); if (!at) return said.push('=' + r); const from = at; x.asyncify_stop_unwind(); const kept = new Uint8Array(x.memory.buffer).slice(), sp = x.__stack_pointer?.value;\n\
          for (const pid of [++children, 0]) {{ new Uint8Array(x.memory.buffer).set(kept); if (x.__stack_pointer) x.__stack_pointer.value = sp; answer = pid; run(() => {{ x.asyncify_start_rewind(from); return f(); }}); }} }};\n\
        run(() => {script}); console.log(said.join(' ') + (blocked ? ' blocked ' + blocked : ''));");
    let out = Command::new("node").arg("-e").arg(js).output().expect("node runs the test");
    std::fs::remove_file(&file).ok();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}
fn module(functions: &str) -> String { format!(r#"(module (import "ure_v0" "fork" (func $fork (param i32) (result i32))) (import "env" "say" (func $say (param i32))) (memory (export "memory") 1) (global $sp (export "__stack_pointer") (mut i32) (i32.const 60000)) {functions})"#) }

#[test] fn variables_and_what_waits_on_the_stack_come_back() {
    let m = module(r#"(func (export "f") (param i32 i64) (result i32) (local f64 i32)
        (local.set 2 (f64.const 2.5)) (local.set 3 (i32.const 100))
        (i32.add (i32.mul (local.get 0) (i32.const 10)) (i32.add (call $fork (i32.const 0)) (i32.add (local.get 3) (i32.trunc_f64_s (f64.add (local.get 2) (f64.convert_i64_s (local.get 1)))))))
        (call $say (local.get 0)))"#);
    assert_eq!(run(&m, "x.f(4, 5n)"), "4 =148 4 =147");
}
#[test] fn calls_on_the_way_are_entered_again_but_nothing_is_done_twice() {
    let m = module(r#"(func $deep (param i32) (result i32) (call $say (local.get 0)) (if (result i32) (local.get 0) (then (i32.add (call $deep (i32.sub (local.get 0) (i32.const 1))) (local.get 0))) (else (call $fork (i32.const 0)))))
        (func (export "f") (param i32) (result i32) (call $say (i32.const 50)) (i32.add (call $deep (local.get 0)) (i32.const 1000)) (call $say (i32.const 51)))"#);
    assert_eq!(run(&m, "x.f(3)"), "50 3 2 1 0 51 =1007 51 =1006");
}
#[test] fn loops_blocks_and_values_that_branches_carry() {
    let m = module(r#"(func (export "f") (param i32) (result i32) (local i32 i32)
        (block $out (result i32)
          (loop $again
            (local.set 1 (i32.add (local.get 1) (i32.const 1))) (call $say (local.get 1))
            (block $skip (br_if $skip (i32.ne (local.get 1) (i32.const 2)))
              (drop (br_if $out (i32.const 77) (i32.eqz (local.tee 2 (call $fork (i32.const 0))))))
              (call $say (i32.const 200)))
            (br_if $again (i32.lt_s (local.get 1) (local.get 0))))
          (block $inner (result i32) (br_table $inner $inner (i32.const 5) (local.get 1)))))"#);
    assert_eq!(run(&m, "x.f(3)"), "1 2 200 3 =5 =77");
    // The child of a child, and a fork in each round.
    let m = module(r#"(func (export "f") (result i32) (local i32 i32) (loop $l (local.set 1 (i32.add (i32.mul (local.get 1) (i32.const 10)) (i32.ne (call $fork (i32.const 0)) (i32.const 0)))) (br_if $l (i32.lt_s (local.tee 0 (i32.add (local.get 0) (i32.const 1))) (i32.const 2)))) (local.get 1))"#);
    assert_eq!(run(&m, "x.f()"), "=11 =10 =1 =0");
}
#[test] fn conditions_are_remembered_and_results_of_both_arms_arrive() {
    let m = module(r#"(func $g (param i32) (result i32) (i32.add (i32.const 1000) (if (result i32) (local.get 0) (then (local.set 0 (i32.const 0)) (i32.add (call $fork (i32.const 0)) (i32.const 10))) (else (i32.add (call $fork (i32.const 0)) (i32.const 20))))))
        (func (export "f") (param i32) (result i32) (call $g (local.get 0)))"#);
    assert_eq!(run(&m, "x.f(1)"), "=1011 =1010"); assert_eq!(run(&m, "x.f(0)"), "=1021 =1020");
}
#[test] fn calls_through_pointers_reach_it_by_their_type() {
    let m = module(r#"(type $t (func (param i32 i32) (result i32))) (type $other (func (param f32))) (table 4 funcref) (elem (i32.const 1) $forks $plain $f32)
        (func $forks (type $t) (i32.add (call $fork (i32.const 0)) (i32.add (local.get 0) (local.get 1)))) (func $plain (type $t) (i32.const 3)) (func $f32 (type $other))
        (func (export "f") (param i32) (result i32) (i32.mul (i32.const 2) (call_indirect (type $t) (i32.const 10) (i32.const 20) (local.get 0))))
        (func (export "never") (call_indirect (type $other) (f32.const 0) (i32.const 3)))"#);
    assert_eq!(run(&m, "x.f(1)"), "=62 =60"); assert_eq!(run(&m, "x.f(2)"), "=6");
    // What such a call gives while the program is left must not take the place of what it needs to be made again.
    let bare = module(r#"(type $t (func (result i32))) (table 4 funcref) (elem (i32.const 2) $forks) (func $forks (type $t) (call $fork (i32.const 0)))
        (func (export "f") (result i32) (call_indirect (type $t) (i32.const 2)))"#);
    assert_eq!(run(&bare, "x.f()"), "=1 =0");
    // What cannot reach it is as it was.
    let before = wat::parse_str(&m).unwrap(); let after = forkable(&before).unwrap();
    let body = |w: &[u8], n: usize| wasmparser::Parser::new(0).parse_all(w).filter_map(|p| match p.unwrap() { wasmparser::Payload::CodeSectionEntry(b) => Some(b.as_bytes().to_vec()), _ => None }).nth(n).unwrap();
    assert_eq!(body(&before, 4), body(&after, 4)); assert_ne!(body(&before, 3), body(&after, 3));
}
#[test] fn returns_from_the_middle_and_functions_without_results() {
    let m = module(r#"(func $g (param i32) (local i32) (local.set 1 (call $fork (i32.const 0))) (if (local.get 1) (then (call $say (local.get 1)) (return))) (call $say (local.get 0)) (br 0))
        (func (export "f") (result i32) (call $g (i32.const 30)) (call $say (i32.const 40)) (return (i32.const 8)))"#);
    assert_eq!(run(&m, "x.f()"), "1 40 =8 30 40 =8");
}
#[test] fn exceptions_are_caught_where_they_were() {
    let m = module(r#"(tag $e (param i32)) (tag $two (param i32 i64))
        (func $g (param i32) (if (i32.eqz (call $fork (i32.const 0))) (then (throw $e (local.get 0)))) (throw $two (i32.const 6) (i64.const 7)))
        (func (export "f") (result i32) (local i64)
          (block $one (result i32) (block $both (result i32 i64) (try_table (catch $e $one) (catch $two $both) (call $g (i32.const 5))) (return (i32.const 0))) (local.set 0) (i32.add (i32.wrap_i64 (local.get 0)) (i32.const 100)) (i32.add))
          (call $say (i32.const 1)))"#);
    assert_eq!(run(&m, "x.f()"), "1 =113 1 =5");
}
/// Nobody can copy a caught exception into another process, so while a function holds one, `fork` has to do without.
#[test] fn while_a_caught_exception_waits_the_program_cannot_be_left() {
    let m = module(r#"(tag $e (param i32)) (func $clean (call $say (call $fork (i32.const 0))))
        (func $g (local exnref) (global.set $sp (i32.sub (global.get $sp) (i32.const 16)))
          (block $c (result exnref) (try_table (catch_all_ref $c) (throw $e (i32.const 9))) (unreachable)) (local.set 0) (call $clean) (global.set $sp (i32.add (global.get $sp) (i32.const 16))) (throw_ref (local.get 0)))
        (func (export "f") (result i32) (block $one (result i32) (try_table (catch $e $one) (call $g)) (i32.const 0)) (call $clean))"#);
    assert_eq!(run(&m, "x.f()"), "-38 1 =9 0 =9 blocked 1");
}
#[test] fn a_program_that_never_forks_stays_the_same() {
    let w = wat::parse_str(r#"(module (func (export "f")))"#).unwrap(); assert_eq!(forkable(&w).unwrap(), w);
}
