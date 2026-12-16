// Prototype P1: measures the three riskiest host assumptions in a real browser.
// Usage: CHROME=/path/to/chrome node prototypes/p1-host-risks/run.mjs
import http from 'node:http';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { chromium } from 'playwright-core';
import wabtInit from 'wabt';

const wabt = await wabtInit();
const wat = `(module (import "h" "c" (func $c (param i32) (result i32)))
 (func (export "run") (param $n i32) (result i32) (local $s i32)
  (loop $l (local.set $s (i32.add (local.get $s) (call $c (local.get $n))))
   (br_if $l (local.tee $n (i32.sub (local.get $n) (i32.const 1))))) (local.get $s)))`;
const wasm = Buffer.from(wabt.parseWat('x.wat', wat).toBinary({}).buffer);

const kernel = `onmessage = e => { const p = e.ports[0];
  if (e.data.sab) { const c = new Int32Array(e.data.sab); p.onmessage = m => { c[1] = m.data; Atomics.store(c,0,1); Atomics.notify(c,0); }; }
  else p.onmessage = m => p.postMessage(m.data); };`;
const guest = `onmessage = async e => { const { mode, n, wasm, port, sab } = e.data; const mod = await WebAssembly.compile(wasm);
  let t, r;
  if (mode === 'sab') { const c = new Int32Array(sab);
    const i = await WebAssembly.instantiate(mod, { h: { c: x => { Atomics.store(c,0,0); port.postMessage(x); Atomics.wait(c,0,0); return c[1]; } } });
    t = performance.now(); r = i.exports.run(n);
  } else { let res; port.onmessage = m => res(m.data);
    const i = await WebAssembly.instantiate(mod, { h: { c: new WebAssembly.Suspending(x => new Promise(k => { res = k; port.postMessage(x); })) } });
    const run = WebAssembly.promising(i.exports.run); t = performance.now(); r = await run(n); }
  postMessage({ us: (performance.now() - t) * 1000 / n, ok: r === n * (n + 1) / 2 }); };`;

function serve(isolated) {
  return new Promise(res => { const s = http.createServer((q, r) => {
    const h = { 'content-type': 'text/html' };
    if (isolated) { h['cross-origin-opener-policy'] = 'same-origin'; h['cross-origin-embedder-policy'] = 'require-corp'; }
    if (q.url === '/k.js') { h['content-type'] = 'text/javascript'; r.writeHead(200, h); return r.end(kernel); }
    if (q.url === '/g.js') { h['content-type'] = 'text/javascript'; r.writeHead(200, h); return r.end(guest); }
    r.writeHead(200, h); r.end('<!doctype html><title>p1</title><body style="height:400px">');
  }); s.listen(PORT, '127.0.0.1', () => res(s)); });
}

const rpc = async ({ mode, n, wasm }) => {
  const k = new Worker('/k.js'), g = new Worker('/g.js'), ch = new MessageChannel();
  const sab = mode === 'sab' ? new SharedArrayBuffer(8) : undefined;
  k.postMessage({ sab }, [ch.port1]);
  const out = new Promise((res, rej) => { g.onmessage = e => res(e.data); g.onerror = e => rej(new Error(e.message)); });
  g.postMessage({ mode, n, wasm: new Uint8Array(wasm), port: ch.port2, sab }, [ch.port2]);
  const r = await out; k.terminate(); g.terminate(); return r;
};
const fsBench = async (dir) => {
  const time = async (n, f) => { const t = performance.now(); for (let i = 0; i < n; i++) await f(i); return +((performance.now() - t) / n).toFixed(3); };
  const w = async (name, data) => { const h = await dir.getFileHandle(name, { create: true }); const s = await h.createWritable(); await s.write(data); await s.close(); };
  const d = await dir.getDirectoryHandle('many', { create: true });
  const r = { write4kMs: await time(50, i => w('a' + i, new Uint8Array(4096))), write1MMs: await time(5, i => w('b' + i, new Uint8Array(1 << 20))) };
  r.createEmptyMs = await time(200, i => d.getFileHandle('f' + i, { create: true }));
  r.read4kMs = await time(50, async i => (await (await dir.getFileHandle('a' + i)).getFile()).arrayBuffer());
  let t = performance.now(), c = 0; for await (const _ of d.entries()) c++; r.list200Ms = +(performance.now() - t).toFixed(2); r.listed = c;
  const f = await dir.getFileHandle('a0'); r.fileMove = await f.move?.('moved').then(() => 'ok', e => String(e)) ?? 'absent';
  r.dirMove = typeof d.move === 'function' ? await d.move('many2').then(() => 'ok', e => String(e)) : 'absent';
  return r;
};
const journalBench = async () => {
  const src = `onmessage=async()=>{const r=await navigator.storage.getDirectory();const f=await r.getFileHandle('j',{create:true});const a=await f.createSyncAccessHandle();
   const b=new Uint8Array(4096);let t=performance.now();let o=0;for(let i=0;i<500;i++){o+=a.write(b,{at:o});a.flush();}const ms=(performance.now()-t)/500;a.close();postMessage(ms)}`;
  const w = new Worker(URL.createObjectURL(new Blob([src])));
  return new Promise((res, rej) => { w.onmessage = e => res(+e.data.toFixed(4)); w.onerror = e => rej(new Error(e.message)); w.postMessage(0); });
};

