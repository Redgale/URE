//! Lets a program leave all its functions at `fork` and enter them again, once in each process (ADR 0058).
//!
//! WebAssembly shows nobody the calls that are open, so a program that is to go on from the same place in a new process has to write them
//! down itself. Binaryen's Asyncify does this for whole programs; it is not in URE, and it prepares nearly every function, as it takes
//! any call through a pointer for one that may lead anywhere. Here such a call leads to the functions of its type whose address is taken,
//! and only functions from which a call can reach `fork` change.
//!
//! In those, whatever waits on WebAssembly's stack while such a call runs is in variables. After the call, the function looks whether the
//! program is being left: then it writes its variables to memory, and returns. When it is entered again, it reads them, skips what it
//! has done, and makes the same call. Everything between two such calls is skipped at once. The interface is Asyncify's.
use crate::{Error, instead};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use wasm_encoder::{AbstractHeapType, BlockType, CodeSection, ConstExpr, ExportKind, ExportSection, Function, FunctionSection, GlobalSection, GlobalType, HeapType, Instruction as I, MemArg, RefType, TypeSection, ValType, reencode::{self, Reencode, utils}};
use wasmparser::{Catch, ElementItems, FuncToValidate, FuncType, FunctionBody, Operator, Parser, Payload, TypeRef, ValidPayload, Validator, ValidatorResources, WasmFeatures};

type Of = wasmparser::ValType;
fn plain(t: Of) -> Result<ValType, Error> { ValType::try_from(t).map_err(|_| "a type of value that is not known".into()) }

#[derive(Default)]
struct Facts {
    types: Vec<FuncType>, functions: Vec<u32>, tags: Vec<u32>, imported: u32, globals: u32, pointed: BTreeSet<u32>,
    fork: Option<u32>, stack_pointer: Option<u32>, /** Binaryen has been here. */ prepared: bool,
    /// Whom each function calls, and the types of its calls through pointers.
    calls: Vec<(BTreeSet<u32>, BTreeSet<u32>)>,
}
impl Facts {
    fn read(wasm: &[u8]) -> Result<Facts, Error> {
        let mut f = Facts::default();
        let refer = |e: wasmparser::ConstExpr, to: &mut BTreeSet<u32>| -> Result<(), Error> { for o in e.get_operators_reader() { if let Operator::RefFunc { function_index } = o? { to.insert(function_index); } } Ok(()) };
        for p in Parser::new(0).parse_all(wasm) {
            match p? {
                Payload::TypeSection(s) => for t in s.into_iter_err_on_gc_types() { f.types.push(t?); },
                Payload::ImportSection(s) => for i in s.into_imports() {
                    let i = i?;
                    match i.ty {
                        TypeRef::Func(t) => { if (i.module, i.name) == ("ure_v0", "fork") { f.fork = Some(f.imported); } f.functions.push(t); f.imported += 1; }
                        TypeRef::Global(_) => f.globals += 1,
                        TypeRef::Tag(t) => f.tags.push(t.func_type_idx),
                        _ => {}
                    }
                },
                Payload::FunctionSection(s) => { if f.fork.is_none() { return Ok(f); } for t in s { f.functions.push(t?); } }
                Payload::TagSection(s) => for t in s { f.tags.push(t?.func_type_idx); },
                Payload::GlobalSection(s) => for g in s { refer(g?.init_expr, &mut f.pointed)?; f.globals += 1; },
                Payload::ExportSection(s) => for e in s { let e = e?; match e.name { "__stack_pointer" => f.stack_pointer = Some(e.index), "asyncify_get_state" => f.prepared = true, _ => {} } },
                Payload::ElementSection(s) => for e in s { match e?.items {
                    ElementItems::Functions(l) => for x in l { f.pointed.insert(x?); },
                    ElementItems::Expressions(_, l) => for x in l { refer(x?, &mut f.pointed)?; },
                } },
                Payload::CodeSectionEntry(b) => {
                    let (mut direct, mut through) = (BTreeSet::new(), BTreeSet::new());
                    for o in b.get_operators_reader()? { match o? {
                        Operator::Call { function_index } | Operator::ReturnCall { function_index } => { direct.insert(function_index); }
                        Operator::CallIndirect { type_index, .. } | Operator::ReturnCallIndirect { type_index, .. } => { through.insert(type_index); }
                        Operator::RefFunc { function_index } => { f.pointed.insert(function_index); }
                        _ => {}
                    } }
                    f.calls.push((direct, through));
                }
                _ => {}
            }
        }
        Ok(f)
    }
    fn of(&self, f: u32) -> &FuncType { &self.types[self.functions[f as usize] as usize] }
    /// The functions from which a call can reach `fork`, and the types of calls through pointers that can.
    fn reaching(&self, fork: u32) -> Result<(BTreeSet<u32>, BTreeSet<u32>), Error> {
        // A call can find a function of another type too, which is then called as it is (program.rs).
        let signature = |t: &FuncType| -> Result<crate::Signature, Error> { Ok((t.params().iter().map(|t| plain(*t)).collect::<Result<_, _>>()?, t.results().iter().map(|t| plain(*t)).collect::<Result<_, _>>()?)) };
        let mut by_type: HashMap<crate::Signature, Vec<u32>> = HashMap::new();
        for f in &self.pointed { by_type.entry(signature(self.of(*f))?).or_default().push(*f); }
        let mut finds: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for t in self.calls.iter().flat_map(|c| &c.1) { if !finds.contains_key(t) {
            let s = signature(self.types.get(*t as usize).ok_or("a call has no type")?)?;
            finds.insert(*t, instead(&s.0, &s.1).into_iter().chain([s]).filter_map(|s| by_type.get(&s)).flatten().copied().collect());
        } }
        // Who is called, by function, the other way round.
        let (mut callers, mut askers, mut found_by): (HashMap<u32, Vec<u32>>, HashMap<u32, Vec<u32>>, HashMap<u32, Vec<u32>>) = Default::default();
        for (i, (direct, through)) in self.calls.iter().enumerate() {
            let me = self.imported + i as u32;
            for f in direct { callers.entry(*f).or_default().push(me); }
            for t in through { askers.entry(*t).or_default().push(me); }
        }
        for (t, fs) in &finds { for f in fs { found_by.entry(*f).or_default().push(*t); } }
        let (mut functions, mut types, mut next) = (BTreeSet::from([fork]), BTreeSet::new(), vec![fork]);
        while let Some(f) = next.pop() {
            let through = found_by.get(&f).into_iter().flatten().filter(|t| types.insert(**t)).flat_map(|t| askers.get(t).into_iter().flatten());
            for c in callers.get(&f).into_iter().flatten().chain(through) { if functions.insert(*c) { next.push(*c); } }
        }
        Ok((functions, types))
    }
}

