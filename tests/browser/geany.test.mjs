// A desktop program for Linux, from its repository to its window, all inside URE: `git clone`, its own build files, `meson install`, and then
// it is used. Nothing of its source is changed. The commit and Meson are fetched once and then served by this computer.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import https from 'node:https';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { ROOT, boot, sh, tempFolder, terminal, until, wispAt } from './helpers.mjs';
import { certificate, wisp } from './wisp.mjs';

// After 2.1.0, whose Scintilla does not compile where `long` and `int` are of one size.
const COMMIT = '36d963df7c490cce6713f03afd994bf2633cf503', SERVED = path.join(ROOT, 'target/geany');
const MESON = { url: 'https://files.pythonhosted.org/packages/03/61/c3c6dffe016ccdbb39811912124207cbc184720c37db79fc16536c738038/meson-1.13.1-py3-none-any.whl', sha256: 'a00d772ab99f1388b360f9641563927261b27856f61d0f34e3efee791967acf7' };
async function sources() {
  const git = (...a) => execFileSync('git', ['-C', path.join(SERVED, 'geany.git'), ...a], { stdio: 'pipe' }), wheel = path.join(SERVED, path.basename(MESON.url));
  if (!fs.existsSync(path.join(SERVED, 'geany.git/refs/heads/master'))) {
    fs.rmSync(path.join(SERVED, 'geany.git'), { recursive: true, force: true }); fs.mkdirSync(path.join(SERVED, 'geany.git'), { recursive: true });
    git('init', '-q', '--bare', '-b', 'master'); git('fetch', '-q', '--depth', '1', 'https://github.com/geany/geany.git', COMMIT); git('update-ref', 'refs/heads/master', COMMIT);
  }
  if (!fs.existsSync(wheel)) fs.writeFileSync(wheel, Buffer.from(await (await fetch(MESON.url)).arrayBuffer()));
  assert.equal(crypto.createHash('sha256').update(fs.readFileSync(wheel)).digest('hex'), MESON.sha256);
  return wheel;
}

