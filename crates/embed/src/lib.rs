//! WebAssembly modules inside a program. The program's own memory is the only one that it and its JavaScript can both see, so a module
//! that it loads is rewritten to live in there: its memory becomes a part of the program's, at `base`, and every access adds that and is
//! checked against the size. Functions are called through ones that take their arguments from memory, all of it in WebAssembly, so that
//! whatever is called may wait. ADR 0043.
//!
//! The module that comes out imports from `env` what `Host` lists and the program's `memory`; the globals, tables and tags that the
//! module itself imported by number from `g`, `t` and `e`. It exports `set` (new base and size), `init` (fills memory, and starts),
//! `c<n>` to call function n, `f<n>` as itself for tables, and `g<n>`, `t<n>` and `e<n>`.
#![no_std]
extern crate alloc;
#[cfg(feature = "c")]
mod c;
use alloc::{format, string::{String, ToString}, vec, vec::Vec};
use core::fmt::Write;
use wasm_encoder as e;
use e::{Encode, Instruction as I, reencode::{Reencode, RoundtripReencoder}};
use wasmparser as p;
use p::{ExternalKind, Operator as O, Payload, TypeRef, ValType as V};

/// The functions of `env`, in this order: a call of an import, `(instance, function, arguments) -> failed`; `(memory, pages) -> pages before`;
/// one that throws what an import threw; an outer reference and a function from their numbers and back; `(instance, address, bytes, value,
/// nanoseconds) -> as memory.atomic.wait, or failed`, because the memory is not one that the browser would wait on; and `(address, count) -> woken`.
const HOST: [&str; 9] = ["call", "grow", "fail", "ref", "unref", "func", "unfunc", "wait", "notify"];
const HOSTS: u32 = HOST.len() as u32;
const CALL: u32 = 0;
const GROW: u32 = 1;
const FAIL: u32 = 2;
const REF: u32 = 3;
const UNREF: u32 = 4;
const FUNC: u32 = 5;
const UNFUNC: u32 = 6;
const WAIT: u32 = 7;
const NOTIFY: u32 = 8;
/// The globals of `env`: where memory begins, its size in bytes, its number, the instance's number, and the program's stack pointer.
const GLOBALS: [&str; 5] = ["base", "size", "id", "me", "sp"];
const PAGE: u64 = 65536;
/// The largest memory, so that its size in bytes is a number of 32 bits.
const MOST: u64 = 65535;

type Res<T> = Result<T, String>;
fn bad(e: impl core::fmt::Display) -> String { e.to_string() }

/// Moves the numbers of functions and of globals that the module defines.
struct Move { globals_in: u32 }
impl Reencode for Move {
    type Error = core::convert::Infallible;
    fn function_index(&mut self, f: u32) -> Result<u32, e::reencode::Error<Self::Error>> { Ok(f + HOSTS) }
    fn global_index(&mut self, g: u32) -> Result<u32, e::reencode::Error<Self::Error>> { Ok(if g < self.globals_in { g } else { g + GLOBALS.len() as u32 + 2 }) }
}
impl Move {
    fn host(&self, n: u32) -> u32 { self.globals_in + n }
    /// The two that can change.
    fn base(&self) -> u32 { self.globals_in + GLOBALS.len() as u32 }
    fn size(&self) -> u32 { self.base() + 1 }
}

#[derive(Default)]
struct Seen { types: Vec<Option<p::FuncType>>, funcs: Vec<u32>, imported: u32, globals: Vec<p::GlobalType>, tables: Vec<p::TableType>, tags: Vec<u32>, memory: Option<(bool, p::MemoryType)>, datas: u32 }
impl Seen {
    fn of(&self, f: u32) -> Res<&p::FuncType> { self.funcs.get(f as usize).and_then(|t| self.types.get(*t as usize)?.as_ref()).ok_or_else(|| "unknown function".into()) }
}

