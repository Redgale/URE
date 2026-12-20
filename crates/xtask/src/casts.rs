//! Calls through function pointers whose type is not the function's (URE's ADR 0027).
//!
//! C code often calls a function through a pointer of another type: GLib stores `void f(Self *)` as a `GInstanceInitFunc`, which it
//! calls with two arguments, and `g_list_foreach (l, (GFunc) g_object_unref, NULL)` passes one too many. Native code ignores the
//! extra arguments; WebAssembly's `call_indirect` checks the type and traps. Here each `call_indirect` becomes a call to a function
//! that looks at what is in the table (`ref.test`) and calls it as it is (`call_ref`): with the same arguments if its type is the
//! call's, which is the usual case; otherwise with fewer of them, or more (zeros), or a result dropped or made zero, as a native call
//! would. What fits none of these traps as before. Types are compared by structure, so this works for functions of other modules.

use crate::Res;
use std::collections::BTreeMap;
use wasm_encoder::{CodeSection, Function, FunctionSection, HeapType, Instruction, RefType, TypeSection, ValType, reencode::{Error, Reencode, utils}};
use wasmparser::{FunctionBody, Operator, Parser, Payload, TypeRef};

type Signature = (Vec<ValType>, Vec<ValType>);

struct Casts {
    /// The module's own types, as many as there are.
    types: Vec<Signature>,
    functions: u32,
    /// For each (type, table) that a call goes through: the function that replaces those calls.
    calls: BTreeMap<(u32, u32), u32>,
    /// Types added for the replacements and the types they try.
    added: Vec<Signature>,
}

impl Casts {
    fn ty(&mut self, s: Signature) -> u32 {
        if let Some(i) = self.types.iter().chain(&self.added).position(|t| *t == s) { return i as u32; }
        self.added.push(s);
        (self.types.len() + self.added.len() - 1) as u32
    }
    /// What a call of this type may find instead, in order: fewer arguments first, as C programs pass extra ones far more often.
    fn instead(params: &[ValType], results: &[ValType]) -> Vec<Signature> {
        let mut ways = vec![];
        for n in (0..params.len()).rev() { ways.push((params[..n].to_vec(), results.to_vec())); }
        for extra in 1..=2 { ways.push(([params, &vec![ValType::I32; extra]].concat(), results.to_vec())); }
        for n in (0..=params.len()).rev() {
            if results.is_empty() { for r in [ValType::I32, ValType::I64, ValType::F32, ValType::F64] { ways.push((params[..n].to_vec(), vec![r])); } }
            else { ways.push((params[..n].to_vec(), vec![])); }
        }
        ways
    }
    fn caller(&mut self, ty: u32, table: u32) -> Function {
        let (params, results) = self.types[ty as usize].clone();
        let at = params.len() as u32;
        let f = at + 1;
        let mut out = Function::new([(1, ValType::Ref(RefType::FUNCREF))]);
        out.instruction(&Instruction::LocalGet(at)).instruction(&Instruction::TableGet(table)).instruction(&Instruction::LocalSet(f));
        for (p, r) in std::iter::once((params.clone(), results.clone())).chain(Self::instead(&params, &results)) {
            let t = self.ty((p.clone(), r.clone()));
            out.instruction(&Instruction::LocalGet(f)).instruction(&Instruction::RefTestNonNull(HeapType::Concrete(t))).instruction(&Instruction::If(wasm_encoder::BlockType::Empty));
            for i in 0..p.len() {
                if i < params.len() { out.instruction(&Instruction::LocalGet(i as u32)); } else { out.instruction(&Instruction::I32Const(0)); }
            }
            out.instruction(&Instruction::LocalGet(f)).instruction(&Instruction::RefCastNonNull(HeapType::Concrete(t))).instruction(&Instruction::CallRef(t));
            match (r.first(), results.first()) {
                (Some(_), None) => { out.instruction(&Instruction::Drop); }
                (None, Some(v)) => { out.instruction(&zero(*v)); }
                _ => {}
            }
            out.instruction(&Instruction::Return).instruction(&Instruction::End);
        }
        // Nothing fits: as before.
        for i in 0..=at { out.instruction(&Instruction::LocalGet(i)); }
        out.instruction(&Instruction::CallIndirect { type_index: ty, table_index: table }).instruction(&Instruction::End);
        out
    }
}

fn zero(v: ValType) -> Instruction<'static> {
    match v { ValType::I64 => Instruction::I64Const(0), ValType::F32 => Instruction::F32Const(0.0.into()), ValType::F64 => Instruction::F64Const(0.0.into()), _ => Instruction::I32Const(0) }
}

