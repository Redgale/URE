// Node.js and npm inside URE (ADR 0038). Needs `cargo xtask packages node`; skipped without that optional package.
// The registry is one that the test runs, so nothing here leaves this computer.
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import https from 'node:https';
import os from 'node:os';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { BUILDS, ROOT, boot, screen, sh, tempFolder, terminal, until } from './helpers.mjs';
import { certificate, wisp } from './wisp.mjs';

const PACKAGE = path.join(ROOT, 'dist/node.urepkg'), PROGRAM = path.join(ROOT, 'tests/fixtures/node/program.mjs');
/** Packages of the registry: `greet` needs `left` and has a command, and `made` writes a file as it is installed. */
const PACKAGES = {
  left: { 'package.json': { name: 'left', version: '1.2.0' }, 'index.js': 'module.exports = (s, n) => String(s).padStart(n);\n' },
  greet: { 'package.json': { name: 'greet', version: '2.0.1', bin: { greet: 'cli.js' }, dependencies: { left: '^1.0.0' } }, 'index.js': "module.exports = n => require('left')('hello ' + n, 12);\n", 'cli.js': "#!/usr/bin/env node\nconsole.log(require('./')(process.argv[2] ?? 'you'));\n" },
  esbuild: { 'package.json': { name: 'esbuild', version: '1.1.0', scripts: { postinstall: 'exit 1' } }, 'index.js': 'throw new Error("for another processor");\n' }, 'esbuild-wasm': { 'package.json': { name: 'esbuild-wasm', version: '1.1.0' }, 'index.js': 'module.exports = "for WebAssembly";\n' },
  made: { 'package.json': { name: 'made', version: '1.0.0', type: 'module', exports: './index.js', scripts: { postinstall: 'node -p "6 * 7" > made.txt' } }, 'index.js': "import fs from 'node:fs';\nexport default fs.readFileSync(new URL('made.txt', import.meta.url), 'utf8').trim();\n" },
};
function registry() {
  const { ca, key, cert } = certificate('registry.test'), files = {}, dir = fs.mkdtempSync(path.join(os.tmpdir(), 'ure-registry-'));
  for (const [name, parts] of Object.entries(PACKAGES)) {
    fs.mkdirSync(path.join(dir, name, 'package'), { recursive: true });
    for (const [f, text] of Object.entries(parts)) fs.writeFileSync(path.join(dir, name, 'package', f), typeof text === 'string' ? text : JSON.stringify(text), { mode: 0o755 });
    const tgz = execFileSync('tar', ['cz', '-C', path.join(dir, name), 'package']), about = parts['package.json'], file = `/${name}/-/${name}-${about.version}.tgz`; files[file] = tgz;
    files[`/${name}`] = JSON.stringify({ name, 'dist-tags': { latest: about.version }, versions: { [about.version]: { ...about, ...about.scripts && { hasInstallScript: true }, dist: { tarball: `https://registry.test${file}`, integrity: `sha512-${crypto.createHash('sha512').update(tgz).digest('base64')}` } } } });
  }
  fs.rmSync(dir, { recursive: true });
  const web = https.createServer({ key, cert }, (q, r) => files[q.url] ? r.writeHead(200, { 'content-type': q.url.endsWith('.tgz') ? 'application/octet-stream' : 'application/json' }).end(files[q.url]) : r.writeHead(404, { 'content-type': 'application/json' }).end('{}'));
  web.on('tlsClientError', () => {}); return { web, ca };
}

