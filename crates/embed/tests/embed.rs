//! Each module runs as it is, and rewritten inside a larger memory. Both must give the same.
use wasmi::*;

const AT: u32 = 3 * 65536 + 32;
struct Inside { store: Store<Vec<String>>, i: Instance, memory: Memory, info: String }
/// The host's part as the program will do it: a call of an import adds its two numbers.
fn inside(wat: &str) -> Inside {
    let (bytes, info) = embed::embed(&wat::parse_str(wat).unwrap()).unwrap();
    let engine = Engine::default();
    let module = Module::new(&engine, &bytes).unwrap_or_else(|e| panic!("{e}\n{info}"));
    let mut store = Store::new(&engine, vec![]);
    let memory = Memory::new(&mut store, MemoryType::new(16, None)).unwrap();
    let size = info.split("\"memory\":{\"imported\":").nth(1).map_or(0, |s| s.split("\"minimum\":").nth(1).unwrap().split([',', '}']).next().unwrap().parse::<i32>().unwrap() * 65536);
    let mut l = Linker::<Vec<String>>::new(&engine);
    // Around it lies what it must not touch.
    memory.data_mut(&mut store).fill(0xee);
    memory.data_mut(&mut store)[AT as usize..][..size as usize].fill(0);
    let sp = Global::new(&mut store, Val::I32(4096), Mutability::Var);
    l.define("env", "memory", memory).unwrap(); l.define("env", "sp", sp).unwrap();
    for (name, v) in [("base", AT as i32), ("size", size), ("id", 7), ("me", 9)] { let g = Global::new(&mut store, Val::I32(v), Mutability::Const); l.define("env", name, g).unwrap(); }
    l.func_wrap("env", "call", move |mut c: Caller<'_, Vec<String>>, me: i32, f: i32, at: i32| -> i32 {
        let mut b = [0; 16]; memory.read(&c, at as usize, &mut b).unwrap();
        let (x, y) = (i32::from_le_bytes(b[..4].try_into().unwrap()), i64::from_le_bytes(b[8..].try_into().unwrap()));
        c.data_mut().push(format!("{me} {f} {x} {y}"));
        memory.write(&mut c, at as usize, &(x as i64 + y).to_le_bytes()).unwrap();
        (x == 666) as i32
    }).unwrap();
    l.func_wrap("env", "grow", |mut c: Caller<'_, Vec<String>>, m: i32, n: i32| -> i32 { c.data_mut().push(format!("grow {m} {n}")); -1 }).unwrap();
    // Waiting is tried with threads, in tests/fixtures/node/threads.cjs.
    l.func_wrap("env", "wait", |_: i32, _: i32, _: i32, _: i64, _: i64| -> i32 { unreachable!() }).unwrap();
    l.func_wrap("env", "notify", |_: i32, _: i32| -> i32 { unreachable!() }).unwrap();
    l.func_wrap("env", "fail", || -> Result<(), Error> { Err(Error::new("it threw")) }).unwrap();
    for (name, from, to) in [("ref", ValType::I32, ValType::ExternRef), ("unref", ValType::ExternRef, ValType::I32), ("func", ValType::I32, ValType::FuncRef), ("unfunc", ValType::FuncRef, ValType::I32)] {
        let f = Func::new(&mut store, FuncType::new([from], [to]), |_, _, _| Ok(())); l.define("env", name, f).unwrap();
    }
    let i = l.instantiate_and_start(&mut store, &module).unwrap();
    Inside { store, i, memory, info }
}
impl Inside {
    fn init(&mut self) -> Result<(), Error> { self.i.get_typed_func::<(), ()>(&self.store, "init").unwrap().call(&mut self.store, ()) }
    /// Arguments and results as they lie in memory.
    fn call(&mut self, f: u32, args: &[i64]) -> Result<i64, Error> {
        for (n, a) in args.iter().enumerate() { self.memory.write(&mut self.store, 256 + n * 8, &a.to_le_bytes()).unwrap(); }
        self.i.get_typed_func::<i32, ()>(&self.store, &format!("c{f}")).unwrap().call(&mut self.store, 256)?;
        let mut b = [0; 8]; self.memory.read(&self.store, 256, &mut b).unwrap(); Ok(i64::from_le_bytes(b))
    }
    fn sp(&self) -> Vec<u8> { self.memory.data(&self.store)[AT as usize - 32..AT as usize].to_vec() }
}

