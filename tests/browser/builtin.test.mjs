// C, C++, make and JavaScript come inside the HTML file. Needs `cargo xtask build`.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { describe, test } from 'node:test';
import { app, boot, file, launch, sh, tempFolder, terminal, until, win } from './helpers.mjs';

const PROJECT = { 'hello.c': '#include <stdio.h>\nint main(void) { puts(WORD); return 0; }\n', Makefile: 'hello: hello.c\n\tcc -DWORD=\'"built here"\' -o $@ $<\n' };
for (const build of ['st', 'mt']) describe(`built in, ${build}`, { timeout: 300000 }, () => {
  test('a new folder has compilers at once; what is removed stays away until it is asked for', async () => {
    const folder = tempFolder(), user = (...p) => path.join(folder, 'home/user', ...p), t = Date.now(); let b = await boot({ build, folder, packages: true, fresh: true });
    try {
      const { page } = b; console.log(`${build}: first start: ${Date.now() - t} ms`); await terminal(page);
      assert.match(await sh(page, 'pkg list', 120000), /^bash +5\.3\.20 .*\nbrowser +0\.1\.0 .*\nclang +22\S* .*\ngnu +2026\.12 .*\njs +\S+ .*\nlua +5\.5\.1 .*\nmake +4\.4\.1 .*\nnano +9\.4 .*\npkgconf +3\.0\.11 .*\npython +3\.15\.3 .*\nterminfo +6\.5 .*\ntoybox +0\.8\.15 .*\ntzdata +2026f .*\nunzip +3\.8\.12 .*\nzlib +1\.4 .*$/);
      for (const [n, s] of Object.entries(PROJECT)) fs.writeFileSync(user(n), s);
      assert.match(await sh(page, 'make && ./hello', 60000), /\nbuilt here$/); assert.equal(await sh(page, `js -e 'console.log([1, 2].map(x => x * 2))'`), '[ 2, 4 ]');
      assert.equal(await sh(page, 'pkg check', 60000), 'bash: ok\nbrowser: ok\nclang: ok\ngnu: ok\njs: ok\nlua: ok\nmake: ok\nnano: ok\npkgconf: ok\npython: ok\nterminfo: ok\ntoybox: ok\ntzdata: ok\nunzip: ok\nzlib: ok');
      assert.match(await sh(page, 'pkg remove js; echo mine > /usr/bin/make'), /Removed js/); await until(() => !fs.existsSync(path.join(folder, 'usr/bin/js')) && fs.readFileSync(path.join(folder, 'usr/bin/make'), 'utf8') === 'mine\n', 'the removal on disk');
      const again = async () => { await page.waitForTimeout(600); const t = Date.now(); await page.reload(); await page.waitForSelector('.taskbar', { timeout: 60000 }); const took = Date.now() - t; await terminal(page); return took; };
      const took = await again(); console.log(`${build}: later start: ${took} ms`); assert.ok(took < 4000, `starting again took ${took} ms`); assert.match(await sh(page, 'js; cat /usr/bin/make'), /js: .*not found\nmine/);
      await app(page, 'Settings'); await win(page, 'settings').getByRole('button', { name: 'Put back at the next start' }).click(); await until(() => !fs.existsSync(path.join(folder, 'var/state/builtin.json')), 'the note to be gone');
      await again(); assert.equal(await sh(page, `js -e 'console.log(1)'; make -v | head -n 1; cat /usr/bin/make.yours`), '1\nGNU Make 4.4.1\nmine'); assert.deepEqual(b.errors, []);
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
      const tomllib = 'usr/lib/python3.15/tomllib';
      // The programs are still being unpacked when the desktop is there.
      await until(() => fs.existsSync(at(tomllib, 'mypy\u{f02e}ini')), 'Python to be unpacked', 120000);
      assert.ok(!fs.existsSync(at(tomllib, 'mypy.ini')), 'mypy.ini stored otherwise');
      await sh(page, `t=/${tomllib}`); assert.equal(await sh(page, 'ls $t | grep mypy; head -c 6 $t/mypy.ini; echo; pkg check python', 120000), `mypy.ini\n${fs.readFileSync(at(tomllib, 'mypy\u{f02e}ini'), 'utf8').slice(0, 6)}\npython: ok`);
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
