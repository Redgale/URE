// What this prints must be the same in URE as with Node on Linux.
import assert from 'node:assert';
import { exec, execFileSync, fork, spawn } from 'node:child_process';
import crypto from 'node:crypto';
import { EventEmitter, once } from 'node:events';
import fs from 'node:fs';
import http from 'node:http';
import { createRequire } from 'node:module';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { Readable, Transform } from 'node:stream';
import { pipeline } from 'node:stream/promises';
import { setTimeout as wait } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import util, { promisify } from 'node:util';
import { Worker, isMainThread, parentPort, workerData } from 'node:worker_threads';
import zlib from 'node:zlib';

const me = fileURLToPath(import.meta.url), say = (...a) => console.log(...a);
if (!isMainThread) { const a = new Int32Array(workerData); Atomics.add(a, 0, 5); Atomics.notify(a, 0); parentPort.on('message', m => { parentPort.postMessage({ twice: m * 2, map: new Map([[1, new Date(0)]]) }); parentPort.close(); }); }
else if (process.argv[2] === 'child') { process.on('message', m => { process.send({ got: m }); process.disconnect(); }); }
else {
  say(process.version.split('.')[0], process.platform, path.basename(process.execPath), process.argv.length, os.EOL === '\n');
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'node-')), at = n => path.join(dir, n);
  fs.writeFileSync(at('a.txt'), 'one\ntwo\n'); fs.appendFileSync(at('a.txt'), 'three\n'); fs.symlinkSync('a.txt', at('l')); fs.mkdirSync(at('d/e'), { recursive: true }); await fs.promises.copyFile(at('l'), at('d/e/b.txt'));
  say(fs.readdirSync(dir, { recursive: true }).sort(), fs.readlinkSync(at('l')), fs.statSync(at('l')).size, fs.lstatSync(at('l')).isSymbolicLink());
  try { fs.readFileSync(at('none')); } catch (e) { say(e.code, e.syscall, e.errno); }
  await pipeline(fs.createReadStream(at('a.txt')), new Transform({ transform(c, _, f) { f(null, String(c).toUpperCase()); } }), zlib.createGzip(), fs.createWriteStream(at('a.gz')));
  say(zlib.gunzipSync(fs.readFileSync(at('a.gz'))).toString(), zlib.brotliDecompressSync(zlib.brotliCompressSync('brotli'.repeat(50))).length, zlib.crc32('ure'));
  say(crypto.createHash('sha256').update('ure').digest('hex'), crypto.createHmac('sha1', 'k').update('v').digest('base64'), crypto.randomBytes(8).length);
  const { publicKey, privateKey } = crypto.generateKeyPairSync('ed25519'); say(crypto.verify(null, Buffer.from('x'), publicKey, crypto.sign(null, Buffer.from('x'), privateKey)));
  say(execFileSync('sh', ['-c', 'echo $A; exit 0'], { env: { ...process.env, A: 'from the environment' }, encoding: 'utf8' }).trim());
  const c = spawn('cat'); c.stdin.end('through cat'); say(await Readable.from(c.stdout).toArray().then(b => Buffer.concat(b).toString()), (await once(c, 'close')));
  await promisify(exec)('echo out; echo err >&2; exit 3').catch(e => say(e.code, e.stdout, e.stderr));
  const f = fork(me, ['child']); f.send({ hello: [1, 2] }); say((await once(f, 'message'))[0]);
  const shared = new SharedArrayBuffer(4), w = new Worker(me, { workerData: shared }), ended = once(w, 'exit'); w.postMessage(21); say((await once(w, 'message'))[0], Atomics.load(new Int32Array(shared), 0), await ended);
  const s = http.createServer(async (q, r) => { let b = ''; for await (const x of q) b += x; r.setHeader('x-test', q.method); r.end(JSON.stringify({ url: q.url, b })); }); s.listen(0, '127.0.0.1'); await once(s, 'listening');
  const q = http.request({ port: s.address().port, host: '127.0.0.1', method: 'POST', path: '/p?q=1' }); q.end('body'); const [r] = await once(q, 'response'); let text = ''; for await (const x of r) text += x; say(r.statusCode, r.headers['x-test'], text); s.close();
  const e = net.connect({ port: 1, host: '127.0.0.1' }); say((await once(e, 'error').catch(x => [x]))[0].code);
  const order = []; setTimeout(() => order.push('timeout'), 1); setImmediate(() => order.push('immediate')); process.nextTick(() => order.push('tick')); Promise.resolve().then(() => order.push('promise')); await wait(30); say(order.slice(0, 2), order.length);
  const em = new EventEmitter(); em.once('x', v => say('event', v)); em.emit('x', 1); say(em.emit('x', 2));
  say(util.inspect({ a: [1, { b: new Set(['x']) }], f() {}, [Symbol('s')]: 1n, d: new Date(0), r: /x/g, e: class A {} }, { depth: 4 }), util.format('%s %d %j', 'a', 1.5, { a: 1 }));
  say(new URL('../b?x=1#h', 'https://a.test/c/d').href, new URLSearchParams({ a: '1 2' }).toString(), structuredClone(new Map([['a', [1]]])), Buffer.from('héllo').toString('base64'), new TextDecoder().decode(new Uint8Array([226, 130, 172])));
  fs.writeFileSync(at('m.cjs'), 'exports.v = require("node:path").basename(__filename); exports.main = require.main === module;'); say(createRequire(me)(at('m.cjs')), (await import(at('m.cjs'))).default.v);
  fs.writeFileSync(at('t.mjs'), 'export const x = await Promise.resolve(7); export default import.meta.filename.endsWith("t.mjs");'); say(await import(at('t.mjs')));
  fs.writeFileSync(at('made.cjs'), 'const run = text => new Function(text)(); module.exports = () => [run("return import(`./t.mjs`)"), eval("import(`./t.mjs`)"), run("return eval(\\"import(`./t.mjs`)\\")"), run("return import(`./none.mjs`)")];');
  for (const p of createRequire(me)(at('made.cjs'))()) await p.then(m => say(m.x), e => say(e.code, e.message.replaceAll(dir, '')));
  try { assert.deepStrictEqual({ a: 1, b: [1, 2] }, { a: 1, b: [1, 3] }); } catch (x) { say(x.message); }
  const err = new Error('outer', { cause: new TypeError('inner') }); say(err.cause.name, err.stack.split('\n')[0]); fs.rmSync(dir, { recursive: true }); say(fs.existsSync(dir));
  process.on('exit', c => say('exit', c)); process.exitCode = 4;
}
