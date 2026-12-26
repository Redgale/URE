// The way to the outside through a wisp server (ADR 0033): one that the test runs, so nothing here leaves this computer. Needs `cargo xtask build`.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import https from 'node:https';
import os from 'node:os';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { ROOT, app, boot, sh, tempFolder, terminal, until, win } from './helpers.mjs';
import { certificate, wisp } from './wisp.mjs';

const LARGE = crypto.createHash('sha512').update('ure').digest(), body = Buffer.alloc(3_000_000, LARGE);
const head = n => `HTTP/1.0 200 OK\r\nContent-Length: ${n}\r\n\r\n`;
const sum = b => { let s = 0; for (const x of b) s = (Math.imul(s, 31) + x) >>> 0; return s.toString(16).padStart(8, '0'); };

/** An authority of its own, a certificate by it for packages.test, and an index like PyPI's with one package, `farewell`. */
function index() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'ure-index-')), at = n => path.join(dir, n), { ca, key, cert } = certificate('packages.test');
  try {
    const name = 'farewell-1.0-py3-none-any.whl', info = 'farewell-1.0.dist-info/';
    execFileSync('python3', ['-I', '-c', `import sys, zipfile
with zipfile.ZipFile(sys.argv[1], 'w') as z:
    z.writestr('farewell.py', 'print("goodbye")\\n'); z.writestr('${info}METADATA', 'Metadata-Version: 2.1\\nName: farewell\\nVersion: 1.0\\n')
    z.writestr('${info}WHEEL', 'Wheel-Version: 1.0\\nGenerator: test\\nRoot-Is-Purelib: true\\nTag: py3-none-any\\n'); z.writestr('${info}RECORD', '')`, at(name)]);
    const wheel = fs.readFileSync(at(name)), page = `<!DOCTYPE html><a href="/files/${name}#sha256=${crypto.createHash('sha256').update(wheel).digest('hex')}">${name}</a>`;
    const web = https.createServer({ key, cert }, (q, r) => {
      if (q.url === '/simple/farewell/') r.writeHead(200, { 'content-type': 'text/html' }).end(page); else if (q.url === `/files/${name}`) r.writeHead(200).end(wheel); else r.writeHead(404).end();
    });
    web.on('tlsClientError', () => {});
    return { web, ca };
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
}

