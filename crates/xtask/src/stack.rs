//! Lets a program see how much of the browser's stack it uses.
//!
//! WebAssembly keeps return addresses and local variables on a stack that programs cannot look at. When it is full the program ends, and
//! nothing can be caught. Interpreters such as Python avoid that by comparing the address of a variable with a limit, but most C functions
//! have no variables in memory, so that address hardly moves. Here every function that can take part in a recursion also moves the
//! program's own stack pointer by about the size of its frame in the browser.
use crate::Res;
use std::collections::HashSet;
use wasm_encoder::{BlockType, CodeSection, Function, Instruction, reencode::{Error, Reencode, utils}};
use wasmparser::{ElementItems, ElementKind, ExternalKind, FunctionBody, Operator, Parser, Payload, TypeRef};

/// What the browser needs besides the variables: the return address, saved registers, and values on their way.
const FIXED: i32 = 96;
fn frame_size(variables: u32) -> i32 { (FIXED + 8 * variables as i32 + 15) & !15 }

#[derive(Default)]
struct Facts { /** By function index: parameters and results. */ signatures: Vec<(u32, Vec<wasmparser::ValType>)>, imported: u32, stack_pointer: Option<u32>, /** Function indices that indirect calls can reach. */ in_tables: Vec<u32>, /** Direct calls; the last entry is for whoever calls through a table. */ calls: Vec<Vec<u32>> }

fn facts(wasm: &[u8]) -> Res<Facts> {
    let (mut f, mut types, mut indirect) = (Facts::default(), vec![], vec![]);
    for p in Parser::new(0).parse_all(wasm) {
        match p? {
            Payload::TypeSection(s) => for t in s.into_iter_err_on_gc_types() { let t = t?; types.push((t.params().len() as u32, t.results().to_vec())); },
            Payload::ImportSection(s) => for i in s.into_imports() { if let TypeRef::Func(t) = i?.ty { f.signatures.push(types[t as usize].clone()); f.imported += 1; } },
            Payload::FunctionSection(s) => for t in s { f.signatures.push(types[t? as usize].clone()); },
            Payload::ExportSection(s) => for e in s { let e = e?; if e.name == "__stack_pointer" && e.kind == ExternalKind::Global { f.stack_pointer = Some(e.index); } },
            Payload::ElementSection(s) => for e in s { let e = e?; if let (ElementKind::Active { .. } | ElementKind::Passive, ElementItems::Functions(items)) = (e.kind, e.items) { for i in items { f.in_tables.push(i?); } } },
            Payload::CodeSectionEntry(body) => {
                let (mut to, mut table) = (vec![], false);
                for o in body.get_operators_reader()? { match o? { Operator::Call { function_index } => to.push(function_index), Operator::CallIndirect { .. } => table = true, _ => {} } }
                f.calls.push(to); indirect.push(table);
            }
            _ => {}
        }
    }
    let anyone = f.signatures.len() as u32;
    for (c, i) in f.calls.iter_mut().zip(indirect) { if i { c.push(anyone); } c.sort_unstable(); c.dedup(); }
    let mut calls = vec![vec![]; f.imported as usize];
    calls.append(&mut f.calls);
    calls.push(std::mem::take(&mut f.in_tables));
    f.calls = calls;
    Ok(f)
}

/// The functions from which a chain of calls leads back to themselves (Tarjan's strongly connected components, without recursion).
fn recursive(calls: &[Vec<u32>]) -> HashSet<u32> {
    const NEW: u32 = u32::MAX;
    let n = calls.len();
    let (mut order, mut low, mut open, mut stack, mut next, mut found) = (vec![NEW; n], vec![0; n], vec![false; n], vec![], 0, HashSet::new());
    for root in 0..n {
        if order[root] != NEW { continue; }
        let mut path = vec![(root, 0)];
        while let Some((v, i)) = path.last_mut() {
            let v = *v;
            if *i == 0 { order[v] = next; low[v] = next; next += 1; stack.push(v); open[v] = true; }
            if let Some(&w) = calls[v].get(*i) {
                *i += 1;
                let w = w as usize;
                if order[w] == NEW { path.push((w, 0)); } else if open[w] { low[v] = low[v].min(order[w]); }
                continue;
            }
            path.pop();
            if let Some((u, _)) = path.last() { low[*u] = low[*u].min(low[v]); }
            if low[v] == order[v] {
                let group = stack.split_off(stack.iter().rposition(|w| *w == v).expect("it is on the stack"));
                for w in &group { open[*w] = false; }
                if group.len() > 1 || calls[v].contains(&(v as u32)) { found.extend(group.iter().map(|w| *w as u32)); }
            }
        }
    }
    found
}

