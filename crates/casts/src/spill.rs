//! Shows a garbage collector what the functions of a library or a program hold.
//!
//! Collectors such as Ruby's look through the stack for whatever may be the address of an object. WebAssembly keeps a function's variables,
//! and what waits to be an argument, where no program can look. An object that only an extension's variable names would be freed while
//! it is in use. Here every function that calls others takes a part of the C stack and writes to it each 32-bit variable whenever it
//! changes, and what else has to outlast a call. Binaryen's `--spill-pointers` does the same; it is not in URE.
use crate::Error;
use std::convert::Infallible;
use wasm_encoder::{BlockType, CodeSection, Function, GlobalType, ImportSection, Instruction, MemArg, ValType, reencode::{self, Reencode, utils}};
use wasmparser::{CompositeInnerType, ContType, FrameKind, FuncType, FunctionBody, ModuleArity, Operator, Parser, Payload, RefType, SubType, TypeRef};

#[derive(Default)]
pub(crate) struct Facts { types: Vec<SubType>, /** The type of each function. */ functions: Vec<u32>, tags: Vec<u32>, imported: u32, /** Global variables that come from outside. */ globals: u32, stack_pointer: Option<u32>, calls: bool }
impl Facts {
    pub(crate) fn read(wasm: &[u8]) -> Result<Facts, Error> {
        let mut f = Facts::default();
        for p in Parser::new(0).parse_all(wasm) {
            match p? {
                Payload::TypeSection(s) => for g in s { f.types.extend(g?.into_types()); },
                Payload::ImportSection(s) => for i in s.into_imports() {
                    let i = i?;
                    match i.ty {
                        TypeRef::Func(t) | TypeRef::FuncExact(t) => { f.functions.push(t); f.imported += 1; }
                        TypeRef::Global(_) => { if (i.module, i.name) == ("env", "__stack_pointer") { f.stack_pointer = Some(f.globals); } f.globals += 1; }
                        TypeRef::Tag(t) => f.tags.push(t.func_type_idx),
                        _ => {}
                    }
                },
                Payload::FunctionSection(s) => for t in s { f.functions.push(t?); },
                // A program's own.
                Payload::ExportSection(s) => for e in s { let e = e?; if e.name == "__stack_pointer" { f.stack_pointer = Some(e.index); } },
                Payload::TagSection(s) => for t in s { f.tags.push(t?.func_type_idx); },
                Payload::CodeSectionEntry(b) => if !f.calls { for o in b.get_operators_reader()? { if is_call(&o?) { f.calls = true; break; } } },
                _ => {}
            }
        }
        Ok(f)
    }
    fn signature(&self, t: u32) -> Option<&FuncType> { match &self.types.get(t as usize)?.composite_type.inner { CompositeInnerType::Func(f) => Some(f), _ => None } }
    /// Whether this leaves one 32-bit value, which may be an address and is nowhere else.
    fn makes(&self, o: &Operator) -> bool {
        let of = |t: Option<u32>| t.and_then(|t| self.signature(t)).is_some_and(|s| s.results() == [wasmparser::ValType::I32]);
        match o { Operator::Call { function_index } => of(self.functions.get(*function_index as usize).copied()), Operator::CallIndirect { type_index, .. } => of(Some(*type_index)), Operator::I32Load { .. } => true, _ => false }
    }
    /// Whether the value that `ops[at]` leaves waits while something is called. `variable`: it is also in that one, and nothing needs to be done unless that changes meanwhile.
    fn waits(&self, ops: &[Operator], at: usize, variable: Option<u32>) -> bool {
        let (mut above, mut called, mut changed) = (0, false, variable.is_none());
        for o in &ops[at + 1..] {
            match o {
                Operator::If { .. } if above == 0 => break,
                // It lies under a block. Compilers rarely do this; what is in the block does not matter then.
                Operator::Block { .. } | Operator::Loop { .. } | Operator::If { .. } | Operator::TryTable { .. } | Operator::Try { .. } => return true,
                _ => {}
            }
            // Without labels, only what leaves the block has no answer: the value goes with it, or is dropped.
            let Some((takes, leaves)) = o.operator_arity(self) else { break };
            if takes > above { break; }
            if is_call(o) { called = true; }
            if let (Operator::LocalSet { local_index } | Operator::LocalTee { local_index }, Some(v)) = (o, variable) { changed |= *local_index == v; }
            above = above - takes + leaves;
        }
        called && changed
    }
}
impl ModuleArity for Facts {
    fn sub_type_at(&self, t: u32) -> Option<&SubType> { self.types.get(t as usize) }
    fn tag_type_arity(&self, at: u32) -> Option<(u32, u32)> { self.signature(*self.tags.get(at as usize)?).map(|f| (f.params().len() as u32, f.results().len() as u32)) }
    fn type_index_of_function(&self, f: u32) -> Option<u32> { self.functions.get(f as usize).copied() }
    fn func_type_of_cont_type(&self, _: &ContType) -> Option<&FuncType> { None }
    fn sub_type_of_ref_type(&self, _: &RefType) -> Option<&SubType> { None }
    fn control_stack_height(&self) -> u32 { 0 }
    fn label_block(&self, _: u32) -> Option<(wasmparser::BlockType, FrameKind)> { None }
}
fn is_call(o: &Operator) -> bool { matches!(o, Operator::Call { .. } | Operator::CallIndirect { .. } | Operator::CallRef { .. }) }
fn leaves(o: &Operator) -> bool { matches!(o, Operator::ReturnCall { .. } | Operator::ReturnCallIndirect { .. } | Operator::ReturnCallRef { .. }) }

