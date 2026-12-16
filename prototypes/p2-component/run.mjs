// Prototype P2: a Rust wasm32-wasip2 component, transpiled by jco, running in Chrome with host-supplied imports.
// Setup in an empty directory (kept out of URE's own dependencies):
//   npm i @bytecodealliance/jco@1.43.0 @bytecodealliance/preview2-shim@0.32.0 esbuild
//   rustc --target wasm32-wasip2 -O h.rs -o h.wasm
//   npx jco transpile h.wasm -o out --name h --instantiation async --no-typescript && mkdir www
//   copy this file there (fix the playwright-core path) and run: CHROME=... node run.mjs
import { build } from 'esbuild'; import http from 'http'; import fs from 'fs'; import { createRequire } from 'module';
const { chromium } = createRequire(new URL('../../package.json', import.meta.url))('playwright-core');
fs.writeFileSync('entry.js', `import {instantiate} from './out/h.js'; import {WASIShim} from '@bytecodealliance/preview2-shim/instantiation'; import {_setArgs,_setStdin,_setStdout} from '@bytecodealliance/preview2-shim/cli'; _setArgs(['h','x y']); let sent=false; _setStdin({blockingRead(){ if(sent) throw {tag:'closed'}; sent=true; return new TextEncoder().encode('hello component'); }}); _setStdout({write(b){console.log(new TextDecoder().decode(b));},blockingFlush(){}}); const t=performance.now(); try{ const i=await instantiate(async u=>WebAssembly.compileStreaming(fetch('/'+u)), new WASIShim().getImportObject()); const r=i.run??i['wasi:cli/run']; r.run(); console.log('done ms',performance.now()-t);}catch(e){console.log('ERR '+(e.stack||e))}`);
await build({ entryPoints:['entry.js'], bundle:true, format:'esm', outfile:'www/e.js', platform:'browser', conditions:['browser'], external:['node:*'], logLevel:'error' });
for (const f of fs.readdirSync('out')) if (f.endsWith('.wasm')) fs.copyFileSync('out/'+f,'www/'+f);
const s=http.createServer((q,r)=>{const f='www'+q.url;if(q.url==='/')return r.writeHead(200,{'content-type':'text/html'}).end('<script type=module src=/e.js></script>');if(!fs.existsSync(f))return r.writeHead(404).end();r.writeHead(200,{'content-type':f.endsWith('wasm')?'application/wasm':'text/javascript'}).end(fs.readFileSync(f));}).listen(0);
const b=await chromium.launch({executablePath:process.env.CHROME}); const p=await b.newPage(); p.on('console',m=>console.log('[page]',m.text())); p.on('pageerror',e=>console.log('[err]',e.message)); await p.goto('http://127.0.0.1:'+s.address().port); await p.waitForTimeout(2000); await b.close(); s.close();