for (const build of Object.keys(BUILDS)) describe(`Node, ${build}`, { timeout: 600000, skip: fs.existsSync(PACKAGE) ? false : 'dist/node.urepkg was not built' }, () => {
  let b, folder, server, reg; const user = (...p) => path.join(folder, 'home/user', ...p);
  /** Runs a script in the terminal; what it printed. */
  const script = async (text, ms = 120000) => { fs.writeFileSync(user('run.sh'), text); await sh(b.page, 'cd; bash run.sh > said 2>&1; sync', ms); return fs.readFileSync(user('said'), 'utf8'); };
  before(async () => {
    reg = registry(); await new Promise(ok => reg.web.listen(0, '127.0.0.1', ok));
    server = await wisp({ tcp: { '192.0.2.3:443': reg.web.address().port }, names: { 'registry.test': '192.0.2.3' } });
    folder = tempFolder();
    b = await boot({ build, folder, packages: true, online: true, viewport: { width: 1200, height: 800 } }); fs.writeFileSync(path.join(folder, 'etc/wisp.conf'), `${server.url}\n`); await terminal(b.page);
    fs.copyFileSync(PACKAGE, user('node.urepkg')); assert.match(await sh(b.page, 'pkg install node.urepkg', 120000), /^Installed node /m);
    fs.writeFileSync(user('ca.pem'), reg.ca); fs.writeFileSync(user('.npmrc'), 'registry=https://registry.test/\ncafile=/home/user/ca.pem\nupdate-notifier=false\nfund=false\naudit=false\n');
  });
  after(async () => { await b?.close(); server?.close(); reg?.web.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('a program prints what it prints on Linux: files, streams, crypto, processes, threads, HTTP, modules, util', async () => {
    fs.copyFileSync(PROGRAM, user('program.mjs')); const here = spawnSync(process.execPath, [PROGRAM], { encoding: 'utf8' });
    assert.equal(here.status, 4, here.stderr);
    assert.equal(await script('node program.mjs; echo "[$?]"'), `${here.stdout.replace(/^v\d+/, 'v26')}[4]\n`);
  });
  test('WebAssembly: modules, memory, tables, exceptions, threads, imports, and fetch, whose parser is a module', async () => {
    const file = path.join(ROOT, 'tests/fixtures/node/webassembly.cjs'), want = spawnSync('node', [file], { encoding: 'utf8' });
    assert.equal(want.status, 0, want.stderr); fs.copyFileSync(file, user('webassembly.cjs'));
    assert.equal(await script('node webassembly.cjs 2> warned; echo "ended $?"\n'), `${want.stdout}ended 0\n`);
  });
  test('memory that threads share: WebAssembly and JavaScript wait on it, wake each other, and can be ended meanwhile', async () => {
    const file = path.join(ROOT, 'tests/fixtures/node/threads.cjs'), want = spawnSync('node', [file], { encoding: 'utf8' });
    assert.equal(want.status, 0, want.stderr); fs.copyFileSync(file, user('threads.cjs'));
    assert.equal(await script('node threads.cjs 2>&1; echo "ended $?"\n'), `${want.stdout}ended 0\n`);
  });
  test('errors read as on Linux: their texts, the calls in their stacks, lines and columns', async () => {
    const file = path.join(ROOT, 'tests/fixtures/node/errors.cjs'), want = spawnSync('node', [file], { encoding: 'utf8', cwd: path.dirname(file) });
    assert.equal(want.status, 1, want.stderr); fs.copyFileSync(file, user('errors.cjs'));
    assert.equal(await script('node errors.cjs 2> uncaught; echo "ended $?"; grep -c "thrown: 1" uncaught\n'), `${want.stdout}ended 1\n${want.stderr.match(/thrown: 1/g).length}\n`);
  });
  test('wrong syntax and modules that do not fit together: the same messages and places as on Linux', async () => {
    const file = path.join(ROOT, 'tests/fixtures/node/syntax.cjs'), want = spawnSync('node', [file], { encoding: 'utf8' });
    assert.equal(want.status, 0, want.stderr); fs.copyFileSync(file, user('syntax.cjs')); assert.equal(await script('node syntax.cjs\n'), want.stdout);
  });
  test('errors: an exception nobody caught, a rejected promise, wrong syntax, a missing module', async () => {
    const said = await script(`node -e 'function f() { throw new RangeError("too far") } f()'; echo "[$?]"\nnode -e 'Promise.reject(new Error("no"))'; echo "[$?]"\necho 'let a = ;' > bad.js; node bad.js; echo "[$?]"\nnode -e 'require("nowhere")'; echo "[$?]"\nnode nothere.js; echo "[$?]"\n`);
    assert.equal(await script(`printf 'const a = 1;\\nif (a)\\n  await new Promise(() => {});\\n' > waits.mjs; node waits.mjs; echo "[$?]"\n`), 'Warning: Detected unsettled top-level await at file:///home/user/waits.mjs:3\n  await new Promise(() => {});\n  ^\n\n\n\n[13]\n');
    assert.match(said, /RangeError: too far\n +at f [^]*\[1\][^]*Error: no\n[^]*\[1\][^]*bad\.js:1[^]*SyntaxError[^]*\[1\][^]*Cannot find module 'nowhere'[^]*code: 'MODULE_NOT_FOUND'[^]*\[1\][^]*Cannot find module '\/home\/user\/nothere\.js'[^]*\[1\]\n$/);
  });
  test('recursion goes as deep as on Linux, and endless recursion is an error', async () => {
    fs.writeFileSync(user('deep.js'), `const deep = (n, f) => { let v = f(null); for (let i = 1; i < n; i++) v = f(v); return v; }, say = (what, f) => { try { console.log(what, f()); } catch (e) { console.log(what, e.name, e.message); } };
let n = 0; const down = k => k ? 1 + down(k - 1) : 0, endless = () => { n++; endless(); };
say('calls', () => down(9000)); say('endless', endless); console.log(n > 9000);
say('through map', () => { const f = k => k ? [0].map(() => f(k - 1) + 1)[0] : 0; return f(1200); });
say('getters', () => { let k = 0; const o = { get x() { return ++k < 2500 ? this.x : k; } }; return o.x; });
say('generators', () => { function* g(k) { if (k) yield* g(k - 1); yield k; } let c = 0; for (const _ of g(500)) c++; return c; });
say('JSON', () => { const t = JSON.stringify(deep(3000, v => [v])); return t.length + ' ' + JSON.stringify(JSON.parse(t)).length; });
say('source', () => eval('['.repeat(1000) + ']'.repeat(1000)).length); say('clone', () => JSON.stringify(structuredClone(deep(1000, v => ({ v })))).length);
new Promise(r => { let k = 0; const f = async () => { if (++k < 1000) await f(); }; f().then(() => r(k)); }).then(k => console.log('async', k));
new (require('worker_threads').Worker)('const f = k => k ? 1 + f(k - 1) : 0; console.log("worker", f(5000)); try { (function g() { g(); })(); } catch (e) { console.log(e.name); }', { eval: true });`);
    assert.equal(await script('node deep.js; echo "[$?]"'), spawnSync(process.execPath, [user('deep.js')], { encoding: 'utf8' }).stdout + '[0]\n');
  });
  test('npm installs from a registry, runs scripts and commands, and npx fetches one', async () => {
    const said = await script(`export NODE_EXTRA_CA_CERTS=~/ca.pem\nnpm --version; mkdir p; cd p; npm init -y > /dev/null; npm install greet; ls node_modules node_modules/.bin; node -p 'require("greet")("npm")'\nnpm pkg set scripts.hi='greet script'; npm run -s hi; npm ls\nnpm install nothere 2>&1 | grep code\ncd ..; npx -y greet npx; mkdir q; cd q; echo '{"type":"module","dependencies":{"made":"1"}}' > package.json; npm install; npm install-scripts approve made; npm rebuild; node -e 'import("made").then(m => console.log(m.default))'\nnpm install -g greet > /dev/null; greet all\n`, 240000);
    assert.match(said, /^11\.20\.0\n\nadded 2 packages in [^\n]+\nnode_modules:\ngreet\nleft\n?[^]*\n +hello npm\nhello script\np@1\.0\.0 \/home\/user\/p\n└── greet@2\.0\.1\n\nnpm error code E404\n +hello npx\n[^]*added 1 package[^]*\n42\n +hello all\n$/);
    assert.deepEqual(fs.readdirSync(user('p/node_modules')).filter(n => n[0] !== '.').sort(), ['greet', 'left'], 'in the folder on disk');
  });
  test('npm takes the version for WebAssembly of packages that have one under another name', async () => {
    const said = await script(`mkdir w; cd w; npm init -y > /dev/null; npm install esbuild 2>&1; node -p 'require("esbuild")'; grep '"resolved"' package-lock.json; rm -r node_modules; npm ci > /dev/null 2>&1; node -p 'require("esbuild")'\n`);
    assert.match(said, /npm notice esbuild@1\.1\.0: installed esbuild-wasm@1\.1\.0[^]*added 1 package[^]*\nfor WebAssembly\n +"resolved": "https:\/\/registry\.test\/esbuild\/-\/esbuild-1\.1\.0\.tgz",\nfor WebAssembly\n$/);
  });
  test('the prompt of node evaluates, keeps variables, completes names and ends', async () => {
    const { page } = b; await page.keyboard.type('clear; node\n'); await until(async () => /\n> ?\s*$/.test(await screen(page)), () => screen(page), 30000);
    await page.keyboard.type('const a = [1, 2].map(x => x * 21)\n'); await page.keyboard.type('a\n'); await until(async () => /\[ 21, 42 \]/.test(await screen(page)), () => screen(page));
    await page.keyboard.type('process.versio'); await page.keyboard.press('Tab'); await until(async () => /process\.version/.test(await screen(page)), () => screen(page)); await page.keyboard.type('.length > 5\n');
    // While it evaluates, Node lets the terminal show what is typed, on Linux too: so not before it has answered.
    await until(async () => /\ntrue\n> /.test(await screen(page)), () => screen(page)); await page.keyboard.type('await Promise.resolve(7 * 11)\n'); await until(async () => /\ntrue\n[^]*\n77\n/.test(await screen(page)), () => screen(page));
    await page.keyboard.type('.exit\n'); await until(async () => /\n[^>\n]*\$ $/.test((await screen(page)).trimEnd() + ' '), () => screen(page));
  });
  test('Ctrl-C ends a program that computes, and one that waits', async () => {
    const { page } = b;
    for (const code of ['for(;;);', 'setInterval(() => {}, 1000)']) {
      await page.keyboard.type(`clear; node -e '${code}'\n`); await page.waitForTimeout(1500); await page.keyboard.press('Control+c'); await page.keyboard.type('echo "ended $?"\n'); await until(async () => /^ended 130$/m.test(await screen(page)), () => screen(page));
    }
  });
});