struct Spill { facts: Facts, next: u32, stack_pointer: u32, added: bool }
impl Reencode for Spill {
    type Error = Infallible;
    fn global_index(&mut self, g: u32) -> Result<u32, reencode::Error<Infallible>> { Ok(if self.added && g >= self.facts.globals { g + 1 } else { g }) }
    fn parse_import_section(&mut self, imports: &mut ImportSection, section: wasmparser::ImportSectionReader<'_>) -> Result<(), reencode::Error<Infallible>> {
        utils::parse_import_section(self, imports, section)?;
        if self.added { imports.import("env", "__stack_pointer", GlobalType { val_type: ValType::I32, mutable: true, shared: false }); }
        Ok(())
    }
    fn parse_function_body(&mut self, code: &mut CodeSection, body: FunctionBody<'_>) -> Result<(), reencode::Error<Infallible>> {
        let index = self.next;
        self.next += 1;
        let ops = body.get_operators_reader()?.into_iter().collect::<Result<Vec<_>, _>>()?;
        let signature = self.facts.functions.get(index as usize).and_then(|t| self.facts.signature(*t)).cloned();
        let Some(signature) = signature.filter(|s| s.results().len() < 2 && ops.iter().any(is_call)) else { return utils::parse_function_body(self, code, body) };
        let (mut types, mut locals) = (signature.params().to_vec(), vec![]);
        for l in body.get_locals_reader()? { let (n, t) = l?; types.extend(std::iter::repeat_n(t, n as usize)); locals.push((n, self.val_type(t)?)); }
        // Two variables of its own: where its part of the stack is, and a value on its way there.
        let (frame, passing) = (types.len() as u32, types.len() as u32 + 1);
        locals.push((2, ValType::I32));
        // Each 32-bit variable has a place, and each value that has to wait has one after them.
        let mut places = 0;
        let place: Vec<Option<u64>> = types.iter().map(|t| (*t == wasmparser::ValType::I32).then(|| { places += 1; (places - 1) * 4 })).collect();
        let waiting: Vec<Option<u64>> = ops.iter().enumerate().map(|(i, o)| {
            let waits = match o {
                Operator::LocalGet { local_index } | Operator::LocalTee { local_index } => place[*local_index as usize].is_some() && self.facts.waits(&ops, i, Some(*local_index)),
                o => self.facts.makes(o) && self.facts.waits(&ops, i, None),
            };
            waits.then(|| { places += 1; (places - 1) * 4 })
        }).collect();
        let size = ((places * 4 + 15) & !15) as i32;
        let (stack_pointer, mut out) = (self.stack_pointer, Function::new(locals));
        let store = |out: &mut Function, at: u64, value: u32| { out.instruction(&Instruction::LocalGet(frame)); out.instruction(&Instruction::LocalGet(value)); out.instruction(&Instruction::I32Store(MemArg { offset: at, align: 2, memory_index: 0 })); };
        let back = |out: &mut Function| { out.instruction(&Instruction::LocalGet(frame)); out.instruction(&Instruction::I32Const(size)); out.instruction(&Instruction::I32Add); out.instruction(&Instruction::GlobalSet(stack_pointer)); };
        for i in [Instruction::GlobalGet(stack_pointer), Instruction::I32Const(size), Instruction::I32Sub, Instruction::LocalTee(frame), Instruction::GlobalSet(stack_pointer)] { out.instruction(&i); }
        for (v, at) in place.iter().enumerate().take(signature.params().len()) { if let Some(at) = at { store(&mut out, *at, v as u32); } }
        // Branches out of the function now lead to the end of this block. Only `return` has to change.
        let block = match signature.results().first() { Some(t) => BlockType::Result(self.val_type(*t)?), None => BlockType::Empty };
        out.instruction(&Instruction::Block(block));
        let mut depth = 0u32;
        for (o, waits) in ops.into_iter().zip(waiting) {
            match o { Operator::Block { .. } | Operator::Loop { .. } | Operator::If { .. } | Operator::Try { .. } | Operator::TryTable { .. } => depth += 1, Operator::End | Operator::Delegate { .. } => depth = depth.saturating_sub(1), _ => {} }
            if matches!(o, Operator::Return) { out.instruction(&Instruction::Br(depth)); continue; }
            if leaves(&o) { back(&mut out); }
            let set = match o { Operator::LocalSet { local_index } | Operator::LocalTee { local_index } => place[local_index as usize].map(|at| (at, local_index)), _ => None };
            out.instruction(&self.instruction(o)?);
            if let Some((at, v)) = set { store(&mut out, at, v); }
            if let Some(at) = waits { out.instruction(&Instruction::LocalTee(passing)); store(&mut out, at, passing); }
        }
        back(&mut out);
        out.instruction(&Instruction::End);
        code.function(&out);
        Ok(())
    }
}

/// The library or program, or the same bytes if none of its functions calls another. A library gets the program's `__stack_pointer`.
pub fn spill(wasm: &[u8]) -> Result<Vec<u8>, Error> {
    let facts = Facts::read(wasm)?;
    if !facts.calls { return Ok(wasm.to_vec()); }
    let mut s = Spill { next: facts.imported, added: facts.stack_pointer.is_none(), stack_pointer: facts.stack_pointer.unwrap_or(facts.globals), facts };
    let mut module = wasm_encoder::Module::new();
    s.parse_core_module(&mut module, Parser::new(0), wasm).map_err(|e| e.to_string())?;
    Ok(module.finish())
}
