//! For whole programs, whose functions are all known. Calls are changed where they are, so that everything else stays as it was,
//! with what debuggers know about it; and only those that can find a function of another type.
use crate::{Error, Signature, instead};
use std::{collections::{BTreeMap, BTreeSet}, ops::Range};
use wasm_encoder::{CodeSection, Encode, Function, FunctionSection, HeapType, Instruction, Module, RawSection, RefType, TypeSection, ValType};
use wasmparser::{ElementItems, Name, NameSectionReader, KnownCustom, Operator, Parser, Payload, TypeRef};

/// What the linker calls the traps that it puts where a function is called as if it had another type.
const MISMATCH: &str = "signature_mismatch:";

#[derive(Default)]
struct Program {
    types: Vec<Signature>,
    /// The type of each function, imported ones first.
    functions: Vec<u32>,
    imported: u32,
    /// Functions whose address is taken.
    pointed: BTreeSet<u32>,
    /// Calls through pointers: where, and which type and table.
    calls: Vec<(Range<usize>, u32, u32)>,
    bodies: Vec<Range<usize>>,
    names: BTreeMap<u32, String>,
}
fn value(t: wasmparser::ValType) -> Result<ValType, Error> { ValType::try_from(t).map_err(|_| "an unknown type".into()) }
fn read(wasm: &[u8]) -> Result<Program, Error> {
    let mut p = Program::default();
    let refer = |e: wasmparser::ConstExpr, to: &mut BTreeSet<u32>| -> Result<(), Error> { for o in e.get_operators_reader() { if let Operator::RefFunc { function_index } = o? { to.insert(function_index); } } Ok(()) };
    for part in Parser::new(0).parse_all(wasm) {
        match part? {
            Payload::TypeSection(s) => for f in s.into_iter_err_on_gc_types() {
                let f = f?;
                let list = |t: &[wasmparser::ValType]| t.iter().map(|t| value(*t)).collect::<Result<Vec<_>, _>>();
                p.types.push((list(f.params())?, list(f.results())?));
            },
            Payload::ImportSection(s) => for i in s.into_imports() { if let TypeRef::Func(t) = i?.ty { p.functions.push(t); p.imported += 1; } },
            Payload::FunctionSection(s) => for t in s { p.functions.push(t?); },
            Payload::GlobalSection(s) => for g in s { refer(g?.init_expr, &mut p.pointed)?; },
            Payload::ElementSection(s) => for e in s {
                match e?.items {
                    ElementItems::Functions(l) => for f in l { p.pointed.insert(f?); },
                    ElementItems::Expressions(_, l) => for x in l { refer(x?, &mut p.pointed)?; },
                }
            },
            Payload::CodeSectionEntry(body) => {
                p.bodies.push(body.range());
                let mut r = body.get_operators_reader()?;
                while !r.eof() {
                    let from = r.original_position();
                    match r.read()? {
                        Operator::CallIndirect { type_index, table_index } => p.calls.push((from..r.original_position(), type_index, table_index)),
                        Operator::RefFunc { function_index } => { p.pointed.insert(function_index); }
                        _ => {}
                    }
                }
            }
            Payload::CustomSection(s) => if let KnownCustom::Name(names) = s.as_known() { p.names = functions(names).unwrap_or_default(); },
            _ => {}
        }
    }
    Ok(p)
}
fn functions(names: NameSectionReader<'_>) -> Result<BTreeMap<u32, String>, Error> {
    let mut all = BTreeMap::new();
    for n in names { if let Name::Function(l) = n? { for n in l { let n = n?; all.insert(n.index, n.name.to_string()); } } }
    Ok(all)
}
impl Program {
    fn signature(&self, f: u32) -> &Signature { &self.types[self.functions[f as usize] as usize] }
    fn ty(&mut self, s: Signature) -> u32 {
        if let Some(i) = self.types.iter().position(|t| *t == s) { return i as u32; }
        self.types.push(s);
        self.types.len() as u32 - 1
    }
}