const MEMORY: &str = r#"(module (memory (export "m") 2 5) (data (i32.const 8) "\01\82\03\84\05\86\07\88\09\0a\0b\0c\0d\0e\0f\10") (data $late "abcdef")
  (func (export "l8") (param i32) (result i64) (i64.load8_s (local.get 0)))
  (func (export "l64") (param i32) (result i64) (i64.load offset=3 align=1 (local.get 0)))
  (func (export "s16") (param i32 i64) (i64.store16 offset=2 (local.get 0) (local.get 1)))
  (func (export "far") (param i32) (result i32) (i32.load offset=131069 (local.get 0)))
  (func (export "max") (param i32) (result i32) (i32.load offset=4294967295 (local.get 0)))
  (func (export "simd") (param i32) (result i64) (local v128) (local.set 1 (v128.load (local.get 0))) (v128.store8_lane 1 (i32.const 100) (local.get 1)) (i64x2.extract_lane 1 (v128.load8_lane offset=1 15 (local.get 0) (local.get 1))))
  (func (export "copy") (param i32 i32 i32) (memory.copy (local.get 0) (local.get 1) (local.get 2)))
  (func (export "fill") (param i32 i32 i32) (memory.fill (local.get 0) (local.get 1) (local.get 2)))
  (func (export "init") (param i32 i32 i32) (memory.init $late (local.get 0) (local.get 1) (local.get 2)))
  (func (export "size") (result i32) (memory.size)))"#;

#[test]
fn memory_does_the_same_and_stays_in_its_place() {
    let bytes = wat::parse_str(MEMORY).unwrap();
    let engine = Engine::default();
    let module = Module::new(&engine, &bytes).unwrap();
    let mut store = Store::new(&engine, ());
    let plain = Linker::new(&engine).instantiate_and_start(&mut store, &module).unwrap();
    let own = plain.get_memory(&store, "m").unwrap();
    let mut t = inside(MEMORY);
    t.init().unwrap();
    let last = 2 * 65536i64;
    let calls: Vec<(u32, Vec<i64>)> = [
        (0, [8, 9, 0, last - 1, last, -1, 1 << 31].map(|a| vec![a]).to_vec()),
        (1, [5, 0, last - 11, last - 10, -1, -3].map(|a| vec![a]).to_vec()),
        (2, vec![vec![0, 0x12345], vec![last - 4, -2], vec![last - 3, 1], vec![-2, 1]]),
        (3, vec![vec![-1], vec![0]]), (4, vec![vec![0], vec![1], vec![-1]]),
        (5, vec![vec![8], vec![last - 16], vec![last - 15], vec![-1]]),
        (6, vec![vec![30, 8, 9], vec![10, 8, 9], vec![last - 4, 0, 4], vec![last - 4, 0, 5], vec![0, last - 4, 5], vec![last, 0, 0], vec![last + 1, 0, 0], vec![0, 0, -1]]),
        (7, vec![vec![60, 0x155, 7], vec![last - 1, 3, 1], vec![last - 1, 3, 2], vec![-1, 1, 1]]),
        (8, vec![vec![80, 1, 4], vec![80, 3, 4], vec![last - 2, 0, 3], vec![last, 6, 0]]), (9, vec![vec![]]),
    ].into_iter().flat_map(|(f, all)| all.into_iter().map(move |a| (f, a))).collect();
    let names = ["l8", "l64", "s16", "far", "max", "simd", "copy", "fill", "init", "size"];
    for (f, args) in calls {
        let func = plain.get_func(&store, names[f as usize]).unwrap();
        let ty = func.ty(&store);
        let given: Vec<Val> = args.iter().zip(ty.params()).map(|(a, t)| if *t == ValType::I64 { Val::I64(*a) } else { Val::I32(*a as i32) }).collect();
        let mut got = vec![Val::I32(0); ty.results().len()];
        let want = func.call(&mut store, &given, &mut got).map(|()| match got.first() { Some(Val::I32(v)) => *v as i64, Some(Val::I64(v)) => *v, _ => 0 });
        let have = t.call(f, &args).map(|v| match ty.results() { [ValType::I32] => v as i32 as i64, [] => 0, _ => v });
        assert_eq!(have.is_ok(), want.is_ok(), "{} {args:?}: {have:?} {want:?}", names[f as usize]);
        if let (Ok(h), Ok(w)) = (have, want) { assert_eq!(h, w, "{} {args:?}", names[f as usize]); }
        let (all, n) = (t.memory.data(&t.store), own.data(&store).len());
        assert!(all[AT as usize..][..n] == *own.data(&store), "memory after {} {args:?}", names[f as usize]);
        assert!(all[AT as usize + n..].iter().chain(&all[8192..AT as usize]).all(|b| *b == 0xee), "around it after {} {args:?}", names[f as usize]);
    }
}