for (const build of ['st', 'mt']) describe(`network, ${build}`, { timeout: 300000 }, () => {
  let b, folder, web, server, packages;
  before(async () => {
    web = http.createServer((q, r) => { const d = q.url === '/large' ? body : Buffer.from('hello\n'); r.socket.end(Buffer.concat([Buffer.from(head(d.length)), d])); });
    await new Promise(ok => web.listen(0, '127.0.0.1', ok));
    packages = index(); await new Promise(ok => packages.web.listen(0, '127.0.0.1', ok));
    server = await wisp({ tcp: { '192.0.2.1:80': web.address().port, '192.0.2.2:443': packages.web.address().port }, names: { 'test.example': '192.0.2.1', 'packages.test': '192.0.2.2' }, secret: 'a%20word' });
    folder = tempFolder(); b = await boot({ build, folder, packages: true, online: true, viewport: { width: 1500, height: 900 } });
  });
  after(async () => { await b?.close(); server?.close(); web?.close(); packages?.web.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0).filter(e => !e.includes('WebSocket connection to')), [], 'the page reported no errors'));

  test('the user chooses the server in Settings', async () => {
    const { page } = b; await app(page, 'Settings'); const w = win(page, 'settings'), field = w.getByLabel('Wisp server');
    assert.equal(await field.inputValue(), 'wss://anura.pro/');
    await field.fill('http://nowhere'); await field.press('Enter'); await until(async () => (await w.innerText()).includes('starts with wss:// or ws://'), 'a word about the address');
    await field.fill(server.url); await field.press('Enter');
    await until(() => fs.existsSync(path.join(folder, 'etc/wisp.conf')) && fs.readFileSync(path.join(folder, 'etc/wisp.conf'), 'utf8') === `${server.url}\n`, 'the choice is kept');
    const conf = () => fs.readFileSync(path.join(folder, 'etc/wisp.conf'), 'utf8'), secret = w.getByLabel('Secret'); assert.equal(await secret.getAttribute('type'), 'password');
    await secret.fill('for another'); await secret.press('Enter'); await until(() => conf() === `${server.url}\nsecret for another\n`, 'the secret is kept');
    // It is for one server only.
    await field.fill('ws://localhost:1/'); await field.press('Enter'); await until(() => conf() === 'ws://localhost:1/\n', 'the secret to go with its server'); assert.equal(await secret.inputValue(), '');
    await field.fill(server.url); await field.press('Enter'); await secret.fill('/a word/'); await secret.press('Enter'); await until(() => conf() === `${server.url}\nsecret /a word/\n`, 'both are kept');
    await w.locator('.close').click(); assert.equal(server.connections, 0, 'nothing connects before a program asks');
  });
  test('a Linux program finds names, downloads, and hears what fails', async () => {
    const { page } = b; await terminal(page); await page.keyboard.press('Alt+Shift+ArrowUp');
    fs.mkdirSync(path.join(folder, 'home/user/net')); fs.copyFileSync(path.join(ROOT, 'tests/fixtures/linux/net.c'), path.join(folder, 'home/user/net/net.c'));
    fs.copyFileSync(path.join(ROOT, 'tests/fixtures/linux/lookup.c'), path.join(folder, 'home/user/net/lookup.c')); assert.equal(await sh(page, 'cd ~/net; cc --target=wasm32-linux-musl -Wall -Werror lookup.c -o lookup; echo "built $?"', 60000), 'built 0');
    assert.equal(await sh(page, 'cd ~/net; cc --target=wasm32-linux-musl -Wall -Werror net.c -o net; echo "built $?"', 60000), 'built 0');
    const small = Buffer.from(head(6) + 'hello\n'), large = Buffer.concat([Buffer.from(head(body.length)), body]);
    assert.equal(await sh(page, './net', 60000), ['test.example is 192.0.2.1', `/small: ${small.length} bytes, ${sum(small)}, end`, 'test.example is 192.0.2.1', `/large: ${large.length} bytes, ${sum(large)}, end`,
      'test.example is 192.0.2.1', 'poll 1, writable 1, error 0', `/small: ${small.length} bytes, ${sum(small)}, end`, '192.0.2.9 is 192.0.2.9', 'refused: -1 Connection refused', 'none.example: Name does not resolve', 'IPv6: -1 Network unreachable'].join('\n'));
    assert.equal(server.connections, 1, 'everything shares one connection'); assert.ok(server.seen.includes('udp 1.1.1.1:53'));
  });
  test('Python speaks TLS, and pip installs from an index', async () => {
    const { page } = b, home = path.join(folder, 'home/user'), script = async (text, ms = 120000) => { fs.writeFileSync(path.join(home, 'run.sh'), text); await sh(page, 'cd; bash run.sh > said 2>&1; sync', ms); return fs.readFileSync(path.join(home, 'said'), 'utf8'); };
    fs.writeFileSync(path.join(home, 'ca.pem'), packages.ca);
    fs.writeFileSync(path.join(home, 'tls.py'), `import ssl, sys, urllib.request\ntry: print(urllib.request.urlopen('https://packages.test/simple/farewell/').status)\nexcept urllib.error.URLError as e: print(e.reason.verify_message)\nprint(len(ssl.create_default_context().get_ca_certs()) > 100)\n`);
    assert.equal(await script('python3 tls.py; SSL_CERT_FILE=ca.pem python3 tls.py'), 'unable to get local issuer certificate\nTrue\n200\nFalse\n');
    assert.match(await script('export SSL_CERT_FILE=~/ca.pem PIP_INDEX_URL=https://packages.test/simple/\npython3 -m venv v; . v/bin/activate; pip install farewell; python3 -m farewell; pip install nothere'), /Successfully installed farewell-1\.0\ngoodbye\n[^]*ERROR: No matching distribution found for nothere\n$/);
  });
  test('the network can be turned off', async () => {
    const { page } = b, seen = server.seen.length; await app(page, 'Settings'); const w = win(page, 'settings'), on = w.getByLabel('Let programs use the network');
    await on.uncheck(); await until(() => fs.readFileSync(path.join(folder, 'etc/wisp.conf'), 'utf8') === `off\n# ${server.url}\n# secret /a word/\n`, 'off is kept'); await w.locator('.close').click();
    await win(page, 'terminal').click(); assert.match(await sh(page, 'cd ~/net; ./net | tail -3', 60000), /^connect: Network unreachable$/m); assert.equal(server.seen.length, seen);
    const t = Date.now(); assert.match(await sh(page, './lookup test.example', 60000), /^test\.example: Try again$/m); assert.ok(Date.now() - t < 4000, `a lookup says so at once, not after ${Date.now() - t} ms`);
    await app(page, 'Settings'); await until(async () => !(await on.isChecked()), 'the choice to be shown'); await on.check(); await until(() => fs.readFileSync(path.join(folder, 'etc/wisp.conf'), 'utf8') === `${server.url}\nsecret /a word/\n`, 'the server and its secret are remembered');
    assert.deepEqual(server.refused, [], 'nothing came without the secret');
  });
});