fn zero(v: ValType) -> Instruction<'static> { match v { ValType::I64 => Instruction::I64Const(0), ValType::F32 => Instruction::F32Const(0.0.into()), ValType::F64 => Instruction::F64Const(0.0.into()), _ => Instruction::I32Const(0) } }
/// The same functions with a whole number of the other size as their result.
fn converted((params, results): &Signature) -> Vec<Signature> {
    let other = match results[..] { [ValType::I32] => ValType::I64, [ValType::I64] => ValType::I32, _ => return vec![] };
    (0..=params.len()).rev().map(|n| (params[..n].to_vec(), vec![other])).collect()
}
/// The first of `given` that `wanted` asks for, and zeros for the rest.
fn arguments(out: &mut Function, given: &[ValType], wanted: &[ValType]) {
    for (i, w) in wanted.iter().enumerate() { if i < given.len() { out.instruction(&Instruction::LocalGet(i as u32)); } else { out.instruction(&zero(*w)); } }
}
fn result(out: &mut Function, given: &[ValType], wanted: &[ValType]) {
    match (given.first(), wanted.first()) {
        (Some(ValType::I64), Some(ValType::I32)) => { out.instruction(&Instruction::I32WrapI64); }
        (Some(ValType::I32), Some(ValType::I64)) => { out.instruction(&Instruction::I64ExtendI32U); }
        (Some(_), None) => { out.instruction(&Instruction::Drop); } (None, Some(v)) => { out.instruction(&zero(*v)); }
        _ => {}
    }
}
/// Calls what is in the table, whichever of these types it has.
fn caller(call: &Signature, ty: u32, table: u32, others: &[(u32, Signature)]) -> Function {
    let (params, results) = call;
    let (at, found) = (params.len() as u32, params.len() as u32 + 1);
    let concrete = |t: u32| RefType { nullable: false, heap_type: HeapType::Concrete(t) };
    let known = |i: usize| found + 1 + i as u32;
    let ways: Vec<(u32, &Signature)> = std::iter::once((ty, call)).chain(others.iter().map(|(t, s)| (*t, s))).collect();
    let mut out = Function::new_with_locals_types([ValType::Ref(RefType::FUNCREF)].into_iter().chain(ways.iter().map(|(t, _)| ValType::Ref(concrete(*t)))));
    out.instruction(&Instruction::LocalGet(at)).instruction(&Instruction::TableGet(table)).instruction(&Instruction::LocalSet(found));
    for (i, (t, (p, r))) in ways.iter().enumerate() {
        out.instruction(&Instruction::Block(wasm_encoder::BlockType::Result(ValType::Ref(RefType::FUNCREF)))).instruction(&Instruction::LocalGet(found))
            .instruction(&Instruction::BrOnCastFail { relative_depth: 0, from_ref_type: RefType::FUNCREF, to_ref_type: concrete(*t) }).instruction(&Instruction::LocalSet(known(i)));
        arguments(&mut out, params, p);
        out.instruction(&Instruction::LocalGet(known(i))).instruction(&Instruction::CallRef(*t));
        result(&mut out, r, results);
        out.instruction(&Instruction::Return).instruction(&Instruction::End).instruction(&Instruction::Drop);
    }
    // Nothing fits: as before.
    for i in 0..=at { out.instruction(&Instruction::LocalGet(i)); }
    out.instruction(&Instruction::CallIndirect { type_index: ty, table_index: table }).instruction(&Instruction::End);
    out
}
/// `call f` in this many bytes if they are enough. LEB128 may be longer than it needs to be, up to five bytes.
fn call(f: u32, bytes: usize) -> Vec<u8> {
    let long = leb(f).max(bytes.saturating_sub(1).min(5));
    let mut out = vec![0x10];
    for i in 0..long { out.push((f >> (7 * i)) as u8 & 0x7f | if i + 1 < long { 0x80 } else { 0 }); }
    if out.len() < bytes { out.resize(bytes, 0x01); }
    out
}

