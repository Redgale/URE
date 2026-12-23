// Windows of unmodified programs for X11 (ADR 0044). Needs `cargo xtask packages x11`; skipped without that optional package.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { BUILDS, HEAR, ROOT, boot, heard, sh, tempFolder, terminal, until, win } from './helpers.mjs';

const PACKAGE = path.join(ROOT, 'dist/x11.urepkg'), missing = n => fs.existsSync(path.join(ROOT, `dist/${n}.urepkg`)) ? false : `dist/${n}.urepkg was not built`;
for (const build of Object.keys(BUILDS)) describe(`X11, ${build}`, { timeout: 300000, skip: fs.existsSync(PACKAGE) ? false : 'dist/x11.urepkg was not built' }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p), said = () => fs.existsSync(user('said')) ? fs.readFileSync(user('said'), 'utf8') : '';
  const titled = t => b.page.locator(`.window[data-app=program][aria-label="${t}"]`), canvas = w => w.locator('canvas');
  const pixel = (w, x, y) => canvas(w).evaluate((c, [x, y]) => [...c.getContext('2d').getImageData(x, y, 1, 1).data], [x, y]);
  const hears = async text => { await until(() => said().includes(text), () => `"${text}" in:\n${said()}`); };
  const type = async text => { await win(b.page, 'terminal').locator('.term-screen').click(); await b.page.keyboard.type(text); };
  // What programs write is read from the disk here, which has it after all that came before.
  const saved = () => until(async () => await b.page.locator('.saving').innerText() === 'Saved', 'everything on the disk', 90000);
  const there = new Set(), install = async (name, source) => { await win(b.page, 'terminal').locator('.term-screen').click(); if (source) fs.copyFileSync(path.join(ROOT, 'tests/fixtures/x11', source), user(source)); if (there.has(name)) return; there.add(name); fs.copyFileSync(path.join(ROOT, `dist/${name}.urepkg`), user(`${name}.urepkg`)); assert.match(await sh(b.page, `pkg install ${name}.urepkg`, 120000), /^Installed /m); await saved(); };
  before(async () => {
    folder = tempFolder(); b = await boot({ build, folder, packages: true, init: HEAR, viewport: { width: 1200, height: 800 } }); await terminal(b.page);
    fs.copyFileSync(PACKAGE, user('x11.urepkg')); assert.match(await sh(b.page, 'pkg install x11.urepkg', 120000), /^Installed x11 /m); await saved();
    fs.copyFileSync(path.join(ROOT, 'tests/fixtures/x11/window.c'), user('window.c'));
    assert.equal(await sh(b.page, 'cc --target=wasm32-linux-musl window.c -o window -lX11; echo "built $?"', 60000), 'built 0');
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('a program for Xlib opens a window, draws, and hears the pointer and the keyboard', async () => {
    const { page } = b; await type('clear; ./window > said; echo "ended $?" >> said\n');
    const w = titled('X window'); await canvas(w).waitFor({ timeout: 30000 }); await hears('drawn 300x200');
    assert.match(said(), /^screen 1 depth 24 vendor The X\.Org Foundation$/m);
    await until(async () => String(await pixel(w, 20, 20)) === '0,0,255,255', 'the rectangle'); assert.deepEqual(await pixel(w, 200, 20), [255, 128, 0, 255]);
    const at = await canvas(w).boundingBox(); assert.deepEqual([at.width, at.height], [300, 200]);
    await hears('focus'); await page.mouse.click(at.x + 30, at.y + 40); await hears('button 1 down at 30,40'); await hears('button 1 up at 30,40');
    await page.mouse.wheel(0, 120); await hears('button 5 down at 30,40');
    assert.equal(await canvas(w).evaluate(c => getComputedStyle(c).cursor), 'text');
    await page.keyboard.press('a'); await hears('key a "a"'); await page.keyboard.press('Shift+b'); await hears('key B "B"'); await page.keyboard.press('ArrowLeft'); await hears('key Left ""');
  });
  test('the program changes its size and title, and the user its size', async () => {
    const { page } = b; await page.keyboard.press('r'); await hears('size 340x220');
    await until(async () => { const at = await canvas(titled('X window')).boundingBox(); return at.width === 340 && at.height === 220; }, 'the size');
    await page.keyboard.press('t'); await titled('Another title').waitFor();
    await page.keyboard.press('Alt+Shift+ArrowUp'); await until(() => /size (?:1[01]\d\d|1200)x/.test(said()), said); await page.keyboard.press('Alt+Shift+ArrowUp'); await until(() => said().match(/size 340x220/g)?.length === 2, said);
  });
  test('a menu opens where the pointer is, and closes with a press beside it', async () => {
    const { page } = b, w = titled('Another title'), at = await canvas(w).boundingBox(), popup = page.locator('.popup canvas');
    await page.mouse.click(at.x + 100, at.y + 60, { button: 'right' }); await hears('menu 0'); await popup.waitFor();
    const m = await popup.boundingBox(); assert.deepEqual([m.x - at.x, m.y - at.y, m.width, m.height], [100, 60, 120, 80]);
    await page.mouse.click(m.x + 5, m.y + 6); await hears('button 1 down at 5,6 in the menu'); await popup.waitFor({ state: 'detached' });
    await page.mouse.click(at.x + 100, at.y + 60, { button: 'right' }); await popup.waitFor();
    await win(page, 'terminal').locator('.titlebar').click({ position: { x: 60, y: 10 } }); await popup.waitFor({ state: 'detached' });
    await until(() => said().match(/menu closed/g).length === 2, said);
  });
  test('a dialog belongs to its window, and closing asks the program', async () => {
    const { page } = b; await canvas(titled('Another title')).click(); await page.keyboard.press('d'); const dialog = titled('Café'); await dialog.waitFor();
    assert.equal(await page.locator('.taskbar .task:has-text("Café")').count(), 0);
    await dialog.locator('.close').click(); await hears('close dialog'); await dialog.waitFor({ state: 'detached' });
    await titled('Another title').locator('.close').click(); await hears('close window'); await hears('ended 0');
  });
  test('X.Org\'s own programs, unmodified: xdpyinfo, xeyes, xclock and xcalc', async () => {
    const { page } = b, info = await sh(page, 'xdpyinfo > info; echo "ended $?"; sync', 30000); assert.equal(info, 'ended 0');
    assert.match(fs.readFileSync(user('info'), 'utf8'), /name of display:\s+:0\n[^]*vendor string:\s+The X\.Org Foundation[^]*Composite[^]*RANDR[^]*RENDER[^]*XKEYBOARD/);
    await sh(page, '(xeyes & xclock & xcalc &); sleep 1');
    for (const name of ['xeyes', 'xclock']) await titled(name).waitFor({ timeout: 30000 });
    const calc = titled('Calculator'); await calc.waitFor({ timeout: 30000 });
    await titled('Calculator').locator('.titlebar').click({ position: { x: 40, y: 10 } });
    // As with a window manager on Linux, its keys work while the pointer is over it.
    await canvas(calc).hover();
    const picture = () => canvas(calc).evaluate(c => c.toDataURL()), before = await picture(); await page.keyboard.type('6*7='); await until(async () => await picture() !== before, 'the result on the display');
    for (const name of ['xeyes', 'xclock', 'Calculator']) { await titled(name).locator('.close').click(); await titled(name).waitFor({ state: 'detached' }); }
  });
  test('smooth text with fontconfig, FreeType and Xft: FLTK\'s window, menu and message', { skip: missing('fltk') }, async () => {
    const { page } = b; fs.rmSync(user('said'), { force: true }); await install('fltk', 'fltk.cc');
    assert.match(await sh(page, 'fc-match sans; fc-match monospace', 30000), /^DejaVuSans\.ttf: .*\nDejaVuSansMono\.ttf: /);
    assert.equal(await sh(page, 'c++ --target=wasm32-linux-musl fltk.cc -o fltk -lfltk; echo "built $?"', 120000), 'built 0');
    await type('./fltk > said; echo "ended $?" >> said\n'); const w = titled('FLTK window'); await canvas(w).waitFor({ timeout: 30000 }); const at = await canvas(w).boundingBox(); assert.deepEqual([at.width, at.height], [360, 200]);
    // Smooth letters have greys between their black and the button's own colour.
    await until(() => canvas(w).evaluate(c => { const d = c.getContext('2d').getImageData(90, 105, 100, 26).data, s = new Set(); for (let i = 0; i < d.length; i += 4) s.add(d[i]); return s.size > 12; }), 'smooth letters');
    await page.mouse.click(at.x + 270, at.y + 64); await page.keyboard.press('End'); await page.keyboard.type(' x'); await page.mouse.click(at.x + 140, at.y + 118); await hears('pressed Ångström x');
    await page.mouse.click(at.x + 20, at.y + 14); const popup = page.locator('.popup canvas').last(); await until(async () => await page.locator('.popup canvas').count() === 2, 'the menu and its title'); const m = await popup.boundingBox(); await page.mouse.click(m.x + 30, m.y + m.height / 2); await hears('menu');
    await until(async () => await page.locator('.window[data-app=program]').count() === 2, 'the message'); await page.keyboard.press('Enter'); await hears('closed');
    await w.locator('.close').click(); await hears('ended 0');
  });
  test('a program for SDL 3 draws, hears keys, text and the pointer, and quits', { skip: missing('sdl') }, async () => {
    const { page } = b; fs.rmSync(user('said'), { force: true }); await install('sdl', 'sdl.c');
    assert.equal(await sh(page, 'cc --target=wasm32-linux-musl -O2 sdl.c -o sdl -lSDL3; echo "built $?"', 60000), 'built 0');
    await type('./sdl > said; echo "ended $?" >> said\n'); const w = titled('SDL window'); await canvas(w).waitFor({ timeout: 30000 }); await hears('x11, software');
    await until(async () => String(await pixel(w, 30, 30)) === '255,200,0,255', 'the rectangle'); assert.deepEqual(await pixel(w, 5, 5), [20, 40, 80, 255]);
    await canvas(w).click({ position: { x: 50, y: 60 } }); await hears('button 1 at 50,60'); await page.keyboard.press('ArrowRight'); await hears('key Right'); await until(async () => String(await pixel(w, 30, 30)) === '20,40,80,255', 'the rectangle elsewhere');
    await page.keyboard.press('a'); await hears('text a');
    await w.locator('.close').click(); await hears('quit'); await hears('ended 0');
  });
  test('pointers of a program\'s own: two colours, with transparency, none, and a usual one again', async () => {
    const { page } = b; fs.rmSync(user('said'), { force: true }); fs.copyFileSync(path.join(ROOT, 'tests/fixtures/x11/pointer.c'), user('pointer.c'));
    await win(page, 'terminal').locator('.term-screen').click(); assert.equal(await sh(page, 'cc --target=wasm32-linux-musl pointer.c -o pointer -lXcursor; echo $?', 60000), '0');
    await type('./pointer > said\n'); const w = titled('Pointers'); await canvas(w).waitFor({ timeout: 30000 }); await hears('drawn'); await canvas(w).click({ position: { x: 100, y: 50 } });
    // Where it points, its size, and its dots.
    const shown = () => canvas(w).evaluate(async c => {
      const css = getComputedStyle(c).cursor, m = /^url\("(.*)"\) (\d+) (\d+), default$/.exec(css); if (!m) return css;
      const i = new Image(); i.src = m[1]; await i.decode(); const o = document.createElement('canvas'); [o.width, o.height] = [i.width, i.height]; const g = o.getContext('2d'); g.drawImage(i, 0, 0);
      const d = g.getImageData(0, 0, i.width, i.height).data, rows = []; for (let y = 0; y < i.height; y++) rows.push(Array.from({ length: i.width }, (_, x) => d[(y * i.width + x) * 4 + 3] ? [...d.slice((y * i.width + x) * 4, (y * i.width + x) * 4 + 4)].map(v => v.toString(16).padStart(2, '0')).join('') : '-')); return { at: [+m[2], +m[3]], rows };
    });
    const row = [...Array(8).fill('ff0000ff'), ...Array(4).fill('0000ffff'), ...Array(4).fill('-')];
    await until(async () => typeof await shown() === 'object', 'a picture'); assert.deepEqual(await shown(), { at: [5, 1], rows: [row, row] });
    await page.keyboard.press('a'); await hears('pointer 1'); await until(async () => (await shown()).at?.[0] === 2, 'the next picture'); assert.deepEqual(await shown(), { at: [2, 1], rows: [Array(3).fill('00ff00ff'), Array(3).fill('ff000080'), Array(3).fill('-')] });
    await page.keyboard.press('a'); await until(async () => await shown() === 'none', 'no pointer'); await page.keyboard.press('a'); await until(async () => await shown() === 'pointer', 'the hand');
    await w.locator('.close').click();
  });
  test('/dev/dsp: a program for OSS sets its sound, plays it, and is told how much was heard', async () => {
    const { page } = b; await win(page, 'terminal').locator('.term-screen').click(); await heard(page); fs.copyFileSync(path.join(ROOT, 'tests/fixtures/x11/dsp.c'), user('dsp.c'));
    assert.equal(await sh(page, 'cc --target=wasm32-linux-musl dsp.c -o dsp -lm && ./dsp', 60000), 'device 1, listening: No such device or address\n8 and 16 bits 1, format 16, 2 channels, 44100 a second, parts of 4096, room for all 1\nsome waited 1, heard 88200 of 88200\nnonsense: Invalid argument; not a sound: Not a tty');
    const h = await heard(page); assert.ok(h.sounding > 21000 && h.sounding <= 22050, `${h.sounding}`); assert.deepEqual({ ...h, sounding: 0 }, { rates: [44100], channels: [2], sounding: 0, hz: 440, left: 0.49, right: 0.49 });
  });
  test('SDL 3 plays sound', { skip: missing('sdl') }, async () => {
    const { page } = b; await install('sdl', 'sdlsound.c'); await heard(page);
    assert.equal(await sh(page, 'cc --target=wasm32-linux-musl -O2 sdlsound.c -o sdlsound -lSDL3 -lm && ./sdlsound', 90000), 'dsp, all played 1');
    const h = await heard(page); assert.equal(h.hz, 440); assert.ok(h.left > 0.48 && h.left < 0.52, `${h.left}`); assert.ok(h.sounding > h.rates[0] * 0.49 && h.sounding < h.rates[0] * 0.52, `${h.sounding} of ${h.rates}`);
  });
});
