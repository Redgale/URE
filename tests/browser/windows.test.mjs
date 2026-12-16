// Windows opened by programs: drawing, input, closing. Uses crates/ure-sys/examples/events.rs, which prints every event it gets.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { after, before, describe, test } from 'node:test';
import { ROOT, boot, screen, sh, tempFolder, terminal, until, win } from './helpers.mjs';

const pixel = (page, x, y) => win(page, 'program').locator('canvas').evaluate((c, [x, y]) => [...c.getContext('2d').getImageData(x, y, 1, 1).data], [x, y]);
for (const build of ['st', 'mt']) describe(`program windows, ${build}`, { timeout: 120000 }, () => {
  let b, folder; const w = () => win(b.page, 'program'), log = () => { const f = path.join(folder, 'home/user/log'); return fs.existsSync(f) ? fs.readFileSync(f, 'utf8') : ''; };
  const start = async args => { await b.page.keyboard.type(`clear\n./events.wasm ${args}\n`); await w().waitFor(); await until(async () => (await w().locator('canvas').getAttribute('width')) !== '300' || args === 'frames', 'a picture'); };
  before(async () => {
    execFileSync('cargo', ['build', '--quiet', '--release', '-p', 'ure-sys', '--example', 'events', '--target', 'wasm32-wasip1', '--target-dir', 'target/guest'], { cwd: ROOT, stdio: 'inherit' });
    folder = tempFolder(); b = await boot({ build, folder, viewport: { width: 1400, height: 900 } });
    fs.copyFileSync(path.join(ROOT, 'target/guest/wasm32-wasip1/release/examples/events.wasm'), path.join(folder, 'home/user/events.wasm')); await terminal(b.page);
  });
  after(async () => { const e = b?.errors ?? []; await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); assert.deepEqual(e, []); });

  test('a window has the size, title and picture the program asked for', async () => {
    await start('| tee log'); const box = await w().locator('canvas').boundingBox(); assert.deepEqual([box.width, box.height], [400, 240]);
    await until(async () => (await w().getAttribute('aria-label')) === 'Events 400x240', 'the title'); assert.deepEqual(await pixel(b.page, 200, 100), [0, 200, 0, 255]);
    assert.equal(await b.page.locator('.taskbar .task:has-text("Events 400x240")').count(), 1); await until(() => log().startsWith('Resize { width: 400, height: 240, scale: 100 }\n'), log);
  });
  test('pointer, wheel, keys and text reach the program', async () => {
    const { page } = b, at = await w().locator('canvas').boundingBox(), key = page.keyboard;
    await page.mouse.move(at.x + 50, at.y + 60); await page.mouse.down(); await page.mouse.move(at.x + 70, at.y + 80); await page.mouse.up(); await page.mouse.click(at.x + 5, at.y + 6, { button: 'right' }); await page.mouse.wheel(0, 120);
    await key.press('a'); await key.press('ArrowLeft'); await key.press('Tab'); await key.press('Control+s'); await key.insertText('日本語 and a longer text from an input method');
    // The log is a file that stays open, which URE saves every two seconds.
    await until(() => log().includes('method")'), log); let rest = log();
    for (const t of ['Focus(true)', 'Pointer { action: Down, x: 50, y: 60, button: 0, buttons: 1, modifiers: 0 }', 'Pointer { action: Move, x: 70, y: 80, button: 0, buttons: 1', 'Pointer { action: Up, x: 70, y: 80, button: 0, buttons: 0', 'Pointer { action: Down, x: 5, y: 6, button: 2, buttons: 4', 'Wheel { x: 5, y: 6, dx: 0, dy: 120',
      'Key { down: true, repeat: false, key: 4, symbol: 97, modifiers: 0 }', 'Text("a")', 'Key { down: false, repeat: false, key: 4', 'key: 80, symbol: 0', 'key: 43', 'key: 22, symbol: 115, modifiers: 2 }']) { const i = rest.indexOf(t); assert.notEqual(i, -1, `${t} in\n${log()}`); if (t !== 'Focus(true)') rest = rest.slice(i); }
    assert.equal([...log().matchAll(/^Text\("(.*)"\)$/gm)].map(m => m[1]).join(''), 'a日本語 and a longer text from an input method', 'typed text is complete and shortcuts are not text');
  });
  test('resizing and closing are up to the program', async () => {
    const { page } = b; await page.keyboard.press('Alt+Shift+ArrowUp'); await until(async () => /Events 1\d\d\dx/.test(await w().getAttribute('aria-label')), 'the new size'); assert.ok(!/key: 82/.test(log()), 'window shortcuts stay with the desktop');
    await page.keyboard.press('Alt+Shift+ArrowUp'); await until(async () => (await w().getAttribute('aria-label')) === 'Events 400x240', 'the old size'); await w().locator('.close').click(); await w().waitFor({ state: 'detached' }); await until(() => log().trimEnd().split('\n').includes('Close'), log);
  });
  test('a program that ignores the request to close can be stopped', async () => {
    const { page } = b; await win(page, 'terminal').locator('.term-screen').click(); await start('deaf'); assert.deepEqual(await pixel(page, 2, 2), [200, 0, 0, 255]); await w().locator('.close').click(); assert.equal(await page.locator('dialog').count(), 0);
    await page.waitForTimeout(2200); await w().locator('.close').click(); await page.locator('dialog button:has-text("Force stop")').click(); await w().waitFor({ state: 'detached' }); await until(async () => /\$\s*$/.test((await screen(page)).trimEnd()), 'the prompt');
  });
  test('full HD pictures keep up with the screen', async () => {
    const { page } = b; await win(page, 'terminal').locator('.term-screen').click(); const out = await sh(page, './events.wasm frames', 30000); const ms = Number(/60 frames in (\d+) ms/.exec(out)?.[1]); console.log(`${build}: ${out}`); assert.ok(ms > 500 && ms < 4000, out);
  });
});
