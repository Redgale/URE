// Text that programs, the desktop and the browser copy and paste (ADR 0045). The parts for X11 and Java need their optional packages.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { BUILDS, ROOT, boot, sh as run, tempFolder, terminal, until, win } from './helpers.mjs';

const sh = async (page, ...rest) => { await win(page, 'terminal').locator('.term-screen').click(); return run(page, ...rest); };

const pkg = n => path.join(ROOT, `dist/${n}.urepkg`), missing = n => fs.existsSync(pkg(n)) ? false : `dist/${n}.urepkg was not built`;
const FX = `import javafx.application.*; import javafx.scene.*; import javafx.scene.control.*; import javafx.stage.*;
public class Fx extends Application { public void start(Stage s) { var t = new TextField("from JavaFX"); t.textProperty().addListener((o, a, b) -> System.out.println("has " + b)); s.setTitle("Fx"); s.setScene(new Scene(t, 240, 60)); s.show(); } }`;
const SWING = `import java.awt.*; import javax.swing.*;
public class Clip { public static void main(String[] a) { SwingUtilities.invokeLater(() -> { var f = new JFrame("Clip"); var t = new JTextField("from Swing", 20); f.add(t); f.pack(); f.setDefaultCloseOperation(JFrame.EXIT_ON_CLOSE); f.setVisible(true); t.selectAll();
  t.getDocument().addDocumentListener(new javax.swing.event.DocumentListener() { void say() { System.out.println("has " + t.getText()); } public void insertUpdate(javax.swing.event.DocumentEvent e) { say(); } public void removeUpdate(javax.swing.event.DocumentEvent e) { } public void changedUpdate(javax.swing.event.DocumentEvent e) { } }); }); } }`;
