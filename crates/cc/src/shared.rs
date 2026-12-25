//! Programs that are linked with shared libraries by name (ADR 0057). The linker knows such programs only as position-independent code,
//! which nobody asks a compiler for who writes a program. So it gets, in place of the libraries, a list of their functions, which the
//! program then imports, and room for copies of their variables, as linkers for Linux make ("copy relocations"). What the program
//! needs when it starts stands in two sections of the file: the libraries' names, and a module through which its calls reach them.
use std::collections::BTreeMap;
use wasm_encoder::{CodeSection, CustomSection, ExportKind, ExportSection, Function, FunctionSection, Module, RefType, TableSection, TableType, TypeSection, reencode::{Reencode, RoundtripReencoder}};
use wasmparser::{BinaryReader, Dylink0Subsection, ExternalKind, KnownCustom, Name, Operator, Parser, Payload, SymbolFlags, TypeRef};

/// Names the libraries, then the folders to look in: each a number and as many strings.
pub const NEEDED: &str = "ure.needed";
/// The module of calls. It exports its table as `table`, and one function for each entry, under the name of what goes there.
pub const CALLS: &str = "ure.calls";
/// The program exports the place of each variable that it has a copy of a second time, as this, the size, a dot, and its name.
pub const COPY: &str = "__ure_copy.";

pub struct Library { pub name: String, functions: Vec<String>, variables: Vec<Variable> }
/// All names of one place.
struct Variable { names: Vec<String>, size: u32 }
#[derive(Default)]
pub struct Shared { pub libraries: Vec<Library>, pub folders: Vec<String> }

impl Library {
    /// None: not a shared library for WebAssembly.
    pub fn read(wasm: &[u8], file: &str) -> Option<Library> {
        let (mut name, mut end, mut threads) = (None, None, vec![]);
        let (mut functions, mut places, mut globals, mut imported) = (vec![], BTreeMap::<u32, Vec<String>>::new(), vec![], 0);
        for p in Parser::new(0).parse_all(wasm) {
            match p.ok()? {
                Payload::CustomSection(c) => match c.as_known() {
                    KnownCustom::Dylink0(d) => for s in d { match s.ok()? {
                        Dylink0Subsection::MemInfo(m) => end = Some(m.memory_size),
                        Dylink0Subsection::ExportInfo(e) => threads.extend(e.into_iter().filter(|e| e.flags.contains(SymbolFlags::TLS)).map(|e| e.name.to_string())),
                        _ => {}
                    } },
                    KnownCustom::Name(n) => for s in n { if let Ok(Name::Module { name: n, .. }) = s { name = Some(n.to_string()); } },
                    _ => {}
                },
                Payload::ImportSection(s) => for i in s.into_imports() { if matches!(i.ok()?.ty, TypeRef::Global(_)) { imported += 1; } },
                Payload::GlobalSection(s) => for g in s { globals.push(match g.ok()?.init_expr.get_operators_reader().read() { Ok(Operator::I32Const { value }) => Some(value as u32), _ => None }); },
                Payload::ExportSection(s) => for e in s {
                    let e = e.ok()?;
                    if e.name.starts_with("__wasm_") || e.name.starts_with("__tls_") { continue; }
                    match e.kind {
                        ExternalKind::Func => functions.push(e.name.to_string()),
                        ExternalKind::Global => if let Some(Some(at)) = (e.index as usize).checked_sub(imported).and_then(|i| globals.get(i)) { places.entry(*at).or_default().push(e.name.to_string()); },
                        _ => {}
                    }
                },
                _ => {}
            }
        }
        let end = end?;
        // Nothing says how long a variable is. It ends where the next one begins, at the latest.
        let starts: Vec<u32> = places.keys().copied().collect();
        let variables = places.into_iter().zip(starts.into_iter().skip(1).chain([end])).map(|((at, names), next)| Variable { names: names.into_iter().filter(|n| !threads.contains(n)).collect(), size: next.saturating_sub(at).max(1) }).filter(|v| !v.names.is_empty()).collect();
        let file = file.rsplit('/').next().unwrap_or(file);
        Some(Library { name: name.filter(|n| !n.is_empty() && !n.contains('/')).unwrap_or(file.into()), functions, variables })
    }
}

