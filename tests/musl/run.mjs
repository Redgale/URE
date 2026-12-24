// Runs musl's own tests (libc-test) in URE: node tests/musl/run.mjs [st|mt] [names…]
// Needs the files in dist/, and what `cargo xtask build` left in target/. The tests are compiled on this computer with the same C library,
// headers and options that URE's cc has. Those of the API are only compiled. What fails is printed, with its output.
import { execFile, execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { promisify } from 'node:util';
import { ROOT, boot, screen, sh, tempFolder, terminal, until } from '../browser/helpers.mjs';

const COMMIT = '63e36e934e8f2bedf645303a90b64098e2af6c8f', run = promisify(execFile);
const args = process.argv.slice(2), build = ['st', 'mt'].includes(args[0]) ? args.shift() : 'st';
const source = path.join(ROOT, `target/libc-test-${COMMIT.slice(0, 12)}`), src = (...p) => path.join(source, 'src', ...p);
if (!fs.existsSync(source)) {
  const part = fs.mkdtempSync(`${source}-`);
  execFileSync('git', ['clone', '-q', 'https://repo.or.cz/libc-test.git', part]); execFileSync('git', ['-C', part, 'checkout', '-q', COMMIT]);
  fs.renameSync(part, source);
}
const work = fs.mkdtempSync(path.join(os.tmpdir(), 'ure-musl-')), out = (...p) => path.join(work, ...p), CC = execFileSync('cargo', ['xtask', 'linux-cc'], { cwd: ROOT, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] }).trim().split('\n').find(l => l.endsWith('/linux-cc'));
const OPTIONS = ['-std=c99', '-D_POSIX_C_SOURCE=200809L', '-fno-builtin', '-frounding-math', '-Wno-everything', '-Werror=implicit-function-declaration', `-I${out()}`, `-I${src('common')}`];
// As its Makefile does.
const options = execFileSync(CC, [...OPTIONS, '-E', '-'], { input: fs.readFileSync(src('common/options.h.in')), encoding: 'utf8' });
let header = '', named = null;
for (const words of options.slice(options.indexOf('optiongroups_unistd_end')).split('\n').slice(1).filter(l => l.trim() && !l.startsWith('#')).map(l => l.trim().split(/\s+/))) {
  if (!named) { named = words[0]; if (words.length === 1) continue; }
  header += `#define ${named} ${words.at(-1)}\n`; named = null;
}
fs.writeFileSync(out('options.h'), header);
const common = [];
for (const f of fs.readdirSync(src('common')).filter(f => f.endsWith('.c') && f !== 'runtest.c')) { common.push(out(`${f}.o`)); await run(CC, [...OPTIONS, '-c', src('common', f), '-o', out(`${f}.o`)]); }

const all = ['functional', 'regression', 'math', 'api'].flatMap(d => fs.readdirSync(src(d)).filter(f => f.endsWith('.c') && f !== 'main.c').map(f => `${d}/${f.slice(0, -2)}`));
// Libraries that some tests load, or name when they are linked.
const names = args.length ? args : all.filter(n => !/_dso$/.test(n)), failed = new Map(), programs = [];
fs.mkdirSync(out('programs'));
for (const n of all.filter(n => /_dso$/.test(n))) await run(CC, [...OPTIONS, '-fPIC', '-shared', src(`${n}.c`), '-o', out('programs', `${n.split('/')[1]}.so`)]);
const LOADS = ['functional/dlopen', 'functional/tls_align_dlopen', 'functional/tls_init_dlopen', 'regression/tls_get_new-dtv'];
const queue = [...names];
await Promise.all(Array.from({ length: 6 }, async () => {
  for (let n; (n = queue.shift());) {
    const [dir, name] = n.split('/'), api = dir === 'api';
    try {
      if (api) await run(CC, [...OPTIONS, '-D_XOPEN_SOURCE=700', '-c', src(dir, `${name}.c`), '-o', '/dev/null']);
      else { await run(CC, [...OPTIONS, ...LOADS.includes(n) ? ['-rdynamic'] : [], src(dir, `${name}.c`), ...common, '-o', out('programs', `${dir}-${name}`)]); programs.push(n); }
    } catch (e) { failed.set(n, `not compiled: ${(e.stderr ?? String(e)).split('\n').find(l => /error/.test(l))}`); }
  }
}));

