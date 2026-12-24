// Kotlin's own compiler on URE's Java. Needs `cargo xtask build` and `cargo xtask packages java` and `… kotlin`.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { BUILDS, ROOT, boot, sh, tempFolder, terminal, until } from './helpers.mjs';

for (const build of Object.keys(BUILDS)) describe(`Kotlin, ${build}`, { timeout: 900000 }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p);
  const run = async (script, ms) => { fs.writeFileSync(user('run.sh'), `${script}\n`); const code = await sh(b.page, 'bash run.sh > out 2>&1; echo $?; sync', ms); return [code, fs.readFileSync(user('out'), 'utf8')]; };
  before(async () => {
    folder = tempFolder(); b = await boot({ build, folder, packages: true }); await until(() => fs.existsSync(path.join(folder, 'var/state/builtin.json')), 'the built-in packages', 180000);
    await terminal(b.page); for (const p of ['java', 'kotlin']) { fs.copyFileSync(path.join(ROOT, `dist/${p}.urepkg`), user(`${p}.urepkg`)); assert.match(await sh(b.page, `pkg install ${p}.urepkg | tail -1; sync`, 300000), new RegExp(`^Installed ${p} `)); }
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('kotlinc makes a jar that java runs, and says what is wrong', async () => {
    fs.writeFileSync(user('a.kt'), 'import kotlin.concurrent.thread\n\nsealed interface Shape\ndata class Square(val side: Double) : Shape\ndata class Circle(val r: Double) : Shape\n\nfun area(s: Shape) = when (s) {\n    is Square -> s.side * s.side\n    is Circle -> 3.0 * s.r * s.r\n}\n\nfun numbers() = sequence { var a = 1; while (true) { yield(a); a *= 2 } }\n\nfun main(args: Array<String>) {\n    println(listOf(Square(2.0), Circle(1.0)).associateWith(::area))\n    println(numbers().take(6).toList() + args.map { it.length })\n    thread { println("from a thread") }.join()\n    println(runCatching { error("no") }.exceptionOrNull())\n}\n');
    fs.writeFileSync(user('b.kt'), 'fun main() { val x: Int = "text" }\n');
    let [code, out] = await run('kotlinc a.kt -include-runtime -d a.jar && java -jar a.jar one three', 600000);
    assert.equal(out, '{Square(side=2.0)=4.0, Circle(r=1.0)=3.0}\n[1, 2, 4, 8, 16, 32, 3, 5]\nfrom a thread\njava.lang.IllegalStateException: no\n'); assert.equal(code, '0');
    [code, out] = await run('kotlinc b.kt -d b.jar', 600000); assert.match(out, /^b\.kt:1:25: error: initializer type mismatch: expected 'Int', actual 'String'\.$/m); assert.equal(code, '1');
  });
  test('the compiler starts from the archive of its classes, and says nothing about it', async () => {
    const [code, out] = await run('JAVA_OPTS=-Xlog:class+load:file=loaded kotlinc -version', 120000); assert.match(out, /^info: kotlinc-jvm 2\.5\.0 \(JRE 25[^\n]*\)\n$/); assert.equal(code, '0');
    const loaded = fs.readFileSync(user('loaded'), 'utf8').split('\n').filter(l => l.includes(' org.jetbrains.kotlin.')); assert.ok(loaded.length > 20, `${loaded.length} classes`);
    assert.ok(loaded.filter(l => l.includes('shared objects file (top)')).length > loaded.length / 2, loaded.slice(0, 5).join('\n'));
  });
  test('kotlinr runs a script', async () => {
    fs.writeFileSync(user('s.main.kts'), 'println(args.joinToString("+") + " " + listOf(3, 1, 2).sorted())\n');
    assert.deepEqual(await run('kotlinr s.main.kts a b', 300000), ['0', 'a+b [1, 2, 3]\n']);
  });
});
