// The Browser: pages through the wisp server, as in WispX Browser (ADR 0048). The test runs the server and the sites, so nothing here leaves this computer. Needs `cargo xtask build`.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { app, boot, icon, tempFolder, until, win, wispAt } from './helpers.mjs';
import { wisp } from './wisp.mjs';

const PAGES = {
  '/': '<!doctype html><title>First page</title><link rel=icon href=/icon.png><h1>Hello from the web</h1><a id=next href=/second>second</a> <a id=tab target=_blank href=/second>in a tab</a> <a id=get href=/file.bin download>file</a><p id=made></p><img id=pic src=/icon.png><script type=module>import { word } from "/word.js"; const r = await fetch("/data"); made.textContent = word + " " + (await r.json()).n; localStorage.kept = (+localStorage.kept || 0) + 1;</script>',
  '/second': '<!doctype html><title>Second page</title><h1>Second</h1><form action=/said><input name=q id=q><button>Go</button></form>',
};
const PNG = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64');
// What only secure contexts have.
const SECRETS = `const hex = b => Array.from(new Uint8Array(b), x => x.toString(16).padStart(2, '0')).join(''), text = new TextEncoder().encode('abc'), s = crypto.subtle, out = { secure: isSecureContext };
  out.digest = hex(await s.digest('SHA-256', text)); out.uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(crypto.randomUUID());
  const hmac = await s.importKey('raw', new Uint8Array(32), { name: 'HMAC', hash: 'SHA-256' }, true, ['sign', 'verify']); out.hmac = hex(await s.sign('HMAC', hmac, text)); out.jwk = (await s.exportKey('jwk', hmac)).kty; out.key = [hmac instanceof CryptoKey, hmac.type, hmac.usages.join(), hmac.algorithm.name];
  const pair = await s.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, ['sign', 'verify']), how = { name: 'ECDSA', hash: 'SHA-256' }; out.ecdsa = await s.verify(how, pair.publicKey, await s.sign(how, pair.privateKey, text), text); out.refused = await s.exportKey('pkcs8', pair.privateKey).catch(e => e.name);
  const [a, b] = await Promise.all([0, 1].map(() => s.generateKey({ name: 'ECDH', namedCurve: 'P-256' }, false, ['deriveKey']))), aes = (k, p) => s.deriveKey({ name: 'ECDH', public: p.publicKey }, k.privateKey, { name: 'AES-GCM', length: 256 }, false, ['encrypt', 'decrypt']), iv = new Uint8Array(12);
  out.ecdh = new TextDecoder().decode(await s.decrypt({ name: 'AES-GCM', iv }, await aes(b, a), await s.encrypt({ name: 'AES-GCM', iv }, await aes(a, b), text)));`;

