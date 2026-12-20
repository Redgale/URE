//! The modules behind libffi (sdk/ffi/ffi.c), made when a program asks: WebAssembly can call a function only by a type fixed in
//! the code, so each type of call needs a function of its own. ffi.js puts that function in the program's table.
//!
//! A signature is a letter for each parameter, a colon, and one for the result: `i` i32, `j` i64, `f` f32, `d` f64, `v` none.
//! Values pass through memory in slots of 8 bytes.
//!
//! A call through a trampoline forgives a function whose type is not the call's, as native code and URE's libraries do
//! (crates/xtask/src/casts.rs, ADR 0027): GObject's signals call their handlers this way, and handlers often take fewer arguments.

#[derive(Clone, Copy, PartialEq)]
enum Ty { I32, I64, F32, F64 }
impl Ty {
    fn of(c: u8) -> Option<Ty> { Some(match c { b'i' => Ty::I32, b'j' => Ty::I64, b'f' => Ty::F32, b'd' => Ty::F64, _ => return None }) }
    fn code(self) -> u8 { match self { Ty::I32 => 0x7f, Ty::I64 => 0x7e, Ty::F32 => 0x7d, Ty::F64 => 0x7c } }
    fn load(self) -> [u8; 2] { match self { Ty::I32 => [0x28, 2], Ty::I64 => [0x29, 3], Ty::F32 => [0x2a, 2], Ty::F64 => [0x2b, 3] } }
    fn store(self) -> [u8; 2] { match self { Ty::I32 => [0x36, 2], Ty::I64 => [0x37, 3], Ty::F32 => [0x38, 2], Ty::F64 => [0x39, 3] } }
    fn zero(self, out: &mut Vec<u8>) { match self { Ty::I32 => out.extend([0x41, 0]), Ty::I64 => out.extend([0x42, 0]), Ty::F32 => out.extend([0x43, 0, 0, 0, 0]), Ty::F64 => out.extend([0x44, 0, 0, 0, 0, 0, 0, 0, 0]) } }
}
struct Sig { params: Vec<Ty>, result: Option<Ty> }
/// More parameters than a function may have are refused.
fn parse(s: &str) -> Option<Sig> {
    let (p, r) = s.split_once(':')?;
    let params = p.bytes().map(Ty::of).collect::<Option<Vec<_>>>()?;
    let result = match r.as_bytes() { b"v" => None, [c] => Some(Ty::of(*c)?), _ => return None };
    (params.len() <= 1000).then_some(Sig { params, result })
}

fn leb(out: &mut Vec<u8>, mut v: u32) { loop { let b = (v & 0x7f) as u8; v >>= 7; if v == 0 { out.push(b); break; } out.push(b | 0x80); } }
fn sleb(out: &mut Vec<u8>, mut v: i32) { loop { let b = (v & 0x7f) as u8; v >>= 7; if (v == 0 && b & 0x40 == 0) || (v == -1 && b & 0x40 != 0) { out.push(b); break; } out.push(b | 0x80); } }
fn name(out: &mut Vec<u8>, s: &str) { leb(out, s.len() as u32); out.extend(s.as_bytes()); }
fn section(out: &mut Vec<u8>, id: u8, body: Vec<u8>) { out.push(id); leb(out, body.len() as u32); out.extend(body); }
fn functype(out: &mut Vec<u8>, params: &[Ty], result: Option<Ty>) { out.push(0x60); leb(out, params.len() as u32); out.extend(params.iter().map(|t| t.code())); leb(out, result.is_some() as u32); out.extend(result.map(Ty::code)); }
fn memarg(out: &mut Vec<u8>, op: [u8; 2], offset: u32) { out.extend(op); leb(out, offset); }
const THROUGH: [Ty; 3] = [Ty::I32; 3];

/// What a call of this type may find instead, in order, as in casts.rs: fewer arguments, more (zeros), a result dropped or made zero.
fn instead(params: &[Ty], result: Option<Ty>) -> Vec<(Vec<Ty>, Option<Ty>)> {
    let mut ways = vec![];
    for n in (0..params.len()).rev() { ways.push((params[..n].to_vec(), result)); }
    for extra in 1..=2 { ways.push(([params, &vec![Ty::I32; extra]].concat(), result)); }
    for n in (0..=params.len()).rev() {
        if result.is_none() { for r in [Ty::I32, Ty::I64, Ty::F32, Ty::F64] { ways.push((params[..n].to_vec(), Some(r))); } }
        else { ways.push((params[..n].to_vec(), None)); }
    }
    ways
}