/// Takes the shared libraries out of a linker command that makes a program, and where it says they will be. As with linkers for Linux,
/// a folder's shared library comes before its archive of the same name.
pub fn take(l: &mut Vec<String>, read: &dyn Fn(&str) -> Option<Vec<u8>>, exists: &dyn Fn(&str) -> bool) -> (Shared, usize) {
    let (mut shared, mut first, mut dynamic) = (Shared::default(), None, !l.iter().any(|a| a == "-static" || a == "--static"));
    let mut folders = vec![];
    for (i, a) in l.iter().enumerate() { if a == "-L" { folders.extend(l.get(i + 1).cloned()); } else if let Some(d) = a.strip_prefix("-L") { folders.push(d.into()); } }
    let mut kept: Vec<String> = vec![];
    let mut words = std::mem::take(l).into_iter();
    while let Some(a) = words.next() {
        let rpath = ["-rpath", "--rpath", "-R"].iter().find_map(|o| a.strip_prefix(o)).and_then(|r| if r.is_empty() { words.next() } else { r.strip_prefix('=').map(String::from) });
        if let Some(r) = rpath { shared.folders.extend(r.split(':').filter(|f| !f.is_empty()).map(String::from)); continue; }
        match a.as_str() {
            "-Bstatic" | "-dn" | "-non_shared" => { dynamic = false; continue; }
            "-Bdynamic" | "-dy" | "-call_shared" => { dynamic = true; continue; }
            "-o" | "-L" | "-z" | "-m" | "-mllvm" => { kept.push(a); kept.extend(words.next()); continue; }
            _ => {}
        }
        let file = if let Some(name) = a.strip_prefix("-l") {
            let (so, archive) = match name.strip_prefix(':') { Some(n) => (n.to_string(), n.to_string()), None => (format!("lib{name}.so"), format!("lib{name}.a")) };
            let mut found = None;
            for d in folders.iter().filter(|_| dynamic) {
                let at = format!("{d}/{so}");
                if let Some(lib) = read(&at).and_then(|b| Library::read(&b, &at)) { found = Some(lib); break; }
                if exists(&format!("{d}/{archive}")) { break; }
            }
            found
        } else if !a.starts_with('-') && a.rsplit('/').next().is_some_and(|n| n.ends_with(".so") || n.contains(".so.")) { read(&a).and_then(|b| Library::read(&b, &a)) } else { None };
        match file {
            Some(lib) => { first.get_or_insert(kept.len()); if !shared.libraries.iter().any(|l| l.name == lib.name) { shared.libraries.push(lib); } }
            None => kept.push(a),
        }
    }
    *l = kept;
    (shared, first.unwrap_or(0))
}

fn leb(out: &mut Vec<u8>, mut v: usize) { loop { let b = (v & 127) as u8; v >>= 7; if v == 0 { out.push(b); return; } out.push(b | 128); } }
fn text(out: &mut Vec<u8>, s: &str) { leb(out, s.len()); out.extend(s.as_bytes()); }
fn part(out: &mut Vec<u8>, id: u8, body: &[u8]) { out.push(id); leb(out, body.len()); out.extend(body); }
/// An object file with a variable of zeros, exported.
fn room(v: &Variable) -> Vec<u8> {
    let mut o = b"\0asm\x01\0\0\0".to_vec();
    part(&mut o, 2, &[&[1, 3][..], b"env", &[15], b"__linear_memory", &[2, 0, 1]].concat());
    let mut data = vec![1, 0, 0x41, 0, 0x0b];
    leb(&mut data, v.size as usize); data.resize(data.len() + v.size as usize, 0);
    part(&mut o, 11, &data);
    let mut linking = vec![]; text(&mut linking, "linking"); linking.push(2);
    let mut segment = vec![1]; text(&mut segment, &format!(".bss.{}", v.names[0])); segment.extend([4, 0]);
    part(&mut linking, 5, &segment);
    let names: Vec<String> = v.names.iter().flat_map(|n| [n.clone(), format!("{COPY}{}.{n}", v.size)]).collect();
    let mut symbols = vec![]; leb(&mut symbols, names.len());
    // Data; exported.
    for n in &names { symbols.extend([1, 0x20]); text(&mut symbols, n); symbols.extend([0, 0]); leb(&mut symbols, v.size as usize); }
    part(&mut linking, 8, &symbols);
    part(&mut o, 0, &linking);
    o
}

