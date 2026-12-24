// Runs the tests of Go's own standard library in URE: node tests/go/run.mjs [st|mt] [packages, as strings or net/http…]
// Needs the files in dist/ and `cargo xtask packages go`, whose Go for this computer compiles the tests, for here and for URE. Only what passes here
// counts, so that what fails is URE's. What the tests print goes to target/go-suite/. The tests run without the `go` command, in both places.
// WORKERS: how many browsers at once (6). LIMIT: seconds for one package (600).
import { execFile, execFileSync, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { ROOT, boot, sh, tempFolder, terminal, until } from '../browser/helpers.mjs';

const args = process.argv.slice(2), build = ['st', 'mt'].includes(args[0]) ? args.shift() : 'st', { WORKERS = 6, LIMIT = 600 } = process.env;
const base = path.join(ROOT, 'target/go-suite'), out = path.join(base, build), bins = path.join(base, 'bin'), linux = path.join(base, 'linux');
for (const d of [out, bins, linux]) fs.mkdirSync(d, { recursive: true });
const made = path.join(ROOT, 'target/unix'), go = path.join(made, fs.readdirSync(made).filter(n => /^go-cross-\w+$/.test(n) && !n.endsWith('building')).sort((a, b) => fs.statSync(path.join(made, b)).mtimeMs - fs.statSync(path.join(made, a)).mtimeMs)[0], 'go');
const env = { PATH: '/usr/bin:/bin', HOME: base, GOPATH: path.join(base, 'path'), GOCACHE: path.join(base, 'cache'), GOFLAGS: '', GOTOOLCHAIN: 'local', GOPROXY: 'off', GOTELEMETRY: 'off', CGO_ENABLED: '0' }, wasm = { ...env, GOOS: 'linux', GOARCH: 'wasm' };
const src = path.join(go, 'src'), list = execFileSync(path.join(go, 'bin/go'), ['list', '-f', '{{if or .TestGoFiles .XTestGoFiles}}{{.ImportPath}}{{end}}', 'std'], { cwd: src, env: wasm, encoding: 'utf8' }).split('\n').filter(p => p && !p.startsWith('vendor/') && (!args.length || args.includes(p)));
const name = p => p.replaceAll('/', '_'), FLAGS = ['-test.v', '-test.short', `-test.timeout=${LIMIT}s`];
const compile = (p, e, to) => new Promise(ok => execFile(path.join(go, 'bin/go'), ['test', '-c', '-vet=off', '-o', to, p], { cwd: src, env: e, maxBuffer: 1e8 }, (error, _, said) => ok(error ? said : '')));
/** How each test ended, and which was running at the end. */
function judge(text) {
  const how = new Map([...text.matchAll(/^--- (PASS|FAIL|SKIP): (\S+)/gm)].map(m => [m[2], m[1]]));
  return { how, running: [...new Map([...text.matchAll(/^=== (RUN|PAUSE|CONT) +([^\s/]+)/gm)].map(m => [m[2], m[1]]))].filter(([t, last]) => !how.has(t) && last !== 'PAUSE').map(([t]) => t), ended: /^(PASS|FAIL)$/m.test(text) };
}
const queue = [], broken = [];
{ // Compiling, four at once: each has threads of its own.
  const todo = [...list];
  await Promise.all(Array.from({ length: 4 }, async () => {
    for (let p; (p = todo.shift());) {
      const said = await compile(p, wasm, path.join(bins, `${name(p)}.wasm`)) || await compile(p, env, path.join(bins, `${name(p)}.native`)), known = path.join(linux, `${name(p)}.log`);
      if (said) { broken.push(p); console.log(`cannot be compiled: ${p}\n    ${said.trim().split('\n').slice(0, 4).join('\n    ')}`); continue; }
      if (!fs.existsSync(path.join(bins, `${name(p)}.wasm`))) continue;
      if (!fs.existsSync(known)) { const r = spawnSync(path.join(bins, `${name(p)}.native`), FLAGS, { cwd: path.join(src, p), env: { PATH: '/usr/bin:/bin', HOME: base }, encoding: 'latin1', maxBuffer: 1e9, timeout: LIMIT * 1100 }); fs.writeFileSync(known, r.stdout + r.stderr, 'latin1'); }
      // Not those that Go has only for other processors.
      const inside = fs.readFileSync(path.join(bins, `${name(p)}.wasm`), 'latin1');
      queue.push({ p, here: [...judge(fs.readFileSync(known, 'latin1')).how].filter(([t, h]) => h === 'PASS' && inside.includes(t)).map(([t]) => t) });
    }
  }));
}
queue.sort((a, b) => list.indexOf(a.p) - list.indexOf(b.p)); const count = { pass: 0, skipped: 0, not: 0 }, all = queue.reduce((n, q) => n + q.here.length, 0);

let scripts = 0;
async function worker() {
  let o, folder, used, has = '';
  const start = async () => { folder = tempFolder(); used = 0; has = ''; o = await boot({ build, folder, packages: true, viewport: { width: 1200, height: 800 } }); await until(() => fs.existsSync(path.join(folder, 'var/state/builtin.json')), 'the built-in packages', 240000); await terminal(o.page); await sh(o.page, 'cd', 60000); };
  const stop = async () => { await o.close().catch(() => {}); fs.rmSync(folder, { recursive: true, force: true }); };
  await start();
  for (let q; (q = queue.shift());) {
    const { p, here } = q, t = Date.now(), how = new Map(); let text = '', skip = [];
    for (let round = 0; round < 12; round++) {
      // Tests also read beside their folder.
      const user = path.join(folder, 'home/user'), at = path.join(user, 'src', p), number = ++scripts, log = path.join(user, `log-${number}`), done = path.join(user, `done-${number}`);
      const top = p.split('/')[0];
      if (has !== top) { fs.rmSync(path.join(user, 'src'), { recursive: true, force: true }); for (const d of [top, 'testdata']) fs.cpSync(path.join(src, d), path.join(user, 'src', d), { recursive: true }); fs.cpSync(path.join(go, 'lib/time'), path.join(user, 'lib/time'), { recursive: true }); has = top; }
      fs.copyFileSync(path.join(bins, `${name(p)}.wasm`), path.join(at, 'package.test')); fs.chmodSync(path.join(at, 'package.test'), 0o755); await o.page.waitForTimeout(700);
      // Each has files of its own, so that no run is taken for another.
      const script = `run-${number}.sh`; fs.writeFileSync(path.join(user, script), `exec 2> ~/log-${number}; cd ~/src/${p}; GOROOT=/home/user ./package.test ${FLAGS.join(' ')} ${skip.length ? `'-test.skip=^(${skip.join('|')})$'` : ''} >> ~/log-${number} 2>&1 < /dev/null; cd; sync; echo $? > done-${number}; sync\n`);
      await o.page.keyboard.type(`clear; bash ${script}\n`); let ended = true;
      try { await until(() => fs.existsSync(done) && fs.statSync(done).size > 0, p, LIMIT * 1000 + 30000); } catch { ended = false; }
      const said = fs.existsSync(log) ? fs.readFileSync(log, 'latin1') : ''; text += said; const j = judge(said); for (const [k, v] of j.how) how.set(k, v);
      if (!ended) { await stop(); await start(); }
      if (j.ended && ended) break;
      // It stopped in the middle: the others get another chance.
      for (const c of j.running) how.set(c, 'STOPPED'); const more = how.size > skip.length; skip = [...how.keys()]; if (!more || here.every(n => how.has(n))) break;
    }
    fs.writeFileSync(path.join(out, `${name(p)}.log`), text, 'latin1');
    const not = here.filter(n => !['PASS', 'SKIP'].includes(how.get(n))), skipped = here.filter(n => how.get(n) === 'SKIP'); count.pass += here.length - not.length - skipped.length; count.skipped += skipped.length; count.not += not.length;
    console.log(`${p}: ${here.length - not.length - skipped.length} of ${here.length}, ${Date.now() - t} ms${skipped.length ? `; skipped: ${skipped.join(' ')}` : ''}${not.map(n => `\n    ${how.get(n) ?? 'NOT RUN'} ${n}`).join('')}`);
    fs.rmSync(path.join(folder, 'home/user/src', p, 'package.test'), { force: true }); if (++used > 25) { await stop(); await start(); }
  }
  await stop();
}
await Promise.all(Array.from({ length: Math.min(+WORKERS, queue.length) }, worker));
console.log(`${list.length - broken.length} packages; of ${all} tests that pass on this computer, ${count.pass} pass, ${count.skipped} are skipped, ${count.not} do not pass; ${broken.length} packages cannot be compiled`);
process.exit(0);