/// The pieces both kinds have: types, the memory and table, perhaps globals, one function of type 0, and its code.
/// `locals` are counts of i32s and of funcrefs.
fn module(types: &[(&[Ty], Option<Ty>)], globals: &[(&str, bool)], locals: (u32, u32), code: Vec<u8>) -> Vec<u8> {
    let mut m = b"\0asm\x01\0\0\0".to_vec();
    let mut t = vec![]; leb(&mut t, types.len() as u32); for (p, r) in types { functype(&mut t, p, *r); } section(&mut m, 1, t);
    let mut i = vec![]; leb(&mut i, 2 + globals.len() as u32);
    name(&mut i, "env"); name(&mut i, "memory"); i.extend([2, 0, 0]);
    name(&mut i, "env"); name(&mut i, "table"); i.extend([1, 0x70, 0, 0]);
    for (g, mutable) in globals { name(&mut i, "env"); name(&mut i, g); i.extend([3, 0x7f, *mutable as u8]); }
    section(&mut m, 2, i);
    section(&mut m, 3, vec![1, 0]);
    let mut e = vec![1]; name(&mut e, "f"); e.extend([0, 0]); section(&mut m, 7, e);
    let groups: Vec<(u32, u8)> = [(locals.0, 0x7f), (locals.1, 0x70)].into_iter().filter(|(n, _)| *n > 0).collect();
    let mut body = vec![groups.len() as u8]; for (n, t) in groups { leb(&mut body, n); body.push(t); } body.extend(code); body.push(0x0b);
    let mut c = vec![1]; leb(&mut c, body.len() as u32); c.extend(body); section(&mut m, 10, c);
    m
}

/// `f(function, arguments, result)`: calls `function`, of the signature, with the arguments from their slots, and puts what it returns in
/// the first slot of `result`. A function of another type is called as it is: the type of each way to call it is tested (`ref.test`),
/// the call's own first; the first that fits is called (`call_ref`). If none does, `call_indirect` traps as it would have.
pub fn trampoline(signature: &str) -> Option<Vec<u8>> {
    let s = parse(signature)?;
    let ways: Vec<(Vec<Ty>, Option<Ty>)> = std::iter::once((s.params.clone(), s.result)).chain(instead(&s.params, s.result)).collect();
    // Local 3 holds the function.
    let mut code = vec![0x20, 0, 0x25, 0, 0x21, 3];
    for (k, (params, result)) in ways.iter().enumerate() {
        let ty = 1 + k as i32;
        code.extend([0x20, 3, 0xfb, 0x14]); sleb(&mut code, ty); code.extend([0x04, 0x40]);
        if s.result.is_some() { code.extend([0x20, 2]); }
        for (i, t) in params.iter().enumerate() {
            if i < s.params.len() { code.extend([0x20, 1]); memarg(&mut code, t.load(), 8 * i as u32); } else { t.zero(&mut code); }
        }
        code.extend([0x20, 3, 0xfb, 0x16]); sleb(&mut code, ty); code.push(0x14); leb(&mut code, ty as u32);
        match (result, s.result) {
            (Some(_), None) => code.push(0x1a),
            (None, Some(r)) => { r.zero(&mut code); memarg(&mut code, r.store(), 0); }
            (_, Some(r)) => memarg(&mut code, r.store(), 0),
            (None, None) => {}
        }
        code.extend([0x0f, 0x0b]);
    }
    if s.result.is_some() { code.extend([0x20, 2]); }
    for (k, t) in s.params.iter().enumerate() { code.extend([0x20, 1]); memarg(&mut code, t.load(), 8 * k as u32); }
    code.extend([0x20, 0, 0x11, 1, 0]);
    if let Some(r) = s.result { memarg(&mut code, r.store(), 0); }
    let mut types: Vec<(&[Ty], Option<Ty>)> = vec![(&THROUGH, None)];
    types.extend(ways.iter().map(|(p, r)| (&p[..], *r)));
    Some(module(&types, &[], (0, 1), code))
}

