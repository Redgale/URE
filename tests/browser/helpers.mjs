// Shared by the browser tests: builds' locations, a server with isolation headers, and Chrome on a real folder.
import { chromium } from 'playwright-core';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import zlib from 'node:zlib';

export const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
export const BUILDS = { st: 'ure.html', mt: 'ure-mt.html' };
const chrome = () => {
  if (process.env.CHROME) return process.env.CHROME;
  const base = path.join(os.homedir(), '.cache/puppeteer/chrome'), v = fs.existsSync(base) ? fs.readdirSync(base).sort().at(-1) : null;
  if (!v) throw new Error('set CHROME to the path of a Chrome or Chromium binary');
  return path.join(base, v, 'chrome-linux64/chrome');
};
/** Serves one folder the way `cargo xtask serve` serves dist/. */
export async function serve(dir, port = 0) {
  const server = http.createServer((q, r) => {
    const f = path.join(dir, path.basename(q.url));
    if (!fs.existsSync(f)) return r.writeHead(404).end();
    r.writeHead(200, { 'content-type': 'text/html; charset=utf-8', 'cross-origin-opener-policy': 'same-origin', 'cross-origin-embedder-policy': 'require-corp' }).end(fs.readFileSync(f));
  });
  await new Promise(ok => server.listen(port, '127.0.0.1', ok));
  return { origin: `http://127.0.0.1:${server.address().port}`, close: () => server.close() };
}
/**
 * Opens a build in Chrome. The single-threaded build is opened from disk and the multithreaded one from a server,
 * as a user would. `folder` is granted in advance in the browser profile, since tests cannot use the native picker.
 */
