// Runs PHP's own tests in URE: NATIVE=<php of this computer> node tests/php/run.mjs [st|mt] [files or folders of PHP's source, as Zend/tests or ext/json…]
// Needs the files in dist/, with php.urepkg. NATIVE is the same version, configured with the options in crates/xtask/src/php.rs: only the tests that
// pass with it run in URE, so that what fails is URE's. What the tests print goes to target/php-suite/.
// WORKERS: how many browsers at once (4). JOBS: how many tests at once in each (3). LIMIT: seconds for one test (120).
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { ROOT, boot, sh, tempFolder, terminal, until } from '../browser/helpers.mjs';

const args = process.argv.slice(2), build = ['st', 'mt'].includes(args[0]) ? args.shift() : 'st', { WORKERS = 4, JOBS = 3, LIMIT = 120, NATIVE } = process.env;
if (!NATIVE) { console.error('NATIVE=<path of php 8.6.1 on this computer> is missing'); process.exit(2); }
const base = path.join(ROOT, 'target/php-suite'), out = path.join(base, build), tree = path.join(base, 'tree'), known = path.join(base, 'linux.txt');
const archive = execFileSync('cargo', ['xtask', 'fixture', 'php'], { cwd: ROOT, encoding: 'utf8' }).trim().split('\n').at(-1);
for (const d of [tree, out]) { fs.rmSync(d, { recursive: true, force: true }); fs.mkdirSync(d, { recursive: true }); }
execFileSync('tar', ['xf', archive, '-C', tree, '--strip-components=1']);
// The files beside the tests that tests of other folders may use.
const shared = path.join(base, 'shared'); fs.rmSync(shared, { recursive: true, force: true });
fs.cpSync(tree, shared, { recursive: true, filter: f => fs.statSync(f).isDirectory() ? !/\/(?:Zend|main|TSRM|build|scripts|win32|docs)$/.test(f) : /\/tests\/.*\.(?:inc|php|pem|key|crt|cert|wsdl|html|xml)$/.test(f) });
const FLAGS = ['-q', '--offline', '--set-timeout', LIMIT, '-g', 'FAIL,BORK,LEAK', '--show-diff'];
/** The results that `run-tests.php -W` writes: how each test ended. */
const read = f => new Map((fs.existsSync(f) ? fs.readFileSync(f, 'latin1') : '').split('\n').filter(l => l.includes('\t')).map(l => l.split('\t')).map(([how, name]) => [name.replace(/^.*?((Zend|ext|sapi|tests)\/.*\.phpt).*$/, '$1').replace(/\.phpt: .*?\/(ext\/.*)$/, '.phpt: $1'), how]));

// What this computer's PHP says, kept for the next time. Its tests write beside themselves, so it gets a tree of its own.
if (!fs.existsSync(known)) {
  const own = path.join(base, 'linux-tree'); fs.rmSync(own, { recursive: true, force: true }); fs.cpSync(tree, own, { recursive: true });
  try { execFileSync(NATIVE, ['-n', 'run-tests.php', '-n', '-p', NATIVE, ...FLAGS, '-j12', '-W', `${known}.part`], { cwd: own, env: { PATH: '/usr/bin:/bin', HOME: own, LANG: 'C.UTF-8' }, stdio: ['ignore', fs.openSync(path.join(base, 'linux.log'), 'w'), 'ignore'] }); } catch { /* Some fail. */ }
  fs.renameSync(`${known}.part`, known); fs.rmSync(own, { recursive: true, force: true });
}
const all = [...read(known)].filter(([, how]) => how === 'PASSED').map(([n]) => n).filter(n => !args.length || args.some(a => n === a || n.startsWith(`${a.replace(/\/$/, '')}/`))).sort();
// Tests of one folder of tests together, as they share files.
const of = n => n.replace(/^((?:ext|sapi)\/[^/]+\/tests|Zend\/tests|tests)\/.*$/, '$1'), queue = [];
for (const n of all) { const last = queue.at(-1); if (last && last.of === of(n) && (last.tests.length < 100 || n.includes(': '))) last.tests.push(n); else queue.push({ of: of(n), tests: [n], number: queue.length }); }
const result = new Map();

