//! The modules behind libffi (sdk/ffi/ffi.c), made when a program asks: WebAssembly can call a function only by a type fixed in
//! the code, so each type of call needs a function of its own. ffi.js puts that function in the program's table.
//!
//! A signature is a letter for each parameter, a colon, and one for the result: `i` i32, `j` i64, `f` f32, `d` f64, `v` none.
//! Values pass through memory in slots of 8 bytes.

#[derive(Clone, Copy, PartialEq)]
enum Ty { I32, I64, F32, F64 }
impl Ty {
    fn of(c: u8) -> Option<Ty> { Some(match c { b'i' => Ty::I32, b'j' => Ty::I64, b'f' => Ty::F32, b'd' => Ty::F64, _ => return None }) }
    fn code(self) -> u8 { match self { Ty::I32 => 0x7f, Ty::I64 => 0x7e, Ty::F32 => 0x7d, Ty::F64 => 0x7c } }
    fn load(self) -> [u8; 2] { match self { Ty::I32 => [0x28, 2], Ty::I64 => [0x29, 3], Ty::F32 => [0x2a, 2], Ty::F64 => [0x2b, 3] } }
    fn store(self) -> [u8; 2] { match self { Ty::I32 => [0x36, 2], Ty::I64 => [0x37, 3], Ty::F32 => [0x38, 2], Ty::F64 => [0x39, 3] } }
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

/// The pieces both kinds have: types, the memory and table, perhaps globals, one function of type 0, and its code.
fn module(types: &[(&[Ty], Option<Ty>)], globals: &[(&str, bool)], locals: u32, code: Vec<u8>) -> Vec<u8> {
    let mut m = b"\0asm\x01\0\0\0".to_vec();
    let mut t = vec![]; leb(&mut t, types.len() as u32); for (p, r) in types { functype(&mut t, p, *r); } section(&mut m, 1, t);
    let mut i = vec![]; leb(&mut i, 2 + globals.len() as u32);
    name(&mut i, "env"); name(&mut i, "memory"); i.extend([2, 0, 0]);
    name(&mut i, "env"); name(&mut i, "table"); i.extend([1, 0x70, 0, 0]);
    for (g, mutable) in globals { name(&mut i, "env"); name(&mut i, g); i.extend([3, 0x7f, *mutable as u8]); }
    section(&mut m, 2, i);
    section(&mut m, 3, vec![1, 0]);
    let mut e = vec![1]; name(&mut e, "f"); e.extend([0, 0]); section(&mut m, 7, e);
    let mut body = vec![]; if locals > 0 { body.push(1); leb(&mut body, locals); body.push(0x7f); } else { body.push(0); } body.extend(code); body.push(0x0b);
    let mut c = vec![1]; leb(&mut c, body.len() as u32); c.extend(body); section(&mut m, 10, c);
    m
}

/// `f(function, arguments, result)`: calls `function`, of the signature, with the arguments from their slots, and puts what it returns in
/// the first slot of `result`.
pub fn trampoline(signature: &str) -> Option<Vec<u8>> {
    let s = parse(signature)?;
    let mut code = vec![];
    if s.result.is_some() { code.extend([0x20, 2]); }
    for (k, t) in s.params.iter().enumerate() { code.extend([0x20, 1]); memarg(&mut code, t.load(), 8 * k as u32); }
    code.extend([0x20, 0, 0x11, 1, 0]);
    if let Some(r) = s.result { memarg(&mut code, r.store(), 0); }
    Some(module(&[(&THROUGH, None), (&s.params, s.result)], &[], 0, code))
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
    Some(module(&[(&s.params, s.result), (&THROUGH, None)], &[("sp", true), ("data", false), ("entry", false)], 1, code))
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
    fn ty(c: u8) -> ValType { match c { b'i' => ValType::I32, b'j' => ValType::I64, b'f' => ValType::F32, _ => ValType::F64 } }

    #[test]
    fn trampolines_call_with_arguments_from_memory() {
        let mut w = world();
        // The function called records what it got and returns a double.
        let target = Func::new(&mut w.store, wasmi::FuncType::new(b"ijfd".map(ty), [ValType::F64]), |mut c: Caller<Vec<Vec<Val>>>, args: &[Val], out: &mut [Val]| { c.data_mut().push(args.to_vec()); out[0] = Val::F64(2.5f64.into()); Ok(()) });
        w.table.set(&mut w.store, 1, Ref::Func(Nullable::Val(target))).unwrap();
        let mut slots = vec![0u8; 40]; slots[0..4].copy_from_slice(&(-7i32).to_le_bytes()); slots[8..16].copy_from_slice(&(1i64 << 40).to_le_bytes()); slots[16..20].copy_from_slice(&1.5f32.to_le_bytes()); slots[24..32].copy_from_slice(&0.25f64.to_le_bytes());
        w.memory.write(&mut w.store, 100, &slots).unwrap();
        let t = f(&mut w, &trampoline("ijfd:d").unwrap());
        t.call(&mut w.store, &[Val::I32(1), Val::I32(100), Val::I32(200)], &mut []).unwrap();
        let got = &w.store.data()[0];
        assert_eq!((got[0].i32(), got[1].i64(), got[2].f32().map(f32::from), got[3].f64().map(f64::from)), (Some(-7), Some(1 << 40), Some(1.5), Some(0.25)));
        let mut r = [0u8; 8]; w.memory.read(&w.store, 200, &mut r).unwrap(); assert_eq!(f64::from_le_bytes(r), 2.5);
        // Nothing to return, nothing to pass.
        let none = Func::new(&mut w.store, wasmi::FuncType::new([], []), |mut c: Caller<Vec<Vec<Val>>>, _: &[Val], _: &mut [Val]| { c.data_mut().push(vec![]); Ok(()) });
        w.table.set(&mut w.store, 2, Ref::Func(Nullable::Val(none))).unwrap();
        f(&mut w, &trampoline(":v").unwrap()).call(&mut w.store, &[Val::I32(2), Val::I32(0), Val::I32(0)], &mut []).unwrap();
        assert_eq!(w.store.data().len(), 2);
        // The wrong type is the program's mistake, and WebAssembly stops it.
        assert!(f(&mut w, &trampoline("i:v").unwrap()).call(&mut w.store, &[Val::I32(1), Val::I32(100), Val::I32(200)], &mut []).is_err());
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
        assert!(Module::new(&Engine::default(), &trampoline(&many).unwrap()[..]).is_ok() && Module::new(&Engine::default(), &stub(&many).unwrap()[..]).is_ok(), "long encodings are right too");
    }
}