impl Reencode for Casts {
    type Error = std::convert::Infallible;
    fn parse_type_section(&mut self, types: &mut TypeSection, section: wasmparser::TypeSectionReader<'_>) -> Result<(), Error<Self::Error>> {
        utils::parse_type_section(self, types, section)?;
        for (p, r) in &self.added { types.ty().function(p.iter().copied(), r.iter().copied()); }
        Ok(())
    }
    fn parse_function_section(&mut self, functions: &mut FunctionSection, section: wasmparser::FunctionSectionReader<'_>) -> Result<(), Error<Self::Error>> {
        utils::parse_function_section(self, functions, section)?;
        for (ty, _) in self.calls.keys().copied().collect::<Vec<_>>() {
            let (mut p, r) = self.types[ty as usize].clone();
            p.push(ValType::I32);
            let t = self.types.iter().chain(&self.added).position(|t| *t == (p.clone(), r.clone())).expect("added before") as u32;
            functions.function(t);
        }
        Ok(())
    }
    fn parse_function_body(&mut self, code: &mut CodeSection, body: FunctionBody<'_>) -> Result<(), Error<Self::Error>> {
        let mut locals = vec![];
        for l in body.get_locals_reader()? { let (n, t) = l?; locals.push((n, self.val_type(t)?)); }
        let mut out = Function::new(locals);
        for o in body.get_operators_reader()? {
            match o? {
                Operator::CallIndirect { type_index, table_index } => { out.instruction(&Instruction::Call(self.calls[&(type_index, table_index)])); }
                o => { let i = self.instruction(o)?; out.instruction(&i); }
            }
        }
        code.function(&out);
        Ok(())
    }
    fn parse_code_section(&mut self, code: &mut CodeSection, section: wasmparser::CodeSectionReader<'_>) -> Result<(), Error<Self::Error>> {
        utils::parse_code_section(self, code, section)?;
        for (ty, table) in self.calls.keys().copied().collect::<Vec<_>>() { let f = self.caller(ty, table); code.function(&f); }
        Ok(())
    }
    fn parse_custom_section(&mut self, module: &mut wasm_encoder::Module, section: wasmparser::CustomSectionReader<'_>) -> Result<(), Error<Self::Error>> {
        // Where code is in the file changes, so what debuggers know about it would be wrong.
        if section.name().starts_with(".debug") { return Ok(()); }
        utils::parse_custom_section(self, module, section)
    }
}

/// The module, with every `call_indirect` forgiving as native calls are. A module without one comes back as it was.
pub fn forgive(wasm: &[u8]) -> Res<Vec<u8>> {
    let mut c = Casts { types: vec![], functions: 0, calls: BTreeMap::new(), added: vec![] };
    let mut found = vec![];
    for p in Parser::new(0).parse_all(wasm) {
        match p? {
            Payload::TypeSection(s) => for g in s.into_iter_err_on_gc_types() {
                let f = g?;
                let mut v = |t: &[wasmparser::ValType]| t.iter().map(|t| c.val_type(*t)).collect::<Result<Vec<_>, _>>();
                let (p, r) = (v(f.params()).map_err(|e| e.to_string())?, v(f.results()).map_err(|e| e.to_string())?);
                c.types.push((p, r));
            },
            Payload::ImportSection(s) => for i in s.into_imports() { if let TypeRef::Func(_) = i?.ty { c.functions += 1; } },
            Payload::FunctionSection(s) => c.functions += s.count(),
            Payload::CodeSectionEntry(body) => for o in body.get_operators_reader()? {
                match o? {
                    Operator::CallIndirect { type_index, table_index } => found.push((type_index, table_index)),
                    Operator::ReturnCallIndirect { .. } => return Err("return_call_indirect is not handled".into()),
                    _ => {}
                }
            },
            _ => {}
        }
    }
    if found.is_empty() { return Ok(wasm.to_vec()); }
    found.sort(); found.dedup();
    for (n, (ty, table)) in found.into_iter().enumerate() {
        c.calls.insert((ty, table), c.functions + n as u32);
        let (mut p, r) = c.types[ty as usize].clone();
        let instead = Casts::instead(&p, &r);
        p.push(ValType::I32);
        c.ty((p, r));
        for s in instead { c.ty(s); }
    }
    let mut module = wasm_encoder::Module::new();
    c.parse_core_module(&mut module, Parser::new(0), wasm).map_err(|e| e.to_string())?;
    Ok(module.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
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

    fn run(script: &str) -> String {
        let wasm = forgive(&wat::parse_str(MODULE).unwrap()).unwrap();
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
        assert_eq!(forgive(&wasm).unwrap(), wasm);
    }
}
