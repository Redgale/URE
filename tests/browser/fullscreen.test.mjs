// The full screen button, and that the keyboard really belongs to URE while it is on. Needs `cargo xtask build`.
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import readline from 'node:readline';
import { describe, test } from 'node:test';
import { ROOT, app, boot, screen, sh, tempFolder, terminal, until, win } from './helpers.mjs';

const full = page => page.evaluate(() => document.fullscreenElement !== null);
const on = async (o, f) => { const folder = tempFolder(); let b; try { b = await boot({ folder, ...o }); await f(b, folder); assert.deepEqual(b.errors, []); } finally { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); } };

for (const build of ['st', 'mt']) describe(`full screen, ${build}`, { timeout: 60000 }, () => {
  test('the button next to the URE button turns it on and off, and typing goes on where it was', () => on({ build }, async ({ page }) => {
    const button = page.locator('.launcher + .fullscreen');
    assert.equal(await button.getAttribute('aria-pressed'), 'false');
    await terminal(page); await button.click();
    await until(() => full(page), 'full screen');
    await page.locator('.toast:has-text("Hold Esc")').waitFor();
    assert.equal(await button.getAttribute('aria-pressed'), 'true');
    assert.equal(await sh(page, 'echo still here'), 'still here');
    await button.click(); await until(async () => !await full(page), 'the normal page');
    await until(async () => await button.getAttribute('aria-pressed') === 'false', 'the button to follow');
    assert.equal(await sh(page, 'echo and here'), 'and here');
  }));
  test('browser shortcuts are held back only in full screen, and editing keys never are', () => on({ build }, async ({ page }) => {
    await app(page, 'Files'); await win(page, 'files').locator('.crumbs').click({ position: { x: 300, y: 15 } });
    await page.evaluate(() => { globalThis.seen = {}; addEventListener('keydown', e => { seen[`${e.ctrlKey ? 'Control+' : ''}${e.altKey ? 'Alt+' : ''}${e.key}`] = e.defaultPrevented; }); });
    const press = async keys => { await page.evaluate(() => { seen = {}; }); for (const k of keys) await page.keyboard.press(k); return page.evaluate(() => seen); };
    const keys = ['Control+p', 'Control+j', 'F3', 'Control+a', 'Control+c', 'x'];
    const free = await press(keys); for (const k of keys) assert.equal(free[k], false, `${k} outside full screen`);
    await page.click('.fullscreen'); await until(() => full(page), 'full screen'); await win(page, 'files').locator('.crumbs').click({ position: { x: 300, y: 15 } });
    const held = await press(keys); for (const k of keys) assert.equal(held[k], ['Control+p', 'Control+j', 'F3'].includes(k), `${k} in full screen`);
  }));
  test('a browser that cannot lock the keyboard says so', () => on({ build, init: () => { delete Navigator.prototype.keyboard; } }, async ({ page }) => {
    await page.click('.fullscreen'); await until(() => full(page), 'full screen');
    await page.locator('.toast:has-text("cannot lock the keyboard")').waitFor();
  }));
});

const tool = path.join(os.tmpdir(), `ure-x11-keys-${process.pid}`);
const missing = ['Xvfb', 'cc'].find(t => spawnSync('which', [t]).status !== 0) ?? (spawnSync('cc', ['-o', tool, path.join(ROOT, 'tests/browser/x11-keys.c'), '-lX11', '-lXtst']).status !== 0 && 'libXtst');
for (const build of ['st', 'mt']) test(`real key presses, ${build}: Ctrl+W, Ctrl+T and a tap on Esc stay in URE; holding Esc leaves`, { timeout: 60000, skip: missing && `${missing} is not installed` }, async () => {
  const xvfb = spawn('Xvfb', ['-displayfd', '1', '-screen', '0', '1280x900x24', '-nolisten', 'tcp'], { stdio: ['ignore', 'pipe', 'ignore'] });
  let keys;
  try {
    const display = `:${(await readline.createInterface(xvfb.stdout)[Symbol.asyncIterator]().next()).value}`;
    keys = spawn(tool, { env: { ...process.env, DISPLAY: display }, stdio: ['pipe', 'pipe', 'inherit'] });
    const answers = readline.createInterface(keys.stdout)[Symbol.asyncIterator]();
    const key = async (...cmds) => { for (const c of cmds) { keys.stdin.write(`${c}\n`); assert.equal((await answers.next()).value, 'ok', c); } };
    const chord = (mod, k) => key(`down ${mod}`, `down ${k}`, 'sleep 30', `up ${k}`, `up ${mod}`);
    const env = { ...process.env, DISPLAY: display }; delete env.WAYLAND_DISPLAY;
    await on({ build, headless: false, env }, async ({ page, context }) => {
      await terminal(page); await page.click('.fullscreen'); await until(() => full(page), 'full screen');
      await page.locator('.toast:has-text("Hold Esc")').waitFor(); await page.waitForTimeout(500);
      for (const k of ['a', 'b', 'space', 'c', 'd']) await key(`down ${k}`, `up ${k}`);
      await until(async () => (await screen(page)).includes('ab cd'), 'typed keys');
      await chord('Control_L', 'w');
      await until(async () => /ab\s*$/.test(await screen(page)), async () => `Ctrl+W to erase a word: ${await screen(page)}`);
      await chord('Control_L', 't'); await chord('Control_L', 'n'); await key('down Escape', 'sleep 50', 'up Escape', 'sleep 400');
      assert.equal(context.pages().length, 1, 'no tab or window was opened'); assert.equal(await full(page), true, 'a tap on Esc does not leave');
      await key('down Escape', 'sleep 2500', 'up Escape');
      await until(async () => !await full(page), 'holding Esc to leave');
      assert.equal(await page.locator('.fullscreen').getAttribute('aria-pressed'), 'false');
    });
  } finally { keys?.kill(); xvfb.kill(); }
});
process.on('exit', () => fs.rmSync(tool, { force: true }));
