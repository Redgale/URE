// Programs from elsewhere, threads, permissions, and browsers with fewer features. Needs `cargo xtask build`.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { describe, test } from 'node:test';
import wabt from 'wabt';
import { ROOT, app, boot, dropFolder, file, launch, sh, tempFolder, terminal, until, win } from './helpers.mjs';

const wat = async (src, features = {}) => Buffer.from((await wabt()).parseWat('t.wat', src, features).toBinary({}).buffer);
const PRINT = `(func $print (param $at i32) (param $len i32) (i32.store (i32.const 0) (local.get $at)) (i32.store (i32.const 4) (local.get $len)) (drop (call $write (i32.const 1) (i32.const 0) (i32.const 1) (i32.const 8))))`;
const WRITE = `(import "wasi_snapshot_preview1" "fd_write" (func $write (param i32 i32 i32 i32) (result i32)))`;
const THREADS = `(module ${WRITE} (import "wasi" "thread-spawn" (func $spawn (param i32) (result i32))) (import "env" "memory" (memory 1 1 shared)) (data (i32.const 64) "from a thread\\n") (data (i32.const 96) "joined\\n") ${PRINT}
  (func (export "wasi_thread_start") (param $tid i32) (param $arg i32) (call $print (i32.const 64) (i32.const 14)) (i32.atomic.store (i32.const 32) (local.get $arg)) (drop (memory.atomic.notify (i32.const 32) (i32.const 1))))
  (func (export "_start") (if (i32.lt_s (call $spawn (i32.const 7)) (i32.const 1)) (then unreachable)) (drop (memory.atomic.wait32 (i32.const 32) (i32.const 0) (i64.const 5000000000))) (if (i32.ne (i32.atomic.load (i32.const 32)) (i32.const 7)) (then unreachable)) (call $print (i32.const 96) (i32.const 7))) (export "memory" (memory 0)))`;
/** Runs a test body on a fresh folder and cleans up. */
const on = async (o, f) => { const folder = tempFolder(); let b; try { b = await (o.open ?? boot)({ folder, ...o }); await f(b, folder); assert.deepEqual(b.errors, []); } finally { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); } };