struct Frames { facts: Facts, recursive: HashSet<u32>, next: u32, stack_pointer: u32 }
impl Reencode for Frames {
    type Error = std::convert::Infallible;
    fn parse_function_body(&mut self, code: &mut CodeSection, body: FunctionBody<'_>) -> Result<(), Error<Self::Error>> {
        let index = self.next;
        self.next += 1;
        let (params, results) = self.facts.signatures[index as usize].clone();
        // C functions have at most one result.
        if !self.recursive.contains(&index) || results.len() > 1 { return utils::parse_function_body(self, code, body); }
        let mut variables = params;
        let mut locals = vec![];
        for l in body.get_locals_reader()? { let (n, t) = l?; variables += n; locals.push((n, self.val_type(t)?)); }
        let mut out = Function::new(locals);
        let size = frame_size(variables);
        let mut moved = |by: i32| { out.instruction(&Instruction::GlobalGet(self.stack_pointer)); out.instruction(&Instruction::I32Const(by)); out.instruction(&Instruction::I32Add); out.instruction(&Instruction::GlobalSet(self.stack_pointer)); };
        moved(-size);
        let block = match results.first() { Some(t) => BlockType::Result(self.val_type(*t)?), None => BlockType::Empty };
        // Branches out of the function now lead to the end of this block. Only `return` has to change.
        out.instruction(&Instruction::Block(block));
        let mut depth = 0;
        for o in body.get_operators_reader()? {
            match o? {
                Operator::Return => { out.instruction(&Instruction::Br(depth)); }
                o => {
                    match o { Operator::Block { .. } | Operator::Loop { .. } | Operator::If { .. } | Operator::Try { .. } | Operator::TryTable { .. } => depth += 1, Operator::End | Operator::Delegate { .. } => depth = depth.saturating_sub(1), _ => {} }
                    let i = self.instruction(o)?;
                    out.instruction(&i);
                }
            }
        }
        let mut moved = |by: i32| { out.instruction(&Instruction::GlobalGet(self.stack_pointer)); out.instruction(&Instruction::I32Const(by)); out.instruction(&Instruction::I32Add); out.instruction(&Instruction::GlobalSet(self.stack_pointer)); };
        moved(size);
        out.instruction(&Instruction::End);
        code.function(&out);
        Ok(())
    }
}

/// The program must export `__stack_pointer`.
pub fn show_frames(wasm: &[u8]) -> Res<Vec<u8>> {
    let facts = facts(wasm)?;
    let mut f = Frames { recursive: recursive(&facts.calls), next: facts.imported, stack_pointer: facts.stack_pointer.ok_or("the program does not export __stack_pointer")?, facts };
    let mut module = wasm_encoder::Module::new();
    f.parse_core_module(&mut module, Parser::new(0), wasm).map_err(|e| e.to_string())?;
    Ok(module.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasmi::{Engine, Linker, Module, Store, Val};

    const PROGRAM: &str = r#"(module
        (import "t" "note" (func $note (param i32)))
        (global $sp (export "__stack_pointer") (mut i32) (i32.const 10000))
        (table funcref (elem $through $leaf))
        (type $one (func (param i32) (result i32)))
        (func $seen (call $note (global.get $sp)))
        (func $down (export "down") (param $n i32) (result i32) (local i64 i64)
            (call $seen)
            (if (i32.eqz (local.get $n)) (then (return (i32.const 7))))
            (block $b (loop $l (br_if $b (i32.eq (local.get $n) (i32.const 1))) (return (i32.add (i32.const 1) (call $down (i32.sub (local.get $n) (i32.const 1)))))))
            (i32.add (i32.const 10) (call $down (i32.const 0))))
        (func $leaf (export "leaf") (param i32) (result i32) (call $seen) (local.get 0))
        (func $through (export "through") (param i32) (result i32) (call $seen) (if (result i32) (local.get 0) (then (call_indirect (type $one) (i32.sub (local.get 0) (i32.const 1)) (i32.const 0))) (else (i32.const 3))))
        (func $nothing (export "nothing") (param i32) (call $seen) (br_if 0 (local.get 0)) (call $nothing (i32.const 1))))"#;
    fn run(name: &str, arg: i32) -> (Option<i32>, Vec<i32>, i32) {
        let wasm = show_frames(&wat::parse_str(PROGRAM).unwrap()).unwrap();
        let engine = Engine::default();
        let module = Module::new(&engine, &wasm).unwrap();
        let mut store = Store::new(&engine, vec![]);
        let mut linker = Linker::<Vec<i32>>::new(&engine);
        linker.func_wrap("t", "note", |mut c: wasmi::Caller<'_, Vec<i32>>, sp: i32| c.data_mut().push(sp)).unwrap();
        let i = linker.instantiate_and_start(&mut store, &module).unwrap();
        let f = i.get_func(&store, name).unwrap();
        let mut out = vec![Val::I32(0); f.ty(&store).results().len()];
        f.call(&mut store, &[Val::I32(arg)], &mut out).unwrap();
        let end = i.get_global(&store, "__stack_pointer").unwrap().get(&store).i32().unwrap();
        (out.first().and_then(|v| v.i32()), store.data().clone(), end)
    }
    #[test]
    fn a_block_of_the_older_exceptions_that_ends_with_delegate_counts() {
        let wasm = wat::parse_str(r#"(module (global (export "__stack_pointer") (mut i32) (i32.const 10000)) (tag $t)
            (func $f (export "f") (param i32) (result i32) try local.get 0 call $f drop delegate 0 try local.get 0 call $f drop delegate 0 i32.const 1 return))"#).unwrap();
        wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::all()).validate_all(&show_frames(&wasm).unwrap()).unwrap();
    }
    #[test]
    fn recursion_moves_the_stack_pointer_and_every_way_out_restores_it() {
        let f = frame_size(3);
        assert_eq!(run("down", 0), (Some(7), vec![10000 - f], 10000));
        assert_eq!(run("down", 3), (Some(19), (1..=4).map(|n| 10000 - n * f).collect(), 10000));
        assert_eq!(run("nothing", 0), (None, vec![10000 - frame_size(1), 10000 - 2 * frame_size(1)], 10000));
    }
    #[test]
    fn calls_through_a_table_count_and_functions_that_never_come_back_to_themselves_do_not() {
        assert_eq!(run("through", 2), (Some(3), (1..=3).map(|n| 10000 - n * frame_size(1)).collect(), 10000));
        assert_eq!(run("leaf", 5), (Some(5), vec![10000], 10000));
    }
    #[test]
    fn needs_the_stack_pointer() { assert!(show_frames(&wat::parse_str("(module)").unwrap()).unwrap_err().to_string().contains("__stack_pointer")); }
}
