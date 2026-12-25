// Runs Perl's own tests in URE: node tests/perl/run.mjs [st|mt] [files or folders, as t/op or lib/integer.t…]
// Needs the files in dist/, with perl.urepkg. What the tests print goes to target/perl-suite/.
// WORKERS: how many browsers at once (4). LIMIT: seconds for one test file (120).
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { ROOT, boot, sh, tempFolder, terminal, until } from '../browser/helpers.mjs';

const args = process.argv.slice(2), build = ['st', 'mt'].includes(args[0]) ? args.shift() : 'st', { WORKERS = 4, LIMIT = 120 } = process.env;
const out = path.join(ROOT, 'target/perl-suite', build), tree = path.join(ROOT, 'target/perl-suite/tree');
const archive = execFileSync('cargo', ['xtask', 'fixture', 'perl'], { cwd: ROOT, encoding: 'utf8' }).trim().split('\n').at(-1);
fs.rmSync(tree, { recursive: true, force: true }); fs.mkdirSync(tree, { recursive: true }); fs.mkdirSync(out, { recursive: true });
execFileSync('tar', ['xf', archive, '-C', tree, '--strip-components=1']); execFileSync('chmod', ['-R', 'u+w', tree]);
// Tests of the properties of characters, which Perl's makefile has made too.
execFileSync('perl', ['mktables', '-C', '.', '-P', '../../pod', '-maketest', '-p'], { cwd: path.join(tree, 'lib/unicore'), stdio: 'ignore' });
// Those of the language itself and of what is in lib/. Tests in t/porting look after the source, those in t/win32 and t/bigmem need other computers.
const all = ['t/base', 't/comp', 't/cmd', 't/io', 't/op', 't/opbasic', 't/re', 't/uni', 't/mro', 't/class', 't/lib', 't/run', 't/test_pl', 'lib'];
const find = p => fs.statSync(path.join(tree, p)).isDirectory() ? fs.readdirSync(path.join(tree, p)).sort().flatMap(n => find(path.join(p, n))) : p.endsWith('.t') ? [p] : [];
const queue = (args.length ? args : all).flatMap(find), result = {};

/** TAP: how many tests are as they should be, and which are not. */
function judge(text) {
  const plan = /^1\.\.(\d+)(.*)/m.exec(text), exit = /exit (\d+)\s*$/.exec(text)?.[1], bad = [], seen = new Set();
  if (plan?.[1] === '0' || /^1\.\.0/m.test(text)) return { says: 'skipped', ok: 0, bad };
  for (const [, no, n, rest] of text.matchAll(/^(not )?ok\b ?(\d*)(.*)/gm)) { seen.add(n || seen.size + 1); if (no && !/# *TODO/i.test(rest)) bad.push(+n); }
  const whole = plan && seen.size >= +plan[1];
  return { says: exit === undefined ? 'no end' : !bad.length && whole && exit === '0' ? 'ok' : !whole ? `stopped after ${seen.size} of ${plan?.[1] ?? '?'}` : bad.length ? 'failed' : `exit ${exit}`, ok: seen.size - bad.length, bad };
}
async function worker() {
  let o, folder, used;
  const start = async () => {
    folder = tempFolder(); o = await boot({ build, folder, packages: true, viewport: { width: 1200, height: 800 } }); used = 0;
    await until(() => fs.existsSync(path.join(folder, 'var/state/builtin.json')), 'the built-in packages', 120000);
    const user = path.join(folder, 'home/user'); fs.copyFileSync(path.join(ROOT, 'dist/perl.urepkg'), path.join(user, 'perl.urepkg'));
    await terminal(o.page); await sh(o.page, 'pkg install perl.urepkg > installed; sync', 120000);
    // As after building: lib/ has every module, and t/ the program.
    const work = path.join(user, 'perl'); fs.cpSync(path.join(tree, 't'), path.join(work, 't'), { recursive: true }); fs.cpSync(path.join(tree, 'lib'), path.join(work, 'lib'), { recursive: true });
    for (const d of ['usr/share/perl5', 'usr/lib/perl5']) fs.cpSync(path.join(folder, d), path.join(work, 'lib'), { recursive: true });
    for (const f of ['MANIFEST', 'TestInit.pm', 'config_h.SH', 'charclass_invlists.inc', 'regen', 'Porting', 'pod', 'ext/re/t', 'ext/XS-APItest/t', 'perl.h', 'opcode.h', 'feature.h', 'warnings.h', 'keywords.h', 'INTERN.h', 'EXTERN.h']) if (fs.existsSync(path.join(tree, f))) fs.cpSync(path.join(tree, f), path.join(work, f), { recursive: true });
    // For programs that contain Perl.
    const core = path.join(folder, 'usr/lib/perl5/CORE'); for (const f of fs.readdirSync(core)) if (!fs.existsSync(path.join(work, f))) fs.cpSync(path.join(core, f), path.join(work, f), { recursive: true });
    fs.copyFileSync(path.join(folder, 'usr/bin/perl'), path.join(work, 't/perl')); fs.copyFileSync(path.join(folder, 'usr/bin/perl'), path.join(work, 'perl')); for (const f of ['t/perl', 'perl']) fs.chmodSync(path.join(work, f), 0o755);
    fs.mkdirSync(path.join(user, 'out')); await o.page.waitForTimeout(1500);
  };
  const stop = async () => { await o.close().catch(() => {}); fs.rmSync(folder, { recursive: true, force: true }); };
  await start();
  for (let n; (n = queue.shift());) {
    const name = n.replaceAll('/', '_'), at = path.join(folder, 'home/user/out', name), t = Date.now(), first = fs.readFileSync(path.join(tree, n), 'latin1').split('\n')[0], switches = (/^#!.*?perl(.*)/.exec(first)?.[1] ?? '').split(' --')[0].trim().replace(/[^-\w ]/g, '');
    const taint = n.startsWith('t/') ? n.slice(2) : `../${n}`; let ended = true;
    await o.page.keyboard.type(`clear; cd ~/perl/t; PERL_CORE=1 timeout --foreground ${LIMIT} ./perl -I../lib ${switches} ${taint} > ~/out/${name}.part 2>&1 < /dev/null; echo "exit $?" >> ~/out/${name}.part; cd; mv out/${name}.part out/${name}\n`);
    try { await until(() => fs.existsSync(at) && /exit \d+\s*$/.test(fs.readFileSync(at, 'latin1')), n, (+LIMIT + 30) * 1000); } catch { ended = false; }
    const text = fs.readFileSync(fs.existsSync(at) ? at : `${at}.part`, 'latin1'), r = result[n] = judge(ended ? text : text + '\n');
    fs.writeFileSync(path.join(out, name), text, 'latin1'); console.log(`${r.says.padEnd(26)} ${n} ${r.ok} ok${r.bad.length ? `, ${r.bad.length} not: ${r.bad.slice(0, 12).join(' ')}` : ''} ${Date.now() - t} ms`);
    if (!ended || ++used > 80) { await stop(); await start(); }
  }
  await stop();
}
await Promise.all(Array.from({ length: Math.min(+WORKERS, queue.length) }, worker));
fs.writeFileSync(path.join(out, 'summary.json'), JSON.stringify(Object.fromEntries(Object.entries(result).sort()), null, 1));
const count = {}; let ok = 0, bad = 0; for (const r of Object.values(result)) { const k = r.says.startsWith('stopped') ? 'stopped' : r.says; count[k] = (count[k] ?? 0) + 1; ok += r.ok; bad += r.bad.length; } console.log(count, `${ok} tests ok, ${bad} not`);
process.exit(0);
