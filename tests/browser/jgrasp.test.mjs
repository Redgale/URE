// jGRASP 2.1.0_02, Auburn University's zip run unchanged with `java -jar`. It compiles and runs with the JDK's own javac and java,
// so programs may use what Java 25 has. Its licence allows no redistribution: URE never ships it, and this test fetches the zip
// from jGRASP's site with `cargo xtask fixture jgrasp`. Needs `cargo xtask packages java`.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { after, afterEach, before, describe, test } from 'node:test';
import fs from 'node:fs';
import path from 'node:path';
import { BUILDS, ROOT, boot, sh, tempFolder, terminal, until } from './helpers.mjs';

const have = fs.existsSync(path.join(ROOT, 'dist/java.urepkg'));
// Records, `var`, a text block and streams, and a line read from System.in.
const HELLO = `import java.util.*;
import java.util.stream.*;

public class Hello {
  record Word(String text) {}

  public static void main(String[] args) throws Exception {
    java.nio.file.Files.writeString(java.nio.file.Path.of("started.txt"), "yes");
    Scanner in = new Scanner(System.in);
    System.out.print("Name? ");
    System.out.flush();
    String name = in.nextLine();
    var words = Stream.of("compiled", "by", "jGRASP").map(Word::new)
        .sorted(Comparator.comparingInt(w -> w.text().length())).map(Word::text).collect(Collectors.joining(" "));
    String text = """
        %s for %s: %d""".formatted(words, name, 6 * 7);
    System.out.println(text);
    java.nio.file.Files.writeString(java.nio.file.Path.of("/home/user/ran.txt"), text);
  }
}
`;

for (const build of Object.keys(BUILDS)) describe(`jGRASP, ${build}`, { timeout: 3600000, skip: have ? false : 'dist/java.urepkg was not built' }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p);
  // jGRASP's windows by their titles, which are URE's; what is inside is Swing's, and places in it are fixed from its top left.
  const window = t => b.page.locator('.window', { has: b.page.locator('.title', { hasText: t }) }).last();
  const click = async (t, x, y) => { const c = await window(t).locator('canvas').boundingBox(); await b.page.mouse.click(c.x + x, c.y + y); };
  const titles = () => b.page.locator('.window .title').allTextContents();
  const read = f => fs.existsSync(user(f)) ? fs.readFileSync(user(f), 'utf8') : '';
  // Its main window, once it is not the splash screen: both are called jGRASP at first.
  const MAIN = /jGRASP( CSD \(Java\))?$/;
  const big = async () => ((await window(MAIN).locator('canvas').boundingBox().catch(() => null))?.width ?? 0) > 800;
  // What jGRASP asks, and what someone answers. Its two warnings: that it knows Java only from some vendors (it says so of
  // Linux distributions' OpenJDK as well), and that it was not tested on this system; OK is what Enter presses.
  const answer = async (seen, t) => {
    if (t === 'Warning' || t === 'jGRASP: Warning' || t === 'jGRASP: Error') { await click(t, 10, 10); await b.page.keyboard.press('Enter'); }
    // The first start: a look and feel, then whether to report statistics, which this test does not allow.
    else if (t.startsWith('Welcome to jGRASP')) {
      await click(t, 581, 367); await b.page.waitForTimeout(5000);
      await click(t, 274, 321); await b.page.waitForTimeout(2000); await click(t, 581, 367);
    }
    // Its wedge for running programs is C that needs pseudo-terminals, which URE has not: without it, jGRASP runs them through
    // pipes, and says so.
    else if (t === 'jGRASP: Build Wedge?') await click(t, 413, 120);
    else return;
    seen.push(t); await b.page.waitForTimeout(3000);
  };
  const answering = async (seen, done, what, ms) => until(async () => {
    if (await done()) return true;
    for (const t of await titles()) if (t !== 'Terminal') await answer(seen, t);
    return false;
  }, async () => `${what}; answered ${seen.join(', ')}; windows ${(await titles()).join(', ')}; ${read('jgrasp.out')}`, ms);

  before(async () => {
    folder = tempFolder(); b = await boot({ build, folder, packages: true }); await terminal(b.page);
    fs.copyFileSync(path.join(ROOT, 'dist/java.urepkg'), user('java.urepkg'));
    assert.match(await sh(b.page, 'pkg install java.urepkg', 300000), /^Installed java /m);
    const zip = execFileSync('cargo', ['xtask', 'fixture', 'jgrasp'], { cwd: ROOT, encoding: 'utf8' }).trim().split('\n').at(-1);
    execFileSync('unzip', ['-q', zip, '-d', user()]); fs.writeFileSync(user('Hello.java'), HELLO);
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('java -jar jgrasp.jar opens its window, after what it asks the first time', async () => {
    const t = Date.now(); await b.page.keyboard.type('java -jar jgrasp/jgrasp.jar > jgrasp.out 2>&1\n');
    const seen = []; await answering(seen, big, 'its window', 900000);
    console.log(`${build}: jGRASP's window after ${Date.now() - t} ms, having answered ${seen.join(', ')}`);
    assert.ok(seen.includes('Warning') && seen.some(s => s.startsWith('Welcome to jGRASP')), seen.join(', '));
  });
  test('File, Open, and a name typed opens the file', async () => {
    await click(MAIN, 20, 11); await b.page.waitForTimeout(3000); await click(MAIN, 30, 60);
    await until(async () => (await titles()).includes('Open File'), 'Open File', 120000);
    await click('Open File', 412, 321); await b.page.keyboard.type('/home/user/Hello.java\n');
    await until(async () => (await titles()).some(t => t.startsWith('Hello.java')), () => `Hello.java's window; ${read('jgrasp.out')}`, 120000);
  });
  test('Compile makes classes with the JDK\'s javac, of Java 25', async () => {
    const t = Date.now(); await click(/^Hello\.java/, 512, 38);
    const seen = []; await answering(seen, () => ['Hello.class', 'Hello$Word.class'].every(f => fs.existsSync(user(f)) && fs.statSync(user(f)).size > 8), 'Hello.class', 600000);
    console.log(`${build}: Hello.class after ${Date.now() - t} ms, having answered ${seen.join(', ')}`);
    assert.equal(fs.readFileSync(user('Hello.class')).readUInt16BE(6), 69);
  });
  test('Run runs it, and what is typed in Run I/O is its input', async () => {
    const t = Date.now();
    // jGRASP does nothing at a click while the compiler is still ending, which is a little after the classes are there. What is typed
    // before the program runs would go into the source.
    await until(async () => { if (read('started.txt')) return true; await click(/^Hello\.java/, 538, 38); return until(() => read('started.txt'), 'the program', 20000).catch(() => false); }, () => `the program to start; ${read('jgrasp.out')}`, 120000);
    for (let tries = 0; read('ran.txt') !== 'by jGRASP compiled for URE: 42'; tries++) {
      assert.ok(tries < 10, `ran.txt has ${JSON.stringify(read('ran.txt'))}; ${read('jgrasp.out')}`);
      await click(/^Hello\.java/, 785, 546); await b.page.keyboard.type('URE\n');
      await until(() => read('ran.txt') !== '', 'ran.txt', 30000).catch(() => {});
    }
    console.log(`${build}: ran after ${Date.now() - t} ms`);
  });
});
