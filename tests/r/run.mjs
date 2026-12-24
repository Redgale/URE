// Runs R's own tests in URE: node tests/r/run.mjs [st|mt] [files, as reg-tests-2…]
// Needs the files in dist/, with r.urepkg. Each file also runs with the same R on this computer (made by `cargo xtask packages r`), and what both print is
// compared, apart from times, addresses and the names of temporary files. What the tests print goes to target/r-suite/.
// WORKERS: how many browsers at once (4). LIMIT: seconds for one test file (240).
import { execFileSync, spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { ROOT, boot, sh, tempFolder, terminal, until } from '../browser/helpers.mjs';

const args = process.argv.slice(2), build = ['st', 'mt'].includes(args[0]) ? args.shift() : 'st', { WORKERS = 4, LIMIT = 240 } = process.env;
const base = path.join(ROOT, 'target/r-suite'), out = path.join(base, build), linux = path.join(base, 'linux'), tree = path.join(base, 'tree'), made = path.join(ROOT, 'target/unix');
const native = fs.readdirSync(made).filter(n => /^r-native-(?!building)/.test(n)).map(n => path.join(made, n, 'bin/R')).filter(p => fs.existsSync(p)).sort((a, b) => fs.statSync(b).mtimeMs - fs.statSync(a).mtimeMs)[0];
const archive = execFileSync('cargo', ['xtask', 'fixture', 'r'], { cwd: ROOT, encoding: 'utf8' }).trim().split('\n').at(-1);
for (const d of [tree, linux]) fs.rmSync(d, { recursive: true, force: true }); for (const d of [tree, out, linux]) fs.mkdirSync(d, { recursive: true });
execFileSync('tar', ['xf', archive, '-C', tree, '--strip-components=2', '--wildcards', '*/tests/*']);
// Left out: what needs the network or a compiler, other systems, the packages that R only recommends, or R's own source and Makefiles beside it.
const other = /^(internet2?|libcurl|download\.file|CRANtools|misc-devel|reg-win|reg-packages|sockets|test-system|testit|gct-foot|reg-large|reg-translation|demos2|eval-etc-2|r-strict-tst)$/;
const queue = args.length ? args.map(n => n.replace(/\.R$/, '')) : fs.readdirSync(tree).filter(n => n.endsWith('.R')).map(n => n.slice(0, -2)).filter(n => !other.test(n)), result = {};
// The C library here must not use instructions that WebAssembly does not have either: they round differently.
const ENV = { LANGUAGE: 'en', LC_ALL: 'C.UTF-8', TZ: 'UTC', SRCDIR: '.' }, SET = Object.entries(ENV).map(([k, v]) => `${k}=${v}`);

/** The lines, without what is different each time, also on one computer. */
const lines = text => text.replaceAll('\r', '').replace(/\s*exit \d+\s*$/, '').split('\n').filter(l => !/^exit \d+$|proc\.time|^ +user +system +elapsed|^ *[\d.]+ +[\d.]+ +[\d.]+ *$|Time elapsed|Sys\.time/.test(l))
  .map(l => l.replace(/0x[\da-f]{4,}/g, '0x…').replace(/(\/tmp\/)?Rtmp\w+/g, 'Rtmp…').replace(/file[\da-f]{6,}/g, 'file…').replace(/20\d\d-\d\d-\d\d[ T]\d\d:\d\d(:\d\d(\.\d+)?)?/g, 'date').trimEnd());
/** How many lines of either text the other does not have, by `diff`. */
function compare(a, b) {
  const at = [a, b].map((t, i) => { const p = path.join(base, `compare-${build}-${process.pid}-${i}`); fs.writeFileSync(p, lines(t).join('\n') + '\n'); return p; });
  let text = ''; try { execFileSync('diff', at); } catch (e) { text = e.stdout.toString(); }
  for (const p of at) fs.rmSync(p); return text;
}
const slot = Array.from({ length: 4 }, () => Promise.resolve()); let turn = 0;
function here(f) {
  const n = turn++ % slot.length; return slot[n] = slot[n].then(() => new Promise(r => {
    const dir = fs.mkdtempSync(path.join(base, 'here-')); fs.cpSync(tree, dir, { recursive: true });
    const p = spawn('timeout', [LIMIT, native, '--vanilla', '--no-echo', `--file=${f}.R`], { cwd: dir, env: { PATH: '/usr/bin:/bin', HOME: dir, ...ENV, GLIBC_TUNABLES: 'glibc.cpu.hwcaps=-FMA,-AVX2,-FMA4' }, stdio: ['ignore', 'pipe', 'pipe'] }), all = [];
    p.stdout.on('data', d => all.push(d)); p.stderr.on('data', d => all.push(d));
    p.on('close', code => { fs.rmSync(dir, { recursive: true, force: true }); const t = `${Buffer.concat(all).toString('latin1')}\nexit ${code}\n`; fs.writeFileSync(path.join(linux, f), t, 'latin1'); r(t); });
  }));
}
async function worker() {
  let o, folder; const start = async () => {
    folder = tempFolder(); o = await boot({ build, folder, packages: true, viewport: { width: 1200, height: 800 } }); await until(() => fs.existsSync(path.join(folder, 'var/state/builtin.json')), 'the built-in packages', 120000);
    const user = path.join(folder, 'home/user'); fs.copyFileSync(path.join(ROOT, 'dist/r.urepkg'), path.join(user, 'r.urepkg')); await terminal(o.page); await sh(o.page, 'pkg install r.urepkg > installed; sync', 240000);
    fs.cpSync(tree, path.join(user, 'tests'), { recursive: true }); fs.mkdirSync(path.join(user, 'out')); await o.page.waitForTimeout(1500);
  }, stop = async () => { await o.close().catch(() => {}); fs.rmSync(folder, { recursive: true, force: true }); };
  await start();
  for (let f; (f = queue.shift());) {
    const at = path.join(folder, 'home/user/out', f), t = Date.now(), wanted = here(f); let ended = true;
    await o.page.keyboard.type(`clear; cd ~/tests; ${SET.join(' ')} timeout -k 5 ${LIMIT} R --vanilla --no-echo --file=${f}.R > ~/out/${f}.part 2>&1 < /dev/null; echo "exit $?" >> ~/out/${f}.part; cd; mv out/${f}.part out/${f}\n`);
    try { await until(() => fs.existsSync(at) && /exit \d+\s*$/.test(fs.readFileSync(at, 'latin1')), f, (+LIMIT + 60) * 1000); } catch { ended = false; }
    const from = [at, `${at}.part`].find(p => fs.existsSync(p)), text = from ? fs.readFileSync(from, 'latin1') : '', w = await wanted, code = s => /exit (\d+)\s*$/.exec(s)?.[1], diff = compare(w, text), n = diff.split('\n').filter(l => /^[<>]/.test(l)).length;
    fs.writeFileSync(path.join(out, f), text, 'latin1'); fs.writeFileSync(path.join(out, `${f}.diff`), diff, 'latin1');
    result[f] = { exit: code(text) ?? null, here: code(w), lines: lines(w).length, different: n };
    console.log(`${(code(text) !== code(w) ? `exit ${code(text)}, not ${code(w)}` : n ? 'differs' : 'same').padEnd(16)} ${f} ${n ? `${n} lines of ${result[f].lines} ` : ''}${((Date.now() - t) / 1000).toFixed(1)} s`);
    if (!ended) { await stop(); await start(); }
  }
  await stop();
}
await Promise.all(Array.from({ length: Math.min(+WORKERS, queue.length) }, worker));
fs.writeFileSync(path.join(out, 'summary.json'), JSON.stringify(Object.fromEntries(Object.entries(result).sort()), null, 1));
const all = Object.values(result);
console.log(`${all.length} files; ${all.filter(r => r.exit === r.here).length} end as on this computer, ${all.filter(r => r.exit === r.here && !r.different).length} print the same`);
process.exit(0);