const folder = tempFolder(), at = (...p) => path.join(folder, 'home/user', ...p);
const o = await boot({ build, folder, packages: true, viewport: { width: 1200, height: 800 } });
await until(() => fs.existsSync(path.join(folder, 'var/state/builtin.json')), 'the built-in packages', 60000);
fs.cpSync(out('programs'), at('programs'), { recursive: true }); fs.mkdirSync(at('out')); fs.mkdirSync(at('work'));
// Some name their libraries as seen from the tests' own folder.
fs.writeFileSync(at('some.sh'), 'cd ~/work; mkdir -p src; ln -sfn ~/programs src/functional; export LD_LIBRARY_PATH=~/programs\nfor n in "$@"; do timeout -s KILL 15 ../programs/$n > ../out/$n.log 2>&1 < /dev/null; echo $? > ../out/$n.code; done\nsync\n');
await terminal(o.page);
// What fails, and why. Anything else is news.
const IPC = 'no System V IPC', OWN = 'fails with musl 1.2.6 on Linux too', LINKS = 'needs /dev/shm and hard links';
const KNOWN = {
  'functional/tls_align': 'a program cannot name a library when it is linked, only load it',
  'functional/ipc_msg': IPC, 'functional/ipc_sem': IPC, 'functional/ipc_shm': IPC, 'functional/sem_open': LINKS, 'functional/pthread_cancel-points': LINKS,
  'functional/strptime': OWN, 'functional/wordexp': OWN, 'regression/regex-backref-oob': OWN, 'regression/regexec-backref': OWN, 'api/unistd': 'musl 1.2.6 does not have a newer constant',
  'functional/strtold': 'musl rounds hexadecimal numbers with more than 113 bits wrongly where long double has 113',
  'functional/pthread_cancel': 'a thread that computes for ever gives nobody else a turn; it passes when the thread happens to lose its turn before',
  'functional/utime': 'files have no time of access', 'regression/statvfs': 'no statvfs yet',
  'regression/daemon-failure': 'a child returns from main', 'regression/raise-race': 'a child returns from the function that called fork',
};
const text = f => { try { return fs.readFileSync(f, 'utf8').trim(); } catch { return ''; } }, left = programs.map(n => n.replace('/', '-')).sort();
// A few at a time, so that a computer that hangs loses little, and what fails is told soon.
for (let ids; (ids = left.splice(0, 12)).length;) {
  fs.writeFileSync(at('next.sh'), `bash ~/some.sh ${ids.join(' ')}\n`);
  let ended = true;
  try { await sh(o.page, 'bash next.sh', 200000); } catch { ended = false; console.log(`does not end:\n${await screen(o.page)}`); }
  for (const id of ids) {
    const code = text(at('out', `${id}.code`));
    if (code !== '0') { const n = id.replace('-', '/'); failed.set(n, `exit ${code || 'none'}: ${text(at('out', `${id}.log`)).replaceAll(`${source}/`, '').split('\n').slice(0, 3).join(' / ')}`); console.log(`${KNOWN[n] ? `known ${n}: ${KNOWN[n]}` : `FAIL ${n}: ${failed.get(n).slice(0, 260)}`}`); }
  }
  if (!ended) { for (const id of left) failed.set(id.replace('-', '/'), 'not run'); break; }
}
for (const [n, why] of failed) if (why.startsWith('not')) console.log(KNOWN[n] && why !== 'not run' ? `known ${n}: ${KNOWN[n]}` : `FAIL ${n}: ${why.slice(0, 260)}`);
const news = [...failed].filter(([n, why]) => !KNOWN[n] || why === 'not run');
console.log(`${build}: ${names.length - failed.size} of ${names.length} passed, ${news.length} failed that are not known`);
process.exitCode = news.length ? 1 : 0;
await o.close(); fs.rmSync(folder, { recursive: true, force: true }); fs.rmSync(work, { recursive: true, force: true });
