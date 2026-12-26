// C, C++, make and JavaScript come inside the HTML file. Needs `cargo xtask build`.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { describe, test } from 'node:test';
import { removedList, app, boot, file, launch, sh, tempFolder, terminal, until, win } from './helpers.mjs';

const PROJECT = { 'hello.c': '#include <stdio.h>\nint main(void) { puts(WORD); return 0; }\n', Makefile: 'hello: hello.c\n\tcc -DWORD=\'"built here"\' -o $@ $<\n' };
for (const build of ['st', 'mt']) describe(`built in, ${build}`, { timeout: 300000 }, () => {
  test('a new folder has compilers at once; what is removed stays away until it is asked for', async () => {
    const folder = tempFolder(), user = (...p) => path.join(folder, 'home/user', ...p), t = Date.now(); let b = await boot({ build, folder, packages: true, fresh: true });
    try {
      const { page } = b; console.log(`${build}: first start: ${Date.now() - t} ms`); await terminal(page);
      assert.match(await sh(page, 'pkg list', 120000), /^bash +5\.3\.20 .*\nbrowser +0\.2\.0 .*\nclang +22\S* .*\ngnu +2026\.12 .*\njs +\S+ .*\nlua +5\.5\.1 .*\nmake +4\.4\.1 .*\nnano +9\.4 .*\npkgconf +3\.0\.11 .*\npython +3\.15\.3 .*\nterminfo +6\.5 .*\ntoybox +0\.8\.15 .*\ntzdata +2026f .*\nunzip +3\.8\.12 .*\nzlib +1\.4 .*$/);
      for (const [n, s] of Object.entries(PROJECT)) fs.writeFileSync(user(n), s);
      assert.match(await sh(page, 'make && ./hello', 60000), /\nbuilt here$/); assert.equal(await sh(page, `js -e 'console.log([1, 2].map(x => x * 2))'`), '[ 2, 4 ]');
      assert.equal(await sh(page, 'pkg check', 60000), 'bash: ok\nbrowser: ok\nclang: ok\ngnu: ok\njs: ok\nlua: ok\nmake: ok\nnano: ok\npkgconf: ok\npython: ok\nterminfo: ok\ntoybox: ok\ntzdata: ok\nunzip: ok\nzlib: ok');
      assert.match(await sh(page, 'pkg remove js; echo mine > /usr/bin/make'), /Removed js/); await until(() => { try { return /^\/usr\/bin\/js$/m.test(fs.readFileSync(removedList(folder), 'utf8')) && fs.readFileSync(path.join(folder, 'usr/bin/make'), 'utf8') === 'mine\n'; } catch { return false; } }, 'the removal on disk', 60000);
      const again = async () => { await page.waitForTimeout(600); const t = Date.now(); await page.reload(); await page.waitForSelector('.taskbar', { timeout: 60000 }); const took = Date.now() - t; await terminal(page); return took; };
      const took = await again(); console.log(`${build}: later start: ${took} ms`); assert.ok(took < 4000, `starting again took ${took} ms`); assert.match(await sh(page, 'js; cat /usr/bin/make'), /js: .*not found\nmine/);
      await app(page, 'Settings'); await win(page, 'settings').getByRole('button', { name: 'Put back at the next start' }).click(); await until(() => !fs.existsSync(path.join(folder, 'var/state/builtin.json')), 'the note to be gone');
      await again(); assert.equal(await sh(page, `js -e 'console.log(1)'; make -v | head -n 1; cat /usr/bin/make.yours`), '1\nGNU Make 4.4.1\nmine'); assert.deepEqual(b.errors, []);
    } finally { await b.close(); fs.rmSync(folder, { recursive: true, force: true }); }
  });
  test('programs answer while they are being stored, and a setup that was cut short continues', async () => {
    const folder = tempFolder(), at = (...p) => path.join(folder, ...p), whole = () => fs.existsSync(at('var/state/builtin.json')); let b = await boot({ build, folder, packages: true, fresh: true });
    const pieces = () => { try { const d = at('.ure/programs'), id = fs.readdirSync(d).find(n => /^[0-9a-f]{64}$/.test(n)); return fs.readdirSync(path.join(d, id)).filter(n => /^\d+$/.test(n) && fs.statSync(path.join(d, id, n)).size).map(n => [n, fs.statSync(path.join(d, id, n)).mtimeMs]); } catch { return []; } };
    try {
      await terminal(b.page); assert.equal(await sh(b.page, 'awk "BEGIN { print 6 * 7 }"', 60000), '42'); await until(() => pieces().length > 1, 'the first pieces', 60000);
      const early = !whole(); await b.close(); const before = pieces(); assert.ok(early, 'awk answered before everything was stored'); assert.ok(!whole());
      b = await boot({ build, folder, packages: true, fresh: true }); await terminal(b.page); assert.equal(await sh(b.page, 'ls -l /usr/bin/make | cut -c1-10; echo "print(6*7)" | python3 -', 60000), '-rwxr-xr-x\n42');
      await until(whole, 'the rest', 180000); const after = new Map(pieces()); for (const [n, t] of before) assert.equal(after.get(n), t, `piece ${n} was written once`);
      assert.ok(!fs.existsSync(at('usr/bin/make')), 'programs are not files of their own'); assert.deepEqual(b.errors, []);
    } finally { await b.close(); fs.rmSync(folder, { recursive: true, force: true }); }
  });
  // Chrome on Windows refuses more names than on Linux, such as those it counts as dangerous downloads: Python's mypy.ini there.
  // The workers that use the folder get a script that refuses names ending in .ini as Chrome does there, with a TypeError.
  test('names that the browser refuses beyond those URE knows are stored otherwise, as on Windows', async () => {
    const init = () => {
      const refuse = () => {
        const no = name => /\.ini$/i.test(name) ? Promise.reject(new TypeError('Name is not allowed.')) : null;
        const D = globalThis.FileSystemDirectoryHandle?.prototype, H = globalThis.FileSystemHandle?.prototype;
        if (!D) return;
        for (const m of ['getFileHandle', 'getDirectoryHandle', 'removeEntry']) { const f = D[m]; D[m] = function (name, o) { return no(name) ?? f.call(this, name, o); }; }
        if (H?.move) { const f = H.move; H.move = function (...a) { return no(a.at(-1)) ?? f.apply(this, a); }; }
      };
      refuse(); const shim = `(${refuse})();\n`, B = Blob;
      globalThis.Blob = function (parts, o) { return new B(/javascript/.test(o?.type ?? '') ? [shim, ...parts] : parts, o); }; globalThis.Blob.prototype = B.prototype;
    };
    const folder = tempFolder(), at = (...p) => path.join(folder, ...p), b = await boot({ build, folder, packages: true, fresh: true, init });
    try {
      const { page } = b; await terminal(page);
      assert.equal(await page.locator('.toast:has-text("could not be set up")').count(), 0);
      await sh(page, 't=/usr/lib/python3.15/tomllib'); assert.equal(await sh(page, 'cp $t/mypy.ini ~; ls $t | grep mypy; cmp {$t,.}/mypy.ini; pkg check python', 120000), 'mypy.ini\npython: ok');
      await until(() => fs.existsSync(at('home/user/mypy\u{f02e}ini')), 'it to be stored otherwise'); assert.ok(!fs.existsSync(at('home/user/mypy.ini'))); await sh(page, 'rm mypy.ini');
      assert.equal(await sh(page, 'echo one > a.ini && mv a.ini b.ini && cat b.ini && ls *.ini'), 'one\nb.ini');
      assert.equal(await sh(page, 'rm b.ini && ls | grep -c ini'), '0');
      assert.equal(fs.readdirSync(at('home/user')).filter(n => n.includes('ini')).length, 0); assert.deepEqual(b.errors, []);
    } finally { await b.close(); fs.rmSync(folder, { recursive: true, force: true }); }
  });
  test('a package file installs from Files, after a question', async () => {
    const folder = tempFolder(), b = await boot({ build, folder }), at = path.join(folder, 'home/user/greet.urepkg'), body = '#!/bin/sh\necho hello from a package\n';
    try {
      const { page } = b, m = { format: 1, name: 'greet', version: '1.2', title: 'A greeting', description: 'Says hello.', license: 'CC0-1.0', files: { '/usr/bin/greet': createHash('sha256').update(body).digest('hex') } };
      execFileSync('python3', ['-I', '-c', 'import sys,zipfile\nz=zipfile.ZipFile(sys.argv[1],"w")\nz.writestr("manifest.json",sys.argv[2]);z.writestr("files/usr/bin/greet",sys.argv[3]);z.close()', at, JSON.stringify(m), body]);
      await app(page, 'Files'); await file(page, 'greet.urepkg').dblclick(); const d = page.locator('dialog'); await d.waitFor(); assert.match(await d.innerText(), /A greeting.*1\.2.*CC0-1\.0/s); await d.locator('button:has-text("Install")').click();
      await page.locator('.term-screen:has-text("Installed greet 1.2")').waitFor(); await page.keyboard.press('Enter'); await win(page, 'files').locator('.close').click(); await terminal(page); assert.equal(await sh(page, 'greet; pkg remove greet'), 'hello from a package\nRemoved greet.'); assert.deepEqual(b.errors, []);
    } finally { await b.close(); fs.rmSync(folder, { recursive: true, force: true }); }
  });
  test('a temporary system has them too', async () => {
    const b = await launch({ build, packages: true });
    try { const { page } = b; await page.click('text=Try without saving'); await page.waitForSelector('.taskbar', { timeout: 60000 }); await terminal(page); assert.equal(await sh(page, `echo 'int main(){return 7;}' > a.c; cc a.c && ./a.out; echo $?`, 60000), '7'); } finally { await b.close(); }
  });
});