const profile = fs.mkdtempSync(path.join(os.tmpdir(), 'ure-p1-')), disk = path.join(profile, 'root'); fs.mkdirSync(disk);
// Chrome stores "allow on every visit" as content settings. Seed that grant for this temp folder in this temp profile only.
const PORT = 41731, originKey = `http://127.0.0.1:${PORT},*`;
fs.mkdirSync(path.join(profile, 'p/Default'), { recursive: true });
fs.writeFileSync(path.join(profile, 'p/Default/Preferences'), JSON.stringify({ profile: { content_settings: { exceptions: {
  file_system_access_extended_permission: { [originKey]: { setting: 1 } },
  file_system_access_chooser_data: { [originKey]: { setting: { 'chosen-objects': [{ 'display-name': 'root', 'is-directory': true, path: disk, readable: true, writable: true }] } } },
} } } }));
const ctx = await chromium.launchPersistentContext(path.join(profile, 'p'), { executablePath: process.env.CHROME, headless: true });
const report = { browser: ctx.browser()?.version() };
for (const isolated of [true, false]) {
  const s = await serve(isolated), url = `http://127.0.0.1:${s.address().port}/`, page = await ctx.newPage();
  await page.goto(url);
  const key = isolated ? 'isolated' : 'notIsolated';
  report[key] = await page.evaluate(() => ({ crossOriginIsolated, sab: typeof SharedArrayBuffer, jspi: 'Suspending' in WebAssembly, picker: 'showDirectoryPicker' in window }));
  for (const mode of isolated ? ['sab', 'jspi'] : ['jspi']) report[key][mode] = await page.evaluate(rpc, { mode, n: 20000, wasm: [...wasm] }).catch(e => String(e));
  if (isolated) {
    report.opfs = await page.evaluate(`navigator.storage.getDirectory().then(${fsBench})`).catch(e => String(e));
    report.opfsJournalAppendFlush4kMs = await page.evaluate(journalBench).catch(e => String(e));
    // Real-disk handle: drop the folder onto the page, then ask for write access.
    await page.evaluate(() => { window.drop = new Promise(r => { ondragover = e => e.preventDefault(); ondrop = async e => { e.preventDefault(); r(await e.dataTransfer.items[0].getAsFileSystemHandle()); }; }); });
    const cdp = await ctx.newCDPSession(page);
    const data = { items: [], files: [disk], dragOperationsMask: 1 };
    for (const type of ['dragEnter', 'dragOver', 'drop']) await cdp.send('Input.dispatchDragEvent', { type, x: 100, y: 100, data });
    report.disk = { kind: await page.evaluate(() => Promise.race([window.drop.then(h => (window.h = h).kind), new Promise(r => setTimeout(r, 3000, 'no drop'))])) };
    report.disk.query = await page.evaluate(() => h.queryPermission({ mode: 'readwrite' })).catch(e => String(e));
    await page.mouse.click(50, 50);
    report.disk.request = await page.evaluate(() => Promise.race([h.requestPermission({ mode: 'readwrite' }), new Promise(r => setTimeout(r, 3000, 'prompt pending'))])).catch(e => String(e));
    if (report.disk.request === 'granted') { report.disk.bench = await page.evaluate(`(${fsBench})(h)`).catch(e => String(e)); report.disk.onDisk = fs.readdirSync(disk).length; }
  }
  await page.close(); s.close();
}
await ctx.close(); fs.rmSync(profile, { recursive: true, force: true });
console.log(JSON.stringify(report, null, 1));
