// JavaScript and TypeScript in URE: the programs in tests/js must print the same as in the Node that runs this test. Needs `cargo xtask packages`.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { ROOT, boot, screen, sh, tempFolder, terminal, until } from './helpers.mjs';

const PROGRAMS = path.join(ROOT, 'tests/js');
for (const build of ['st', 'mt']) describe(`JavaScript, ${build}`, { timeout: 240000 }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p);
  before(async () => { folder = tempFolder(); b = await boot({ build, folder, viewport: { width: 1200, height: 800 } }); await terminal(b.page); fs.copyFileSync(path.join(ROOT, 'dist/js.urepkg'), user('js.urepkg')); fs.cpSync(PROGRAMS, user('js'), { recursive: true }); assert.match(await sh(b.page, 'pkg install js.urepkg', 60000), /^Installed js /m); });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  for (const [file, args = ''] of [['modules.mjs'], ['common.cjs', 'arg'], ['inspect.mjs'], ['files.mjs'], ['types.ts'], ['input.mjs']]) test(`${file} does the same as in Node`, async () => {
    const input = 'l1\nl2', r = spawnSync(process.execPath, [file, ...args.split(' ').filter(Boolean)], { cwd: PROGRAMS, input, encoding: 'utf8', env: { PATH: process.env.PATH, HOME: '/home/user', NODE_NO_WARNINGS: '1' } }); fs.writeFileSync(user('in'), input); const t = Date.now();
    assert.equal(await sh(b.page, `cd js; js ${file} ${args} < ../in > ../out 2> ../err; echo "code $?"; cd ..; sync`, 60000), `code ${r.status}`, fs.existsSync(user('err')) ? fs.readFileSync(user('err'), 'utf8') : ''); console.log(`${build}: ${file}: ${Date.now() - t} ms`); assert.equal(fs.readFileSync(user('out'), 'utf8'), r.stdout, fs.readFileSync(user('err'), 'utf8'));
  });
  test('scripts, errors, endless recursion and Ctrl-C', async () => {
    const { page } = b; fs.writeFileSync(user('tool'), '#!/usr/bin/env js\nconsole.log("tool", process.argv.slice(2), process.platform)\n'); fs.writeFileSync(user('bad.ts'), 'interface A {\n  a: string\n}\nconst f = (x: A) => { throw new Error(x.a); };\nf({ a: "oh" });\n');
    assert.equal(await sh(page, './tool a b'), "tool [ 'a', 'b' ] wasi"); assert.match(await sh(page, 'js bad.ts; echo $?'), /^Error: oh\n    at f \(\/home\/user\/bad\.ts:4:\d+\)\n    at \/home\/user\/bad\.ts:5:1\n1$/);
    fs.writeFileSync(user('deep.js'), 'for (const f of [f => f(), f => [1].map(f), f => ({ get a() { return f(); } }).a, f => new (class { constructor() { f(); } })(), f => [2, 1].sort(f), f => new Proxy({}, { get: f }).x]) { let n = 0; const g = () => { n++; f(g); return 0; }; try { g(); } catch (e) { console.log(e.name, n > 200); } } let n = 0; const h = () => { n++; h(); }; try { h(); } catch { console.log(n > 1000); }');
    assert.equal(await sh(page, 'js deep.js', 30000), `${'RangeError true\n'.repeat(6)}true`);
    await page.keyboard.type("clear\njs -e 'for (;;);'\n"); await page.waitForTimeout(800); await page.keyboard.press('Control+c'); await until(async () => /\$$/.test((await screen(page)).trimEnd()), () => screen(page)); assert.equal(await sh(page, 'echo fine'), 'fine');
  });
  test('typing JavaScript', async () => {
    const { page } = b; await page.keyboard.type('clear\njs\n'); await until(async () => /> *$/.test((await screen(page)).trimEnd()), () => screen(page)); await page.keyboard.type('const a = 20\na * 2 + 2\n{ b: a }\nawait Promise.resolve("later")\nnope\nrequire("path").join("x", "y")\n'); await until(async () => /'x\/y'/.test(await screen(page)), () => screen(page)); const s = await screen(page); for (const want of ['42', '{ b: 20 }', "'later'", 'ReferenceError: nope is not defined']) assert.ok(s.includes(want), `${want} in ${s}`); await page.keyboard.press('Control+d'); await until(async () => /\$$/.test((await screen(page)).trimEnd()), 'the shell');
  });
});