/// A function of the signature that puts its arguments in slots on the program's stack, and calls `entry(data, arguments, result)` through
/// the table. What that leaves in the result's slot is returned. `sp` is the program's stack pointer.
pub fn stub(signature: &str) -> Option<Vec<u8>> {
    let s = parse(signature)?;
    let (n, frame) = (s.params.len() as u32, (8 + 8 * s.params.len() as i32 + 15) & !15);
    let mut code = vec![0x23, 0]; code.push(0x41); sleb(&mut code, frame); code.push(0x6b); code.push(0x22); leb(&mut code, n); code.extend([0x24, 0]);
    for (k, t) in s.params.iter().enumerate() { code.push(0x20); leb(&mut code, n); code.push(0x20); leb(&mut code, k as u32); memarg(&mut code, t.store(), 8 + 8 * k as u32); }
    code.extend([0x23, 1, 0x20]); leb(&mut code, n); code.extend([0x41, 8, 0x6a, 0x20]); leb(&mut code, n); code.extend([0x23, 2, 0x11, 1, 0]);
    if let Some(r) = s.result { code.push(0x20); leb(&mut code, n); memarg(&mut code, r.load(), 0); }
    code.push(0x20); leb(&mut code, n); code.push(0x41); sleb(&mut code, frame); code.extend([0x6a, 0x24, 0]);
    Some(module(&[(&s.params, s.result), (&THROUGH, None)], &[("sp", true), ("data", false), ("entry", false)], (1, 0), code))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasmi::{Caller, Engine, Extern, Func, Global, Linker, Memory, MemoryType, Module, Mutability, Ref, Nullable, RefType, Store, Table, TableType, Val, ValType};

    struct World { store: Store<Vec<Vec<Val>>>, memory: Memory, table: Table, linker: Linker<Vec<Vec<Val>>> }
    fn world() -> World {
        let engine = Engine::default();
        let mut store = Store::new(&engine, vec![]);
        let memory = Memory::new(&mut store, MemoryType::new(1, None)).unwrap();
        let table = Table::new(&mut store, TableType::new(RefType::Func, 4, None), Ref::Func(Nullable::Null)).unwrap();
        let mut linker = Linker::new(&engine); linker.define("env", "memory", memory).unwrap(); linker.define("env", "table", table).unwrap();
        World { store, memory, table, linker }
    }
    fn f(w: &mut World, bytes: &[u8]) -> Func {
        let m = Module::new(w.store.engine(), bytes).expect("a valid module");
        w.linker.instantiate_and_start(&mut w.store, &m).unwrap().get_export(&w.store, "f").and_then(Extern::into_func).unwrap()
    }

    // Trampolines use typed function references, which wasmi does not have: V8 runs them, through node.
    const TARGETS: &str = r#"(module (import "env" "memory" (memory 1))
        (func (export "four") (param i32 i64 f32 f64) (result f64)
            (i32.store (i32.const 300) (local.get 0)) (i64.store (i32.const 308) (local.get 1)) (f32.store (i32.const 316) (local.get 2)) (f64.store (i32.const 324) (local.get 3)) (f64.const 2.5))
        (func (export "one") (param i32) (i32.store (i32.const 340) (local.get 0)))
        (func (export "answer") (result i32) (i32.const 42))
        (func (export "three") (param i32 i32 i32) (i32.store (i32.const 344) (i32.add (local.get 2) (i32.const 1000)))))"#;
    /// Calls the trampoline of each signature on the target in the table at that number, with slots at 100 and the result at 200;
    /// says what each call left at 200 (as a double for `d`, else an i32) or that it trapped, and then the memory at 300..348.
    fn through(calls: &[(&str, u32, &[u8])]) -> String {
        // Tests run at once, in one process: each call has a folder of its own.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!("ure-ffi-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("targets.wasm"), wat::parse_str(TARGETS).unwrap()).unwrap();
        let mut js = format!("const fs = require('fs'), memory = new WebAssembly.Memory({{ initial: 1 }}), table = new WebAssembly.Table({{ initial: 8, element: 'anyfunc' }}), out = [];\n\
            const t = new WebAssembly.Instance(new WebAssembly.Module(fs.readFileSync({:?})), {{ env: {{ memory }} }}).exports;\n\
            ['four', 'one', 'answer', 'three'].forEach((n, i) => table.set(i + 1, t[n])); const view = new DataView(memory.buffer);\n", dir.join("targets.wasm"));
        for (k, (sig, at, slots)) in calls.iter().enumerate() {
            let file = dir.join(format!("t{k}.wasm"));
            std::fs::write(&file, trampoline(sig).unwrap()).unwrap();
            js += &format!("new Uint8Array(memory.buffer).set({slots:?}, 100); view.setFloat64(200, 0, true);\n\
                try {{ new WebAssembly.Instance(new WebAssembly.Module(fs.readFileSync({file:?})), {{ env: {{ memory, table }} }}).exports.f({at}, 100, 200); out.push({}); }} catch (e) {{ out.push(e.constructor.name); }}\n",
                if sig.ends_with('d') { "view.getFloat64(200, true)" } else { "view.getInt32(200, true)" });
        }
        js += "console.log(out.join(' ') + ' | ' + [view.getInt32(300, true), view.getBigInt64(308, true), view.getFloat32(316, true), view.getFloat64(324, true), view.getInt32(340, true), view.getInt32(344, true)].join(' '));";
        let out = std::process::Command::new("node").arg("-e").arg(js).output().expect("node runs the test");
        std::fs::remove_dir_all(&dir).ok();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    }
    fn slots(values: &[[u8; 8]]) -> Vec<u8> { values.concat() }

    #[test]
    fn trampolines_call_with_arguments_from_memory() {
        let four = slots(&[(-7i64).to_le_bytes(), (1i64 << 40).to_le_bytes(), [&1.5f32.to_le_bytes()[..], &[0; 4]].concat().try_into().unwrap(), 0.25f64.to_le_bytes()]);
        assert_eq!(through(&[("ijfd:d", 1, &four), (":i", 3, &[])]), "2.5 42 | -7 1099511627776 1.5 0.25 0 0");
    }
    #[test]
    fn a_function_of_another_type_is_called_as_native_code_calls_it() {
        let args = slots(&[5i64.to_le_bytes(), 6i64.to_le_bytes(), 7i64.to_le_bytes()]);
        // Too many arguments, as GObject gives signal handlers; too few; a result nobody wants; one wanted but not given.
        assert_eq!(through(&[("iii:v", 2, &args), ("i:v", 4, &args), (":v", 3, &[]), ("ii:i", 2, &args)]), "0 0 0 0 | 0 0 0 0 5 1000");
    }
    #[test]
    fn what_fits_no_way_still_traps() {
        assert_eq!(through(&[("i:v", 1, &[0; 8]), ("i:v", 7, &[0; 8])]), "RuntimeError RuntimeError | 0 0 0 0 0 0");
    }

    #[test]
    fn stubs_pass_their_arguments_to_the_entry() {
        let mut w = world();
        let sp = Global::new(&mut w.store, Val::I32(4096), Mutability::Var);
        // The entry gets (data, arguments, result), reads the arguments and leaves a result of the stub's type.
        let entry = Func::new(&mut w.store, wasmi::FuncType::new([ValType::I32; 3], []), |mut c: Caller<Vec<Vec<Val>>>, args: &[Val], _: &mut [Val]| {
            let (data, at, ret) = (args[0].i32().unwrap(), args[1].i32().unwrap(), args[2].i32().unwrap());
            c.data_mut().push(vec![Val::I32(data), Val::I32(at), Val::I32(ret)]);
            Ok(())
        });
        w.table.set(&mut w.store, 3, Ref::Func(Nullable::Val(entry))).unwrap();
        w.linker.define("env", "sp", sp).unwrap();
        let data = Global::new(&mut w.store, Val::I32(77), Mutability::Const); w.linker.define("env", "data", data).unwrap();
        let at = Global::new(&mut w.store, Val::I32(3), Mutability::Const); w.linker.define("env", "entry", at).unwrap();
        // The result's slot holds what the entry left; here it is written before the call, where the stub's frame will be.
        let frame = 4096 - 32;
        w.memory.write(&mut w.store, frame, &(-1.25f64).to_le_bytes()).unwrap();
        let s = f(&mut w, &stub("jf:d").unwrap());
        let mut out = [Val::F64(0f64.into())];
        s.call(&mut w.store, &[Val::I64(-5), Val::F32(0.5f32.into())], &mut out).unwrap();
        assert_eq!(out[0].f64().map(f64::from), Some(-1.25));
        assert_eq!(w.store.data()[0].iter().map(|v| v.i32().unwrap()).collect::<Vec<_>>(), [77, frame as i32 + 8, frame as i32]);
        let mut slots = [0u8; 16]; w.memory.read(&w.store, frame + 8, &mut slots).unwrap();
        assert_eq!((i64::from_le_bytes(slots[..8].try_into().unwrap()), f32::from_le_bytes(slots[8..12].try_into().unwrap())), (-5, 0.5));
        assert_eq!(sp.get(&w.store).i32(), Some(4096), "the stack is as it was");
    }

    #[test]
    fn bad_signatures_are_refused() {
        for s in ["", "i", "x:v", "i:vv", "i:x"] { assert!(trampoline(s).is_none() && stub(s).is_none(), "{s}"); }
        let many = format!("{}:i", "j".repeat(300));
        assert!(Module::new(&Engine::default(), &stub(&many).unwrap()[..]).is_ok(), "long encodings are right too");
        assert_eq!(through(&[(&format!("{}:i", "i".repeat(300)), 3, &[0; 2400])]), "42 | 0 0 0 0 0 0", "and in trampolines");
    }
}