for (const build of ['st', 'mt']) describe(`programs and permissions, ${build}`, { timeout: 90000 }, () => {
  test('a program built elsewhere runs from Files; a native one is refused with the reason', () => on({ build }, async ({ page }, folder) => {
    fs.writeFileSync(path.join(folder, 'home/user/hello.wasm'), await wat(`(module ${WRITE} (memory (export "memory") 1) (data (i32.const 64) "hello from wasm\\n") ${PRINT} (func (export "_start") (call $print (i32.const 64) (i32.const 16))))`));
    fs.copyFileSync('/bin/true', path.join(folder, 'home/user/native'));
    await app(page, 'Files'); await file(page, 'hello.wasm').dblclick();
    await page.locator('.term-screen:has-text("hello from wasm")').waitFor(); await page.locator('.term-screen:has-text("The program ended with code 0")').waitFor();
    await page.keyboard.press('Enter'); await terminal(page);
    assert.match((await sh(page, './native')).replaceAll('\n', ''), /native machine code; URE never emulates CPUs/);
  }));
  test(build === 'mt' ? 'WASI threads share memory and run in parallel workers' : 'a threaded program is refused with the reason', () => on({ build }, async ({ page }, folder) => {
    fs.writeFileSync(path.join(folder, 'home/user/threads.wasm'), await wat(THREADS, { threads: true })); await terminal(page);
    const out = await sh(page, './threads.wasm'); if (build === 'mt') assert.equal(out, 'from a thread\njoined'); else assert.match(out, /multithreaded build/);
  }));
  test('a program that never stops computing is interrupted, and closing a terminal ends its programs', () => on({ build }, async ({ page }, folder) => {
    fs.writeFileSync(path.join(folder, 'home/user/spin.wasm'), await wat('(module (memory (export "memory") 1) (func (export "_start") (loop (br 0))))')); await terminal(page);
    await page.keyboard.type('clear\n./spin.wasm\n'); await page.waitForTimeout(500); await page.keyboard.press('Control+c'); assert.equal(await sh(page, 'echo back'), 'back');
    await page.keyboard.type('sleep 900 | ./spin.wasm\n'); await app(page, 'System Monitor'); const running = win(page, 'monitor').locator('tbody tr:has-text("running")'); await until(async () => await running.count() === 3, 'three programs');
    await win(page, 'terminal').locator('.close').click(); await until(async () => await running.count() === 0, 'every program to end');
  }));
  test('hundreds of short programs, and dozens at once', () => on({ build }, async ({ page }, folder) => {
    await terminal(page); const t = Date.now();
    for (let i = 0; i < 6; i++) assert.equal(await sh(page, `${'true;'.repeat(50)}echo ok`).then(s => s.split('\n').at(-1)), 'ok'); console.log(`${build}: 300 programs in ${Date.now() - t} ms`);
    fs.writeFileSync(path.join(folder, 'home/user/many'), 'sleep 300 &\n'.repeat(70)); assert.match(await sh(page, 'source many'), /^sh: try again: too many programs are running at once$/m); await win(page, 'terminal').locator('.close').click(); await terminal(page);
    assert.equal(await sh(page, `seq 5${' | cat'.repeat(30)} | tail -n 1`).then(s => s.split('\n').at(-1)), '5');
  }));
  test('the system monitor takes away write access from a running program', () => on({ build }, async ({ page }, folder) => {
    await terminal(page); assert.equal(await sh(page, 'echo 1 > a; cat a'), '1');
    await app(page, 'System Monitor'); await win(page, 'monitor').locator('tr:has-text("sh")').first().click(); await win(page, 'monitor').locator('button:has-text("Make read-only")').click();
    await page.locator('.detail:has-text("May change: nothing")').waitFor(); await win(page, 'monitor').locator('.close').click();
    assert.match(await sh(page, 'echo 2 > a; cat a'), /[Pp]ermission denied[^]*\n1$/); // Files reach the folder a moment after they are written.
    await until(() => fs.readFileSync(path.join(folder, 'home/user/a'), 'utf8') === '1\n', 'the first contents in the folder');
  }));
  test('a folder with other files is left alone unless confirmed, and its files are kept', () => on({ build, open: async o => { fs.writeFileSync(path.join(o.folder, 'photo.jpg'), 'mine'); return launch(o); } }, async ({ page }, folder) => {
    await page.waitForSelector('.boot'); await dropFolder(page, '.boot', folder); await page.locator('dialog:has-text("not empty (1 item)") button:has-text("Cancel")').click();
    await page.waitForTimeout(100); assert.deepEqual(fs.readdirSync(folder), ['photo.jpg']);
    await dropFolder(page, '.boot', folder); await page.locator('dialog button.primary').click(); await page.waitForSelector('.taskbar'); assert.equal(fs.readFileSync(path.join(folder, 'photo.jpg'), 'utf8'), 'mine');
  }));
});

