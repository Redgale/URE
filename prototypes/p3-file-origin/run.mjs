// Prototype P3: what works when URE is one HTML file opened straight from disk (file://)?
// Usage: CHROME=/path/to/chrome node prototypes/p3-file-origin/run.mjs
import fs from 'node:fs'; import os from 'node:os'; import path from 'node:path'; import { chromium } from 'playwright-core';
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'ure-p3-')), disk = path.join(tmp, 'root'), html = path.join(tmp, 'ure.html'); fs.mkdirSync(disk);
fs.writeFileSync(html, `<!doctype html><title>p3</title><body style="height:400px"><script>
const inner = "onmessage=async e=>{const m=await WebAssembly.compile(e.data);postMessage('nested '+(m instanceof WebAssembly.Module)+' jspi '+('Suspending' in WebAssembly))}";
const outer = "onmessage=async e=>{const r={};const t=async(n,f)=>{try{r[n]=await f()}catch(x){r[n]=x.name+': '+x.message}};" +
 "await t('opfs',async()=>{const d=await navigator.storage.getDirectory();const f=await d.getFileHandle('j',{create:true});const a=await f.createSyncAccessHandle();a.write(new Uint8Array(4));a.close();return 'ok'});" +
 "await t('idb',()=>new Promise((y,n)=>{const q=indexedDB.open('w',1);q.onsuccess=()=>y('ok');q.onerror=()=>n(q.error)}));" +
 "await t('locks',()=>navigator.locks.request('x',()=>'ok'));" +
 "await t('nestedWorker',()=>new Promise((y,n)=>{const w=new Worker(URL.createObjectURL(new Blob([e.data.inner])));w.onmessage=m=>y(m.data);w.onerror=x=>n(new Error(x.message||'blocked'));w.postMessage(new Uint8Array([0,97,115,109,1,0,0,0]))}));" +
 "if(e.data.dir){await t('folderHandleInWorker',async()=>{const h=await e.data.dir.getFileHandle('a.txt',{create:true});const w=await h.createWritable();await w.write('hi');await w.close();return 'wrote'})}postMessage(r)}";
window.probe = dir => new Promise((y,n)=>{const w=new Worker(URL.createObjectURL(new Blob([outer])));w.onmessage=m=>y(m.data);w.onerror=x=>n(new Error(x.message));w.postMessage({inner,dir})});
window.idb = (op,v) => new Promise((y,n)=>{const q=indexedDB.open('ure',1);q.onupgradeneeded=()=>q.result.createObjectStore('h');q.onerror=()=>n(q.error);q.onsuccess=()=>{const s=q.result.transaction('h','readwrite').objectStore('h');const r=op==='put'?s.put(v,'root'):s.get('root');r.onsuccess=()=>y(r.result);r.onerror=()=>n(r.error)}});
window.drop=new Promise(r=>{ondragover=e=>e.preventDefault();ondrop=async e=>{e.preventDefault();r(window.h=await e.dataTransfer.items[0].getAsFileSystemHandle())}});
</script>`);
const prof = path.join(tmp, 'p'), seed = key => ({ file_system_access_extended_permission: { [key]: { setting: 1 } }, file_system_access_chooser_data: { [key]: { setting: { 'chosen-objects': [{ 'display-name': 'root', 'is-directory': true, path: disk, readable: true, writable: true }] } } } });
fs.mkdirSync(path.join(prof, 'Default'), { recursive: true });
fs.writeFileSync(path.join(prof, 'Default/Preferences'), JSON.stringify({ profile: { content_settings: { exceptions: seed('file:///*,*') } } }));
const go = async f => { const c = await chromium.launchPersistentContext(prof, { executablePath: process.env.CHROME, headless: true }); try { const p = await c.newPage(); await p.goto('file://' + html); return await f(p, c); } finally { await c.close(); } };
const out = {};
out.page = await go(async (p, c) => {
  const r = await p.evaluate(() => ({ origin: String(origin), secure: isSecureContext, isolated: crossOriginIsolated, sab: typeof SharedArrayBuffer, picker: 'showDirectoryPicker' in window, jspi: 'Suspending' in WebAssembly, gzip: 'DecompressionStream' in window }));
  const cdp = await c.newCDPSession(p); for (const type of ['dragEnter', 'dragOver', 'drop']) await cdp.send('Input.dispatchDragEvent', { type, x: 100, y: 100, data: { items: [], files: [disk], dragOperationsMask: 1 } });
  r.drop = await p.evaluate(() => Promise.race([drop.then(h => h.kind), new Promise(r => setTimeout(r, 3000, 'none'))]));
  await p.mouse.click(40, 40); r.permission = await p.evaluate(() => Promise.race([h.requestPermission({ mode: 'readwrite' }), new Promise(r => setTimeout(r, 3000, 'prompt pending'))])).catch(String);
  r.worker = await p.evaluate(g => probe(g ? window.h : null), r.permission === 'granted').catch(String);
  r.storeHandle = await p.evaluate(() => idb('put', window.h).then(() => 'ok')).catch(String); return r;
});
out.afterRestart = await go(p => p.evaluate(async () => { const h = await idb('get'); return { kind: h?.kind, permission: await h?.queryPermission({ mode: 'readwrite' }) }; }).catch(String));
out.onDisk = fs.readdirSync(disk); fs.rmSync(tmp, { recursive: true, force: true }); console.log(JSON.stringify(out, null, 1));