/// What lies on the stack above the address that an instruction uses.
fn access(op: &O) -> Option<(p::MemArg, &'static [e::ValType])> {
    use e::ValType::{F32, F64, I32, I64, V128};
    use O::*;
    Some(match op {
        I32Load { memarg } | I64Load { memarg } | F32Load { memarg } | F64Load { memarg } | I32Load8S { memarg } | I32Load8U { memarg } | I32Load16S { memarg } | I32Load16U { memarg }
        | I64Load8S { memarg } | I64Load8U { memarg } | I64Load16S { memarg } | I64Load16U { memarg } | I64Load32S { memarg } | I64Load32U { memarg } | V128Load { memarg }
        | V128Load8x8S { memarg } | V128Load8x8U { memarg } | V128Load16x4S { memarg } | V128Load16x4U { memarg } | V128Load32x2S { memarg } | V128Load32x2U { memarg }
        | V128Load8Splat { memarg } | V128Load16Splat { memarg } | V128Load32Splat { memarg } | V128Load64Splat { memarg } | V128Load32Zero { memarg } | V128Load64Zero { memarg }
        | I32AtomicLoad { memarg } | I64AtomicLoad { memarg } | I32AtomicLoad8U { memarg } | I32AtomicLoad16U { memarg } | I64AtomicLoad8U { memarg } | I64AtomicLoad16U { memarg } | I64AtomicLoad32U { memarg } => (*memarg, &[]),
        I32Store { memarg } | I32Store8 { memarg } | I32Store16 { memarg } | I32AtomicStore { memarg } | I32AtomicStore8 { memarg } | I32AtomicStore16 { memarg } | MemoryAtomicNotify { memarg } => (*memarg, &[I32]),
        I64Store { memarg } | I64Store8 { memarg } | I64Store16 { memarg } | I64Store32 { memarg } | I64AtomicStore { memarg } | I64AtomicStore8 { memarg } | I64AtomicStore16 { memarg } | I64AtomicStore32 { memarg } => (*memarg, &[I64]),
        F32Store { memarg } => (*memarg, &[F32]),
        F64Store { memarg } => (*memarg, &[F64]),
        V128Store { memarg } | V128Load8Lane { memarg, .. } | V128Load16Lane { memarg, .. } | V128Load32Lane { memarg, .. } | V128Load64Lane { memarg, .. }
        | V128Store8Lane { memarg, .. } | V128Store16Lane { memarg, .. } | V128Store32Lane { memarg, .. } | V128Store64Lane { memarg, .. } => (*memarg, &[V128]),
        I32AtomicRmwAdd { memarg } | I32AtomicRmw8AddU { memarg } | I32AtomicRmw16AddU { memarg } | I32AtomicRmwSub { memarg } | I32AtomicRmw8SubU { memarg } | I32AtomicRmw16SubU { memarg }
        | I32AtomicRmwAnd { memarg } | I32AtomicRmw8AndU { memarg } | I32AtomicRmw16AndU { memarg } | I32AtomicRmwOr { memarg } | I32AtomicRmw8OrU { memarg } | I32AtomicRmw16OrU { memarg }
        | I32AtomicRmwXor { memarg } | I32AtomicRmw8XorU { memarg } | I32AtomicRmw16XorU { memarg } | I32AtomicRmwXchg { memarg } | I32AtomicRmw8XchgU { memarg } | I32AtomicRmw16XchgU { memarg } => (*memarg, &[I32]),
        I64AtomicRmwAdd { memarg } | I64AtomicRmw8AddU { memarg } | I64AtomicRmw16AddU { memarg } | I64AtomicRmw32AddU { memarg } | I64AtomicRmwSub { memarg } | I64AtomicRmw8SubU { memarg } | I64AtomicRmw16SubU { memarg } | I64AtomicRmw32SubU { memarg }
        | I64AtomicRmwAnd { memarg } | I64AtomicRmw8AndU { memarg } | I64AtomicRmw16AndU { memarg } | I64AtomicRmw32AndU { memarg } | I64AtomicRmwOr { memarg } | I64AtomicRmw8OrU { memarg } | I64AtomicRmw16OrU { memarg } | I64AtomicRmw32OrU { memarg }
        | I64AtomicRmwXor { memarg } | I64AtomicRmw8XorU { memarg } | I64AtomicRmw16XorU { memarg } | I64AtomicRmw32XorU { memarg } | I64AtomicRmwXchg { memarg } | I64AtomicRmw8XchgU { memarg } | I64AtomicRmw16XchgU { memarg } | I64AtomicRmw32XchgU { memarg } => (*memarg, &[I64]),
        I32AtomicRmwCmpxchg { memarg } | I32AtomicRmw8CmpxchgU { memarg } | I32AtomicRmw16CmpxchgU { memarg } => (*memarg, &[I32, I32]),
        I64AtomicRmwCmpxchg { memarg } | I64AtomicRmw8CmpxchgU { memarg } | I64AtomicRmw16CmpxchgU { memarg } | I64AtomicRmw32CmpxchgU { memarg } => (*memarg, &[I64, I64]),
        MemoryAtomicWait32 { memarg } => (*memarg, &[I32, I64]),
        MemoryAtomicWait64 { memarg } => (*memarg, &[I64, I64]),
        _ => return None,
    })
}

