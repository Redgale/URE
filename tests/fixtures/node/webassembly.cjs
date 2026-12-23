// What this prints must be the same in URE as with Node on Linux.
/*
a.wat, as wasm-as of Binaryen 133 made it below:
(module
  (type $r (func (result i32)))
  (import "env" "log" (func $log (param i32 i64 f32 f64) (result f64)))
  (import "env" "two" (func $two (param externref) (result i32 externref)))
  (import "env" "start" (global $s i32))
  (memory (export "memory") 1 40)
  (table (export "table") 4 8 funcref)
  (elem (i32.const 1) $seven $eight)
  (global (export "count") (mut i32) (i32.const 3))
  (global (export "big") i64 (i64.const 9007199254740993))
  (data (i32.const 16) "Hello from the data")
  (func $seven (export "seven") (result i32) (i32.const 7))
  (func $eight (result i32) (i32.const 8))
  (func (export "add") (param i32 i32) (result i32) (i32.add (local.get 0) (local.get 1)))
  (func (export "mul64") (param i64 i64) (result i64) (i64.mul (local.get 0) (local.get 1)))
  (func (export "call_log") (param i32) (result f64) (call $log (local.get 0) (i64.const -5) (f32.const 0.1) (f64.const 0.1)))
  (func (export "pair") (param externref) (result externref i32) (local i32 externref) (call $two (local.get 0)) (local.set 2) (local.set 1) (local.get 2) (local.get 1))
  (func (export "load") (param i32) (result i32) (i32.load (local.get 0)))
  (func (export "store") (param i32 i32) (i32.store (local.get 0) (local.get 1)))
  (func (export "grow") (param i32) (result i32) (memory.grow (local.get 0)))
  (func (export "size") (result i32) (memory.size))
  (func (export "div") (param i32 i32) (result i32) (i32.div_s (local.get 0) (local.get 1)))
  (func (export "boom") (unreachable))
  (func (export "through") (param i32) (result i32) (call_indirect (type $r) (local.get 0)))
  (func $deep (export "deep") (param i32) (result i32) (i32.add (i32.const 1) (call $deep (local.get 0))))
  (func (export "start") (result i32) (global.get $s))
  (func (export "sum") (param i32) (result i32) (local i32) (loop $l (local.set 1 (i32.add (local.get 1) (local.get 0))) (br_if $l (local.tee 0 (i32.sub (local.get 0) (i32.const 1))))) (local.get 1)))

b.wat, as wasm-as of Binaryen 133 made it below:
(module
  (type $r (func (result i32)))
  (import "a" "memory" (memory 1))
  (import "a" "table" (table 4 funcref))
  (import "a" "add" (func $add (param i32 i32) (result i32)))
  (import "a" "count" (global $count (mut i32)))
  (func $nine (result i32) (i32.const 9))
  (elem (i32.const 3) $nine)
  (func (export "work") (param i32) (result i32)
    (i32.store (local.get 0) (call $add (i32.load (local.get 0)) (call_indirect (type $r) (i32.const 1))))
    (global.set $count (i32.add (global.get $count) (i32.const 1)))
    (i32.load (local.get 0))))

tag.wat, as wasm-as of Binaryen 133 made it below:
(module (import "e" "t" (tag $t (param i32))) (import "e" "f" (func $f))
  (func (export "throw") (param i32) (throw $t (local.get 0)))
  (func (export "catch") (result i32) (block $h (result i32) (try_table (catch $t $h) (call $f)) (i32.const -1)))
  (func (export "all") (result i32) (block $h (try_table (catch_all $h) (call $f)) (return (i32.const -1))) (i32.const 1)))
*/
const A = 'AGFzbQEAAAABPAtgAAF/YAF/AX9gAn9/AX9gBH9+fXwBfGABbwJ/b2ACfn4BfmABfwF8YAFvAm9/YAJ/fwBgAABgAAJvfwIiAwNlbnYFc3RhcnQDfwADZW52A2xvZwADA2VudgN0d28ABAMREAAAAgUGBwEIAQACCQEBAAEEBQFwAQQIBQQBAQEoBhICfwFBAwt+AEKBgICAgICAEAsHkQETBm1lbW9yeQIABXRhYmxlAQAFY291bnQDAQNiaWcDAgVzZXZlbgACA2FkZAAEBW11bDY0AAUIY2FsbF9sb2cABgRwYWlyAAcEbG9hZAAIBXN0b3JlAAkEZ3JvdwAKBHNpemUACwNkaXYADARib29tAA0HdGhyb3VnaAAOBGRlZXAADwVzdGFydAAQA3N1bQARCQgBAEEBCwICAwwBAQqqARAEAEEHCwQAQQgLBwAgACABagsHACAAIAF+CxYAIABCe0PNzMw9RJqZmZmZmbk/EAALHAIDfwJvIAAQASEFIgIhAyAFIQQgAyEBIAQgAQsHACAAKAIACwkAIAAgATYCAAsGACAAQAALBAA/AAsHACAAIAFtCwMAAAsHACAAEQAACwkAQQEgABAPagsEACMACxkBAX8DQCABIABqIQEgAEEBayIADQALIAELCxkBAEEQCxNIZWxsbyBmcm9tIHRoZSBkYXRh', B = 'AGFzbQEAAAABEANgAAF/YAJ/fwF/YAF/AX8CLAQBYQZtZW1vcnkCAAEBYQV0YWJsZQFwAAQBYQVjb3VudAN/AQFhA2FkZAABAwMCAAIHCAEEd29yawACCQcBAEEDCwEBCiYCBABBCQsfACAAIAAoAgBBAREAABAANgIAIwBBAWokACAAKAIACw==', T = 'AGFzbQEAAAABDANgAX8AYAABf2AAAAIOAgFlAWYAAgFlAXQEAAADBAMAAQEHFwMFdGhyb3cAAQVjYXRjaAACA2FsbAADCiwDBgAgAAgACxAAAn8fQAEAAAAQAAtBfwsLEgACQB9AAQIAEAALQX8PC0EBCw==';
const util = require('node:util'), http = require('node:http'), { Worker, isMainThread, workerData, parentPort } = require('node:worker_threads');
const say = (...a) => console.log(...a), bytes = s => Buffer.from(s, 'base64'), tried = (what, f) => { try { say(what, f()); } catch (e) { say(what, e.constructor === globalThis[e.name] || e.constructor === WebAssembly[e.name], e.name, e.message); } };
const env = { log: (...a) => { say('log', ...a); return a[3] * 2; }, two: v => [5, { was: v }], start: 11 };
if (!isMainThread) { const i = new WebAssembly.Instance(workerData, { env }); parentPort.postMessage(i.exports.add(20, 22)); }
else (async () => {
  say(typeof WebAssembly, Object.prototype.toString.call(WebAssembly), Object.getOwnPropertyDescriptor(globalThis, 'WebAssembly').enumerable, Object.getOwnPropertyNames(WebAssembly).filter(n => !/^(JSTag|Suspending|promising|SuspendError)$/.test(n)).sort());
  const module = new WebAssembly.Module(bytes(A));
  say(util.inspect(module), WebAssembly.Module.imports(module), WebAssembly.Module.exports(module).slice(0, 5), WebAssembly.validate(bytes(A)), WebAssembly.validate(Buffer.from('nothing')));
  const { exports: x } = new WebAssembly.Instance(module, { env });
  say(Object.keys(x), Object.isFrozen(x), Object.getPrototypeOf(x), x.add.name, x.add.length, String(x.add), x.memory, x.table.length, x.count.value, x.big.value);
  say(x.add(2 ** 31, '1'), x.add(1), x.mul64(3n, -(2n ** 62n)), x.call_log(7), x.pair('here'), x.pair(null), x.start(), x.sum(100000));
  const m = new Uint8Array(x.memory.buffer); say(Buffer.from(x.memory.buffer, 16, 19).toString(), x.load(16)); x.store(100, 0x01020304); say(m[100], m.length); m[200] = 77; say(x.load(200));
  tried('outside', () => x.load(65533)); tried('far', () => x.load(-1)); tried('edge', () => x.load(65532)); tried('div', () => x.div(1, 0)); tried('over', () => x.div(-(2 ** 31), -1)); tried('boom', () => x.boom()); tried('deep', () => x.deep(1)); tried('bigint', () => x.mul64(1, 2n));
  say(x.through(1), x.through(2), x.table.get(1) === x.seven, x.table.get(0), x.table.get(2)()); try { x.through(0); } catch (e) { say('null', e.name); } tried('undefined element', () => x.through(9));
  // It grows, moves, and keeps what it has. The old buffer is gone.
  const old = x.memory.buffer; say(x.grow(30), x.size(), old.byteLength, m.length, x.memory.buffer.byteLength, x.load(200), x.load(30 * 65536), x.memory.grow(1), x.grow(10), x.size()); tried('memory', () => x.memory.grow(100)); tried('transfer', () => structuredClone(x.memory.buffer, { transfer: [x.memory.buffer] }).byteLength);
  // Two modules with one memory, table and global.
  const b = new WebAssembly.Instance(new WebAssembly.Module(bytes(B)), { a: x }).exports; x.store(400, 35); say(b.work(400), x.load(400), x.count.value, x.table.get(3)(), x.through(3)); x.memory.grow(1); say(b.work(400)); x.count.value = 50; say(b.work(400), x.count.value);
  x.table.set(2, b.work); tried('signature', () => x.through(2)); x.table.set(2, null); tried('not one', () => x.table.set(2, () => 1)); tried('table', () => x.table.get(4)); say(x.table.grow(2), x.table.length, x.table.get(5));
  // What an import throws comes through, also when it called the module again.
  const thrown = new Error('mine'); let n = 0;
  const y = new WebAssembly.Instance(module, { env: { ...env, log: a => { if (a === 1) throw thrown; if (a < 50) return y.call_log(a + 1); n = a; return a; } } }).exports;
  try { y.call_log(1); } catch (e) { say(e === thrown); } say(y.call_log(2), n);
  for (const [what, imports] of [['none'], ['empty', {}], ['no function', { env: { ...env, log: 1 } }], ['no number', { env: { ...env, start: 'x' } }]]) tried(what, () => new WebAssembly.Instance(module, imports));
  tried('no module', () => new WebAssembly.Module(Buffer.from([0, 97, 115, 109, 2, 0, 0, 0]))); tried('nothing', () => new WebAssembly.Module(new Uint8Array())); tried('new', () => WebAssembly.Module(bytes(A)));
  // Exceptions of WebAssembly's.
  const tag = new WebAssembly.Tag({ parameters: ['i32'] }), other = new WebAssembly.Tag({ parameters: [] }); let f = () => {};
  const t = new WebAssembly.Instance(new WebAssembly.Module(bytes(T)), { e: { t: tag, f: () => f() } }).exports;
  try { t.throw(6); } catch (e) { say(e instanceof WebAssembly.Exception, e.is(tag), e.is(other), e.getArg(tag, 0)); }
  say(t.catch()); f = () => { throw new WebAssembly.Exception(tag, [8]); }; say(t.catch(), t.all()); f = () => t.throw(9); say(t.catch()); f = () => { throw new Error('js'); }; tried('js', () => t.catch()); say(t.all());
  // Its parts alone.
  const g = new WebAssembly.Global({ value: 'i64', mutable: true }, 5n); g.value = -1n; say(g.value, g.valueOf(), new WebAssembly.Global({ value: 'f32' }, 0.1).value); tried('constant', () => { new WebAssembly.Global({ value: 'i32' }, 1).value = 2; });
  const shared = new WebAssembly.Memory({ initial: 1, maximum: 3, shared: true }); say(shared.buffer.constructor.name, shared.grow(1), shared.buffer.byteLength);
  const refs = new WebAssembly.Table({ element: 'externref', initial: 2 }, thrown); say(refs.get(1) === thrown, refs.grow(1), refs.get(2)); refs.set(0); say(refs.get(0));
  // What a WeakRef was made of stays until the job is over.
  const weak = new WeakRef({ a: 1 }); say(weak.deref()); let last; { let o = { b: 2 }; last = new WeakRef(o); o = null; } say(last.deref().b);
  for (const v of [1.5, null, Symbol('s'), 'abc', '']) tried('bigint', () => BigInt.asIntN(64, v));
  // Later, and in another thread.
  const all = await WebAssembly.instantiate(bytes(A), { env }); say(Object.keys(all), all.module instanceof WebAssembly.Module, all.instance.exports.add(1, 2)); say((await WebAssembly.instantiate(await WebAssembly.compile(bytes(A)), { env })).exports.seven());
  await WebAssembly.instantiate(Buffer.from('not one'), {}).catch(e => say(e.name)); say(await new Promise((ok, no) => new Worker(__filename, { workerData: module }).on('message', ok).on('error', no)));
  // fetch, whose HTTP parser is WebAssembly, and modules that come over it.
  const server = http.createServer((q, r) => { if (q.url === '/a.wasm') r.writeHead(200, { 'content-type': 'application/wasm' }).end(bytes(A)); else { let s = ''; q.on('data', d => { s += d; }).on('end', () => r.writeHead(201, { 'x-method': q.method, 'content-type': 'application/json' }).end(JSON.stringify({ url: q.url, s, long: 'x'.repeat(200000) }))); } });
  await new Promise(ok => server.listen(0, ok)); const at = `http://127.0.0.1:${server.address().port}`;
  for (let i = 0; i < 3; i++) { const r = await fetch(`${at}/some?n=${i}`, { method: 'POST', body: `body ${i}` }), j = await r.json(); say(r.status, r.headers.get('x-method'), j.url, j.s, j.long.length); }
  say((await WebAssembly.instantiateStreaming(fetch(`${at}/a.wasm`), { env })).instance.exports.add(3, 4)); await WebAssembly.compileStreaming(fetch(at)).catch(e => say(e.name, e.code)); server.close();
  const fs = require('node:fs'), os = require('node:os'), path = require('node:path'), dir = fs.mkdtempSync(path.join(os.tmpdir(), 'wasm-')); fs.writeFileSync(path.join(dir, 'tag.wasm'), bytes(T)); fs.mkdirSync(path.join(dir, 'node_modules/e'), { recursive: true });
  fs.writeFileSync(path.join(dir, 'node_modules/e/package.json'), '{"type":"module","exports":"./i.js"}'); fs.writeFileSync(path.join(dir, 'node_modules/e/i.js'), 'export const t = new WebAssembly.Tag({ parameters: ["i32"] }), f = () => {};');
  say(Object.keys(await import(path.join(dir, 'tag.wasm'))).sort()); fs.rmSync(dir, { recursive: true });
})();
