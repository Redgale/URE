// jEdit inside URE. Needs `cargo xtask packages java` and `cargo xtask packages jedit`; skipped without those optional packages.
// jEdit is the release that its project publishes, run unchanged by URE's Java.
import assert from 'node:assert/strict';
import { after, afterEach, before, describe, test } from 'node:test';
import fs from 'node:fs';
import path from 'node:path';
import { BUILDS, ROOT, app, boot, file, files, sh, tempFolder, terminal, until, win } from './helpers.mjs';

const have = ['java', 'jedit'].every(p => fs.existsSync(path.join(ROOT, `dist/${p}.urepkg`)));
const HELLO = 'public class Hello {\n  public static void main(String[] args) {\n    System.out.println("hello");\n  }\n}\n';
// A Swing program with a mistake: line 6 has no semicolon.
const GREETER = `import javax.swing.*;
public class Greeter {
  public static void main(String[] args) throws Exception {
    SwingUtilities.invokeAndWait(() -> {
      JFrame f = new JFrame("Hello from jEdit");
      f.add(new JLabel("built in jEdit"))
      f.setSize(300, 120); f.setDefaultCloseOperation(JFrame.EXIT_ON_CLOSE); f.setVisible(true);
    });
  }
}
`;

for (const build of Object.keys(BUILDS)) describe(`jEdit, ${build}`, { timeout: 1800000, skip: have ? false : 'dist/java.urepkg or dist/jedit.urepkg was not built' }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p);
  const named = t => b.page.locator('.window[data-app=program]', { hasText: t });
  const read = f => fs.existsSync(user(f)) ? fs.readFileSync(user(f), 'utf8') : '';
  // A window's button on the taskbar brings it to the front; pressed again, it minimizes the window.
  // Its title bar then gives it the keyboard, without a click inside the program.
  const front = async t => {
    const task = b.page.locator('.taskbar button, .task', { hasText: t }).first(); if (await task.getAttribute('aria-pressed') !== 'true') await task.click();
    await b.page.locator('.window', { has: b.page.locator('.title', { hasText: t }) }).last().locator('.title').click(); await b.page.waitForTimeout(500);
  };
  // jEdit runs BeanShell scripts that \`jedit -run\` sends to it: they say what jEdit shows, here through a file.
  const ask = async (name, script) => {
    fs.rmSync(user(`${name}.txt`), { force: true }); fs.writeFileSync(user(`${name}.bsh`), `out = new StringBuilder();\n${script}\nw = new java.io.FileWriter("/home/user/${name}.txt"); w.write(out.toString()); w.close();\n`);
    await front('Terminal'); assert.equal(await sh(b.page, `jedit -run=/home/user/${name}.bsh; echo "[$?]"`, 60000), '[0]');
    await until(() => fs.existsSync(user(`${name}.txt`)) && fs.statSync(user(`${name}.txt`)).size, `${name}.txt`, 60000); await b.page.waitForTimeout(500); return read(`${name}.txt`);
  };
  const consoleShown = () => ask('shown', 'out.append(jEdit.getActiveView().getDockableWindowManager().isDockableWindowVisible("console"));');
  const said = () => ask('said', 'out.append(jEdit.getActiveView().getDockableWindowManager().getDockable("console").getOutputPane().getText());');
  // Where to click in a view, from its bottom left: jEdit lays out a new view the same way each time.
  const at = async (title, x, fromBottom) => { const c = await named(title).locator('canvas').boundingBox(); return [c.x + x, c.y + c.height - fromBottom]; };
  before(async () => {
    folder = tempFolder(); b = await boot({ build, folder, packages: true, viewport: { width: 1400, height: 900 } }); await terminal(b.page);
    for (const p of ['java', 'jedit']) { fs.copyFileSync(path.join(ROOT, `dist/${p}.urepkg`), user(`${p}.urepkg`)); assert.match(await sh(b.page, `pkg install ${p}.urepkg`, 300000), new RegExp(`^Installed ${p} `, 'm')); }
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('the programs menu has jEdit, which opens its view and, the first time, its help', async () => {
    const t0 = Date.now();
    await app(b.page, 'jEdit');
    await named('jEdit - Untitled-1').waitFor({ timeout: 400000 });
    await named('jEdit Help').waitFor({ timeout: 120000 });
    console.log(`jEdit's view after ${Math.round((Date.now() - t0) / 1000)} s`);
    // Its settings go to the user's folder, as on Linux.
    await until(() => fs.existsSync(user('.jedit/activity.log')), 'jEdit\'s settings in ~/.jedit', 30000);
  });

  test('jedit opens a file of the folder in that view, typing changes it, Ctrl+S saves it with a backup, and the Text Editor reads it', async () => {
    const { page } = b; fs.writeFileSync(user('Hello.java'), HELLO);
    await front('Terminal'); assert.equal(await sh(page, 'jedit Hello.java; echo "[$?]"', 120000), '[0]');
    await named('jEdit - Hello.java').waitFor({ timeout: 120000 });
    await front('jEdit - Hello.java'); await page.mouse.click(...await at('jEdit - Hello.java', 400, 200)); await page.waitForTimeout(1500);
    await page.keyboard.press('Control+Home'); await page.keyboard.type('// edited in jEdit\n'); await page.keyboard.press('Control+s');
    await until(() => read('Hello.java') === `// edited in jEdit\n${HELLO}`, () => read('Hello.java'), 60000);
    // The first save keeps the file as it was in Hello.java~.
    await front('Terminal'); assert.equal(await sh(page, "cat 'Hello.java~' | head -1", 30000), 'public class Hello {');
    await files(page, '/home/user'); await file(page, 'Hello.java').dblclick();
    await page.waitForFunction(() => document.querySelector('.window[data-app=editor] textarea')?.value.startsWith('// edited in jEdit\n'), null, { timeout: 30000 });
    await win(page, 'editor').locator('.close').click(); await win(page, 'files').locator('.close').click();
  });

  // Console 5.1.4 shows javac's errors but does not give them to ErrorList, on Linux too (Temurin 25): the test reads the Console.
  test('Console builds in jEdit: javac says what is wrong, and the fixed program\'s window is a URE window of its own', async () => {
    const { page } = b, view = 'jEdit - Greeter.java'; fs.writeFileSync(user('Greeter.java'), GREETER);
    await front('Terminal'); assert.equal(await sh(page, 'jedit Greeter.java; echo "[$?]"', 120000), '[0]');
    await named(view).waitFor({ timeout: 120000 }); await front(view);
    // The Console button at the bottom of the view; the plugin makes the Console the first time. With a new profile jEdit closes the
    // Console again as it first opens it, on Linux too (Temurin 25, jEdit 5.7.0): the second click opens it.
    const events = () => (read('.jedit/activity.log').match(/DockableWindowUpdate\[what=\w+,dockable=console/g) ?? []).length;
    for (let i = 0; i < 3 && (await consoleShown()) !== 'true'; i++) {
      const n = events(); await front(view); await page.mouse.click(...await at(view, 96, 36));
      await until(() => events() > n, 'jEdit to answer the Console button', 180000); await page.waitForTimeout(1000);
      // On a busy computer the Console takes longer to show than to say so.
      for (let j = 0; j < 8 && (await consoleShown()) !== 'true'; j++) await page.waitForTimeout(1000);
    }
    assert.equal(await consoleShown(), 'true');
    const command = async c => { await front(view); await page.mouse.click(...await at(view, 300, 60)); await page.waitForTimeout(1000); await page.keyboard.type(`${c}\n`); };
    await command('javac Greeter.java');
    await until(async () => /Process javac exited with code 1/.test(await said()), () => read('said.txt'), 180000);
    assert.match(read('said.txt'), /Greeter\.java:6: error: ';' expected\n\s+f\.add\(new JLabel\("built in jEdit"\)\)\n/);
    assert.equal(fs.existsSync(user('Greeter.class')), false);
    // The mistake is fixed in jEdit: the end of line 6 gets its semicolon.
    await front(view); await page.mouse.click(...await at(view, 400, 300)); await page.waitForTimeout(1000);
    await page.keyboard.press('Control+Home'); for (let i = 0; i < 5; i++) await page.keyboard.press('ArrowDown');
    await page.keyboard.press('End'); await page.keyboard.type(';'); await page.keyboard.press('Control+s');
    await until(() => read('Greeter.java') === GREETER.replace('jEdit"))\n', 'jEdit"));\n'), () => read('Greeter.java'), 60000);
    await command('javac Greeter.java');
    await until(() => fs.existsSync(user('Greeter.class')), 'Greeter.class', 180000);
    await command('java Greeter');
    const greeter = named('Hello from jEdit'); await greeter.waitFor({ timeout: 300000 });
    // Several applications at once: the terminal, jEdit and the program, each in its own URE window.
    for (const t of ['Terminal', view, 'Hello from jEdit']) assert.equal(await page.locator('.window', { hasText: t }).count() > 0, true, t);
    // Closing the program's window ends it, and the Console says so.
    await greeter.locator('.close').click(); await greeter.waitFor({ state: 'detached', timeout: 60000 });
    await until(async () => /~\/> java Greeter\nProcess java exited with code 0\n/.test(await said()), () => read('said.txt'), 60000);
  });
});
