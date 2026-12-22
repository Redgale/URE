// The way to the outside through a wisp server (ADR 0033): one that the test runs, so nothing here leaves this computer. Needs `cargo xtask build`.
import assert from 'node:assert/strict';
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { ROOT, app, boot, sh, tempFolder, terminal, until, win } from './helpers.mjs';
import { wisp } from './wisp.mjs';

const LARGE = crypto.createHash('sha512').update('ure').digest(), body = Buffer.alloc(3_000_000, LARGE);
const head = n => `HTTP/1.0 200 OK\r\nContent-Length: ${n}\r\n\r\n`;
const sum = b => { let s = 0; for (const x of b) s = (Math.imul(s, 31) + x) >>> 0; return s.toString(16).padStart(8, '0'); };

for (const build of ['st', 'mt']) describe(`network, ${build}`, { timeout: 300000 }, () => {
  let b, folder, web, server;
  before(async () => {
    web = http.createServer((q, r) => { const d = q.url === '/large' ? body : Buffer.from('hello\n'); r.socket.end(Buffer.concat([Buffer.from(head(d.length)), d])); });
    await new Promise(ok => web.listen(0, '127.0.0.1', ok));
    server = await wisp({ tcp: { '192.0.2.1:80': web.address().port }, names: { 'test.example': '192.0.2.1' } });
    folder = tempFolder(); b = await boot({ build, folder, packages: true, online: true, viewport: { width: 1500, height: 900 } });
  });
  after(async () => { await b?.close(); server?.close(); web?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0).filter(e => !e.includes('WebSocket connection to')), [], 'the page reported no errors'));

  test('the user chooses the server in Settings', async () => {
    const { page } = b; await app(page, 'Settings'); const w = win(page, 'settings'), field = w.getByLabel('Wisp server');
    assert.equal(await field.inputValue(), 'wss://anura.pro/');
    await field.fill('http://nowhere'); await field.press('Enter'); await until(async () => (await w.innerText()).includes('starts with wss:// or ws://'), 'a word about the address');
    await field.fill(server.url); await field.press('Enter');
    await until(() => fs.existsSync(path.join(folder, 'etc/wisp.conf')) && fs.readFileSync(path.join(folder, 'etc/wisp.conf'), 'utf8') === `${server.url}\n`, 'the choice is kept');
    await w.locator('.close').click(); assert.equal(server.connections, 0, 'nothing connects before a program asks');
  });
  test('a Linux program finds names, downloads, and hears what fails', async () => {
    const { page } = b; await terminal(page); await page.keyboard.press('Alt+Shift+ArrowUp');
    fs.mkdirSync(path.join(folder, 'home/user/net')); fs.copyFileSync(path.join(ROOT, 'tests/fixtures/linux/net.c'), path.join(folder, 'home/user/net/net.c'));
    assert.equal(await sh(page, 'cd ~/net; cc --target=wasm32-linux-musl -Wall -Werror net.c -o net; echo "built $?"', 60000), 'built 0');
    const small = Buffer.from(head(6) + 'hello\n'), large = Buffer.concat([Buffer.from(head(body.length)), body]);
    assert.equal(await sh(page, './net', 60000), ['test.example is 192.0.2.1', `/small: ${small.length} bytes, ${sum(small)}, end`, 'test.example is 192.0.2.1', `/large: ${large.length} bytes, ${sum(large)}, end`,
      'test.example is 192.0.2.1', 'poll 1, writable 1, error 0', `/small: ${small.length} bytes, ${sum(small)}, end`, '192.0.2.9 is 192.0.2.9', 'refused: -1 Connection refused', 'none.example: Name does not resolve', 'IPv6: -1 Network unreachable'].join('\n'));
    assert.equal(server.connections, 1, 'everything shares one connection'); assert.ok(server.seen.includes('udp 1.1.1.1:53'));
  });
  test('the network can be turned off', async () => {
    const { page } = b, seen = server.seen.length; await app(page, 'Settings'); const w = win(page, 'settings'), on = w.getByLabel('Let programs use the network');
    await on.uncheck(); await until(() => fs.readFileSync(path.join(folder, 'etc/wisp.conf'), 'utf8') === `off\n# ${server.url}\n`, 'off is kept'); await w.locator('.close').click();
    await win(page, 'terminal').click(); assert.match(await sh(page, './net | tail -3', 60000), /^connect: Network unreachable$/m); assert.equal(server.seen.length, seen);
    await app(page, 'Settings'); await until(async () => !(await on.isChecked()), 'the choice to be shown'); await on.check(); await until(() => fs.readFileSync(path.join(folder, 'etc/wisp.conf'), 'utf8') === `${server.url}\n`, 'the server is remembered');
  });
});