for (const build of ['st', 'mt']) describe(`Geany, ${build}`, { timeout: 1500000 }, () => {
  let b, page, folder, web, server;
  const user = (...p) => path.join(folder, 'home/user', ...p), read = f => fs.existsSync(user(f)) ? fs.readFileSync(user(f), 'utf8') : '';
  const window = title => page.locator(`.window[data-app=program][aria-label^="${title}"]`), press = async (title, x, y) => { const c = await window(title).locator('canvas').boundingBox(); await page.mouse.click(c.x + x, c.y + y); };
  const run = async (text, ms) => { fs.writeFileSync(user('go.sh'), text); return sh(page, 'cd; sh go.sh > said 2>&1; echo "ended $?"; sync', ms); };
  before(async () => {
    const wheel = await sources(), { ca, key, cert } = certificate('git.test');
    web = https.createServer({ key, cert }, (q, r) => {
      const u = new URL(q.url, 'https://git.test'), cgi = spawn('git', ['http-backend'], { env: { PATH: process.env.PATH, GIT_PROJECT_ROOT: SERVED, GIT_HTTP_EXPORT_ALL: '1', REQUEST_METHOD: q.method, PATH_INFO: u.pathname, QUERY_STRING: u.search.slice(1), CONTENT_TYPE: q.headers['content-type'] ?? '', HTTP_CONTENT_ENCODING: q.headers['content-encoding'] ?? '', GIT_PROTOCOL: q.headers['git-protocol'] ?? '', REMOTE_ADDR: '127.0.0.1' } });
      const all = []; cgi.stdout.on('data', d => all.push(d)); q.pipe(cgi.stdin); cgi.stdin.on('error', () => {});
      cgi.on('close', () => { const out = Buffer.concat(all), end = out.indexOf('\r\n\r\n'); let code = 200; for (const l of out.subarray(0, end).toString().split('\r\n')) { const [k, v] = l.split(/: (.*)/s); if (k === 'Status') code = parseInt(v); else r.setHeader(k, v); } r.writeHead(code).end(out.subarray(end + 4)); });
    });
    web.on('tlsClientError', () => {}); await new Promise(ok => web.listen(0, '127.0.0.1', ok));
    server = await wisp({ tcp: { '192.0.2.3:443': web.address().port }, names: { 'git.test': '192.0.2.3' } });
    folder = tempFolder(); b = await boot({ build, folder, packages: true, online: true, viewport: { width: 1300, height: 850 } }); ({ page } = b);
    wispAt(folder, `${server.url}\n`); fs.writeFileSync(user('ca.pem'), ca); fs.copyFileSync(wheel, user(path.basename(wheel))); await terminal(page);
    const need = ['x11', 'gtk', 'gettext', 'git', 'cmake']; for (const n of need) fs.copyFileSync(path.join(ROOT, `dist/${n}.urepkg`), user(`${n}.urepkg`));
    assert.equal(await run(need.map(n => `pkg install ${n}.urepkg || exit 1\n`).join('') + 'rm *.urepkg\n', 180000), 'ended 0', read('said'));
  });
  after(async () => { await b?.close(); server?.close(); web?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0).filter(e => !e.includes('WebSocket connection to')), [], 'the page reported no errors'));

  test('its source is cloned', async () => {
    assert.equal(await run(`GIT_SSL_CAINFO=~/ca.pem git clone https://git.test/geany.git && git -C geany rev-parse HEAD\n`, 180000), 'ended 0', read('said')); assert.match(read('said'), new RegExp(`${COMMIT}\\n$`));
  });
  test('its own build files build and install it', async () => {
    // VTE is a library for terminals, which is not there. The other two say of C what is so on every system with musl, and of WebAssembly that `ptrdiff_t` is a `long`.
    assert.equal(await run(`set -e\npip install -q ./meson-*.whl\ncd geany\nmeson setup building -Dvte=false -Dc_std=gnu11 -Dcpp_args=-DPTRDIFF_DOESNT_ALIAS_INT\nninja -C building\nmeson install -C building\ncd\ngeany --version\n`, 1200000), 'ended 0', read('said').slice(-3000));
    assert.match(read('said'), /\ngeany 2\.2\.0 \(git >= 36d963[0-9a-f]*\) \(built on .* with GTK 3\.24\.52, GLib 2\.88\.4\)\n$/);
  });
  test('it edits a file, compiles it and runs it', async () => {
    fs.writeFileSync(user('hello.c'), '#include <stdio.h>\n\nint main(void)\n{\n\tputs("one");\n}\n');
    await page.keyboard.type('geany hello.c > geany.log 2>&1; echo "ended $?" >> geany.log\n'); await window('hello.c').waitFor({ timeout: 60000 }); await page.waitForTimeout(4000);
    await press('hello.c', 560, 181); await page.keyboard.press('End'); await page.keyboard.press('Enter'); await page.keyboard.type('puts("two");', { delay: 30 }); await page.keyboard.press('Control+s');
    await until(() => read('hello.c').includes('\tputs("one");\n\tputs("two");\n}'), () => read('hello.c'), 20000);
    await page.keyboard.press('F9'); await until(() => fs.existsSync(user('hello')), () => 'the compiled program', 30000); await page.waitForTimeout(1000);
    await page.keyboard.press('F5'); const t = page.locator('.window[data-app=terminal]').last(); await t.getByText('program exited with code: 0').waitFor({ timeout: 30000 }); assert.match(await t.locator('.term-screen').innerText(), /one\s+two/);
    await page.keyboard.press('Enter'); await until(async () => await page.locator('.window[data-app=terminal]').count() === 1, () => 'the terminal closes', 20000);
  });
  test('its plugins are loaded', async () => {
    await press('hello.c', 405, 11); await page.waitForTimeout(1000); await press('hello.c', 460, 163); await window('Plugins').waitFor({ timeout: 30000 }); await page.waitForTimeout(2000);
    await press('Plugins', 39, 92); await page.waitForTimeout(1500); await press('Plugins', 437, 430); await window('Plugins').waitFor({ state: 'detached', timeout: 20000 });
    await page.keyboard.press('Control+q'); await until(() => read('geany.log').endsWith('ended 0\n'), () => read('geany.log'), 30000);
    assert.match(read('.config/geany/session.conf'), /active_plugins=\/usr\/local\/lib\/geany\/classbuilder\.so;/); assert.equal(read('geany.log'), 'ended 0\n');
  });
});
