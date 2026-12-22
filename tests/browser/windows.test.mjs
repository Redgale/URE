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
    for (const e of ['events', 'choose']) execFileSync('cargo', ['build', '--quiet', '--release', '-p', 'ure-sys', '--example', e, '--target', 'wasm32-wasip1', '--target-dir', 'target/guest'], { cwd: ROOT, stdio: 'inherit' });
    folder = tempFolder(); b = await boot({ build, folder, viewport: { width: 1400, height: 900 } });
    for (const e of ['events', 'choose']) fs.copyFileSync(path.join(ROOT, `target/guest/wasm32-wasip1/release/examples/${e}.wasm`), path.join(folder, `home/user/${e}.wasm`));
    fs.mkdirSync(path.join(folder, 'home/user/pickme/sub'), { recursive: true }); for (const f of ['a.txt', 'b.java', 'c.java']) fs.writeFileSync(path.join(folder, 'home/user/pickme', f), f);
    await terminal(b.page);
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
    await until(() => log().includes('method")'), log);
    const times = [...log().matchAll(/^Pointer .*, time: (\d+) \}$/gm)].map(m => Number(m[1])); assert.ok(times.length >= 6 && times.every((t, i) => !i || t >= times[i - 1]), 'when each happened'); let rest = log().replace(/, time: \d+/g, '');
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
  // ADR 0023. The program opens a popup 20,30 into its window, and acts on keys (crates/ure-sys/examples/events.rs).
  test('programs place windows: popups, owned windows, positions, grabs and pointer shapes', async () => {
    const { page } = b; await win(page, 'terminal').locator('.term-screen').click(); fs.rmSync(path.join(folder, 'home/user/log'), { force: true });
    await page.keyboard.type('clear\n./events.wasm placed > log\n');
    const main = page.locator('.window[data-app=program]:has-text("Events")'), popup = page.locator('.popup'), canvas = main.locator('canvas'), box = l => l.boundingBox();
    await popup.locator('canvas').waitFor(); await until(() => log().includes('popup Resize'), log);
    const area = await box(page.locator('main.area')), at = await box(canvas);
    const moved = () => [...log().matchAll(/^main Move \{ x: (-?\d+), y: (-?\d+), desktop_width: (\d+), desktop_height: (\d+), left: 1, top: 35 \}$/gm)].map(m => m.slice(1).map(Number)).at(-1);
    assert.deepEqual(moved(), [at.x - area.x, at.y - area.y, area.width, area.height], 'where the inside is, and the desktop');
    // A popup has no frame and no taskbar button, sits where it was put, and keeps its alpha.
    const p = await box(popup.locator('canvas')); assert.deepEqual([p.x - at.x, p.y - at.y, p.width, p.height], [20, 30, 120, 80], log());
    assert.equal(await popup.locator('.titlebar').count(), 0); assert.equal(await page.locator('.taskbar .task').filter({ hasText: 'Menu' }).count(), 0);
    assert.equal(await popup.evaluate(e => getComputedStyle(e).backgroundColor), 'rgba(0, 0, 0, 0)');
    // It gets the pointer, but the keyboard stays with the window that had it.
    await page.mouse.click(p.x + 10, p.y + 12); await page.keyboard.press('a');
    await until(() => /^main Key \{ down: true, repeat: false, key: 4/m.test(log()), log); assert.match(log(), /^popup Pointer \{ action: Down, x: 10, y: 12, button: 0/m); assert.doesNotMatch(log(), /^popup (Key|Focus)/m);
    // It moves with its owner.
    const bar = await box(main.locator('.titlebar')); await page.mouse.move(bar.x + 60, bar.y + 10); await page.mouse.down(); await page.mouse.move(bar.x + 90, bar.y + 30); await page.mouse.move(bar.x + 110, bar.y + 50); await page.mouse.up();
    const at2 = await box(canvas), p2 = await box(popup.locator('canvas')); assert.deepEqual([at2.x - at.x, at2.y - at.y, p2.x - at2.x, p2.y - at2.y], [50, 40, 20, 30]);
    await until(() => moved()?.[0] === at2.x - area.x, log);
    // A grab ends when the user presses outside the window and its popups.
    await page.keyboard.press('g'); await page.waitForTimeout(500); await page.mouse.click(p2.x + 5, p2.y + 5); await page.mouse.click(at2.x + 5, at2.y + 5); await page.waitForTimeout(500); assert.doesNotMatch(log(), /^main Outside/m);
    await page.mouse.click(area.x + 60, area.y + area.height - 20); await until(() => /^main Outside$/m.test(log()), log);
    await main.locator('canvas').click({ position: { x: 5, y: 5 } }); await page.mouse.click(area.x + 60, area.y + area.height - 20); await page.waitForTimeout(500); assert.equal(log().match(/^main Outside$/gm).length, 1, 'once per grab');
    // The pointer's shape, a size the user cannot change, a place and a size from the program.
    await canvas.click({ position: { x: 5, y: 5 } }); await page.keyboard.press('c'); await until(async () => (await canvas.evaluate(c => getComputedStyle(c).cursor)) === 'crosshair', 'the pointer shape');
    // A window placed off the desktop is kept on it, whole.
    await page.keyboard.press('o'); await until(async () => { const f = await box(main), a = await box(page.locator('main.area')); return Math.round(f.x + f.width) === Math.round(a.x + a.width) && Math.round(f.y + f.height) === Math.round(a.y + a.height); }, async () => JSON.stringify([await box(main), await box(page.locator('main.area'))]));
    await page.keyboard.press('r'); await until(async () => (await main.locator('.grip').first().evaluate(g => getComputedStyle(g).display)) === 'none', 'no grips');
    await page.keyboard.press('m'); await until(async () => { const c = await box(canvas); return [c.x - area.x, c.y - area.y, c.width, c.height].join() === '300,200,500,300'; }, async () => JSON.stringify(await box(canvas)));
    await until(() => /^main Resize \{ width: 500, height: 300/m.test(log()) && moved()?.join() === `300,200,${area.width},${area.height}`, log);
    // An owned window has a frame, no taskbar button, opens over its owner and stays above it.
    await page.keyboard.press('d'); const dialog = page.locator('.window[data-app=program]:has-text("Ask")'); await dialog.waitFor();
    assert.equal(await page.locator('.taskbar .task').filter({ hasText: 'Ask' }).count(), 0);
    const d = await box(dialog.locator('canvas')), m = await box(canvas); assert.ok(Math.abs(d.x + d.width / 2 - (m.x + m.width / 2)) <= 1 && Math.abs(d.y + d.height / 2 - (m.y + m.height / 2)) <= 1, 'centred over its owner');
    await canvas.click({ position: { x: 5, y: 5 } }); const z = l => l.evaluate(e => Number(getComputedStyle(e).zIndex));
    assert.ok(await z(dialog) > await z(main), 'above its owner'); assert.ok(await z(popup) > await z(main));
    // Closing the owner takes what it owns off the screen.
    await main.locator('.close').click(); await main.waitFor({ state: 'detached' }); await until(async () => await popup.count() === 0 && await dialog.count() === 0, 'popups and dialogs gone');
    await until(async () => /\$\s*$/.test((await screen(page)).trimEnd()), 'the prompt');
  });
  // ADR 0024. choose.wasm asks for files in ~/pickme (a.txt, b.java, c.java, sub/) and prints what it got (crates/ure-sys/examples/choose.rs).
  test('programs ask the desktop to choose: a file through a filter, several, a name to save over, a folder, and cancelling', async () => {
    const { page } = b, out = () => screen(page);
    const ask = async (args, title) => { await win(page, 'terminal').locator('.term-screen').click(); await page.keyboard.type(`clear\n./choose.wasm ${args}\n`); const c = page.locator(`.window[data-app=files]:has-text("${title}")`); await c.locator('.item').first().waitFor(); return c; };
    const names = async c => (await c.locator('.view .item').evaluateAll(e => e.map(i => i.dataset.name))).sort().join();
    const got = async want => until(async () => (await out()).includes(want), out, 30000);
    // Owned by the program's window, so no taskbar button; the first filter shows only Java files, and folders.
    let c = await ask('open owned', 'Choose (open)'); await win(page, 'program').waitFor();
    assert.equal(await page.locator('.taskbar .task').filter({ hasText: 'Choose' }).count(), 0);
    assert.equal(await names(c), 'b.java,c.java,sub');
    await c.locator('select.filters').selectOption('1'); await until(async () => (await names(c)) === 'a.txt,b.java,c.java,sub', () => names(c));
    await c.locator('.item[data-name="c.java"]').dblclick(); await got('chose /home/user/pickme/c.java'); await c.waitFor({ state: 'detached' });
    c = await ask('many', 'Choose (many)'); await c.locator('.item[data-name="b.java"]').click(); await c.locator('.item[data-name="c.java"]').click({ modifiers: ['Control'] });
    await c.locator('button.choose').click(); await got('chose /home/user/pickme/b.java\nchose /home/user/pickme/c.java');
    // Saving: the suggested name, which the user changes to an existing file, and replacing it is asked first.
    c = await ask('save', 'Choose (save)'); const name = c.locator('input.chosen-name'); assert.equal(await name.inputValue(), 'new.txt');
    await name.fill('a.txt'); await c.locator('button.choose').click(); await page.locator('dialog button:has-text("Replace")').click(); await got('chose /home/user/pickme/a.txt');
    c = await ask('folder', 'Choose (folder)'); await c.locator('.item[data-name="sub"]').click(); await c.locator('button.choose').click(); await got('chose /home/user/pickme/sub');
    c = await ask('folder', 'Choose (folder)'); await c.locator('button.choose').click(); await got('chose /home/user/pickme\n');
    c = await ask('open', 'Choose (open)'); await c.locator('button.cancel').click(); await got('nothing'); await c.waitFor({ state: 'detached' });
  });
  test('full HD pictures keep up with the screen', async () => {
    const { page } = b; await win(page, 'terminal').locator('.term-screen').click(); const out = await sh(page, './events.wasm frames', 30000); const ms = Number(/60 frames in (\d+) ms/.exec(out)?.[1]); console.log(`${build}: ${out}`); assert.ok(ms > 500 && ms < 4000, out);
  });
});