// Every way to ask for a picture; each asks for one of its own.
const PICTURES = {
  'style, text node before': `const e = document.createElement('style'); e.appendChild(document.createTextNode('#§ { background-image: url(/p/§.png) }')); document.head.append(e);`,
  'style, text node after': `const e = document.createElement('style'); document.head.append(e); e.appendChild(document.createTextNode('#§ { background-image: url(/p/§.png) }'));`,
  'style, textContent': `const e = document.createElement('style'); document.head.append(e); e.textContent = '#§ { mask-image: url("/p/§.png") }';`,
  'style, innerHTML': `const e = document.createElement('style'); e.innerHTML = '#§ { background-image: url(/p/§.png) }'; document.head.append(e);`,
  'style, text node changed': `const e = document.createElement('style'), t = document.createTextNode(''); e.append(t); document.head.append(e); t.data = '#§ { background-image: url(/p/§.png) }';`,
  'insertRule': `const e = document.createElement('style'); document.head.append(e); e.sheet.insertRule('#§ { background-image: url(/p/§.png) }');`,
  'adopted sheet': `const c = new CSSStyleSheet(); c.replaceSync('#§ { background-image: url(/p/§.png) }'); document.adoptedStyleSheets = [...document.adoptedStyleSheets, c];`,
  'style property': `box.style.backgroundImage = 'url(/p/§.png)';`, 'setProperty': `box.style.setProperty('background-image', 'url(/p/§.png)');`, 'cssText': `box.style.cssText = 'height: 9px; background-image: url(/p/§.png)';`, 'style attribute': `box.setAttribute('style', 'height: 9px; background-image: url(/p/§.png)');`,
  'custom property': `box.style.setProperty('--p', 'url(/p/§.png)'); box.style.backgroundImage = 'var(--p)';`, 'custom property in a sheet': `const e = document.createElement('style'); e.textContent = '#§ { --p: url(/p/§.png); background-image: var(--p) }'; document.head.append(e);`,
  'image': `const i = new Image(); i.src = '/p/§.png'; box.append(i);`, 'srcset': `const i = new Image(); i.srcset = '/p/§.png 1x'; box.append(i);`, 'innerHTML': `box.innerHTML = '<img src=/p/§.png>';`, 'innerHTML, srcset': `box.innerHTML = '<picture><source srcset=/p/§.png><img></picture>';`,
  'svg image': `box.innerHTML = '<svg><image href="/p/§.png" width="5" height="5"/></svg>';`, 'cloned template': `const t = document.createElement('template'); t.innerHTML = '<img src=/p/§.png>'; box.append(t.content.cloneNode(true));`, 'shadow root': `box.attachShadow({ mode: 'open' }).innerHTML = '<style>p { height: 9px; background-image: url(/p/§.png) }</style><p></p>';`,
  'video poster': `box.innerHTML = '<video poster=/p/§.png></video>';`, 'parsed document': `box.append(document.importNode(new DOMParser().parseFromString('<img src=/p/§.png>', 'text/html').body.firstChild, true));`, 'linked sheet': `const l = document.createElement('link'); l.rel = 'stylesheet'; l.href = '/sheet-§.css'; document.head.append(l);`,
};
const GALLERY = '<!doctype html><title>Gallery</title><body>gallery' + Object.values(PICTURES).map((js, n) => `<div id=§ style="height: 9px"></div><script>{ const box = document.getElementById('§'); ${js} }</script>`.replaceAll('§', `n${n}`)).join('');

// Addresses that stay in the page, and what a page can see of the rewriting.
const LOCAL = `<!doctype html><title>Local</title><a id=a href=/second?y=1>x</a><p id=said></p><script type=module>const out = {}, blob = (s, type) => URL.createObjectURL(new Blob([s], { type })), soon = p => Promise.race([Promise.resolve(p).catch(e => 'failed: ' + e.message), new Promise(r => setTimeout(() => r('never'), 5000))]);
  const framed = src => soon(new Promise(ok => { const f = document.createElement('iframe'); f.src = src; document.body.append(f); const i = setInterval(() => { const t = f.contentDocument?.body?.innerText.trim(); if (t) { clearInterval(i); ok(t); } }, 50); }));
  out.fetch = [await soon(fetch(blob('a blob')).then(r => r.text())), await soon(fetch('data:text/plain,some%20data').then(r => r.text()))]; out.frames = [await framed(blob('<p>blob page</p>', 'text/html')), await framed('data:text/html,<p>data%20page</p>')];
  out.worker = await soon(new Promise(ok => { new Worker(blob('postMessage("blob worker")', 'text/javascript')).onmessage = e => ok(e.data); })); out.modules = [await soon(import(blob('export default 8', 'text/javascript')).then(m => m.default)), await soon(import('data:text/javascript,export default 7').then(m => m.default))];
  out.link = String(document.getElementById('a')); out.eval = window.eval === window.eval; document.getElementById('said').textContent = 'local ' + JSON.stringify(out);</script>`;