/// A function that is being written: its instructions, and locals of its own after those that it had.
struct Body { code: Vec<u8>, first: u32, added: Vec<e::ValType> }
impl Body {
    fn new(first: u32) -> Body { Body { code: vec![], first, added: vec![] } }
    fn put(&mut self, all: &[I]) { for i in all { i.encode(&mut self.code); } }
    /// The `n`th of the added locals of a type.
    fn local(&mut self, ty: e::ValType, n: usize) -> u32 {
        loop {
            if let Some((at, _)) = self.added.iter().enumerate().filter(|(_, t)| **t == ty).nth(n) { return self.first + at as u32; }
            self.added.push(ty);
        }
    }
    /// Three numbers from the stack, last first, into locals.
    fn three(&mut self) -> [u32; 3] { let l = [0, 1, 2].map(|n| self.local(e::ValType::I32, n)); self.put(&[I::LocalSet(l[2]), I::LocalSet(l[1]), I::LocalSet(l[0])]); l }
    /// Traps unless `n` bytes from `at` are in memory.
    fn room(&mut self, m: &Move, at: u32, n: u32) { self.put(&[I::LocalGet(at), I::I64ExtendI32U, I::LocalGet(n), I::I64ExtendI32U, I::I64Add, I::GlobalGet(m.size()), I::I64ExtendI32U, I::I64GtU, I::If(e::BlockType::Empty)]); self.outside(); self.put(&[I::End]); }
    /// Traps as an access outside of memory does, so that the browser says so.
    fn outside(&mut self) { self.put(&[I::I32Const(-1), I::I32Load(e::MemArg { offset: 0xffff_ffff, align: 0, memory_index: 0 }), I::Drop, I::Unreachable]); }
    fn based(&mut self, m: &Move, at: u32) { self.put(&[I::GlobalGet(m.base()), I::LocalGet(at), I::I32Add]); }
    fn finish(self, locals: &[(u32, e::ValType)]) -> Vec<u8> {
        let mut out = vec![];
        (locals.len() + self.added.len()).encode(&mut out);
        for (n, t) in locals.iter().copied().chain(self.added.iter().map(|t| (1, *t))) { n.encode(&mut out); t.encode(&mut out); }
        out.extend(self.code);
        I::End.encode(&mut out);
        out
    }
}
fn val(t: V) -> Res<e::ValType> { RoundtripReencoder.val_type(t).map_err(bad) }
const REFS: [V; 2] = [V::EXTERNREF, V::FUNCREF];
/// Whether JavaScript can hand over such values.
fn passes(t: &p::FuncType) -> bool { t.params().iter().chain(t.results()).all(|t| matches!(t, V::I32 | V::I64 | V::F32 | V::F64) || REFS.contains(t)) }
fn place(n: usize) -> e::MemArg { e::MemArg { offset: n as u64 * 8, align: 2, memory_index: 0 } }
fn load(t: V, n: usize) -> Vec<I<'static>> {
    let at = place(n);
    match t { V::I64 => vec![I::I64Load(at)], V::F32 => vec![I::F32Load(at)], V::F64 => vec![I::F64Load(at)], V::I32 => vec![I::I32Load(at)], t => vec![I::I32Load(at), I::Call(if t == V::EXTERNREF { REF } else { FUNC })] }
}
fn store(t: V, n: usize) -> Vec<I<'static>> {
    let at = place(n);
    match t { V::I64 => vec![I::I64Store(at)], V::F32 => vec![I::F32Store(at)], V::F64 => vec![I::F64Store(at)], V::I32 => vec![I::I32Store(at)], t => vec![I::Call(if t == V::EXTERNREF { UNREF } else { UNFUNC }), I::I32Store(at)] }
}
/// Takes its arguments from the address it gets, and puts the results there.
fn from_memory(f: u32, t: &p::FuncType) -> Res<Vec<u8>> {
    let mut b = Body::new(1);
    for (n, t) in t.params().iter().enumerate() { b.put(&[I::LocalGet(0)]); b.put(&load(*t, n)); }
    b.put(&[I::Call(f + HOSTS)]);
    let kept = keep(&mut b, t.results())?;
    for (n, (t, l)) in t.results().iter().zip(kept).enumerate() { b.put(&[I::LocalGet(0), I::LocalGet(l)]); b.put(&store(*t, n)); }
    Ok(b.finish(&[]))
}
/// Values from the stack into new locals.
fn keep(b: &mut Body, types: &[V]) -> Res<Vec<u32>> {
    let mut at = vec![];
    for t in types { b.added.push(val(*t)?); at.push(b.first + b.added.len() as u32 - 1); }
    for l in at.iter().rev() { b.put(&[I::LocalSet(*l)]); }
    Ok(at)
}
/// In place of an imported function: its arguments go onto the program's stack, and the program is called.
fn to_memory(m: &Move, f: u32, t: &p::FuncType) -> Res<Vec<u8>> {
    let mut b = Body::new(t.params().len() as u32);
    if !passes(t) { b.put(&[I::Unreachable]); return Ok(b.finish(&[])); }
    let (sp, at) = (m.host(4), b.local(e::ValType::I32, 0));
    let room = (t.params().len().max(t.results().len()) as i32 * 8 + 15) & !15;
    b.put(&[I::GlobalGet(sp), I::I32Const(room), I::I32Sub, I::LocalTee(at), I::GlobalSet(sp)]);
    for (n, t) in t.params().iter().enumerate() { b.put(&[I::LocalGet(at), I::LocalGet(n as u32)]); b.put(&store(*t, n)); }
    b.put(&[I::GlobalGet(m.host(3)), I::I32Const(f as i32), I::LocalGet(at), I::Call(CALL)]);
    b.put(&[I::LocalGet(at), I::I32Const(room), I::I32Add, I::GlobalSet(sp), I::If(e::BlockType::Empty), I::Call(FAIL), I::Unreachable, I::End]);
    for (n, t) in t.results().iter().enumerate() { b.put(&[I::LocalGet(at)]); b.put(&load(*t, n)); }
    Ok(b.finish(&[]))
}