/// The program, with calls that are as forgiving as native ones. One that needs nothing comes back as it was.
pub fn forgive(wasm: &[u8]) -> Result<Vec<u8>, Error> { forgive_but(wasm, &|_| false) }
/// The same, except for the calls in the functions that `strict` names. They stay as fast as they were, and are for code that makes sure
/// itself which functions it calls, like the dispatch of an interpreter. The program needs its names for this.
pub fn forgive_but(wasm: &[u8], strict: &dyn Fn(&str) -> bool) -> Result<Vec<u8>, Error> { forgive_some(wasm, strict, false) }
/// The other way round: only calls in the functions that `loose` names are forgiving. They are for code that calls what others declared.
pub fn forgive_only(wasm: &[u8], loose: &dyn Fn(&str) -> bool) -> Result<Vec<u8>, Error> { forgive_some(wasm, loose, true) }
fn forgive_some(wasm: &[u8], named: &dyn Fn(&str) -> bool, change: bool) -> Result<Vec<u8>, Error> {
    let mut p = read(wasm)?;
    let those: Vec<Range<usize>> = p.names.iter().filter(|(_, n)| named(n)).filter_map(|(i, _)| p.bodies.get(i.checked_sub(p.imported)? as usize).cloned()).collect();
    p.calls.retain(|(at, ..)| those.iter().any(|f| f.contains(&at.start)) == change);
    let own = p.types.len();
    let present: BTreeSet<u32> = p.pointed.iter().map(|f| p.functions[*f as usize]).collect();
    // The functions that are added, by what they are for.
    let mut added: Vec<(u32, Function)> = vec![];
    let mut callers: BTreeMap<(u32, u32), Option<u32>> = BTreeMap::new();
    for (ty, table) in p.calls.iter().map(|c| (c.1, c.2)).collect::<BTreeSet<_>>() {
        let s = p.types[ty as usize].clone();
        let others: Vec<(u32, Signature)> = instead(&s.0, &s.1).into_iter().chain(converted(&s)).filter_map(|w| Some((*present.iter().find(|t| p.types[**t as usize] == w)?, w))).collect();
        if others.is_empty() { callers.insert((ty, table), None); continue; }
        let f = caller(&s, ty, table, &others);
        let t = p.ty(([&s.0[..], &[ValType::I32]].concat(), s.1));
        callers.insert((ty, table), Some((p.functions.len() + added.len()) as u32));
        added.push((t, f));
    }
    let mut changes: Vec<(Range<usize>, Vec<u8>)> = vec![];
    for (at, ty, table) in &p.calls {
        let Some(Some(f)) = callers.get(&(*ty, *table)) else { continue };
        changes.push((at.clone(), call(*f, at.len())));
    }
    // Functions that are called as if they had another type, by those who know no better.
    let by_name: BTreeMap<&str, u32> = p.names.iter().map(|(i, n)| (n.as_str(), *i)).collect();
    let mut bodies: BTreeMap<usize, Function> = BTreeMap::new();
    for (i, name) in &p.names {
        let (Some(real), Some(body)) = (name.strip_prefix(MISMATCH).and_then(|n| by_name.get(n)), i.checked_sub(p.imported)) else { continue };
        let (as_if, is) = (p.signature(*i), p.signature(*real));
        let common = as_if.0.len().min(is.0.len());
        if as_if.0[..common] != is.0[..common] || (as_if.1 != is.1 && !as_if.1.is_empty() && !is.1.is_empty() && !converted(as_if).iter().any(|w| w.1 == is.1)) { continue; }
        let mut f = Function::new([]);
        arguments(&mut f, &as_if.0, &is.0);
        f.instruction(&Instruction::Call(*real));
        result(&mut f, &is.1, &as_if.1);
        f.instruction(&Instruction::End);
        bodies.insert(body as usize, f);
    }
    if changes.is_empty() && bodies.is_empty() { return Ok(wasm.to_vec()); }

    let mut out = Module::new();
    // Where code is changes when a function gets longer, or their number does.
    let mut moved = !bodies.is_empty() || changes.iter().any(|(at, c)| at.len() != c.len());
    let mut later: Vec<(&str, &[u8])> = vec![];
    for part in Parser::new(0).parse_all(wasm) {
        let part = part?;
        match &part {
            Payload::TypeSection(s) => {
                let mut more = TypeSection::new();
                for (params, results) in &p.types[own..] { more.ty().function(params.iter().copied(), results.iter().copied()); }
                section(&mut out, 1, wasm, s.range(), s.count(), more.len(), &content(&more));
            }
            Payload::FunctionSection(s) => {
                let mut more = FunctionSection::new();
                for (t, _) in &added { more.function(*t); }
                section(&mut out, 3, wasm, s.range(), s.count(), more.len(), &content(&more));
            }
            Payload::CodeSectionStart { count, range, .. } => {
                let mut code = CodeSection::new();
                let mut changes = changes.iter().peekable();
                for (i, at) in p.bodies.iter().enumerate() {
                    if let Some(f) = bodies.get(&i) { code.function(f); continue; }
                    let (mut body, mut from) = (vec![], at.start);
                    while let Some((c, new)) = changes.next_if(|(c, _)| c.start < at.end) { body.extend(&wasm[from..c.start]); body.extend(new); from = c.end; }
                    body.extend(&wasm[from..at.end]);
                    code.raw(&body);
                }
                for (_, f) in &added { code.function(f); }
                let new = code.len();
                let bytes = content(&code);
                // The old count's length, and those of the bodies' sizes, which the linker may have written longer than needed.
                moved |= leb(*count) != leb(new) || range.start + leb(*count) + p.bodies.iter().map(|b| b.len() + leb(b.len() as u32)).sum::<usize>() != range.end;
                section(&mut out, 10, wasm, 0..0, 0, new, &bytes);
            }
            Payload::CodeSectionEntry(_) | Payload::Version { .. } | Payload::End(_) => {}
            Payload::CustomSection(s) if s.name().starts_with(".debug") => later.push((s.name(), s.data())),
            other => if let Some((id, range)) = other.as_section() { out.section(&RawSection { id, data: &wasm[range] }); }
        }
    }
    if !moved { for (name, data) in later { out.section(&wasm_encoder::CustomSection { name: name.into(), data: data.into() }); } }
    Ok(out.finish())
}
/// Without what debuggers know about functions and variables.
pub fn without_names(wasm: &[u8]) -> Result<Vec<u8>, Error> {
    let mut out = Module::new();
    for part in Parser::new(0).parse_all(wasm) {
        let part = part?;
        if matches!(&part, Payload::CustomSection(s) if s.name() == "name") { continue; }
        if let Some((id, range)) = part.as_section() { out.section(&RawSection { id, data: &wasm[range] }); }
    }
    Ok(out.finish())
}
fn leb(n: u32) -> usize { (1..5).find(|i| n >> (7 * i) == 0).unwrap_or(5) }
/// What a section has after its size and its count.
fn content(s: &dyn Encode) -> Vec<u8> {
    let mut all = vec![];
    s.encode(&mut all);
    for _ in 0..2 { let end = all.iter().position(|b| b & 0x80 == 0).map_or(0, |e| e + 1); all.drain(..end); }
    all
}
/// A section with what it had and more.
fn section(out: &mut Module, id: u8, wasm: &[u8], old: Range<usize>, had: u32, more: u32, new: &[u8]) {
    let mut data = vec![];
    (had + more).encode(&mut data);
    let rest = &wasm[old];
    data.extend(&rest[rest.iter().position(|b| b & 0x80 == 0).map_or(0, |e| e + 1)..]);
    data.extend(new);
    out.section(&RawSection { id, data: &data });
}
