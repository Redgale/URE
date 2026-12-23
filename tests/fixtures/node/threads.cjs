// What this prints must be the same in URE as with Node on Linux: memory that threads share, and waiting on it.
/*
t.wat, as wasm-as of Binaryen 133 made it below:
(module
  (import "env" "memory" (memory 2 200 shared))
  (func (export "wait") (param i32 i32 i64) (result i32) (memory.atomic.wait32 (local.get 0) (local.get 1) (local.get 2)))
  (func (export "wait64") (param i32 i64 i64) (result i32) (memory.atomic.wait64 offset=8 (local.get 0) (local.get 1) (local.get 2)))
  (func (export "notify") (param i32 i32) (result i32) (memory.atomic.notify (local.get 0) (local.get 1)))
  (func (export "add") (param i32 i32) (result i32) (i32.atomic.rmw.add (local.get 0) (local.get 1)))
  (func (export "load") (param i32) (result i32) (i32.atomic.load (local.get 0)))
  (func (export "grow") (param i32) (result i32) (memory.grow (local.get 0)))
  (func (export "size") (result i32) (memory.size))
  (func (export "forever") (param i32) (loop $l (drop (memory.atomic.wait32 (local.get 0) (i32.const 0) (i64.const -1))) (br $l))))

u.wat, likewise:
(module (memory 1) (func (export "wait") (result i32) (memory.atomic.wait32 (i32.const 0) (i32.const 0) (i64.const 0))) (func (export "notify") (result i32) (memory.atomic.notify (i32.const 0) (i32.const 1))))
*/
const T = 'AGFzbQEAAAABIgZgAn9/AX9gAX8Bf2ADf39+AX9gA39+fgF/YAABf2ABfwACEQEDZW52Bm1lbW9yeQIDAsgBAwkIAgMAAAEBBAUHPwgEd2FpdAAABndhaXQ2NAABBm5vdGlmeQACA2FkZAADBGxvYWQABARncm93AAUEc2l6ZQAGB2ZvcmV2ZXIABwpaCAwAIAAgASAC/gECAAsMACAAIAEgAv4CAwgLCgAgACAB/gACAAsKACAAIAH+HgIACwgAIAD+EAIACwYAIABAAAsEAD8ACxMAA0AgAEEAQn/+AQIAGgwACwAL';
const U = 'AGFzbQEAAAABBQFgAAF/AwMCAAAFAwEAAQcRAgR3YWl0AAAGbm90aWZ5AAEKGQIMAEEAQQBCAP4BAgALCgBBAEEB/gACAAs=';
const { Worker, isMainThread, workerData, parentPort, threadId } = require('node:worker_threads'), { setTimeout: sleep } = require('node:timers/promises');
const say = (...a) => console.log(...a), made = (module, memory) => new WebAssembly.Instance(module, { env: { memory } }).exports, tried = (what, f) => { try { say(what, f()); } catch (e) { say(what, e.name, e.message); } };
if (!isMainThread) {
  // As the threads of napi-rs and Emscripten get theirs: the module and the memory in one message, deep inside.
  parentPort.once('message', ({ load: { payload: { module, memory, what, other } } }) => {
    const x = made(module, memory), at = new Int32Array(memory.buffer);
    parentPort.postMessage(['has', memory instanceof WebAssembly.Memory, memory.buffer instanceof SharedArrayBuffer, Object.isFrozen(memory.buffer), memory.buffer.byteLength, other === memory, x.load(64)]);
    if (what === 'wait') { const r = [x.wait(0, 0, -1n), Atomics.wait(at, 1, 0)]; r.push(x.wait64(8, 0n, -1n), x.size(), memory.buffer.byteLength, x.load(150 * 65536)); parentPort.postMessage(r); }
    if (what === 'count') { for (let i = 0; i < 500; i++) { x.add(128, 1); if (i % 100 === 0) x.wait(256, 0, 100000n); } if (x.add(132, 1) === 2) Atomics.notify(at, 33); parentPort.postMessage('counted'); }
    if (what === 'forever') { parentPort.postMessage('waiting'); x.forever(512); }
    if (what === 'forever in JavaScript') { parentPort.postMessage('waiting'); for (;;) Atomics.wait(at, 128, 0); }
    if (what === 'later') (async () => { setInterval(() => {}, 1000); const w = Atomics.waitAsync(at, 140, 0); parentPort.postMessage('waiting'); parentPort.postMessage([await w.value]); })();
  });
} else (async () => {
  const module = new WebAssembly.Module(Buffer.from(T, 'base64')), memory = new WebAssembly.Memory({ initial: 2, maximum: 200, shared: true }), x = made(module, memory), at = new Int32Array(memory.buffer);
  const start = what => { const w = new Worker(__filename), got = [], wants = []; w.on('message', m => { const f = wants.shift(); if (f) f(m); else got.push(m); }).on('error', e => say('error', e)); w.postMessage({ load: { payload: { module, memory, what, other: memory } } }); return Object.assign(w, { next: () => got.length ? got.shift() : new Promise(ok => wants.push(ok)) }); };
  x.add(64, 77);
  // Alone.
  say(x.wait(0, 1, -1n), x.wait(0, 0, 1000000n), x.wait64(0, 0n, 0n), x.wait64(0, 5n, 0n), x.notify(0, 1)); tried('unaligned', () => x.wait(2, 0, 0n)); tried('unaligned', () => x.notify(2, 1)); tried('outside', () => x.wait(2 * 65536, 0, 0n)); tried('outside', () => x.notify(2 * 65536, 0));
  const u = new WebAssembly.Instance(new WebAssembly.Module(Buffer.from(U, 'base64'))).exports; tried('not shared', () => u.wait()); say(u.notify());
  tried('sent', () => structuredClone(new WebAssembly.Memory({ initial: 1 }))); const copy = structuredClone({ memory }).memory; say(copy === memory, copy instanceof WebAssembly.Memory, new Int32Array(copy.buffer)[16]); at[17] = 5; say(new Int32Array(copy.buffer)[17]);
  for (const v of [new WebAssembly.Table({ element: 'externref', initial: 1 }), new WebAssembly.Global({ value: 'i32' }, 1), new WebAssembly.Tag({ parameters: [] }), new WebAssembly.Instance(new WebAssembly.Module(Buffer.from(U, 'base64')))]) tried('sent', () => structuredClone(v));
  for (const v of [1, 's', null, undefined, [], {}, new Float64Array(2), new Uint8Array(2), new BigInt64Array(1)]) { tried('load', () => Atomics.load(v, 0)); tried('wait', () => Atomics.wait(v, 0, 0)); tried('notify', () => Atomics.notify(v, 0, 0)); }
  // Two threads: one waits in WebAssembly and in JavaScript, the other wakes it from both.
  const w = start('wait'); say(await w.next()); while (!Atomics.notify(at, 0)) await sleep(1); while (!x.notify(4, 5)) await sleep(1);
  say(memory.grow(150), x.size()); new Int32Array(memory.buffer)[150 * 16384] = 99; while (!x.notify(16, 1)) await sleep(1); say(await w.next()); await w.terminate();
  // Three that count together.
  const all = [1, 2, 3].map(() => start('count')); for (const c of all) await c.next(); if (at[33] < 3) await Atomics.waitAsync(at, 33, at[33]).value; for (const c of all) say(await c.next()); say(x.load(128), x.load(132)); await Promise.all(all.map(c => c.terminate()));
  // A thread that waits can be ended.
  for (const what of ['forever', 'forever in JavaScript']) { const f = start(what); await f.next(); say(await f.next()); await sleep(20); say(await f.terminate()); }
  // Waiting without standing still.
  tried('bad', () => Atomics.waitAsync(new Int32Array(4), 0, 0)); say(Atomics.waitAsync(at, 140, 1), Atomics.waitAsync(at, 140, 0, 0), Atomics.waitAsync.length, Atomics.waitAsync.name);
  const a = Atomics.waitAsync(at, 140, 0), b = Atomics.waitAsync(at, 140, 0, 20), keeps = setInterval(() => {}, 1000); say(a.async, a.value, Object.keys(a)); say(await b.value, Atomics.notify(at, 140), await a.value);
  const big = new BigInt64Array(memory.buffer), c = Atomics.waitAsync(big, 200, 0n), d = Atomics.waitAsync(big, 200, 0n); say(x.notify(1600, 1), await c.value, Atomics.notify(big, 200, 5), await d.value);
  const l = start('later'); await l.next(); say(await l.next()); say(x.notify(560, 1), await l.next()); await l.terminate(); clearInterval(keeps);
  Atomics.waitAsync(at, 141, 0); Atomics.waitAsync(at, 141, 0, 1e9).value.then(() => say('never'));
})();