// What sites have in WispX Browser: each line is something that a page may use. A worker does the first part too.
const KEEPS = `const out = {}, on = (r, up) => new Promise((ok, no) => { if (up) r.onupgradeneeded = up; r.onsuccess = () => ok(r.result); r.onerror = () => no(r.error); r.onblocked = () => no(new Error('blocked')); });
  const t = async (n, f) => { try { out[n] = await Promise.race([f(), new Promise((_, no) => setTimeout(() => no(new Error('never')), 5000))]); } catch (e) { out[n] = e.name + ': ' + e.message; } }, mine = 'notes-' + (self.document ? 'page' : 'worker');
  await t('database', async () => { const d = await on(indexedDB.open(mine, 1), e => e.target.result.createObjectStore('s')); const s = d.transaction('s', 'readwrite').objectStore('s'); await on(s.put('text', 1)); const v = await on(s.get(1)); d.close(); return v; });
  await t('databases', async () => (await indexedDB.databases()).map(d => d.name).filter(n => n === mine || !n.startsWith('notes-')).join()); await t('others', async () => { await on(indexedDB.deleteDatabase('ure')); return 'nothing'; });
  await t('forgotten', async () => { await on(indexedDB.open('gone-' + mine, 1)).then(d => d.close()); await on(indexedDB.deleteDatabase('gone-' + mine)); return (await indexedDB.databases()).filter(d => d.name === 'gone-' + mine).length; });
  await t('cache', async () => { const c = await caches.open('c'); const at = self.document ? '/kept' : new URL('/kept', location).href; await c.put(at, new Response('cached')); return (await c.match(at)).text(); }); await t('files', async () => { const d = await navigator.storage.getDirectory(); await d.getFileHandle(mine, { create: true }); const l = []; for await (const n of d.keys()) if (n === mine || !n.startsWith('notes-')) l.push(n); return l.join(); });
  await t('lock', () => navigator.locks.request(mine, async l => l.name + ' ' + (await navigator.locks.query()).held.map(h => h.name).filter(n => n === mine || !n.startsWith('notes-')).join())); await t('steal', () => navigator.locks.request('free', { ifAvailable: true }, l => !!l));`;
const KEPT = (who, f) => ({ database: 'text', databases: `notes-${who}`, others: 'nothing', forgotten: 0, cache: 'cached', files: `notes-${who}`, lock: `notes-${who} notes-${who}`, steal: true, ...f });
const HAS = ['navigator.mediaDevices', 'navigator.keyboard', 'navigator.gpu', 'navigator.storage', 'window.VideoDecoder', 'window.AudioWorklet', 'navigator.requestMediaKeySystemAccess', 'window.showOpenFilePicker', 'crypto.subtle', 'navigator.clipboard'];