/// Where control goes on: a block's end, a loop's beginning, or the end of the function.
#[derive(Clone, Copy, PartialEq)]
enum Kind { Block, Loop, If, Try, Body }
/// A block, or the function itself.
struct Frame { kind: Kind, from: usize, other: Option<usize>, to: usize, inside: Option<usize>, params: Vec<Of>, results: Vec<Of>, hot: bool }
/// What a value has to be when its block is left through a branch.
impl Frame { fn carried(&self) -> &[Of] { if self.kind == Kind::Loop { &self.params } else { &self.results } } }

fn goes_nowhere(o: &Operator) -> bool { matches!(o, Operator::Unreachable | Operator::Br { .. } | Operator::BrTable { .. } | Operator::Return | Operator::Throw { .. } | Operator::ThrowRef | Operator::Rethrow { .. } | Operator::ReturnCall { .. } | Operator::ReturnCallIndirect { .. } | Operator::ReturnCallRef { .. }) }
fn opens(o: &Operator) -> bool { matches!(o, Operator::Block { .. } | Operator::Loop { .. } | Operator::If { .. } | Operator::Try { .. } | Operator::TryTable { .. }) }
fn labels(o: &Operator) -> Result<Vec<u32>, Error> {
    Ok(match o {
        Operator::Br { relative_depth } | Operator::BrIf { relative_depth } | Operator::BrOnNull { relative_depth } | Operator::BrOnNonNull { relative_depth } => vec![*relative_depth],
        Operator::BrTable { targets } => targets.targets().chain([Ok(targets.default())]).collect::<Result<_, _>>()?,
        _ => vec![],
    })
}
fn label(c: &Catch) -> u32 { match c { Catch::One { label, .. } | Catch::OneRef { label, .. } | Catch::All { label } | Catch::AllRef { label } => *label } }

