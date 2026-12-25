// The released files in the installed Firefox, driven over WebDriver BiDi. Skipped when Firefox is not installed.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { pathToFileURL } from 'node:url';
import { ROOT, serve, until } from './helpers.mjs';

const binary = process.env.FIREFOX ?? 'firefox';
let version; try { version = execFileSync(binary, ['--version'], { encoding: 'utf8' }).trim(); } catch { /* not installed */ }

async function firefox(url) {
  const profile = fs.mkdtempSync(path.join(os.tmpdir(), 'ure-firefox-')), p = spawn(binary, ['--headless', '--no-remote', '--profile', profile, '--remote-debugging-port', '0', '--width', '1280', '--height', '800'], { stdio: ['ignore', 'ignore', 'pipe'] });
  const address = await new Promise((ok, fail) => { let s = ''; p.stderr.on('data', d => { s += d; const m = /ws:\/\/[\d.]+:\d+/.exec(s); if (m) ok(m[0]); }); p.on('exit', () => fail(new Error(s))); });
  const ws = new WebSocket(`${address}/session`), waiting = new Map(); let id = 0;
  await new Promise((ok, fail) => { ws.onopen = ok; ws.onerror = fail; });
  ws.onmessage = e => { const m = JSON.parse(e.data), w = waiting.get(m.id); if (w) { waiting.delete(m.id); m.type === 'error' ? w[1](new Error(m.message)) : w[0](m.result); } };
  const send = (method, params = {}) => new Promise((ok, fail) => { waiting.set(++id, [ok, fail]); ws.send(JSON.stringify({ id, method, params })); });
  await send('session.new', { capabilities: {} });
  const context = (await send('browsingContext.getTree')).contexts[0].context;
  await send('browsingContext.navigate', { context, url, wait: 'complete' });
  const run = async f => { const r = await send('script.evaluate', { expression: f, target: { context }, awaitPromise: true, userActivation: true }); if (r.type === 'exception') throw new Error(r.exceptionDetails.text); return r.result.value; };
  const type = text => send('input.performActions', { context, actions: [{ type: 'key', id: 'k', actions: [...text].flatMap(c => { const value = c === '\n' ? '' : c; return [{ type: 'keyDown', value }, { type: 'keyUp', value }]; }) }] });
  return { run, type, shot: async f => fs.writeFileSync(f, Buffer.from((await send('browsingContext.captureScreenshot', { context })).data, 'base64')), close: async () => { const done = new Promise(r => p.on('exit', r)); p.kill(); await done; fs.rmSync(profile, { recursive: true, force: true }); } };
}
const click = text => `[...document.querySelectorAll('button')].find(b => b.textContent.includes(${JSON.stringify(text)})).click()`;

test(`multithreaded build in ${version ?? 'Firefox'}: browser storage and programs`, { skip: !version, timeout: 720000 }, async () => {
  const s = await serve(path.join(ROOT, 'dist')), f = await firefox(`${s.origin}/ure-mt.html`);
  try {
    await until(() => f.run(`document.querySelector('.boot button')?.textContent ?? ''`), 'the start screen', 60000); const t = Date.now(); await f.run(click('Use this browser’s storage'));
    await until(() => f.run(`!!document.querySelector('.taskbar')`), async () => `the desktop: ${await f.run('document.body.innerText')}`, 240000); console.log(`first start: ${Date.now() - t} ms`); await f.run(click('URE')); await until(() => f.run(`!!document.querySelector('.menu [data-app]')`), 'the programs'); await f.run(click('Terminal'));
    const screen = () => f.run(`document.querySelector('.term-screen')?.innerText ?? ''`); await until(async () => (await screen()).includes('$'), 'a prompt', 60000); // The programs are still being stored: 5 s on a quiet computer.
    await f.type('seq 3 | sort -r > x; cat x\n'); await until(async () => (await screen()).includes('3\n2\n1'), screen);
    await f.type('yes\n'); await until(async () => (await screen()).includes('y\ny\ny'), screen); assert.equal(await f.run('1 + 1'), 2); await f.type('\x03');
    // Python is among what is still being put in place. Firefox's storage takes some 20 ms for each of thousands of files.
    await until(async () => !/Setting up/.test(await f.run('document.body.innerText')), 'the programs to be in place', 600000);
    // Threads need JSPI in both builds. Without it, programs hear that none can be started.
    const says = await f.run(`!!WebAssembly.Suspending`) ? '49' : "can't start new thread";
    await f.type('clear; python3 -c "import threading as t; t.Thread(target=lambda: print(7 * 7)).start()"\n'); await until(async () => (await screen()).includes(says), screen, 60000);
    if (process.env.SHOT) await f.shot(process.env.SHOT);
  } finally { await f.close(); s.close(); }
});
test(`single-threaded build in ${version ?? 'Firefox'}: opens from disk, says what is missing, and runs programs where JSPI exists`, { skip: !version, timeout: 300000 }, async () => {
  const f = await firefox(pathToFileURL(path.join(ROOT, 'dist/ure.html')).href);
  try {
    await until(() => f.run(`document.querySelector('.boot button')?.textContent ?? ''`), async () => `the start screen: ${await f.run('document.body.innerText')}`);
    const jspi = await f.run(`!!WebAssembly.Suspending`), says = await f.run('document.body.innerText');
    assert.match(says, /cannot open folders/); assert.equal(/cannot run programs/.test(says), !jspi, says);
    await f.run(click('Try without saving')); await until(() => f.run(`!!document.querySelector('.taskbar')`), async () => `the desktop: ${await f.run('document.body.innerText')}`, 240000);
    if (!jspi) return;
    await f.run(click('URE')); await until(() => f.run(`!!document.querySelector('.menu [data-app]')`), 'the programs'); await f.run(click('Terminal')); const screen = () => f.run(`document.querySelector('.term-screen')?.innerText ?? ''`); await until(async () => (await screen()).includes('$'), 'a prompt');
    await f.type('seq 3 | sort -r > x; cat x\n'); await until(async () => (await screen()).includes('3\n2\n1'), screen);
  } finally { await f.close(); }
});