for (const build of ['st', 'mt']) describe(`Browser, ${build}`, { timeout: 300000 }, () => {
  let b, folder, web, server, asked = [];
  const user = (...p) => path.join(folder, 'home/user', ...p), w = () => win(b.page, 'browser'), bar = () => w().getByLabel('Address or search'), tabs = () => w().locator('.tab');
  /** The frame that shows a page with this text: pages are in frames inside the engine's. */
  const shows = (text, ms = 20000) => until(async () => { for (const f of b.page.frames().slice(1)) { const t = await f.evaluate(() => document.body?.innerText ?? '').catch(() => ''); if (t.includes(text)) return f; } }, `a page with “${text}”`, ms);
  const go = async to => { await bar().fill(to); await bar().press('Enter'); };
  const start = async o => { b = await boot({ build, folder, packages: true, online: true, viewport: { width: 1300, height: 850 }, ...o }); fs.mkdirSync(path.join(folder, 'etc'), { recursive: true }); wispAt(folder, `${server.url}\nsecret a word\n`); };
  before(async () => {
    web = http.createServer((q, r) => {
      asked.push([q.url, q.headers.cookie ?? '']); const page = PAGES[q.url];
      if (page) return r.writeHead(200, { 'content-type': 'text/html', ...(q.url === '/' && { 'set-cookie': 'seen=yes; Max-Age=86400; Path=/' }) }).end(page);
      if (q.url === '/word.js') return r.writeHead(200, { 'content-type': 'text/javascript' }).end('export const word = "module";');
      if (q.url === '/data') return r.writeHead(200, { 'content-type': 'application/json' }).end('{"n":42}');
      if (q.url === '/deep') return r.writeHead(200, { 'content-type': 'text/html' }).end('<!doctype html><title>Deep</title><base href="/some/where/"><p id=at></p><script>at.textContent = "base " + document.baseURI; new Image().src = "by-base.png"; fetch("by-fetch")</script>');
      if (q.url === '/secrets') return r.writeHead(200, { 'content-type': 'text/html' }).end(`<!doctype html><title>Secrets</title><p id=page></p><p id=worker></p><button id=copy>copy</button><script type=module>${SECRETS} page.textContent = JSON.stringify(out); new Worker('/secrets.js').onmessage = m => worker.textContent = m.data; copy.onclick = () => navigator.clipboard.writeText('from a page').then(() => copy.textContent = 'copied', e => copy.textContent = String(e));</script>`);
      if (q.url === '/secrets.js') return r.writeHead(200, { 'content-type': 'text/javascript' }).end(`(async () => { ${SECRETS} postMessage(JSON.stringify(out)); })().catch(e => postMessage(String(e)));`);
      if (q.url === '/keeps') return r.writeHead(200, { 'content-type': 'text/html' }).end(`<!doctype html><title>Keeps</title><p id=page></p><p id=worker></p><button id=up onclick="top.location = '/second'">up</button><script type=module>${KEEPS} out.missing = ${JSON.stringify(HAS)}.filter(n => { try { return !Function('return ' + n)(); } catch { return true; } }); page.textContent = JSON.stringify(out); new Worker('/keeps.js').onmessage = m => worker.textContent = m.data;</script>`);
      if (q.url === '/parts') return r.writeHead(200, { 'content-type': 'text/html' }).end(`<!doctype html><title>Parts</title><p id=parts></p><script>const w = new Worker('/parts.js', { type: 'module' }); w.onmessage = m => parts.textContent = m.data; w.onerror = e => parts.textContent = JSON.stringify(e.message);</script>`);
      if (q.url === '/parts.js') return r.writeHead(200, { 'content-type': 'text/javascript' }).end(`import { both } from './deep.js'; import { word } from './word.js'; const later = await import('./later.js'); postMessage(JSON.stringify({ both, word, later: later.default, same: later.word === word }));`);
      if (q.url === '/deep.js') return r.writeHead(200, { 'content-type': 'text/javascript' }).end(`import { word } from './word.js'; export const both = word + ' twice';`);
      if (q.url === '/later.js') return r.writeHead(200, { 'content-type': 'text/javascript' }).end(`export { word } from './word.js'; export default 'later';`);
      if (q.url === '/keeps.js') return r.writeHead(200, { 'content-type': 'text/javascript' }).end(`(async () => { ${KEEPS} postMessage(JSON.stringify(out)); })().catch(e => postMessage(JSON.stringify(String(e))));`);
      if (q.url === '/local') return r.writeHead(200, { 'content-type': 'text/html' }).end(LOCAL);
      if (q.url === '/gallery') return r.writeHead(200, { 'content-type': 'text/html' }).end(GALLERY);
      if (q.url.startsWith('/sheet-')) return r.writeHead(200, { 'content-type': 'text/css' }).end(`#${q.url.slice(7, -4)} { background-image: url(p/${q.url.slice(7, -4)}.png) }`);
      if (q.url === '/icon.png' || q.url.startsWith('/p/')) return r.writeHead(200, { 'content-type': 'image/png' }).end(PNG);
      if (q.url === '/file.bin') return r.writeHead(200, { 'content-type': 'application/octet-stream' }).end(Buffer.alloc(70000, 7));
      if (q.url.startsWith('/said')) return r.writeHead(200, { 'content-type': 'text/html' }).end(`<title>Said</title>You said ${new URL(q.url, 'http://x').searchParams.get('q')}`);
      r.writeHead(404, { 'content-type': 'text/html' }).end('<title>Nothing</title>nothing here');
    });
    await new Promise(ok => web.listen(0, '127.0.0.1', ok)); server = await wisp({ tcp: { 'site.test:80': web.address().port, 'localhost:80': web.address().port }, secret: 'a%20word' });
    folder = tempFolder(); await start();
  });
  after(async () => { await b?.close(); server?.close(); web?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  // What pages and refused connections say in the browser's console is not URE's.
  afterEach(() => assert.deepEqual(b.errors.splice(0).filter(e => !/WebSocket connection to|Content Security Policy|favicon|\[sjl\]|sjl\.invalid|autofocus|^Unsafe attempt to initiate navigation/i.test(e)), [], 'the page reported no errors'));

  test('it is in the menu and not on the desktop, and opens a new tab page', async () => {
    await until(() => fs.existsSync(path.join(folder, 'var/state/builtin.json')), 'the built-in packages', 90000);
    assert.equal(await icon(b.page, 'Browser.desktop').count(), 0); await app(b.page, 'Browser'); await w().waitFor(); assert.equal(await tabs().count(), 1); assert.match(await tabs().first().innerText(), /New tab/);
    await w().getByPlaceholder(/Search with DuckDuckGo or enter address/).first().waitFor(); assert.equal(server.connections, 0, 'nothing connects before a page is asked for');
  });
  test('an address opens a page with its scripts, links, forms, back and forward', async () => {
    await go('http://site.test/'); let f = await shows('module 42'); await until(async () => /First page/.test(await tabs().first().innerText()), 'the title in the tab'); assert.equal(await bar().inputValue(), 'http://site.test/');
    await until(() => f.evaluate(() => document.getElementById('pic').naturalWidth === 1), 'the picture'); await tabs().first().locator('img').waitFor();
    await f.click('#next'); f = await shows('Second'); await until(async () => await bar().inputValue() === 'http://site.test/second', 'the new address');
    await f.fill('#q', 'hi there'); await f.click('button'); await shows('You said hi there');
    await w().getByLabel('Go back').click(); await shows('Second'); await w().getByLabel('Go back').click(); await shows('Hello from the web'); await w().getByLabel('Go forward').click(); await shows('Second');
    assert.ok(server.seen.every(s => s === 'tcp site.test:80'), server.seen.join());
  });
  test('nothing goes around the wisp server', async () => {
    await shows('Second'); const engine = b.page.frames()[1]; asked = [];
    assert.equal(await engine.evaluate(port => new Promise(ok => { const i = new Image(); i.onload = () => ok('loaded'); i.onerror = () => ok('refused'); i.src = `http://127.0.0.1:${port}/icon.png`; }), web.address().port), 'refused'); assert.equal(asked.length, 0);
  });
  const stores = () => b.page.evaluate(async () => { const d = await new Promise((ok, no) => { const r = indexedDB.open('ure'); r.onsuccess = () => ok(r.result); r.onerror = no; }), l = [...d.objectStoreNames]; d.close(); return l; });
  const said = id => until(async () => { for (const f of b.page.frames()) { const t = await f.locator(`#${id}`).innerText({ timeout: 100 }).catch(() => ''); if (t.startsWith('{') || t.startsWith('"')) return [JSON.parse(t), f]; } }, `the answers of the ${id}`, 40000);
  test('sites have what they have in WispX Browser, and do not see or lose what URE and others keep', async () => {
    await go('http://localhost/keeps'); const [page, f] = await said('page'), [worker] = await said('worker');
    
    // Chrome has no private files for what is opened from disk, and no caches for addresses below its own.
    if (build === 'st') { assert.match(page.cache, /^TypeError/); page.cache = 'cached'; for (const o of [page, worker]) { assert.match(o.files, /^SecurityError/); o.files = o.databases; } }
    assert.deepEqual(page, KEPT('page', { missing: [] })); assert.deepEqual(worker, KEPT('worker')); assert.deepEqual(await stores(), ['journal', 'settings']);
    // The page that shows URE stays where it is.
    const at = b.page.url(); await f.click('#up'); await shows('Second'); assert.equal(b.page.url(), at);
  });
  test('site data can be forgotten, and what URE keeps stays', async () => {
    const names = () => b.page.evaluate(async () => (await indexedDB.databases()).map(d => d.name).filter(n => n !== 'ure').length + (await caches.keys()).length); assert.ok(await names() > 0);
    await w().getByLabel('Browser menu').click(); await b.page.locator('.context').getByRole('menuitem', { name: /Forget history/ }).click(); await b.page.getByRole('button', { name: 'Forget', exact: true }).click();
    await until(async () => await names() === 0, 'nothing is left'); assert.deepEqual(await stores(), ['journal', 'settings']);
  });
  test('tabs: links open them, keys and buttons make and close them', async () => {
    await go('http://site.test/'); let f = await shows('module 42'); await f.click('#tab'); await until(async () => await tabs().count() === 2, 'a second tab'); await until(async () => await bar().inputValue() === 'http://site.test/second', 'its address');
    await w().getByLabel('New tab').click(); assert.equal(await tabs().count(), 3); await until(async () => await bar().inputValue() === '', 'an empty address');
    await tabs().nth(2).getByLabel('Close tab').click(); await b.page.keyboard.press('Alt+w'); await until(async () => await tabs().count() === 1, 'one tab'); assert.match(await tabs().first().innerText(), /First page/);
  });
  test('shortcuts work at every moment while a page loads', async () => {
    for (let ms = 0; ms < 120; ms += 4) {
      await w().getByLabel('New tab').click(); await bar().fill('http://site.test/second'); await bar().press('Enter'); await b.page.waitForTimeout(ms); await b.page.keyboard.press('Alt+w');
      await until(async () => await tabs().count() === 1, `the tab closes ${ms} ms after its address was given`, 5000);
    }
  });
  test('the shortcuts work while a page has the keyboard', async () => {
    const f = await shows('module 42'), press = async k => { await f.click('h1'); await b.page.keyboard.press(k); };
    await press('Alt+t'); await until(async () => await tabs().count() === 2, 'Alt+T'); await b.page.keyboard.press('Alt+w'); await until(async () => await tabs().count() === 1, 'Alt+W');
    for (const k of ['Alt+d', 'F6']) { await press(k); await until(() => bar().evaluate(e => e.getRootNode().activeElement === e), k); }
    await press('Control+h'); await until(() => w().locator('.side').isVisible(), 'Ctrl+H'); await press('Control+h'); await until(async () => !await w().locator('.side').isVisible(), 'Ctrl+H again');
  });
  test('a shortcut to an address opens it in a tab; local files are not offered to the Browser', async () => {
    fs.writeFileSync(user('Desktop/second.desktop'), '[Desktop Entry]\nType=Link\nName=The second\nURL=http://site.test/second\n'); fs.writeFileSync(user('Desktop/note.txt'), 'x');
    await w().getByLabel('Minimize').click(); const i = icon(b.page, 'second.desktop'); await i.waitFor({ timeout: 15000 }); await i.dblclick(); await until(async () => await tabs().count() === 2 && await bar().inputValue() === 'http://site.test/second', 'the address in a second tab'); await shows('Second');
    await tabs().nth(1).getByLabel('Close tab').click(); await w().getByLabel('Minimize').click(); await icon(b.page, 'note.txt').click({ button: 'right' }); await b.page.locator('.context').getByRole('menuitem', { name: 'Open with' }).hover(); await b.page.locator('.context').nth(1).waitFor(); assert.doesNotMatch(await b.page.locator('.context').nth(1).innerText(), /Browser/); await b.page.keyboard.press('Escape'); await b.page.keyboard.press('Escape'); await b.page.click('.taskbar .task:has-text("Browser")');
  });
  test('downloads go to the folder; bookmarks and history are kept', async () => {
    const f = await shows('module 42'); await f.click('#get'); await until(() => fs.existsSync(user('Downloads/file.bin')) && fs.statSync(user('Downloads/file.bin')).size === 70000, 'the file');
    await go('http://site.test/file.bin'); await until(() => fs.existsSync(user('Downloads/file 2.bin')), 'the file, from its address'); await b.page.locator('.taskbar').click({ position: { x: 700, y: 10 } }); await until(async () => await bar().inputValue() === 'http://site.test/', 'the address of the page');
    await w().getByLabel('Bookmark this page').click(); await w().locator('.marks button', { hasText: 'First page' }).waitFor();
    await w().getByRole('button', { name: 'History' }).click(); const l = w().locator('.side'); await until(async () => /First page[\s\S]*Second page|Second page[\s\S]*First page/.test(await l.innerText()), 'the history'); await w().getByRole('button', { name: 'History' }).click(); await until(async () => !await l.isVisible(), 'the panel closes');
  });
  test('pictures arrive in every way that scripts and styles can ask for them', async () => {
    asked = []; await go('http://site.test/gallery'); await shows('gallery'); const missing = () => Object.keys(PICTURES).filter((_, n) => !asked.some(a => a[0] === `/p/n${n}.png`));
    await until(() => !missing().length, () => `these pictures: ${missing().join('; ')}`);
  });
  test('blob: and data: addresses work as pages, workers, modules and requests, and links look like the site\'s', async () => {
    await go('http://site.test/local'); const f = await shows('local {', 40000);
    assert.deepEqual(JSON.parse((await f.locator('#said').innerText()).slice(6)), { fetch: ['a blob', 'some data'], frames: ['blob page', 'data page'], worker: 'blob worker', modules: [8, 7], link: 'http://site.test/second?y=1', eval: true });
  });
  test('workers that are modules get their parts, also later ones', async () => {
    await go('http://site.test/parts'); assert.deepEqual((await said('parts'))[0], { both: 'module twice', word: 'module', later: 'later', same: true });
  });
  test('a page can move the base of its addresses', async () => {
    await go('http://site.test/deep'); await shows('base http://site.test/some/where/'); await until(() => ['png', 'fetch'].every(k => asked.some(a => a[0] === `/some/where/by-${k === 'png' ? 'base.png' : k}`)), 'requests below the base');
  });
  test('pages from secure addresses, and their workers, can encrypt, sign and copy', async () => {
    const right = { secure: true, digest: 'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad', uuid: true, hmac: 'fd7adb152c05ef80dccf50a1fa4c05d5a3ec6da95575fc312ae7c5d091836351', jwk: 'oct', key: [true, 'secret', 'sign,verify', 'HMAC'], ecdsa: true, refused: 'InvalidAccessError', ecdh: 'abc' };
    await go('http://localhost/secrets'); const f = await until(async () => { for (const f of b.page.frames()) if (await f.locator('#worker').innerText({ timeout: 100 }).catch(() => '')) return f; }, 'the answers');
    for (const id of ['page', 'worker']) assert.deepEqual(JSON.parse(await f.locator(`#${id}`).innerText()), right, id);
    await f.click('#copy'); await until(async () => await f.locator('#copy').innerText() === 'copied', () => f.locator('#copy').innerText());
  });
  test('words are searched for with the engine that was chosen', async () => {
    await go('two words'); await until(() => server.seen.includes('tcp duckduckgo.com:443'), 'the search engine'); await w().getByText('This page could not be loaded').waitFor();
    await w().getByLabel('Search engine').click(); await b.page.locator('.context').getByRole('menuitem', { name: 'Bing' }).click(); await go('other words'); await until(() => server.seen.includes('tcp www.bing.com:443'), 'the other one');
  });
  test('the AI sidebar asks which assistant, shows it beside the page, and changes it', async () => {
    await go('http://site.test/'); await shows('module 42'); await w().getByRole('button', { name: 'AI chat' }).click(); const side = w().locator('.side');
    for (const n of ['ChatGPT', 'Gemini']) await side.getByRole('button', { name: n }).waitFor();
    await side.getByRole('button', { name: 'ChatGPT' }).click(); await until(() => server.seen.includes('tcp chatgpt.com:443'), 'ChatGPT'); await shows('module 42');
    await side.getByLabel('Assistant').click(); await b.page.locator('.context').getByRole('menuitem', { name: 'Gemini' }).click(); await until(() => server.seen.includes('tcp gemini.google.com:443'), 'Gemini'); assert.equal(await tabs().count(), 1);
    await w().getByRole('button', { name: 'AI chat' }).click(); await until(async () => !await side.isVisible(), 'the panel closes');
  });
  test('cookies, site data, bookmarks and choices are there again after a restart; the network can be off', async () => {
    await until(() => fs.existsSync(user('.config/ure/browser/storage.json')) && /kept/.test(fs.readFileSync(user('.config/ure/browser/storage.json'), 'utf8')), 'the site data'); await b.page.waitForTimeout(1500); await b.close(); asked = [];
    await start(); await app(b.page, 'Browser'); await w().getByPlaceholder(/Search with Bing/).first().waitFor(); await w().locator('.marks button', { hasText: 'First page' }).click(); const f = await shows('module 42');
    assert.deepEqual(asked.find(a => a[0] === '/'), ['/', 'seen=yes']); assert.ok(+await f.evaluate(() => localStorage.getItem('kept')) > 1);
    wispAt(folder, 'off\n'); await b.page.waitForTimeout(3500); await go('http://site.test/second'); await w().getByText('The network is off').waitFor();
  });
});