for (const build of Object.keys(BUILDS)) describe(`the clipboard, ${build}`, { timeout: 400000 }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p), said = () => fs.existsSync(user('said')) ? fs.readFileSync(user('said'), 'utf8') : '';
  const titled = t => b.page.locator(`.window[data-app=program][aria-label="${t}"]`);
  const hears = async text => { await until(() => said().includes(text), () => `"${text}" in:\n${said()}`); };
  // As another program on the computer does: URE hears nothing of it.
  const outside = { get: () => b.page.evaluate(() => navigator.clipboard.readText()), set: t => b.page.evaluate(t => navigator.clipboard.writeText(t), t) };
  const inside = () => sh(b.page, 'cat /dev/clipboard; echo .');
  const start = async (command, title) => { fs.rmSync(user('said'), { force: true }); await win(b.page, 'terminal').locator('.term-screen').click(); await b.page.keyboard.type(`(${command} > said &)\n`); await titled(title).waitFor({ timeout: 60000 }); };
  // What programs write is read from the disk here, which has it after all that came before.
  const saved = () => until(async () => await b.page.locator('.saving').innerText() === 'Saved', 'everything on the disk', 90000);
  const there = new Set(), need = async name => { if (there.has(name)) return; fs.copyFileSync(pkg(name), user(`${name}.urepkg`)); assert.match(await sh(b.page, `pkg install ${name}.urepkg`, 200000), new RegExp(`^Installed ${name} `, 'm')); await saved(); there.add(name); };
  before(async () => {
    folder = tempFolder(); b = await boot({ build, folder, packages: true, viewport: { width: 1200, height: 800 } }); await b.page.context().grantPermissions(['clipboard-read', 'clipboard-write']); await terminal(b.page);
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('the shell copies with > /dev/clipboard, also for programs outside URE', async () => {
    await sh(b.page, 'printf "from the shell: é" > /dev/clipboard'); assert.equal(await inside(), 'from the shell: é.');
    await until(async () => await outside.get() === 'from the shell: é', 'the text on the browser\'s clipboard');
  });
  test('what was copied outside comes when it is pasted, and what is copied in the page at once', async () => {
    const { page } = b; await outside.set('echo out"side"'); assert.equal(await inside(), 'from the shell: é.');
    await win(page, 'terminal').locator('.term-screen').click(); await page.keyboard.press('Control+Shift+V'); await until(async () => (await page.locator('.term-screen').innerText()).includes('echo out"side"'), 'the pasted command'); await page.keyboard.press('Control+C');
    assert.equal(await inside(), 'echo out"side".');
    await page.evaluate(() => { const t = document.createElement('textarea'); t.id = 'other'; t.value = 'a field of the page'; document.body.append(t); t.focus(); t.setSelectionRange(2, 7); });
    await page.keyboard.press('Control+C'); await page.evaluate(() => document.getElementById('other').remove());
    assert.equal(await inside(), 'field.');
  });
  test('programs for X11 copy and paste', { skip: missing('x11') }, async () => {
    const { page } = b; await need('x11'); fs.copyFileSync(path.join(ROOT, 'tests/fixtures/x11/clipboard.c'), user('clipboard.c'));
    assert.equal(await sh(page, 'cc --target=wasm32-linux-musl clipboard.c -o xclip -lX11; echo "built $?"', 60000), 'built 0');
    await sh(page, 'printf field > /dev/clipboard'); await start('./xclip paste', 'paste'); await hears('targets 2'); await hears('pasted 5 "field"');
    await outside.set('for X, outside'); await titled('paste').locator('canvas').click(); await page.keyboard.press('Control+V'); await hears('pasted 14 "for X, outside"');
    await titled('paste').locator('.close').click(); await hears('closed');
    await start('./xclip copy "Grüße from X"', 'copy'); await hears('owner 1'); await until(async () => await outside.get() === 'Grüße from X', 'the text outside');
    // It stays when the program that had it ends.
    await titled('copy').locator('.close').click(); await hears('closed'); await start('./xclip paste', 'paste'); await hears('"Grüße from X"'); await titled('paste').locator('.close').click(); await hears('closed');
    await start('./xclip latin', 'latin'); await until(async () => await outside.get() === 'Café', 'Latin-1 as UTF-8'); await sh(page, 'printf new > /dev/clipboard'); await hears('lost'); await titled('latin').locator('.close').click();
    await start('./xclip large 300000', 'large'); await hears('given'); assert.equal(await sh(page, 'wc -c < /dev/clipboard; tail -n 1 /dev/clipboard'), '300000\nabcdefg'); await titled('large').locator('.close').click(); await titled('large').waitFor({ state: 'detached' });
  });
  test('Swing copies and pastes', { skip: missing('java') }, async () => {
    const { page } = b; await need('java'); fs.writeFileSync(user('Clip.java'), SWING); await sh(page, 'javac Clip.java', 60000);
    await start('java Clip', 'Clip'); const field = titled('Clip').locator('canvas'); await field.click(); await page.keyboard.press('Control+A'); await page.keyboard.press('Control+C');
    await until(async () => await outside.get() === 'from Swing', 'the text outside');
    await outside.set('into Swing'); await field.click(); await page.keyboard.press('Control+A'); await page.keyboard.press('Control+V'); await hears('has into Swing');
    await titled('Clip').locator('.close').click();
  });
  test('JavaFX copies and pastes', { skip: missing('java') || missing('javafx') }, async () => {
    const { page } = b; await need('java'); await need('javafx'); fs.writeFileSync(user('Fx.java'), FX); await sh(page, 'javac --module-path /usr/share/openjfx/lib --add-modules javafx.controls Fx.java', 90000);
    await start('java --module-path /usr/share/openjfx/lib --add-modules javafx.controls --enable-native-access=javafx.graphics Fx', 'Fx'); const field = titled('Fx').locator('canvas'); await field.click(); await page.keyboard.press('Control+A'); await page.keyboard.press('Control+C');
    await until(async () => await outside.get() === 'from JavaFX', 'the text outside');
    await outside.set('into JavaFX'); await field.click(); await page.keyboard.press('Control+A'); await page.keyboard.press('Control+V'); await hears('has into JavaFX');
    await titled('Fx').locator('.close').click();
  });
});