fn rewrite(m: &mut Move, b: &mut Body, op: O, least: u64) -> Res<()> {
    let (base, size) = (m.base(), m.size());
    if let Some((arg, above)) = access(&op) {
        let mut kept = vec![];
        for (n, t) in above.iter().enumerate().rev() { let l = b.local(*t, above[..n].iter().filter(|o| *o == t).count() + (*t == e::ValType::I32) as usize); b.put(&[I::LocalSet(l)]); kept.insert(0, l); }
        let (at, end) = (b.local(e::ValType::I32, 0), arg.offset + (1 << arg.max_align));
        if end <= least { b.put(&[I::LocalTee(at), I::GlobalGet(size), I::I32Const(end as i32), I::I32Sub, I::I32GtU]); }
        else { b.put(&[I::LocalTee(at), I::I64ExtendI32U, I::I64Const(end as i64), I::I64Add, I::GlobalGet(size), I::I64ExtendI32U, I::I64GtU]); }
        b.put(&[I::If(e::BlockType::Empty)]); b.outside(); b.put(&[I::End, I::GlobalGet(base), I::LocalGet(at), I::I32Add]);
        // An atomic load first, which traps where the instruction would: at addresses that are no multiple of the size.
        match op {
            O::MemoryAtomicWait32 { .. } | O::MemoryAtomicWait64 { .. } => {
                let (wide, arg) = (matches!(op, O::MemoryAtomicWait64 { .. }), m.mem_arg(arg).map_err(bad)?);
                b.put(&[I::LocalTee(at)]); b.put(&if wide { [I::I64AtomicLoad(arg), I::Drop] } else { [I::I32AtomicLoad(arg), I::Drop] });
                b.put(&[I::GlobalGet(m.host(3)), I::LocalGet(at), I::I32Const(arg.offset as u32 as i32), I::I32Add, I::I32Const(if wide { 8 } else { 4 }), I::LocalGet(kept[0])]);
                if !wide { b.put(&[I::I64ExtendI32S]); }
                b.put(&[I::LocalGet(kept[1]), I::Call(WAIT), I::LocalTee(at), I::I32Const(0), I::I32LtS, I::If(e::BlockType::Empty), I::Call(FAIL), I::Unreachable, I::End, I::LocalGet(at)]);
                return Ok(());
            }
            O::MemoryAtomicNotify { .. } => {
                let arg = m.mem_arg(arg).map_err(bad)?;
                b.put(&[I::LocalTee(at), I::I32AtomicLoad(arg), I::Drop, I::LocalGet(at), I::I32Const(arg.offset as u32 as i32), I::I32Add, I::LocalGet(kept[0]), I::Call(NOTIFY)]);
                return Ok(());
            }
            _ => {}
        }
        for l in kept { b.put(&[I::LocalGet(l)]); }
        m.instruction(op).map_err(bad)?.encode(&mut b.code);
        return Ok(());
    }
    match op {
        O::MemorySize { .. } => b.put(&[I::GlobalGet(size), I::I32Const(16), I::I32ShrU]),
        O::MemoryGrow { .. } => { let n = b.local(e::ValType::I32, 0); b.put(&[I::LocalSet(n), I::GlobalGet(m.host(2)), I::LocalGet(n), I::Call(GROW)]); }
        O::MemoryFill { .. } => { let [to, value, n] = b.three(); b.room(m, to, n); b.based(m, to); b.put(&[I::LocalGet(value), I::LocalGet(n), I::MemoryFill(0)]); }
        O::MemoryCopy { .. } => { let [to, from, n] = b.three(); b.room(m, to, n); b.room(m, from, n); b.based(m, to); b.based(m, from); b.put(&[I::LocalGet(n), I::MemoryCopy { src_mem: 0, dst_mem: 0 }]); }
        O::MemoryInit { data_index, .. } => { let [to, from, n] = b.three(); b.room(m, to, n); b.based(m, to); b.put(&[I::LocalGet(from), I::LocalGet(n), I::MemoryInit { mem: 0, data_index }]); }
        op => { m.instruction(op).map_err(bad)?.encode(&mut b.code); }
    }
    Ok(())
}