async function worker() {
  let o, folder, used, there;
  const start = async () => {
    folder = tempFolder(); o = await boot({ build, folder, packages: true, viewport: { width: 1200, height: 800 } }); used = 0; there = new Set();
    await until(() => fs.existsSync(path.join(folder, 'var/state/builtin.json')), 'the built-in packages', 120000);
    const user = path.join(folder, 'home/user'); fs.copyFileSync(path.join(ROOT, 'dist/php.urepkg'), path.join(user, 'php.urepkg'));
    await terminal(o.page); await sh(o.page, 'pkg install php.urepkg > installed; sync', 240000);
    fs.mkdirSync(path.join(user, 'php')); fs.copyFileSync(path.join(tree, 'run-tests.php'), path.join(user, 'php/run-tests.php'));
    // What tests use of each other's folders.
    fs.cpSync(shared, path.join(user, 'php'), { recursive: true });
  };
  const stop = async () => { await o.close().catch(() => {}); fs.rmSync(folder, { recursive: true, force: true }); };
  await start();
  for (let c; (c = queue.shift());) {
    const user = path.join(folder, 'home/user'), t = Date.now(), done = path.join(user, `done-${c.number}`); let ended = true;
    if (!there.has(c.of)) { fs.cpSync(path.join(tree, c.of), path.join(user, 'php', c.of), { recursive: true }); there.add(c.of); await o.page.waitForTimeout(1000); }
    // `common.phpt` of a database runs the tests of another folder.
    if (c.tests.some(n => n.includes(': ext/pdo/')) && !there.has('pdo')) { fs.cpSync(path.join(tree, 'ext/pdo/tests'), path.join(user, 'php/ext/pdo/tests'), { recursive: true }); there.add('pdo'); }
    fs.writeFileSync(path.join(user, `list-${c.number}`), [...new Set(c.tests.map(n => '/home/user/php/' + n.replace(/: .*/, '')))].join('\n') + '\n');
    await o.page.keyboard.type(`clear; cd ~/php; TEST_PHP_EXECUTABLE=/usr/bin/php php -n run-tests.php -n ${FLAGS.join(' ')} -j${JOBS} -W ~/results-${c.number} -r ~/list-${c.number} > ~/log-${c.number} 2>&1 < /dev/null; cd; sync; echo $? > done-${c.number}\n`);
    try { await until(() => fs.existsSync(done) && fs.statSync(done).size > 0, `part ${c.number}`, 900000); } catch { ended = false; }
    const now = read(path.join(user, `results-${c.number}`)), log = path.join(user, `log-${c.number}`), not = [];
    if (fs.existsSync(log)) fs.copyFileSync(log, path.join(out, `${c.number}-${c.of.replaceAll('/', '_')}.log`));
    for (const n of c.tests) { const how = now.get(n) ?? 'NOT RUN'; result.set(n, how); if (how !== 'PASSED') not.push(`${how} ${n}`); }
    console.log(`${ended ? '' : 'did not end: '}${c.of} ${c.tests.length - not.length} of ${c.tests.length}, ${Date.now() - t} ms${not.map(n => `\n    ${n}`).join('')}`);
    if (!ended || ++used > 20) { await stop(); await start(); }
  }
  await stop();
}
await Promise.all(Array.from({ length: Math.min(+WORKERS, queue.length) }, worker));
fs.writeFileSync(path.join(out, 'results.txt'), [...result].map(([n, how]) => `${how}\t${n}\n`).sort().join(''));
const count = {}; for (const how of result.values()) count[how] = (count[how] ?? 0) + 1;
console.log(`of ${result.size} tests that pass on this computer: ${Object.entries(count).map(([k, n]) => `${n} ${k}`).join(', ')}`);
process.exit(0);