impl Shared {
    pub fn is_empty(&self) -> bool { self.libraries.is_empty() }
    /// What the linker reads for the functions.
    pub fn functions(&self) -> String { let mut all: Vec<&str> = self.libraries.iter().flat_map(|l| &l.functions).map(String::as_str).collect(); all.sort_unstable(); all.dedup(); format!("#STUB\n{}\n", all.join("\n")) }
    /// An archive, of which the linker takes what the program uses and does not have itself.
    pub fn variables(&self) -> Vec<u8> {
        let all: Vec<&Variable> = self.libraries.iter().flat_map(|l| &l.variables).collect();
        let count: usize = all.iter().map(|v| v.names.len()).sum();
        let index = 4 + 4 * count + all.iter().flat_map(|v| &v.names).map(|n| n.len() + 1).sum::<usize>();
        let member = |out: &mut Vec<u8>, name: &str, body: &[u8]| { out.extend(format!("{name:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n", 0, 0, 0, 644, body.len()).bytes()); out.extend(body); if !body.len().is_multiple_of(2) { out.push(b'\n'); } };
        let (mut places, mut names, mut members) = (vec![], vec![], vec![]);
        let begin = 8 + 60 + index.next_multiple_of(2);
        for (i, v) in all.iter().enumerate() {
            for n in &v.names { places.extend(((begin + members.len()) as u32).to_be_bytes()); names.extend(n.bytes().chain([0])); }
            member(&mut members, &format!("{i}.o/"), &room(v));
        }
        let mut out = b"!<arch>\n".to_vec();
        member(&mut out, "/", &[&(count as u32).to_be_bytes()[..], &places, &names].concat());
        out.extend(members);
        out
    }
    /// Adds the two sections to the finished program.
    pub fn finish(&self, program: &[u8]) -> Result<Vec<u8>, casts::Error> {
        let mut list = vec![];
        for part in [self.libraries.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), self.folders.iter().map(String::as_str).collect()] { leb(&mut list, part.len()); for s in part { text(&mut list, s); } }
        let (mut types, mut calls) = (vec![], vec![]);
        for p in Parser::new(0).parse_all(program) {
            match p? {
                Payload::TypeSection(s) => for t in s.into_iter_err_on_gc_types() { types.push(t?); },
                Payload::ImportSection(s) => for i in s.into_imports() { let i = i?; if let TypeRef::Func(t) = i.ty && i.module == "env" { calls.push((i.name, t as usize)); } },
                Payload::FunctionSection(_) => break,
                _ => {}
            }
        }
        let calls = calls.into_iter().map(|(n, t)| Ok((n, types.get(t).ok_or("an import has no type")?))).collect::<Result<Vec<_>, casts::Error>>()?;
        let n = calls.len() as u32;
        let (mut ty, mut functions, mut tables, mut exports, mut code) = (TypeSection::new(), FunctionSection::new(), TableSection::new(), ExportSection::new(), CodeSection::new());
        tables.table(TableType { element_type: RefType::FUNCREF, minimum: n as u64, maximum: Some(n as u64), table64: false, shared: false });
        exports.export("table", ExportKind::Table, 0);
        for (i, (name, t)) in calls.iter().enumerate() {
            let i = i as u32;
            ty.ty().func_type(&RoundtripReencoder.func_type((*t).clone())?);
            functions.function(i); exports.export(name, ExportKind::Func, i);
            let mut f = Function::new([]);
            let mut ops = f.instructions();
            for p in 0..t.params().len() as u32 { ops.local_get(p); }
            ops.i32_const(i as i32).call_indirect(0, i).end();
            code.function(&f);
        }
        let mut module = Module::new();
        module.section(&ty).section(&functions).section(&tables).section(&exports).section(&code);
        let mut out = program.to_vec();
        for (name, data) in [(NEEDED, list), (CALLS, module.finish())] { wasm_encoder::Section::append_to(&CustomSection { name: name.into(), data: (&data).into() }, &mut out); }
        Ok(out)
    }
}
/// Reads what is not a module's own: a test's.
pub fn names(section: &[u8]) -> Option<(Vec<String>, Vec<String>)> {
    let mut r = BinaryReader::new(section, 0);
    let mut list = || { let n = r.read_var_u32().ok()?; (0..n).map(|_| r.read_string().ok().map(String::from)).collect::<Option<Vec<_>>>() };
    Some((list()?, list()?))
}