fn text(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() { match c { '"' | '\\' => { o.push('\\'); o.push(c); } c if (c as u32) < 32 || matches!(c, '\u{2028}' | '\u{2029}') => { let _ = write!(o, "\\u{:04x}", c as u32); } c => o.push(c) } }
    o.push('"');
    o
}
fn type_name(t: V) -> &'static str { match t { V::I32 => "i32", V::I64 => "i64", V::F32 => "f32", V::F64 => "f64", V::V128 => "v128", V::EXTERNREF => "externref", V::FUNCREF => "funcref", _ => "other" } }
fn names(types: &[V]) -> String { format!("[{}]", types.iter().map(|t| format!("\"{}\"", type_name(*t))).collect::<Vec<_>>().join(",")) }
fn limits(least: u64, most: Option<u64>) -> String { format!("\"minimum\":{least}{}", most.map(|m| format!(",\"maximum\":{m}")).unwrap_or_default()) }
fn describe(seen: &Seen, kind: ExternalKind, n: u32) -> Res<String> {
    let missing = || String::from("unknown item");
    Ok(match kind {
        ExternalKind::Func | ExternalKind::FuncExact => { let t = seen.of(n)?; format!("\"kind\":\"function\",\"index\":{n},\"parameters\":{},\"results\":{}", names(t.params()), names(t.results())) }
        ExternalKind::Global => { let g = seen.globals.get(n as usize).ok_or_else(missing)?; format!("\"kind\":\"global\",\"index\":{n},\"value\":\"{}\",\"mutable\":{}", type_name(g.content_type), g.mutable) }
        ExternalKind::Table => { let t = seen.tables.get(n as usize).ok_or_else(missing)?; format!("\"kind\":\"table\",\"index\":{n},\"element\":\"{}\",{}", type_name(V::Ref(t.element_type)), limits(t.initial, t.maximum)) }
        ExternalKind::Memory => { let (_, m) = seen.memory.ok_or_else(missing)?; format!("\"kind\":\"memory\",\"index\":{n},{},\"shared\":{}", limits(m.initial, m.maximum), m.shared) }
        ExternalKind::Tag => { let t = seen.tags.get(n as usize).and_then(|t| seen.types.get(*t as usize)?.as_ref()).ok_or_else(missing)?; format!("\"kind\":\"tag\",\"index\":{n},\"parameters\":{}", names(t.params())) }
    })
}

