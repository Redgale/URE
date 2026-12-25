// BlueJ inside URE (JavaFX plan step 13). Needs `cargo xtask packages java`, `javafx` and `bluej`; skipped without those optional
// packages. BlueJ is the release that its project publishes, run unchanged by URE's Java and JavaFX: it runs the user's classes in
// a second Java that it debugs over JDWP (ADR 0028), and shows their documentation in a WebView (ADR 0029).
import assert from 'node:assert/strict';
import { after, afterEach, before, describe, test } from 'node:test';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { BUILDS, ROOT, app, boot, pixels, sh, tempFolder, terminal, until } from './helpers.mjs';

const have = ['java', 'javafx', 'bluej'].every(p => fs.existsSync(path.join(ROOT, `dist/${p}.urepkg`)));
// Typed into BlueJ's editor line by line: each line closes what it opens, so the editor's indentation adds nothing to it.
const exactly = t => new RegExp(`^${t.replace(/[.*+?^$()|[\]\\{}]/g, '\\$&')}$`);
const SOURCE = ['public class Counter { private int x;', 'public Counter() { System.out.println("made " + x); }', 'public int add(int y) { x = x + y; System.out.println("x is " + x); return x; } }'];

for (const build of Object.keys(BUILDS)) describe(`BlueJ, ${build}`, { timeout: 3600000, skip: have ? false : 'dist/java.urepkg, dist/javafx.urepkg or dist/bluej.urepkg was not built' }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p);
  // BlueJ's windows by their titles, which are URE's; what is inside them is JavaFX's, drawn in a canvas, and BlueJ lays each out
  // the same way each time, so places in them are fixed from the canvas's top left.
  const window = t => b.page.locator('.window', { has: b.page.locator('.title', { hasText: exactly(t) }) }).last();
  const shown = (t, ms = 300000) => window(t).waitFor({ timeout: ms });
  const inside = async t => window(t).locator('canvas').boundingBox();
  const click = async (t, x, y, o = {}) => { const c = await inside(t); await b.page.mouse.click(c.x + x, c.y + y, o); };
  const front = async t => {
    const task = b.page.locator('.taskbar .task', { hasText: t }).first(); if (await task.getAttribute('aria-pressed') !== 'true') await task.click();
    await window(t).locator('.title').click(); await b.page.waitForTimeout(500);
  };
  // How much of a part of a window is drawn in a dark colour, such as text: an editor not yet drawn is black, a blank page white.
  const dark = async (t, x0, y0, x1, y1) => {
    const c = await inside(t), p = pixels(await b.page.screenshot({ clip: { x: c.x + x0, y: c.y + y0, width: x1 - x0, height: y1 - y0 } }));
    let n = 0; for (let y = 0; y < p.height; y++) for (let x = 0; x < p.width; x++) { const [r, g, bl] = p.at(x, y); if (r + g + bl < 300) n++; }
    return n / (p.width * p.height);
  };
  // Waits until a window's drawing stays the same for a few seconds, but for a blinking caret: BlueJ draws typed text some time
  // after it is typed.
  const settled = async (t, ms) => {
    const shot = async () => { const c = await inside(t); return pixels(await b.page.screenshot({ clip: c })); };
    const differ = (p, q) => { let n = 0; for (let y = 0; y < p.height; y += 2) for (let x = 0; x < p.width; x += 2) if (p.at(x, y).join() !== q.at(x, y).join()) n++; return n; };
    let last = await shot(), same = 0; const end = Date.now() + ms;
    while (same < 3) { if (Date.now() > end) throw new Error(`${t} still changing`); await b.page.waitForTimeout(1500); const now = await shot(); same = differ(now, last) < 100 ? same + 1 : 0; last = now; }
  };
  const read = f => fs.existsSync(user(f)) ? fs.readFileSync(user(f), 'utf8') : '';
  const MAIN = 'BlueJ:  shapes', EDITOR = 'Counter - shapes', TERMINAL = 'BlueJ: Terminal Window - shapes';

  before(async () => {
    folder = tempFolder(); b = await boot({ build, folder, packages: true }); await terminal(b.page);
    for (const p of ['java', 'javafx', 'bluej']) { fs.copyFileSync(path.join(ROOT, `dist/${p}.urepkg`), user(`${p}.urepkg`)); assert.match(await sh(b.page, `pkg install ${p}.urepkg`, 300000), new RegExp(`^Installed ${p} `, 'm')); }
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  // SHOTS=folder keeps a screenshot after each test, for seeing what BlueJ showed.
  afterEach(async t => {
    if (!process.env.SHOTS) return; const name = path.join(process.env.SHOTS, `${build}-${t.name.slice(0, 30).replace(/\W+/g, '-')}`);
    await b.page.screenshot({ path: `${name}.png` }); fs.writeFileSync(`${name}.log`, read('.bluej/bluej-debuglog.txt'));
  });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('the programs menu has BlueJ, which starts and, the first time, asks about research, as on Linux', async () => {
    const t0 = Date.now();
    await app(b.page, 'BlueJ');
    await shown('BlueJ - Research Participation', 600000);
    console.log(`BlueJ's question after ${Math.round((Date.now() - t0) / 1000)} s`);
    // No thanks, once the dialog is laid out at its size.
    await until(async () => (await inside('BlueJ - Research Participation').then(c => `${Math.round(c.width)} ${Math.round(c.height)}`)) === '620 307', 'the dialog laid out', 120000);
    await b.page.waitForTimeout(3000); await click('BlueJ - Research Participation', 55, 114);
    await shown('BlueJ', 300000);
    console.log(`BlueJ's window after ${Math.round((Date.now() - t0) / 1000)} s`);
    await until(() => fs.existsSync(user('.bluej/bluej.properties')), 'BlueJ\'s settings in ~/.bluej', 120000);
  });

  test('a new project, a class made with New Class, written in the editor and compiled', async () => {
    const { page } = b;
    // Project, then New Project...; the dialog takes the name, and Enter makes the project.
    await page.waitForTimeout(5000); await click('BlueJ', 40, 14); await page.waitForTimeout(2000); await click('BlueJ', 59, 43);
    await shown('New Project', 120000); await page.waitForTimeout(2000); await page.keyboard.type('shapes'); await page.keyboard.press('Enter');
    await shown(MAIN, 180000); await until(() => fs.existsSync(user('shapes/package.bluej')), 'the project', 60000);
    // New Class... is Ctrl+N.
    await page.waitForTimeout(3000); await page.keyboard.press('Control+n'); await shown('BlueJ:  Create New Class', 120000);
    await page.waitForTimeout(2000); await page.keyboard.type('Counter'); await page.keyboard.press('Enter');
    await until(() => /public class Counter/.test(read('shapes/Counter.java')), 'BlueJ\'s template for Counter', 120000);
    // The class's box opens its editor. Until the class is compiled, this test waits rather than looks: screenshots taken over
    // Chrome's DevTools protocol while BlueJ opens its editor can make its next compile keep no classes (an open problem: see the
    // compatibility matrix).
    // The box comes some seconds after the class's file. Its lower part is striped in brown, on a page that is nearly white.
    const drawn = async () => { const c = await inside(MAIN), p = pixels(await page.screenshot({ clip: { x: c.x + 246, y: c.y + 80, width: 1, height: 1 } })), [r, , bl] = p.at(0, 0); return r - bl > 30; };
    await until(drawn, 'the class\'s box', 60000); await page.waitForTimeout(3000); await click(MAIN, 246, 90, { clickCount: 2 }); await shown(EDITOR, 180000); await page.waitForTimeout(40000);
    await click(EDITOR, 321, 243); await page.waitForTimeout(1000); await page.keyboard.press('Control+a'); await page.keyboard.press('Delete');
    for (const [i, line] of SOURCE.entries()) { if (i) await page.keyboard.press('Enter'); await page.keyboard.type(line, { delay: 20 }); }
    // Compile saves the class and compiles it, once BlueJ has taken in what was typed. The editor indents lines 2 and 3.
    await page.waitForTimeout(40000); await click(EDITOR, 42, 83); const t0 = Date.now();
    await until(() => fs.existsSync(user('shapes/Counter.class')), async () => { const shot = path.join(os.tmpdir(), `bluej-${build}-${Date.now()}.png`); await page.screenshot({ path: shot }); return `Counter.class; there are ${fs.readdirSync(user('shapes'))}; the screen is in ${shot}; BlueJ's log ends with ${fs.existsSync(user('.bluej/bluej-debuglog.txt')) ? read('.bluej/bluej-debuglog.txt').slice(-1500) : 'nothing'}`; }, 180000);
    console.log(`Counter.class after ${Math.round((Date.now() - t0) / 1000)} s`);
    assert.equal(read('shapes/Counter.java').replace(/\n\s+/g, '\n').trimEnd(), SOURCE.join('\n'));
  });

  test('an object made on the bench, a method called on it, and what they print in the terminal window', async () => {
    const { page } = b;
    // The class's menu has its constructor; the dialog names the object, and Enter makes it. Its printing opens the terminal window.
    await front(MAIN); await click(MAIN, 246, 90, { button: 'right' }); await page.waitForTimeout(3000); await click(MAIN, 299, 106);
    await shown('BlueJ:  Create Object', 120000); await page.waitForTimeout(2000); await page.keyboard.press('Enter');
    await shown(TERMINAL, 180000);
    // The object's menu has the class's methods under those of Object; add(41) returns 41, which BlueJ shows.
    await front(MAIN); await click(MAIN, 62, 477, { button: 'right' }); await page.waitForTimeout(3000); await click(MAIN, 145, 520);
    await shown('BlueJ:  Method Call', 120000); await page.waitForTimeout(2000); await page.keyboard.type('41'); await page.keyboard.press('Enter');
    await shown('BlueJ:  Method Result', 180000); await page.waitForTimeout(2000); await page.keyboard.press('Enter');
    await until(async () => !await window('BlueJ:  Method Result').isVisible(), 'the result closed', 60000);
  });

  test('a breakpoint set in the editor stops add in the debugger, and Continue lets it finish', async () => {
    const { page } = b;
    // The editor's margin at line 3, add's body, sets a breakpoint.
    await front(EDITOR); await click(EDITOR, 19, 158); await page.waitForTimeout(3000);
    await front(MAIN); await click(MAIN, 62, 477, { button: 'right' }); await page.waitForTimeout(3000); await click(MAIN, 145, 520);
    await shown('BlueJ:  Method Call', 120000); await page.waitForTimeout(2000); await page.keyboard.type('5'); await page.keyboard.press('Enter');
    await shown('BlueJ:  Debugger', 180000);
    // add does not return while it is stopped; the debugger's Continue lets it.
    await page.waitForTimeout(10000); assert.equal(await window('BlueJ:  Method Result').isVisible(), false, 'add stopped at the breakpoint');
    await click('BlueJ:  Debugger', 479, 685);
    await shown('BlueJ:  Method Result', 180000); await page.waitForTimeout(2000); await page.keyboard.press('Enter');
    await until(async () => !await window('BlueJ:  Method Result').isVisible(), 'the result closed', 60000);
    // The debugger stays open, with Terminate as its default button: closed by its title bar instead.
    await window('BlueJ:  Debugger').locator('.close').click(); await until(async () => !await window('BlueJ:  Debugger').isVisible(), 'the debugger closed', 60000);
  });

  test('the terminal window saves what the program printed, through the desktop\'s file chooser', async () => {
    const { page } = b;
    await front(TERMINAL); await page.keyboard.press('Control+s');
    const c = page.locator('.window[data-app=files]:has-text("Save terminal text")'); await c.locator('input.chosen-name').waitFor({ timeout: 120000 });
    await c.locator('input.chosen-name').fill('terminal.txt'); await c.locator('button.choose').click();
    await until(() => read('terminal.txt') === 'made 0\nx is 41\nx is 46\n', () => read('terminal.txt'), 60000);
  });

  test('the editor\'s documentation view shows the class\'s javadoc in a WebView', async () => {
    const { page } = b;
    // The editor's view menu: Source Code, then Documentation, which runs javadoc and loads its page.
    await front(EDITOR); await click(EDITOR, 719, 83); await page.waitForTimeout(3000); await click(EDITOR, 701, 134);
    await until(() => /Class Counter/.test(read('shapes/doc/Counter.html')), 'javadoc\'s page', 300000);
    await until(async () => await dark(EDITOR, 30, 110, 780, 600) > 0.01, 'the page drawn in the WebView', 300000);
    // At the end of the page, add's details, with the link that BlueJ adds from Java to its heading.
    const c = await inside(EDITOR); await page.mouse.move(c.x + 400, c.y + 400); for (let i = 0; i < 10; i++) { await page.mouse.wheel(0, 400); await page.waitForTimeout(300); }
    await settled(EDITOR, 60000);
    // Its link goes back to the source, which BlueJ shows with its methods on yellow, (250, 250, 180); the page has almost none.
    const yellow = async () => {
      const p = pixels(await page.screenshot({ clip: { x: c.x + 10, y: c.y + 110, width: 770, height: 540 } }));
      let n = 0; for (let y = 0; y < p.height; y++) for (let x = 0; x < p.width; x++) { const [r, g, bl] = p.at(x, y); if (r > 235 && g > 235 && bl > 165 && bl < 195) n++; }
      return n;
    };
    assert.ok(await yellow() < 1000, 'the documentation shown');
    await click(EDITOR, 177, 553); await until(async () => await yellow() > 3000, 'the source shown again', 120000);
  });
});
