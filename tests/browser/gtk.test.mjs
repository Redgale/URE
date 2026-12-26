// GTK 3 (ADR 0063). Needs `cargo xtask packages x11`, `gtk` and `python`; skipped without them.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { BUILDS, ROOT, boot, sh, tempFolder, terminal, until, win } from './helpers.mjs';

const missing = ['x11', 'gtk'].find(n => !fs.existsSync(path.join(ROOT, `dist/${n}.urepkg`)));
for (const build of Object.keys(BUILDS)) describe(`GTK, ${build}`, { timeout: 420000, skip: missing ? `dist/${missing}.urepkg was not built` : false }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p), said = () => fs.existsSync(user('said')) ? fs.readFileSync(user('said'), 'utf8') : '';
  const titled = t => b.page.locator(`.window[data-app=program][aria-label="${t}"]`);
  const hears = async (text, ms) => { await until(() => said().includes(text), () => `"${text}" in:\n${said()}`, ms); };
  const type = async text => { await win(b.page, 'terminal').locator('.term-screen').click(); await b.page.keyboard.type(text); };
  const place = name => said().match(new RegExp(`${name} at (\\d+),(\\d+)`)).slice(1).map(Number);
  before(async () => {
    folder = tempFolder(); b = await boot({ build, folder, packages: true, viewport: { width: 1200, height: 800 } }); await terminal(b.page);
    for (const n of ['x11', 'gtk']) { fs.copyFileSync(path.join(ROOT, `dist/${n}.urepkg`), user(`${n}.urepkg`)); assert.match(await sh(b.page, `pkg install ${n}.urepkg`, 120000), new RegExp(`^Installed ${n} `, 'm')); fs.rmSync(user(`${n}.urepkg`)); }
    for (const f of fs.readdirSync(path.join(ROOT, 'tests/fixtures/gtk'))) fs.copyFileSync(path.join(ROOT, 'tests/fixtures/gtk', f), user(f));
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('a program is built with what pkg-config says', async () => {
    assert.equal(await sh(b.page, 'pkg-config --modversion gtk+-3.0 glib-2.0'), '3.24.52\n2.88.4');
    assert.equal(await sh(b.page, 'cc window.c -o window $(pkg-config --cflags --libs gtk+-3.0); echo "built $?"', 120000), 'built 0');
  });
  test('children, threads and pictures', async () => {
    await type('./window red.svg blue.jpg > said 2>&1; echo "ended $?" >> said\n'); await hears('ready 3.24', 60000);
    assert.match(said(), /^child 3 from a child\nbad\nother child \/usr\/share set \nmissing program\nthread 499500\npicture 40x20 255,0,0\npicture 16x16 [0-3],[0-3],25[2-5]$/m); assert.match(said(), /^icon found$/m);
    assert.doesNotMatch(said(), /WARNING|CRITICAL/);
  });
  test('its window hears the keyboard and the pointer', async () => {
    const { page } = b, w = titled('GTK window'); await w.locator('canvas').waitFor(); const at = await w.locator('canvas').boundingBox(), click = n => { const [x, y] = place(n); return page.mouse.click(at.x + x, at.y + y); };
    await click('entry'); await page.keyboard.press('Shift+H'); await page.keyboard.type('allo'); await hears('text Hallo'); await page.keyboard.press('Backspace'); await hears('text Hall\n'); await click('button'); await hears('pressed Hall');
    await click('help'); const popup = page.locator('.popup canvas'); await popup.waitFor(); const m = await popup.boundingBox(); await page.mouse.click(m.x + m.width / 2, m.y + m.height / 2);
    await titled('About').waitFor(); await page.keyboard.press('Enter'); await hears('answer ok'); await titled('About').waitFor({ state: 'detached' });
    await w.locator('.close').click(); await hears('closed');
  });
  test('a window that draws its own title bar has no second one, moves with it, and fills the desktop', async () => {
    const { page } = b, w = titled('Own bar'), c = w.locator('canvas'); await c.waitFor(); await w.locator('.titlebar').waitFor({ state: 'hidden' });
    const from = await c.boundingBox();
    // Beside the title, not on a button.
    await page.mouse.move(from.x + 60, from.y + 20); await page.mouse.down(); for (let i = 1; i <= 12; i++) { await page.mouse.move(from.x + 60 - 15 * i, from.y + 20 - 4 * i); await page.waitForTimeout(40); } await page.mouse.up();
    let at; await until(async () => { at = await c.boundingBox(); return at.x < from.x - 100 && at.y < from.y - 15; }, 'the window to move'); assert.deepEqual([at.width, at.height], [from.width, from.height]);
    // It moves no more.
    await page.mouse.move(at.x + 200, at.y + 150); await page.waitForTimeout(300); assert.deepEqual(await c.boundingBox(), at);
    const twice = async () => { const at = await c.boundingBox(); await page.mouse.dblclick(at.x + 60, at.y + 20); };
    await twice(); await hears('maximized yes'); await until(async () => (await c.boundingBox()).width > 1190, 'the whole width');
    await twice(); await hears('maximized no'); await until(async () => (await c.boundingBox()).width === from.width, 'its size');
    const last = await c.boundingBox(); await page.mouse.click(last.x + last.width - 22, last.y + 22); await hears('ended 0');
  });
});