/// Whether it is a module that `embed` takes.
pub fn check(module: &[u8]) -> Res<()> {
    let features = (p::WasmFeatures::WASM3 - p::WasmFeatures::MEMORY64 - p::WasmFeatures::MULTI_MEMORY) | p::WasmFeatures::THREADS | p::WasmFeatures::LEGACY_EXCEPTIONS;
    p::Validator::new_with_features(features).validate_all(module).map(drop).map_err(|e| format!("{} @+{}", e.message(), e.offset()))
}

/// The rewritten module, and what it imports and exports, as JSON.
pub fn embed(module: &[u8]) -> Res<(Vec<u8>, String)> {
    check(module)?;
    let mut seen = Seen::default();
    let mut m = Move { globals_in: 0 };
    let (mut imports, mut exports, mut start) = (vec![], vec![], None);
    let (mut elements, mut tables_used) = (vec![], false);
    // The first time only what later parts need to know.
    for payload in p::Parser::new(0).parse_all(module) {
        match payload.map_err(bad)? {
            Payload::TypeSection(r) => for g in r { for t in g.map_err(bad)?.into_types() { seen.types.push(match t.composite_type.inner { p::CompositeInnerType::Func(f) => Some(f), _ => None }); } },
            Payload::ImportSection(r) => for i in r.into_imports() {
                let i = i.map_err(bad)?;
                let (kind, n) = match i.ty {
                    TypeRef::Func(t) | TypeRef::FuncExact(t) => { seen.funcs.push(t); (ExternalKind::Func, seen.funcs.len()) }
                    TypeRef::Global(g) => { seen.globals.push(g); (ExternalKind::Global, seen.globals.len()) }
                    TypeRef::Table(t) => { seen.tables.push(t); tables_used = true; (ExternalKind::Table, seen.tables.len()) }
                    TypeRef::Memory(t) => { seen.memory = Some((true, t)); (ExternalKind::Memory, 1) }
                    TypeRef::Tag(t) => { seen.tags.push(t.func_type_idx); (ExternalKind::Tag, seen.tags.len()) }
                };
                imports.push((i, kind, n as u32 - 1));
            },
            Payload::FunctionSection(r) => { seen.imported = seen.funcs.len() as u32; for t in r { seen.funcs.push(t.map_err(bad)?); } }
            Payload::TableSection(r) => for t in r { seen.tables.push(t.map_err(bad)?.ty); },
            Payload::MemorySection(r) => for t in r { seen.memory = Some((false, t.map_err(bad)?)); },
            Payload::TagSection(r) => for t in r { seen.tags.push(t.map_err(bad)?.func_type_idx); },
            Payload::GlobalSection(r) => for g in r { let g = g.map_err(bad)?; seen.globals.push(g.ty); if let Some(O::RefFunc { function_index }) = g.init_expr.get_operators_reader().into_iter().next().transpose().map_err(bad)? { elements.push(function_index); } },
            Payload::ExportSection(r) => for x in r { let x = x.map_err(bad)?; tables_used |= x.kind == ExternalKind::Table; exports.push(x); },
            Payload::StartSection { func, .. } => start = Some(func),
            Payload::ElementSection(r) => for s in r { match s.map_err(bad)?.items {
                p::ElementItems::Functions(r) => for f in r { elements.push(f.map_err(bad)?); },
                p::ElementItems::Expressions(_, r) => for x in r { for op in x.map_err(bad)?.get_operators_reader() { if let O::RefFunc { function_index } = op.map_err(bad)? { elements.push(function_index); } } },
            } },
            Payload::DataSection(r) => seen.datas = r.count(),
            _ => {}
        }
    }
    if seen.imported == 0 && imports.iter().any(|i| i.1 == ExternalKind::Func) { seen.imported = seen.funcs.len() as u32; }
    m.globals_in = imports.iter().filter(|i| i.1 == ExternalKind::Global).count() as u32;
    let least = seen.memory.map_or(0, |(_, t)| t.initial * PAGE);
    if least > MOST * PAGE { return Err("the memory is too large".into()); }

    let mut info = String::from("{\"imports\":[");
    for (n, (i, kind, at)) in imports.iter().enumerate() { let _ = write!(info, "{}{{\"module\":{},\"name\":{},{}}}", if n > 0 { "," } else { "" }, text(i.module), text(i.name), describe(&seen, *kind, *at)?); }
    info += "],\"exports\":[";
    for (n, x) in exports.iter().enumerate() { let _ = write!(info, "{}{{\"name\":{},{}}}", if n > 0 { "," } else { "" }, text(x.name), describe(&seen, x.kind, x.index)?); }
    info += "]";

    // Those that others can get hold of.
    let mut outside: Vec<u32> = exports.iter().filter(|x| x.kind == ExternalKind::Func).map(|x| x.index).chain(if tables_used { elements } else { vec![] }).collect();
    outside.sort_unstable(); outside.dedup();
    let mut callable = vec![];
    for f in &outside { if passes(seen.of(*f)?) { callable.push(*f); } }
    info += ",\"functions\":{";
    for (n, f) in outside.iter().enumerate() { let t = seen.of(*f)?; let _ = write!(info, "{}\"{f}\":[{},{},{}]", if n > 0 { "," } else { "" }, names(t.params()), names(t.results()), callable.contains(f) || callable.binary_search(f).is_ok()); }
    info += "}";
    if let Some((own, t)) = seen.memory { let _ = write!(info, ",\"memory\":{{\"imported\":{own},{}}}", limits(t.initial, t.maximum)); }

    let types = seen.types.len() as u32;
    let mut out = e::Module::new();
    let (mut own_types, mut into, mut funcs, mut code) = (e::TypeSection::new(), e::ImportSection::new(), e::FunctionSection::new(), e::CodeSection::new());
    let (mut globals, mut datas) = (e::GlobalSection::new(), e::DataSection::new());
    let (mut tables, mut tags, mut elems) = (e::TableSection::new(), e::TagSection::new(), e::ElementSection::new());
    let number = e::ValType::I32;
    // `Move` cannot be lent out while it is used, and only its numbers matter.
    let mut again = Move { ..m };

    // Memory that the module fills at its start is filled by `init`, which knows where.
    let mut init = Body::new(0);
    let mut bodies: Vec<Vec<u8>> = vec![];
    for f in 0..seen.imported { bodies.push(to_memory(&m, f, seen.of(f)?)?); }
    let (mut at, mut grows) = (seen.imported, false);
    for payload in p::Parser::new(0).parse_all(module) {
        match payload.map_err(bad)? {
            Payload::TypeSection(r) => m.parse_type_section(&mut own_types, r).map_err(bad)?,
            Payload::TableSection(r) => m.parse_table_section(&mut tables, r).map_err(bad)?,
            Payload::TagSection(r) => m.parse_tag_section(&mut tags, r).map_err(bad)?,
            Payload::GlobalSection(r) => {
                own(&mut globals, &m);
                m.parse_global_section(&mut globals, r).map_err(bad)?;
            }
            Payload::ElementSection(r) => m.parse_element_section(&mut elems, r).map_err(bad)?,
            Payload::CodeSectionEntry(f) => {
                let mut locals = vec![];
                let mut count = seen.of(at)?.params().len() as u32;
                for l in f.get_locals_reader().map_err(bad)? { let (n, t) = l.map_err(bad)?; count += n; locals.push((n, m.val_type(t).map_err(bad)?)); }
                let mut b = Body::new(count);
                let mut ops = f.get_operators_reader().map_err(bad)?;
                while !ops.eof() { let op = ops.read().map_err(bad)?; if ops.eof() { break; } grows |= matches!(op, O::MemoryGrow { .. } | O::MemoryAtomicWait32 { .. } | O::MemoryAtomicWait64 { .. }); rewrite(&mut again, &mut b, op, least)?; }
                bodies.push(b.finish(&locals));
                at += 1;
            }
            Payload::DataSection(r) => for (n, d) in r.into_iter().enumerate() {
                let d = d.map_err(bad)?;
                if let p::DataKind::Active { offset_expr, .. } = d.kind {
                    for op in offset_expr.get_operators_reader() { let op = op.map_err(bad)?; if !matches!(op, O::End) { m.instruction(op).map_err(bad)?.encode(&mut init.code); } }
                    init.put(&[I::I32Const(0), I::I32Const(d.data.len() as i32)]);
                    rewrite(&mut again, &mut init, O::MemoryInit { data_index: n as u32, mem: 0 }, least)?;
                    init.put(&[I::DataDrop(n as u32)]);
                }
                datas.passive(d.data.iter().copied());
            },
            _ => {}
        }
    }
    if globals.is_empty() { own(&mut globals, &m); }

    // Types of `HOST`, then `()`, `(i32)` and `(i32, i32)` without a result.
    let (outer, function) = (e::ValType::EXTERNREF, e::ValType::FUNCREF);
    for (from, to) in [(vec![number; 3], vec![number]), (vec![number; 2], vec![number]), (vec![], vec![]), (vec![number], vec![outer]), (vec![outer], vec![number]), (vec![number], vec![function]), (vec![function], vec![number]), (vec![number, number, number, e::ValType::I64, e::ValType::I64], vec![number]), (vec![number; 2], vec![number]), (vec![], vec![]), (vec![number], vec![]), (vec![number; 2], vec![])] { own_types.ty().function(from, to); }
    for (n, name) in HOST.iter().enumerate() { into.import("env", name, e::EntityType::Function(types + n as u32)); }
    into.import("env", "memory", e::MemoryType { minimum: 0, maximum: None, memory64: false, shared: false, page_size_log2: None });
    for (i, kind, n) in &imports {
        let (from, ty) = match (kind, i.ty) {
            (ExternalKind::Global, TypeRef::Global(g)) => ("g", e::EntityType::Global(m.global_type(g).map_err(bad)?)),
            (ExternalKind::Table, TypeRef::Table(t)) => ("t", e::EntityType::Table(m.table_type(t).map_err(bad)?)),
            (ExternalKind::Tag, TypeRef::Tag(t)) => ("e", e::EntityType::Tag(m.tag_type(t).map_err(bad)?)),
            _ => continue,
        };
        into.import(from, &n.to_string(), ty);
    }
    for name in GLOBALS { into.import("env", name, e::EntityType::Global(e::GlobalType { val_type: number, mutable: name == "sp", shared: false })); }

    for t in &seen.funcs { funcs.function(*t); }
    let mut giving = e::ExportSection::new();
    let mut next = HOSTS + seen.funcs.len() as u32;
    let mut add = |name: &str, ty: u32, body: Vec<u8>, bodies: &mut Vec<Vec<u8>>, giving: &mut e::ExportSection| { funcs.function(types + ty); bodies.push(body); giving.export(name, e::ExportKind::Func, next); next += 1; };
    if let Some(f) = start { init.put(&[I::Call(f + HOSTS)]); }
    add("init", HOSTS, init.finish(&[]), &mut bodies, &mut giving);
    let mut set = Body::new(2);
    set.put(&[I::LocalGet(0), I::GlobalSet(m.base()), I::LocalGet(1), I::GlobalSet(m.size())]);
    add("set", HOSTS + 2, set.finish(&[]), &mut bodies, &mut giving);
    for f in &callable { add(&format!("c{f}"), HOSTS + 1, from_memory(*f, seen.of(*f)?)?, &mut bodies, &mut giving); }
    for f in &outside { giving.export(&format!("f{f}"), e::ExportKind::Func, f + HOSTS); }
    let mut given: Vec<(ExternalKind, u32)> = exports.iter().filter(|x| !matches!(x.kind, ExternalKind::Func | ExternalKind::Memory)).map(|x| (x.kind, x.index)).collect();
    given.sort_unstable_by_key(|(k, n)| (*k as u8, *n)); given.dedup();
    for (kind, n) in given {
        match kind {
            ExternalKind::Global => giving.export(&format!("g{n}"), e::ExportKind::Global, m.global_index(n).map_err(bad)?),
            ExternalKind::Table => giving.export(&format!("t{n}"), e::ExportKind::Table, n),
            _ => giving.export(&format!("e{n}"), e::ExportKind::Tag, n),
        };
    }
    for b in &bodies { code.raw(b); }
    out.section(&own_types).section(&into).section(&funcs).section(&tables);
    if !tags.is_empty() { out.section(&tags); }
    out.section(&globals).section(&giving).section(&elems);
    if seen.datas > 0 { out.section(&e::DataCountSection { count: seen.datas }); }
    out.section(&code).section(&datas);
    let _ = write!(info, ",\"grows\":{grows}}}");
    Ok((out.finish(), info))
}
/// Where memory is and how large, which can change.
fn own(globals: &mut e::GlobalSection, m: &Move) { for n in 0..2 { globals.global(e::GlobalType { val_type: e::ValType::I32, mutable: true, shared: false }, &e::ConstExpr::global_get(m.host(n))); } }

/// The bytes of the custom sections of that name.
pub fn custom<'a>(module: &'a [u8], name: &str) -> Vec<&'a [u8]> {
    p::Parser::new(0).parse_all(module).filter_map(|x| match x { Ok(Payload::CustomSection(c)) if c.name() == name => Some(c.data()), _ => None }).collect()
}