describe('browsers with fewer features', { timeout: 90000 }, () => {
  const noPicker = () => { delete globalThis.showDirectoryPicker; };
  test('without folder access, files live in browser storage and survive a reload', () => on({ build: 'mt', open: launch, init: noPicker }, async ({ page }) => {
    await page.click('button:has-text("Use this browser’s storage")'); await page.waitForSelector('.taskbar'); await terminal(page); await sh(page, 'echo kept > k');
    await page.locator('.saving:has-text("Saved")').waitFor(); await page.waitForTimeout(400); await page.reload();
    await page.click('button:has-text("Use this browser’s storage")'); await page.waitForSelector('.taskbar'); await terminal(page); assert.equal(await sh(page, 'cat k'), 'kept');
  }));
  test('a temporary system says so, and moves to another by ZIP export and import', () => on({ build: 'st', open: launch }, async ({ page }, folder) => {
    const zip = path.join(folder, 'out.zip'), temporary = async () => { await page.click('button:has-text("Try without saving")'); await page.waitForSelector('.saving:has-text("Not saved anywhere")'); };
    await temporary(); await terminal(page); await sh(page, 'mkdir -p Projects/a; echo moved > Projects/a/x; ln -s a/x Projects/l');
    await app(page, 'Settings'); const [d] = await Promise.all([page.waitForEvent('download'), win(page, 'settings').locator('button:has-text("Export as ZIP")').click()]); await d.saveAs(zip);
    assert.match(execFileSync('unzip', ['-l', zip], { encoding: 'utf8' }), /home\/user\/Projects\/a\/x/);
    await win(page, 'settings').locator('button:has-text("Show licences")').click(); await page.waitForFunction(() => document.querySelector('.window[data-app=editor] textarea')?.value.includes('coreutils 0.9.0'));
    page.on('dialog', d => d.accept()); await page.reload(); await temporary(); await app(page, 'Settings');
    const [chooser] = await Promise.all([page.waitForEvent('filechooser'), win(page, 'settings').locator('button:has-text("Import a ZIP")').click()]); await chooser.setFiles(zip); await page.locator('dialog button.primary').click();
    await page.locator('.toast:has-text("Imported")').waitFor(); await terminal(page); assert.equal(await sh(page, 'cat Projects/a/x; readlink Projects/l; cat Projects/l'), 'moved\na/x\nmoved');
  }));
  test('the multithreaded file without isolation headers falls back to JSPI', () => on({ build: 'st', open: async o => { fs.copyFileSync(path.join(ROOT, 'dist/ure-mt.html'), path.join(o.folder, 'ure.html')); return launch({ ...o, dir: o.folder }); } }, async ({ page }) => {
    await page.click('button:has-text("Try without saving")'); await terminal(page); assert.equal(await sh(page, 'echo works | cat'), 'works');
  }));
  // A launcher that opens HTML files as blob: URLs in new tabs, which keep the isolation of the page that made them. An inline
  // script's address is then empty, and a blob: URL cannot resolve it.
  test('the multithreaded file opened from a blob: URL by an isolated page has its threads', () => on({ build: 'mt', open: async o => {
    const dir = tempFolder(); process.on('exit', () => fs.rmSync(dir, { recursive: true, force: true })); fs.copyFileSync(path.join(ROOT, 'dist/ure-mt.html'), path.join(dir, 'ure-mt.html'));
    fs.writeFileSync(path.join(dir, 'launcher.html'), '<!DOCTYPE html><title>launcher</title><link rel="icon" href="data:,">'); return launch({ ...o, dir });
  } }, async ({ page, context, server }, folder) => {
    await page.goto(`${server.origin}/launcher.html`); assert.equal(await page.evaluate(() => crossOriginIsolated), true);
    const [tab] = await Promise.all([context.waitForEvent('page'), page.evaluate(async () => {
      const html = await (await fetch('ure-mt.html')).text(); open(URL.createObjectURL(new Blob([html], { type: 'text/html' })));
    })]);
    const errors = []; tab.on('pageerror', e => errors.push(String(e))); tab.on('console', m => { if (m.type() === 'error') errors.push(m.text()); });
    await tab.waitForLoadState(); assert.match(tab.url(), /^blob:/); assert.equal(await tab.evaluate(() => crossOriginIsolated), true);
    await tab.waitForSelector('.boot', { timeout: 30000 }).catch(() => {}); assert.deepEqual(errors, []);
    await dropFolder(tab, '.boot', folder); await tab.waitForSelector('.taskbar');
    fs.writeFileSync(path.join(folder, 'home/user/threads.wasm'), await wat(THREADS, { threads: true })); await terminal(tab);
    assert.equal(await sh(tab, './threads.wasm'), 'from a thread\njoined');
    // The Browser's engine runs in a frame of that tab: only it can say that there is no network.
    fs.writeFileSync(path.join(folder, 'etc/wisp.conf'), 'off\n'); await app(tab, 'Browser'); await tab.getByLabel('Address or search').fill('http://site.test/'); await tab.keyboard.press('Enter'); await tab.getByText('The network is off').waitFor({ timeout: 90000 }); assert.deepEqual(errors, []);
  }));
});