/** dist/ without the built-in packages, which take seconds to unpack. Tests that use them ask for `packages: true`. */
let light;
const without = () => light ??= (() => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'ure-light-')); process.on('exit', () => fs.rmSync(dir, { recursive: true, force: true }));
  for (const f of Object.values(BUILDS)) fs.writeFileSync(path.join(dir, f), fs.readFileSync(path.join(ROOT, 'dist', f), 'utf8').replace(/(<script [^>]*id="packages" data-id=")[^"]+(">)[^<]+/, '$1$2'));
  return dir;
})();
export async function launch({ build, packages = false, dir = packages ? path.join(ROOT, 'dist') : without(), folder, profile, port, init, http: overHttp = false, viewport = { width: 1280, height: 800 }, headless = true, env, args = [] }) {
  const server = build === 'mt' || overHttp ? await serve(dir, port) : null;
  const url = server ? `${server.origin}/${BUILDS[build]}` : pathToFileURL(path.join(dir, BUILDS.st)).href;
  const user = profile ?? fs.mkdtempSync(path.join(os.tmpdir(), 'ure-profile-'));
  if (folder) {
    const prefs = path.join(user, 'Default/Preferences'), key = server ? `${server.origin},*` : 'file:///*,*';
    const p = fs.existsSync(prefs) ? JSON.parse(fs.readFileSync(prefs, 'utf8')) : {}, at = (p.profile ??= {}).content_settings ??= {}, ex = at.exceptions ??= {};
    const now = String((Date.now() + 11644473600000) * 1000);
    ex.file_system_access_extended_permission = { [key]: { last_modified: now, setting: 1 } };
    ex.file_system_access_chooser_data = { [key]: { last_modified: now, setting: { 'chosen-objects': [{ 'display-name': path.basename(folder), 'is-directory': true, path: folder, readable: true, writable: true }] } } };
    fs.mkdirSync(path.dirname(prefs), { recursive: true });
    fs.writeFileSync(prefs, JSON.stringify(p));
  }
  const context = await chromium.launchPersistentContext(user, { executablePath: chrome(), headless, env, args, viewport: headless ? viewport : null });
  const page = context.pages()[0] ?? await context.newPage();
  const errors = [];
  page.on('console', m => { if (m.type() === 'error') errors.push(m.text()); });
  page.on('pageerror', e => errors.push(String(e)));
  if (init) await page.addInitScript(init);
  const close = async () => { await context.close(); server?.close(); if (!profile) fs.rmSync(user, { recursive: true, force: true }); };
  try { await page.goto(url, { timeout: 90000 }); } catch (e) { await close(); throw e; }
  return { page, context, errors, url, user, server, close };
}
/** Drops a real folder on an element, which gives the page a handle to it like the picker does. */
export async function dropFolder(page, selector, folder) {
  const cdp = await page.context().newCDPSession(page), box = await page.locator(selector).boundingBox({ timeout: 3000 });
  const data = { items: [], files: [folder], dragOperationsMask: 1 }, x = box.x + box.width / 2, y = box.y + box.height / 2;
  for (const type of ['dragEnter', 'dragOver', 'drop']) await cdp.send('Input.dispatchDragEvent', { type, x, y, data });
  await cdp.detach();
}
/** Names the files of the built-in programs that were removed. There is none until the folder has all programs. */
export const removedList = folder => { const d = path.join(folder, '.ure/programs'), n = fs.readdirSync(d).find(n => n.endsWith('.removed')); return path.join(d, n ?? 'none.removed'); };
export const tempFolder = () => fs.mkdtempSync(path.join(os.tmpdir(), 'ure-root-'));

/** Which server the network goes through. A new folder has no etc/ yet: the page shows its own files there. */
export const wispAt = (folder, text) => { fs.mkdirSync(path.join(folder, 'etc'), { recursive: true }); fs.writeFileSync(path.join(folder, 'etc/wisp.conf'), text); };
export const until = async (f, what, ms = 10000) => { const end = Date.now() + ms; for (;;) { const v = await f(); if (v) return v; if (Date.now() > end) throw new Error(`timed out waiting for ${typeof what === 'function' ? await what() : what}`); await new Promise(r => setTimeout(r, 40)); } };
export const win = (page, app) => page.locator(`.window[data-app=${app}]`).last();
export const screen = page => win(page, 'terminal').locator('.term-screen').innerText();
export const app = async (page, name) => { await page.click('.launcher'); await page.click(`.menu button:has-text("${name}")`); };
/** Opens a build on a folder, up to the desktop. The network is off, so that no test reaches the outside, except with `online: true`. */
export async function boot(o) {
  // The runner has unpacked the built-in programs once (tests/run.mjs). `fresh: true` is for tests of just that.
  const ready = process.env.URE_PREPARED;
  if (ready && o.packages && !o.fresh && !o.profile && o.folder && !fs.readdirSync(o.folder).length) fs.cpSync(ready, o.folder, { recursive: true, preserveTimestamps: true });
  const b = await launch(o);
  try {
    await b.page.waitForSelector('.boot, .taskbar', { timeout: 90000 });
    // A folder that is remembered from the last time opens by itself.
    try { await dropFolder(b.page, '.boot', o.folder); } catch (e) { if (!o.profile) throw e; }
    // The built-in programs are thousands of files, which take a while when other tests write to the same disk.
    await b.page.waitForSelector('.taskbar', { timeout: o.packages ? 120000 : 30000 });
    if (o.folder && !o.online && !fs.existsSync(path.join(o.folder, 'etc/wisp.conf'))) wispAt(o.folder, 'off\n');
    return b;
    // An open browser would keep the tests from ever ending.
  } catch (e) { await b.close(); throw e; }
}
export async function terminal(page) { await app(page, 'Terminal'); await until(async () => /\$ $/.test((await screen(page)).trimEnd() + ' '), 'a prompt', 60000); }
/** Types a command and waits until the prompt is back. Returns only this command's output. */
export async function sh(page, cmd, ms) {
  // The mark shows that the screen was cleared by this command, and not just empty.
  // While URE saves what was just installed, and other browsers write to the same disk, this has taken 15 s.
  await page.keyboard.type('clear; echo @@\n'); await until(async () => /^@@\n\S+ \$\s*$/.test((await screen(page)).trim()), () => screen(page), 40000);
  await page.keyboard.type(`${cmd}\n`);
  const lines = await until(async () => { const l = (await screen(page)).trimEnd().split('\n'); const n = l[0] === '@@' ? 1 : 0; return l.length > n + 1 && /^\S+ \$\s*$/.test(l.at(-1)) ? l.slice(n) : null; }, async () => `the prompt after ${cmd}:\n${await screen(page)}`, ms);
  return lines.slice(1, -1).join('\n');
}
/** An icon on the desktop, or in the front Files window, by its file name. */
export const icon = (page, name) => page.locator(`.desk .item[data-name="${name}"]`);
export const file = (page, name) => win(page, 'files').locator(`.view .item[data-name="${name}"]`);
/** Right-clicks something and chooses from the menu; each further label is in a submenu. */
export async function choose(page, target, ...labels) {
  if (target) { if (Array.isArray(target)) await page.mouse.click(...target, { button: 'right' }); else await target.click({ button: 'right' }); }
  for (const l of labels) await page.locator('.context').last().getByRole('menuitem', { name: l, exact: true }).click();
}
/** Drops real files from outside the browser at a point. */
export async function dropFiles(page, files, x, y) {
  const cdp = await page.context().newCDPSession(page), data = { items: [], files, dragOperationsMask: 1 };
  for (const type of ['dragEnter', 'dragOver', 'drop']) await cdp.send('Input.dispatchDragEvent', { type, x, y, data });
  await cdp.detach();
}
export const middle = async l => { const b = await l.boundingBox(); return [b.x + b.width / 2, b.y + b.height / 2]; };
/** Opens a folder in a new Files window. */
export async function files(page, dir) { await app(page, 'Files'); const w = win(page, 'files'); await w.waitFor(); await page.keyboard.press('Control+l'); await page.keyboard.press('Control+a'); await page.keyboard.type(`${dir}\n`); await w.locator(`.view[data-path="${dir}"]`).waitFor(); return w; }
/** The pixels of a PNG screenshot, 8-bit RGB or RGBA without interlacing, as Chrome takes them: { width, height, at(x, y) → [r, g, b] }. */
export function pixels(png) {
  const width = png.readUInt32BE(16), height = png.readUInt32BE(20), type = png[25], n = type === 6 ? 4 : 3, row = width * n, idat = [];
  if (png[24] !== 8 || (type !== 2 && type !== 6) || png[28]) throw new Error('not an 8-bit RGB(A) PNG without interlacing');
  for (let i = 8; i < png.length;) { const len = png.readUInt32BE(i), kind = png.toString('latin1', i + 4, i + 8); if (kind === 'IDAT') idat.push(png.subarray(i + 8, i + 8 + len)); i += 12 + len; }
  const raw = zlib.inflateSync(Buffer.concat(idat)), out = Buffer.alloc(row * height);
  for (let y = 0; y < height; y++) {
    const f = raw[y * (row + 1)], src = raw.subarray(y * (row + 1) + 1, (y + 1) * (row + 1)), cur = out.subarray(y * row, (y + 1) * row), up = y ? out.subarray((y - 1) * row, y * row) : Buffer.alloc(row);
    for (let x = 0; x < row; x++) {
      const a = x >= n ? cur[x - n] : 0, b = up[x], c = x >= n ? up[x - n] : 0, p = a + b - c, pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c);
      cur[x] = (src[x] + [0, a, b, (a + b) >> 1, pa <= pb && pa <= pc ? a : pb <= pc ? b : c][f]) & 255;
    }
  }
  return { width, height, at: (x, y) => [...out.subarray(y * row + x * n, y * row + x * n + 3)] };
}
// What the page gives the browser's sound: every buffer started.
export const HEAR = () => {
  const heard = window.heardByTest = [], start = AudioBufferSourceNode.prototype.start;
  AudioBufferSourceNode.prototype.start = function (...a) { const b = this.buffer; if (b) heard.push({ rate: b.sampleRate, channels: b.numberOfChannels, left: Array.from(b.getChannelData(0)), right: Array.from(b.getChannelData(b.numberOfChannels - 1)) }); return start.apply(this, a); };
};
// Its rates and channels, how much was not silence, the tone's frequency from the commonest distance between upward crossings of zero, and how loud each side was.
export const heard = page => page.evaluate(() => {
  const h = window.heardByTest.splice(0), left = h.flatMap(b => b.left), right = h.flatMap(b => b.right), rate = h[0]?.rate ?? 0, periods = new Map();
  let last = -1; for (let i = 1; i < left.length; i++) if (left[i - 1] < 0 && left[i] >= 0) { if (last >= 0) periods.set(i - last, (periods.get(i - last) ?? 0) + 1); last = i; }
  const period = [...periods].sort((a, b) => b[1] - a[1])[0]?.[0] ?? 0, peak = a => Math.round(a.reduce((m, v) => Math.max(m, Math.abs(v)), 0) * 100) / 100;
  return { rates: [...new Set(h.map(b => b.rate))], channels: [...new Set(h.map(b => b.channels))], sounding: left.filter(v => v !== 0).length, hz: period && Math.round(rate / period / 10) * 10, left: peak(left), right: peak(right) };
});