#[test]
fn imports_get_their_arguments_and_may_fail() {
    let mut t = inside(r#"(module (import "a \"b\"" "f" (func $f (param i32 i64) (result i64))) (import "a" "g" (func $g)) (memory 1) (global $n (mut i32) (i32.const 5))
      (func (export "go") (param i32) (result i64) (global.set $n (i32.add (global.get $n) (i32.const 1))) (call $f (local.get 0) (i64.const -7)))
      (func (export "n") (result i32) (global.get $n)) (func (export "grow") (result i32) (memory.grow (i32.const 3))) (func $s (drop (call $f (i32.const 1) (i64.const 2)))) (start $s))"#);
    assert_eq!(t.info, r#"{"imports":[{"module":"a \"b\"","name":"f","kind":"function","index":0,"parameters":["i32","i64"],"results":["i64"]},{"module":"a","name":"g","kind":"function","index":1,"parameters":[],"results":[]}],"exports":[{"name":"go","kind":"function","index":2,"parameters":["i32"],"results":["i64"]},{"name":"n","kind":"function","index":3,"parameters":[],"results":["i32"]},{"name":"grow","kind":"function","index":4,"parameters":[],"results":["i32"]}],"functions":{"2":[["i32"],["i64"],true],"3":[[],["i32"],true],"4":[[],["i32"],true]},"memory":{"imported":false,"minimum":1},"grows":true}"#);
    let before = t.sp();
    t.init().unwrap();
    assert_eq!(t.call(2, &[40]).unwrap(), 33); assert_eq!(t.call(3, &[]).unwrap() as i32, 6);
    assert!(t.call(2, &[666]).unwrap_err().to_string().contains("it threw")); assert_eq!(t.call(4, &[]).unwrap() as i32, -1);
    assert_eq!(t.store.data().as_slice(), ["9 0 1 2", "9 0 40 -7", "9 0 666 -7", "grow 7 3"]); assert_eq!(t.sp(), before);
}

#[test]
fn tables_and_calls_through_them() {
    let mut t = inside(r#"(module (table (export "t") 4 funcref) (elem (i32.const 1) $one $two) (type $r (func (result i32))) (global (mut funcref) (ref.func $three)) (elem declare func $three)
      (func $one (result i32) (i32.const 1)) (func $two (result i32) (i32.const 2)) (func $three (result i32) (i32.const 3))
      (func (export "go") (param i32) (result i32) (call_indirect (type $r) (local.get 0))) (func (export "tail") (param i32) (result i32) (return_call_indirect (type $r) (local.get 0))))"#);
    t.init().unwrap();
    assert_eq!((t.call(3, &[1]).unwrap() as i32, t.call(3, &[2]).unwrap() as i32, t.call(4, &[2]).unwrap() as i32), (1, 2, 2)); assert!(t.call(3, &[0]).is_err());
    // Whoever takes them out of the table can call them.
    assert_eq!(t.call(0, &[]).unwrap() as i32, 1); assert_eq!(t.call(2, &[]).unwrap() as i32, 3);
}

#[test]
fn what_is_not_a_module_says_why() {
    for (wat, why) in [("(module (memory i64 1))", "memory64"), ("(module (memory 1) (memory 1))", "multiple memories"), ("(module (func (result i32)))", "type mismatch"), ("(module (memory 65536))", "too large")] { let e = embed::embed(&wat::parse_str(wat).unwrap()).unwrap_err(); assert!(e.contains(why), "{e}"); }
    assert!(embed::check(b"\0asm\x02\0\0\0").is_err());
}

#[test]
fn a_segment_that_does_not_fit_traps() {
    let mut t = inside(r#"(module (memory 1) (data (i32.const 65534) "ab") (data (i32.const 65535) "cd"))"#);
    assert!(t.init().is_err()); assert_eq!(&t.memory.data(&t.store)[AT as usize + 65534..][..3], b"ab\xee", "the first one was written");
}

#[test]
fn custom_sections() { let m = wat::parse_str(r#"(module (@custom "x" "one") (@custom "y" "no") (@custom "x" "two"))"#).unwrap(); assert_eq!(embed::custom(&m, "x"), [&b"one"[..], b"two"]); }