/// One function: its operators without those that nothing reaches, and their blocks.
struct Shape<'a> { ops: Vec<Operator<'a>>, /** Which of the function's operators each was. */ was: Vec<usize>, frames: Vec<Frame>, /** The block that each operator is in; for those that open or end one, that one. */ at: Vec<usize> }
impl<'a> Shape<'a> {
    fn read(all: Vec<Operator<'a>>, facts: &Facts, signature: &FuncType) -> Result<Shape<'a>, Error> {
        let mut s = Shape { ops: vec![], was: vec![], at: vec![], frames: vec![Frame { kind: Kind::Body, from: 0, other: None, to: 0, inside: None, params: vec![], results: signature.results().to_vec(), hot: false }] };
        let (mut open, mut dead) = (vec![0], None);
        for (i, o) in all.into_iter().enumerate() {
            if let Some(n) = &mut dead {
                if opens(&o) { *n += 1; continue; }
                if *n > 0 { if matches!(o, Operator::End | Operator::Delegate { .. }) { *n -= 1; } continue; }
                if !matches!(o, Operator::End | Operator::Else | Operator::Catch { .. } | Operator::CatchAll | Operator::Delegate { .. }) { continue; }
                dead = None;
            }
            let here = s.ops.len();
            let of = |t: wasmparser::BlockType| match t { wasmparser::BlockType::Empty => (vec![], vec![]), wasmparser::BlockType::Type(t) => (vec![], vec![t]), wasmparser::BlockType::FuncType(t) => { let f = &facts.types[t as usize]; (f.params().to_vec(), f.results().to_vec()) } };
            let begins = match &o { Operator::Block { blockty } => Some((Kind::Block, *blockty)), Operator::Loop { blockty } => Some((Kind::Loop, *blockty)), Operator::If { blockty } => Some((Kind::If, *blockty)), Operator::TryTable { try_table } => Some((Kind::Try, try_table.ty)), Operator::Try { .. } => return Err("it uses the older kind of exceptions".into()), _ => None };
            if let Some((kind, t)) = begins {
                let (params, results) = of(t);
                s.frames.push(Frame { kind, from: here, other: None, to: 0, inside: open.last().copied(), params, results, hot: false });
                open.push(s.frames.len() - 1);
            }
            let me = *open.last().ok_or("code after its end")?;
            if goes_nowhere(&o) { dead = Some(0); }
            match &o { Operator::Else => s.frames[me].other = Some(here), Operator::End => { s.frames[me].to = here; open.pop(); } _ => {} }
            s.at.push(me); s.ops.push(o); s.was.push(i);
        }
        Ok(s)
    }
    /// The block that a label means, seen from `frame`.
    fn target(&self, mut frame: usize, depth: u32) -> usize { for _ in 0..depth { frame = self.frames[frame].inside.unwrap_or(0); } frame }
    /// Which of these variables still matter after each operator, as bits.
    fn alive(&self, variables: &[u32]) -> Result<Vec<u64>, Error> {
        let bit = |v: &u32| variables.iter().position(|w| w == v).map_or(0, |i| 1u64 << i);
        let n = self.ops.len();
        let (mut before, mut after) = (vec![0u64; n + 1], vec![0u64; n]);
        loop {
            let mut changed = false;
            for i in (0..n).rev() {
                let (o, me) = (&self.ops[i], self.at[i]);
                let goes = |f: usize| if self.frames[f].kind == Kind::Loop { self.frames[f].from } else { self.frames[f].to };
                let mut then = if goes_nowhere(o) { 0 } else { before[i + 1] };
                for l in labels(o)? { then |= before[goes(self.target(me, l))]; }
                match o { Operator::Else => then = before[self.frames[me].to], Operator::If { .. } => then |= before[self.frames[me].other.map_or(self.frames[me].to, |e| e + 1)], _ => {} }
                // Anything may throw.
                let mut around = Some(me);
                while let Some(f) = around { if let Operator::TryTable { try_table } = &self.ops[self.frames[f].from] && self.frames[f].kind == Kind::Try { for c in &try_table.catches { then |= before[goes(self.target(self.frames[f].inside.unwrap_or(0), label(c)))]; } } around = self.frames[f].inside; }
                let first = match o { Operator::LocalSet { local_index } | Operator::LocalTee { local_index } => then & !bit(local_index), Operator::LocalGet { local_index } => then | bit(local_index), _ => then };
                if after[i] != then || before[i] != first { after[i] = then; before[i] = first; changed = true; }
            }
            if !changed { return Ok(after); }
        }
    }
}

/// Global variables and functions that the program gets.
#[derive(Clone, Copy)]
struct Own { state: u32, data: u32, unforkable: u32, stack_pointer: Option<u32>, first: u32 }
const LEAVING: i32 = 1;
const ENTERING: i32 = 2;

struct Pass { facts: Facts, arity: crate::spill::Facts, functions: BTreeSet<u32>, types: BTreeSet<u32>, own: Own, validate: std::vec::IntoIter<FuncToValidate<ValidatorResources>>, next: u32, /** Types for blocks that give several values. */ several: HashMap<Vec<ValType>, u32> }
type Failed = reencode::Error<String>;
/// The block that a `try_table` leaves to, and for each of its handlers the place, the block it means, and what is thrown to it.
type Handlers = (u32, Vec<(u32, usize, Vec<Of>)>);

impl Pass {
    fn hot_call(&self, o: &Operator) -> bool { match o { Operator::Call { function_index } => self.functions.contains(function_index), Operator::CallIndirect { type_index, .. } => self.types.contains(type_index), _ => false } }
    /// What a call takes, with the place in the table, and what it gives.
    fn call(&self, o: &Operator) -> (Vec<Of>, Vec<Of>) {
        match o {
            Operator::Call { function_index } => { let t = self.facts.of(*function_index); (t.params().to_vec(), t.results().to_vec()) }
            Operator::CallIndirect { type_index, .. } => { let t = &self.facts.types[*type_index as usize]; (t.params().iter().copied().chain([Of::I32]).collect(), t.results().to_vec()) }
            _ => (vec![], vec![]),
        }
    }
    fn function(&mut self, index: u32, body: &FunctionBody<'_>, validate: FuncToValidate<ValidatorResources>) -> Result<Function, Error> {
        let signature = self.facts.of(index).clone();
        let mut all = body.get_operators_reader()?.into_iter().collect::<Result<Vec<_>, _>>()?;
        // A call instead of a return is an ordinary one here, so that it can be left.
        let turned = all.iter().any(|o| matches!(o, Operator::ReturnCall { .. } | Operator::ReturnCallIndirect { .. }));
        if turned { all = all.into_iter().flat_map(|o| match o { Operator::ReturnCall { function_index } => vec![Operator::Call { function_index }, Operator::Return], Operator::ReturnCallIndirect { type_index, table_index } => vec![Operator::CallIndirect { type_index, table_index }, Operator::Return], o => vec![o] }).collect(); }
        let mut locals = signature.params().to_vec();
        for l in body.get_locals_reader()? { let (n, t) = l?; locals.extend(std::iter::repeat_n(t, n as usize)); }
        let mut shape = Shape::read(all.clone(), &self.facts, &signature)?;

        // Caught exceptions cannot go into another process.
        let references: Vec<u32> = (0..locals.len() as u32).filter(|l| matches!(locals[*l as usize], Of::Ref(_))).collect();
        if references.len() > 64 { return Err("a function has too many variables for references".into()); }
        let alive = if references.is_empty() { vec![0; shape.ops.len()] } else { shape.alive(&references)? };

        // What is on the stack before each operator: how much, and where it matters, what.
        let mut v = validate.into_validator(Default::default());
        for (i, t) in locals.iter().enumerate().skip(signature.params().len()) { v.define_locals(i, 1, *t)?; }
        let mut wanted: BTreeSet<usize> = BTreeSet::new();
        for (i, o) in shape.ops.iter().enumerate() { if self.hot_call(o) { wanted.insert(i); let mut f = Some(shape.at[i]); while let Some(x) = f { wanted.insert(shape.frames[x].from); f = shape.frames[x].inside; } } }
        let (mut heights, mut stacks, mut k) = (Vec::with_capacity(shape.ops.len()), HashMap::<usize, Vec<Of>>::new(), 0);
        for (i, o) in all.iter().enumerate() {
            if shape.was.get(k) == Some(&i) {
                let h = v.operand_stack_height();
                heights.push(h as usize);
                if wanted.contains(&k) { stacks.insert(k, (0..h as usize).rev().map(|d| v.get_operand_type(d).flatten().ok_or("a value has no type")).collect::<Result<_, _>>()?); }
                k += 1;
            }
            v.op(i, o)?;
        }
        // Which calls can be left, and so which blocks they are in.
        let mut hot = vec![false; shape.ops.len()];
        let mut held = vec![false; shape.ops.len()];
        for i in wanted.iter().copied().filter(|i| self.hot_call(&shape.ops[*i])) {
            let under = stacks[&i].len() - self.call(&shape.ops[i]).0.len();
            if alive[i] != 0 || stacks[&i][..under].iter().any(|t| matches!(t, Of::Ref(_))) { held[i] = true; continue; }
            hot[i] = true;
            let mut f = Some(shape.at[i]);
            while let Some(x) = f { if x != 0 { hot[shape.frames[x].from] = true; } shape.frames[x].hot = true; f = shape.frames[x].inside; }
        }
        for (i, h) in hot.iter().enumerate() { if *h && opens(&shape.ops[i]) && !shape.frames[shape.at[i]].params.is_empty() { return Err("a block takes values".into()); } }
        if held.contains(&true) && self.own.stack_pointer.is_none() { return Err("it does not export its stack pointer".into()); }

        shape.frames[0].hot = true;
        let mut w = Writer { pass: self, shape: &shape, heights, stacks, hot, held, out: vec![], level: 0, places: vec![0; shape.frames.len()], locals: locals.iter().map(|t| plain(*t)).collect::<Result<_, _>>()?, slots: HashMap::new(), results: HashMap::new(), conditions: HashMap::new(), unwind: 0, sites: 0, entering: 0, site: 0, handlers: HashMap::new() };
        w.entering = w.variable(ValType::I32); w.site = w.variable(ValType::I32);
        w.all()?;
        let code = w.frame()?;
        let mut f = Function::new_with_locals_types(w.locals.into_iter().skip(signature.params().len()));
        for i in &code { f.instruction(i); }
        Ok(f)
    }
}

/// Writes the new function.
struct Writer<'p, 's, 'a> {
    pass: &'p mut Pass, shape: &'s Shape<'a>, heights: Vec<usize>, stacks: HashMap<usize, Vec<Of>>, hot: Vec<bool>, held: Vec<bool>,
    out: Vec<I<'a>>, /** How many blocks are open in `out`, and at which each of the function's begins. */ level: u32, places: Vec<u32>,
    locals: Vec<ValType>, /** Where a value waits, by its height on the stack; what a block gives; what an `if` asks for. */ slots: HashMap<(usize, ValType), u32>, results: HashMap<(usize, usize), u32>, conditions: HashMap<usize, u32>,
    unwind: u32, sites: i32, entering: u32, site: u32, /** Handlers that stand around a `try_table` until it ends. */ handlers: HashMap<usize, Handlers>,
}
impl<'a> Writer<'_, '_, 'a> {
    fn variable(&mut self, t: ValType) -> u32 { self.locals.push(t); self.locals.len() as u32 - 1 }
    fn slot(&mut self, height: usize, t: Of) -> Result<u32, Error> { let t = plain(t)?; if let Some(s) = self.slots.get(&(height, t)) { return Ok(*s); } let s = self.variable(t); self.slots.insert((height, t), s); Ok(s) }
    fn result(&mut self, frame: usize, n: usize, t: Of) -> Result<u32, Error> { if let Some(s) = self.results.get(&(frame, n)) { return Ok(*s); } let s = self.variable(plain(t)?); self.results.insert((frame, n), s); Ok(s) }
    fn put(&mut self, i: I<'a>) { self.out.push(i); }
    fn open(&mut self, i: I<'a>) { self.out.push(i); self.level += 1; }
    fn end(&mut self) { self.out.push(I::End); self.level -= 1; }
    /// The label of the block that was opened when `level` became `place`.
    fn to(&self, place: u32) -> u32 { self.level - place }

    fn all(&mut self) -> Result<(), Error> {
        self.open(I::Block(BlockType::Empty)); self.unwind = self.level;
        self.open(I::Block(BlockType::Empty)); self.places[0] = self.level;
        self.sequence(0, self.shape.ops.len() - 1, 0, &[])?;
        self.end();
        for n in 0..self.shape.frames[0].results.len() { let r = self.result(0, n, self.shape.frames[0].results[n])?; self.put(I::LocalGet(r)); }
        self.put(I::Return);
        self.end();
        Ok(())
    }
    /// The operators from `from` up to the one that ends the block, `to`. `stack`: what is under them.
    fn sequence(&mut self, from: usize, to: usize, frame: usize, stack: &[Of]) -> Result<(), Error> {
        let (mut stack, mut start, mut i) = (stack.to_vec(), from, from);
        // What the block before has given is in its own variables until the next operators run.
        let mut arrived: Vec<(u32, u32)> = vec![];
        while i < to {
            let inner = if opens(&self.shape.ops[i]) { Some(self.shape.at[i]) } else { None };
            if !self.hot[i] { i = inner.map_or(i, |f| self.shape.frames[f].to) + 1; continue; }
            let before = self.stacks[&i].clone();
            match inner {
                None => {
                    let (takes, gives) = self.pass.call(&self.shape.ops[i]);
                    let under = before.len() - takes.len();
                    self.sites += 1;
                    let k = self.sites;
                    self.open(I::Block(BlockType::Empty)); let past = self.level;
                    self.open(I::Block(BlockType::Empty)); let go = self.level;
                    self.put(I::LocalGet(self.entering)); self.open(I::If(BlockType::Empty));
                    self.put(I::LocalGet(self.site)); self.put(I::I32Const(k)); self.put(I::I32Eq); self.put(I::BrIf(self.to(go))); self.put(I::Br(self.to(past)));
                    self.end();
                    self.cold(start, i, &stack, &before, &mut arrived)?;
                    self.end();
                    self.put(I::I32Const(k)); self.put(I::LocalSet(self.site));
                    for (n, t) in takes.iter().enumerate() { let s = self.slot(under + n, *t)?; self.put(I::LocalGet(s)); }
                    let call = self.translate(i)?; self.put(call);
                    self.put(I::I32Const(0)); self.put(I::LocalSet(self.entering));
                    self.put(I::GlobalGet(self.pass.own.state)); self.put(I::BrIf(self.to(self.unwind)));
                    // Only now: when the program is left, what the call takes has to stay in these places.
                    for (n, t) in gives.iter().enumerate().rev() { let s = self.slot(under + n, *t)?; self.put(I::LocalSet(s)); }
                    self.end();
                    stack = [&before[..under], &gives].concat(); i += 1;
                }
                Some(f) => {
                    let (kind, end, other) = (self.shape.frames[f].kind, self.shape.frames[f].to, self.shape.frames[f].other);
                    let mut under = before.clone();
                    self.skipping(|w| {
                        w.cold(start, i, &stack, &before, &mut arrived)?;
                        if kind == Kind::If { let (from, c) = (w.slot(before.len() - 1, Of::I32)?, w.condition(f)); w.put(I::LocalGet(from)); w.put(I::LocalSet(c)); }
                        Ok(())
                    })?;
                    if kind == Kind::If { under.pop(); }
                    match kind {
                        Kind::If => {
                            let c = self.condition(f); self.put(I::LocalGet(c));
                            self.open(I::If(BlockType::Empty)); self.places[f] = self.level;
                            self.sequence(i + 1, other.unwrap_or(end), f, &under)?;
                            if let Some(e) = other { self.put(I::Else); self.sequence(e + 1, end, f, &under)?; }
                            self.end();
                        }
                        Kind::Try => { self.guard(i, f)?; self.sequence(i + 1, end, f, &under)?; self.guarded(f)?; }
                        _ => {
                            self.open(if kind == Kind::Loop { I::Loop(BlockType::Empty) } else { I::Block(BlockType::Empty) }); self.places[f] = self.level;
                            self.sequence(i + 1, end, f, &under)?;
                            self.end();
                        }
                    }
                    let results = self.shape.frames[f].results.clone();
                    for (n, t) in results.iter().enumerate() { let pair = (self.result(f, n, *t)?, self.slot(under.len() + n, *t)?); arrived.push(pair); }
                    stack = [under, results].concat(); i = end + 1;
                }
            }
            start = i;
        }
        // The rest, and what the block gives.
        let gives = self.shape.frames[frame].results.clone();
        let reached = to == from || !goes_nowhere(&self.shape.ops[to - 1]);
        if start == to && arrived.is_empty() && (gives.is_empty() || !reached) { return Ok(()); }
        self.skipping(|w| {
            let base = stack.len();
            let after = if reached { w.heights[to] } else { 0 };
            let mut low = w.lowest(start, to, base)?;
            if reached { low = low.min(after - gives.len()); }
            w.load(&stack, low, &mut arrived)?;
            w.copy(start, to)?;
            if reached { for (n, t) in gives.iter().enumerate().rev() { let r = w.result(frame, n, *t)?; w.put(I::LocalSet(r)); } for _ in low..after - gives.len() { w.put(I::Drop); } }
            Ok(())
        })
    }
    fn condition(&mut self, f: usize) -> u32 { if let Some(c) = self.conditions.get(&f) { return *c; } let c = self.variable(ValType::I32); self.conditions.insert(f, c); c }
    /// Something that is not done while the function is entered again.
    fn skipping(&mut self, what: impl FnOnce(&mut Self) -> Result<(), Error>) -> Result<(), Error> {
        self.open(I::Block(BlockType::Empty)); self.put(I::LocalGet(self.entering)); self.put(I::BrIf(0));
        what(self)?;
        self.end();
        Ok(())
    }
    /// Begins a `try_table`. Its handlers get what was thrown on the stack, and take it to where the block that they mean looks for it.
    fn guard(&mut self, i: usize, f: usize) -> Result<(), Error> {
        let Operator::TryTable { try_table } = &self.shape.ops[i] else { return Err("not a try_table".into()) };
        let outside = self.shape.frames[f].inside.unwrap_or(0);
        // One that can be left gives its results in variables.
        let gives = if self.hot[i] { vec![] } else { self.shape.frames[f].results.clone() };
        if !self.shape.frames[f].params.is_empty() { return Err("a try_table takes values".into()); }
        let t = self.typed(&gives)?;
        self.open(I::Block(t)); let done = self.level;
        let mut handlers = vec![];
        for c in try_table.catches.iter().rev() {
            let of = |tag: u32| self.pass.facts.types[self.pass.facts.tags[tag as usize] as usize].params().to_vec();
            let exception = || vec![Of::Ref(wasmparser::RefType::EXNREF)];
            let values = match c { Catch::One { tag, .. } => of(*tag), Catch::OneRef { tag, .. } => [of(*tag), exception()].concat(), Catch::All { .. } => vec![], Catch::AllRef { .. } => exception() };
            let t = self.typed(&values)?;
            self.open(I::Block(t)); handlers.push((self.level, self.shape.target(outside, label(c)), values));
        }
        let catches = try_table.catches.iter().zip(handlers.iter().rev()).map(|(c, (place, ..))| { let label = self.to(*place); match c {
            Catch::One { tag, .. } => wasm_encoder::Catch::One { tag: *tag, label }, Catch::OneRef { tag, .. } => wasm_encoder::Catch::OneRef { tag: *tag, label },
            Catch::All { .. } => wasm_encoder::Catch::All { label }, Catch::AllRef { .. } => wasm_encoder::Catch::AllRef { label },
        } }).collect::<Vec<_>>();
        self.open(I::TryTable(t, catches.into())); self.places[f] = self.level;
        self.handlers.insert(f, (done, handlers));
        Ok(())
    }
    fn guarded(&mut self, f: usize) -> Result<(), Error> {
        let Some((done, handlers)) = self.handlers.remove(&f) else { return Ok(()) };
        self.end();
        self.put(I::Br(self.to(done)));
        for (_, target, values) in handlers.into_iter().rev() {
            self.end();
            // The call by which the function was entered again may have thrown this.
            self.put(I::I32Const(0)); self.put(I::LocalSet(self.entering));
            if self.shape.frames[target].hot { for (n, t) in values.iter().enumerate().rev() { let r = self.result(target, n, *t)?; self.put(I::LocalSet(r)); } }
            self.put(I::Br(self.to(self.places[target])));
        }
        self.end();
        Ok(())
    }
    fn typed(&mut self, values: &[Of]) -> Result<BlockType, Error> { let l = values.iter().map(|t| plain(*t)).collect::<Result<Vec<_>, _>>()?; Ok(match &l[..] { [] => BlockType::Empty, [t] => BlockType::Result(*t), l => BlockType::FunctionType(*self.pass.several.get(l).ok_or("a type is missing")?) }) }
    /// How far down the stack these operators reach.
    fn lowest(&self, from: usize, to: usize, base: usize) -> Result<usize, Error> {
        let mut low = base;
        for i in from..to { low = low.min(self.heights[i].saturating_sub(self.takes(i)?)); }
        Ok(low)
    }
    fn takes(&self, i: usize) -> Result<usize, Error> {
        let (o, me) = (&self.shape.ops[i], self.shape.at[i]);
        let carried = |l: u32| self.shape.frames[self.shape.target(me, l)].carried().len();
        Ok(match o {
            Operator::End | Operator::Else => 0,
            Operator::Block { .. } | Operator::Loop { .. } | Operator::TryTable { .. } => self.shape.frames[me].params.len(),
            Operator::If { .. } => self.shape.frames[me].params.len() + 1,
            Operator::Br { relative_depth } => carried(*relative_depth),
            Operator::BrIf { relative_depth } => carried(*relative_depth) + 1,
            Operator::BrTable { targets } => carried(targets.default()) + 1,
            Operator::Return => self.shape.frames[0].results.len(),
            Operator::BrOnNull { .. } | Operator::BrOnNonNull { .. } | Operator::BrOnCast { .. } | Operator::BrOnCastFail { .. } => return Err("a branch looks at a reference".into()),
            Operator::Unreachable => 0,
            o => o.operator_arity(&self.pass.arity).ok_or("an instruction is not known")?.0 as usize,
        })
    }
    fn load(&mut self, stack: &[Of], low: usize, arrived: &mut Vec<(u32, u32)>) -> Result<(), Error> {
        for (from, to) in std::mem::take(arrived) { self.put(I::LocalGet(from)); self.put(I::LocalSet(to)); }
        for (h, t) in stack.iter().enumerate().skip(low) { let s = self.slot(h, *t)?; self.put(I::LocalGet(s)); }
        Ok(())
    }
    /// Operators between two calls that can be left. `stack`: what waits before them; `after`: what does then.
    fn cold(&mut self, from: usize, to: usize, stack: &[Of], after: &[Of], arrived: &mut Vec<(u32, u32)>) -> Result<(), Error> {
        let low = self.lowest(from, to, stack.len())?;
        self.load(stack, low, arrived)?;
        self.copy(from, to)?;
        for (h, t) in after.iter().enumerate().skip(low).rev() { let s = self.slot(h, *t)?; self.put(I::LocalSet(s)); }
        Ok(())
    }
    fn translate(&mut self, i: usize) -> Result<I<'a>, Error> { Reencode::instruction(&mut reencode::RoundtripReencoder, self.shape.ops[i].clone()).map_err(|e| e.to_string().into()) }
    fn copy(&mut self, from: usize, to: usize) -> Result<(), Error> {
        for i in from..to {
            let me = self.shape.at[i];
            // A label's block, how to get there, and what it wants to have in variables because it can be left.
            let there = |w: &Self, l: u32| { let t = w.shape.target(me, l); (t, w.to(w.places[t]), if w.shape.frames[t].hot { w.shape.frames[t].carried().to_vec() } else { vec![] }) };
            match &self.shape.ops[i] {
                Operator::TryTable { .. } => self.guard(i, me)?,
                o if opens(o) => { let new = self.translate(i)?; self.open(new); self.places[me] = self.level; }
                Operator::End if self.shape.frames[me].kind == Kind::Try => self.guarded(me)?,
                Operator::End => self.end(),
                Operator::Br { relative_depth } => {
                    let (t, label, values) = there(self, *relative_depth);
                    for (n, v) in values.iter().enumerate().rev() { let r = self.result(t, n, *v)?; self.put(I::LocalSet(r)); }
                    self.put(I::Br(label));
                }
                Operator::BrIf { relative_depth } => {
                    let (t, label, values) = there(self, *relative_depth);
                    if !values.is_empty() {
                        // They stay on the stack if the branch is not taken.
                        let c = self.condition(usize::MAX); self.put(I::LocalSet(c));
                        for (n, v) in values.iter().enumerate().rev() { let r = self.result(t, n, *v)?; self.put(I::LocalSet(r)); }
                        for (n, v) in values.iter().enumerate() { let r = self.result(t, n, *v)?; self.put(I::LocalGet(r)); }
                        self.put(I::LocalGet(c));
                    }
                    self.put(I::BrIf(label));
                }
                Operator::BrTable { targets } => {
                    let all = targets.targets().collect::<Result<Vec<_>, _>>()?;
                    let to: Vec<_> = all.iter().chain([&targets.default()]).map(|l| there(self, *l)).collect();
                    if to.iter().any(|(_, _, v)| !v.is_empty()) {
                        let c = self.condition(usize::MAX); self.put(I::LocalSet(c));
                        // Blocks that can be left look in variables, and others on the stack: both get the values.
                        let values = self.shape.frames[to[0].0].carried().to_vec();
                        let hold: Vec<u32> = values.iter().map(|v| Ok(self.variable(plain(*v)?))).collect::<Result<_, Error>>()?;
                        for h in hold.iter().rev() { self.put(I::LocalSet(*h)); }
                        for (t, _, v) in &to { for (n, v) in v.iter().enumerate() { let r = self.result(*t, n, *v)?; self.put(I::LocalGet(hold[n])); self.put(I::LocalSet(r)); } }
                        if to.iter().any(|(_, _, v)| v.is_empty()) { return Err("a table of branches carries values to different places".into()); }
                        self.put(I::LocalGet(c));
                    }
                    let mut l: Vec<u32> = to.iter().map(|(_, l, _)| *l).collect(); let last = l.pop().unwrap_or(0);
                    self.put(I::BrTable(l.into(), last));
                }
                _ if self.held[i] => {
                    // While this runs, `fork` lets the child borrow the memory instead. The stack tells whether it does: whoever is called has a place below this one.
                    let (was, own) = (self.condition(usize::MAX - 1), self.pass.own);
                    self.put(I::GlobalGet(own.unforkable)); self.put(I::LocalSet(was));
                    self.put(I::GlobalGet(own.stack_pointer.unwrap_or(0))); self.put(I::GlobalSet(own.unforkable));
                    let call = self.translate(i)?; self.put(call);
                    self.put(I::LocalGet(was)); self.put(I::GlobalSet(own.unforkable));
                }
                _ => { let new = self.translate(i)?; self.put(new); }
            }
        }
        Ok(())
    }
    /// The function's beginning and end around what was written: reading and writing its variables.
    fn frame(&mut self) -> Result<Vec<I<'a>>, Error> {
        let own = self.pass.own;
        let at = self.variable(ValType::I32);
        // What only carries a value from one place to the next is not needed again.
        let passing: BTreeSet<u32> = self.results.values().copied().chain(self.conditions.iter().filter(|(k, _)| **k >= usize::MAX - 1).map(|(_, v)| *v)).chain([self.entering, at]).collect();
        let mut size = 0u64;
        let kept: Vec<(u32, ValType, u64)> = self.locals.iter().enumerate().filter(|(i, t)| !passing.contains(&(*i as u32)) && !matches!(t, ValType::Ref(_))).map(|(i, t)| { let from = size; size += match t { ValType::I64 | ValType::F64 => 8, ValType::V128 => 16, _ => 4 }; (i as u32, *t, from) }).collect();
        let m = |offset: u64| MemArg { offset, align: 2, memory_index: 0 };
        let mut o = vec![I::GlobalGet(own.state), I::If(BlockType::Empty), I::GlobalGet(own.data), I::GlobalGet(own.data), I::I32Load(m(0)), I::I32Const(size as i32), I::I32Sub, I::LocalTee(at), I::I32Store(m(0))];
        for (v, t, from) in &kept { o.push(I::LocalGet(at)); o.push(match t { ValType::I32 => I::I32Load(m(*from)), ValType::I64 => I::I64Load(m(*from)), ValType::F32 => I::F32Load(m(*from)), ValType::F64 => I::F64Load(m(*from)), _ => I::V128Load(m(*from)) }); o.push(I::LocalSet(*v)); }
        o.extend([I::I32Const(1), I::LocalSet(self.entering), I::End]);
        o.append(&mut self.out);
        o.extend([I::GlobalGet(own.data), I::I32Load(m(0)), I::LocalTee(at), I::I32Const(size as i32), I::I32Add, I::GlobalGet(own.data), I::I32Load(m(4)), I::I32GtU, I::If(BlockType::Empty), I::Unreachable, I::End]);
        for (v, t, from) in &kept { o.extend([I::LocalGet(at), I::LocalGet(*v)]); o.push(match t { ValType::I32 => I::I32Store(m(*from)), ValType::I64 => I::I64Store(m(*from)), ValType::F32 => I::F32Store(m(*from)), ValType::F64 => I::F64Store(m(*from)), _ => I::V128Store(m(*from)) }); }
        o.extend([I::GlobalGet(own.data), I::LocalGet(at), I::I32Const(size as i32), I::I32Add, I::I32Store(m(0))]);
        for t in self.shape.frames[0].results.clone() { o.push(match plain(t)? { ValType::I32 => I::I32Const(0), ValType::I64 => I::I64Const(0), ValType::F32 => I::F32Const(0f32.into()), ValType::F64 => I::F64Const(0f64.into()), ValType::V128 => I::V128Const(0), ValType::Ref(r) => I::RefNull(r.heap_type) }); }
        o.push(I::End);
        Ok(o)
    }
}

impl Reencode for Pass {
    type Error = String;
    fn parse_type_section(&mut self, types: &mut TypeSection, section: wasmparser::TypeSectionReader<'_>) -> Result<(), Failed> {
        utils::parse_type_section(self, types, section)?;
        types.ty().function([], []); types.ty().function([ValType::I32], []); types.ty().function([], [ValType::I32]);
        let mut all: Vec<_> = self.several.iter().collect(); all.sort_by_key(|(_, i)| **i);
        for (l, _) in all { types.ty().function([], l.iter().copied()); }
        Ok(())
    }
    fn parse_function_section(&mut self, functions: &mut FunctionSection, section: wasmparser::FunctionSectionReader<'_>) -> Result<(), Failed> {
        utils::parse_function_section(self, functions, section)?;
        let t = self.facts.types.len() as u32;
        for (_, takes, _) in INTERFACE { functions.function(t + takes); }
        Ok(())
    }
    fn parse_global_section(&mut self, globals: &mut GlobalSection, section: wasmparser::GlobalSectionReader<'_>) -> Result<(), Failed> {
        utils::parse_global_section(self, globals, section)?;
        for _ in 0..3 { globals.global(GlobalType { val_type: ValType::I32, mutable: true, shared: false }, &ConstExpr::i32_const(0)); }
        Ok(())
    }
    fn parse_export_section(&mut self, exports: &mut ExportSection, section: wasmparser::ExportSectionReader<'_>) -> Result<(), Failed> {
        utils::parse_export_section(self, exports, section)?;
        for (i, (name, ..)) in INTERFACE.iter().enumerate() { exports.export(name, ExportKind::Func, self.own.first + i as u32); }
        exports.export("__ure_unforkable", ExportKind::Global, self.own.unforkable);
        Ok(())
    }
    fn parse_code_section(&mut self, code: &mut CodeSection, section: wasmparser::CodeSectionReader<'_>) -> Result<(), Failed> {
        utils::parse_code_section(self, code, section)?;
        for (_, takes, to) in INTERFACE {
            let mut f = Function::new([]);
            if takes == 1 { f.instruction(&I::LocalGet(0)); f.instruction(&I::GlobalSet(self.own.data)); }
            match to { Some(to) => { f.instruction(&I::I32Const(to)); f.instruction(&I::GlobalSet(self.own.state)); } None => { f.instruction(&I::GlobalGet(self.own.state)); } }
            f.instruction(&I::End);
            code.function(&f);
        }
        Ok(())
    }
    fn parse_function_body(&mut self, code: &mut CodeSection, body: FunctionBody<'_>) -> Result<(), Failed> {
        let index = self.next;
        self.next += 1;
        let validate = self.validate.next().ok_or_else(|| Failed::UserError("a function is missing".into()))?;
        if !self.functions.contains(&index) { return utils::parse_function_body(self, code, body); }
        let f = self.function(index, &body, validate).map_err(|e| Failed::UserError(format!("function {index}: {e}")))?;
        code.function(&f);
        Ok(())
    }
}
/// What the runtime calls (prelude.js): the name, which of three types, and the state that it sets.
const INTERFACE: [(&str, u32, Option<i32>); 5] = [("asyncify_start_unwind", 1, Some(LEAVING)), ("asyncify_stop_unwind", 0, Some(0)), ("asyncify_start_rewind", 1, Some(ENTERING)), ("asyncify_stop_rewind", 0, Some(0)), ("asyncify_get_state", 2, None)];

/// The program, or the same bytes if it does not import `ure_v0.fork` or is prepared already.
pub fn forkable(wasm: &[u8]) -> Result<Vec<u8>, Error> {
    let facts = Facts::read(wasm)?;
    let Some(fork) = facts.fork.filter(|_| !facts.prepared) else { return Ok(wasm.to_vec()) };
    let (functions, types) = facts.reaching(fork)?;
    let (mut validator, mut validate) = (Validator::new_with_features(WasmFeatures::all()), vec![]);
    for p in Parser::new(0).parse_all(wasm) { if let ValidPayload::Func(f, _) = validator.payload(&p?)? { validate.push(f); } }
    // Handlers get everything that a tag carries, and perhaps the exception itself.
    let (mut several, exception) = (HashMap::new(), ValType::Ref(RefType { nullable: true, heap_type: HeapType::Abstract { shared: false, ty: AbstractHeapType::Exn } }));
    for t in &facts.tags {
        let values = facts.types[*t as usize].params().iter().map(|t| plain(*t)).collect::<Result<Vec<_>, _>>()?;
        for l in [values.clone(), [values, vec![exception]].concat()] { let n = facts.types.len() + 3 + several.len(); if l.len() > 1 { several.entry(l).or_insert(n as u32); } }
    }
    let (g, first) = (facts.globals, facts.functions.len() as u32);
    let mut pass = Pass { arity: crate::spill::Facts::read(wasm)?, functions, types, own: Own { state: g, data: g + 1, unforkable: g + 2, stack_pointer: facts.stack_pointer, first }, validate: validate.into_iter(), next: facts.imported, several, facts };
    let mut module = wasm_encoder::Module::new();
    pass.parse_core_module(&mut module, Parser::new(0), wasm).map_err(|e| e.to_string())?;
    Ok(module.finish())
}
