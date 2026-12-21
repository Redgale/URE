// DrJava, the jar that its project published in 2012, run unchanged with `java -jar` (ADR 0031). It was made for Java 5 to 7: its
// Interactions pane starts a second Java with -Xnoagent, its compiler (Eclipse's of 2010) reads the platform's classes from
// $JAVA_HOME/lib/rt.jar, and it listens for other copies of itself on a UDP port. Needs `cargo xtask packages java`; the jar comes
// from `cargo xtask fixture drjava`.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { after, afterEach, before, describe, test } from 'node:test';
import fs from 'node:fs';
import path from 'node:path';
import { BUILDS, ROOT, boot, sh, tempFolder, terminal, until } from './helpers.mjs';

const have = fs.existsSync(path.join(ROOT, 'dist/java.urepkg'));
const exactly = t => new RegExp(`^${t.replace(/[.*+?^$()|[\]\\{}]/g, '\\$&')}$`);
// Java 6, which is what DrJava's compiler knows; the platform's classes are those of Java 25.
const HI = `import java.util.*;
public class Hi {
  public static void main(String[] args) throws Exception {
    List<String> words = new ArrayList<String>(Arrays.asList("compiled", "by", "DrJava"));
    Collections.sort(words, new Comparator<String>() { public int compare(String a, String b) { return a.length() - b.length(); } });
    StringBuilder b = new StringBuilder(); for (String w : words) b.append(w).append(' ');
    java.io.FileWriter f = new java.io.FileWriter("/home/user/ran.txt"); f.write(b.toString().trim() + " " + String.format("%d", 6 * 7)); f.close();
  }
}
`;

for (const build of Object.keys(BUILDS)) describe(`DrJava, ${build}`, { timeout: 3600000, skip: have ? false : 'dist/java.urepkg was not built' }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p);
  // DrJava's windows by their titles, which are URE's; what is inside is Swing's, and places in it are fixed from its top left.
  const window = t => b.page.locator('.window', { has: b.page.locator('.title', { hasText: exactly(t) }) }).last();
  const click = async (t, x, y) => { const c = await window(t).locator('canvas').boundingBox(); await b.page.mouse.click(c.x + x, c.y + y); };
  const titles = () => b.page.locator('.window .title').allTextContents();
  const read = f => fs.existsSync(user(f)) ? fs.readFileSync(user(f), 'utf8') : '';
  const MAIN = '/home/user/Hi.java';
  // DrJava starts its Interactions pane again after compiling and before `java`, and what is typed meanwhile is lost: then it is
  // typed again, as someone would.
  const interact = async (line, done) => {
    for (let tries = 0; !done(); tries++) {
      assert.ok(tries < 10, `${line} did nothing; ${read('drjava.out')}`);
      // The prompt is at the end of the pane, below what came before.
      await click(MAIN, 360, 610); await b.page.keyboard.press('Control+End'); await b.page.keyboard.type(`${line}\n`);
      await until(done, line, 30000).catch(() => {});
    }
  };

  before(async () => {
    folder = tempFolder(); b = await boot({ build, folder, packages: true }); await terminal(b.page);
    fs.copyFileSync(path.join(ROOT, 'dist/java.urepkg'), user('java.urepkg'));
    assert.match(await sh(b.page, 'pkg install java.urepkg', 300000), /^Installed java /m);
    const jar = execFileSync('cargo', ['xtask', 'fixture', 'drjava'], { cwd: ROOT, encoding: 'utf8' }).trim().split('\n').at(-1);
    fs.copyFileSync(jar, user('drjava.jar')); fs.writeFileSync(user('Hi.java'), HI);
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('java -jar drjava.jar opens the file, with nothing to complain of', async () => {
    const t = Date.now(); await b.page.keyboard.type('java -jar drjava.jar Hi.java > drjava.out 2>&1\n');
    // Before its window, DrJava starts its server for other copies of itself, or says it could not.
    const seen = new Set(); await until(async () => { for (const n of await titles()) seen.add(n); return seen.has(MAIN); }, () => [...seen].join(', '), 600000);
    console.log(`${build}: DrJava's window after ${Date.now() - t} ms`);
    await b.page.waitForTimeout(5000); for (const n of await titles()) seen.add(n);
    // Its splash screen has no title, so URE calls it Java; DrJava says nothing else, such as that its server could not start.
    assert.deepEqual([...seen].filter(n => ![MAIN, 'Terminal', 'Java'].includes(n)), [], 'no other window');
  });
  test('F5 compiles with DrJava\'s own compiler, and the Interactions pane runs the class', async () => {
    // The editor has the keyboard; F5 is Compile All.
    let t = Date.now(); await click(MAIN, 400, 200); await b.page.keyboard.press('F5');
    await until(() => fs.existsSync(user('Hi.class')) && fs.statSync(user('Hi.class')).size > 8, () => read('drjava.out'), 600000);
    console.log(`${build}: Hi.class after ${Date.now() - t} ms`);
    // The class is Java 6's, as DrJava's compiler makes it.
    assert.equal(fs.readFileSync(user('Hi.class')).readUInt16BE(6), 50);
    // The Interactions tab, then its text.
    t = Date.now(); await click(MAIN, 56, 565); await b.page.waitForTimeout(2000);
    await interact('java Hi', () => read('ran.txt') === 'by DrJava compiled 42');
    console.log(`${build}: java Hi in the Interactions pane after ${Date.now() - t} ms`);
  });
  test('the Interactions pane evaluates what is typed', async () => {
    await interact('new java.io.FileWriter("/home/user/sum.txt").append(String.valueOf(6 * 7)).close()', () => read('sum.txt') === '42');
  });
});
