// Runs the browser tests from a frozen copy of the project, so that work and builds can go on meanwhile.
//
//   node tests/run.mjs changed        what the changes since the last complete success touch (the usual one)
//   node tests/run.mjs quick          a few minutes: does the system start, do shell, files, programs and compilers work
//   node tests/run.mjs full           everything; before a merge into main
//   node tests/run.mjs bash java:mt   these files, or one build of them
//   … --jobs N   room for N light jobs (a heavy one takes the room of one and a half)   … --list   only say what would run   … --here   no copy
//
// What failed last time runs first, then the longest. Failures are printed when they happen. A job that failed runs once more by itself at
// the end: if it passes then, it is reported as "passed only alone", which is worth a look: often the computer was busy.
import { execFileSync, spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..'), STATE = path.join(ROOT, 'target/suite'), COPY = path.join(STATE, 'copy');
const args = process.argv.slice(2), flag = n => { const i = args.indexOf(`--${n}`); return i >= 0 && !!args.splice(i, 1); };
const at = args.indexOf('--jobs'), most = at >= 0 ? +args.splice(at, 2)[1] : 6, list = flag('list'), here = flag('here'), wanted = args.length ? args : ['changed'];
const files = fs.readdirSync(path.join(ROOT, 'tests/browser')).filter(f => f.endsWith('.test.mjs')).map(f => f.slice(0, -9));
const json = (f, or) => { try { return JSON.parse(fs.readFileSync(path.join(STATE, f), 'utf8')); } catch { return or; } }, keep = (f, v) => fs.writeFileSync(path.join(STATE, f), JSON.stringify(v, null, 1));
const git = (...a) => execFileSync('git', a, { cwd: ROOT, encoding: 'utf8', maxBuffer: 1 << 28 });
fs.mkdirSync(STATE, { recursive: true });

// ---- What to run ----
const QUICK = ['conformance', 'children', 'bash:mt', 'shell:st', 'desktop', 'workspace', 'unix:mt', 'builtin:st', 'toolchain:mt', 'windows:mt'];
const SYSTEM = [...QUICK, 'bash', 'shell', 'unix', 'builtin', 'toolchain', 'windows', 'linux', 'dl', 'modes', 'outside', 'python', 'js', 'node:mt', 'java:mt', 'ruby:mt', 'go:mt', 'network', 'x11:mt'];
const JAVA = ['java', 'javafx', 'jedit', 'bluej', 'drjava', 'jgrasp', 'maven', 'kotlin'];
/** The first line that fits a changed file says which tests it concerns. A file that no line knows concerns all. */
const CONCERNS = [
  [/^(Docs|reference)\/|\.md$|^LICENSE|^\.gitignore$|^prototypes\/|^tools\//, []],
  [/^tests\/run\.mjs$|^tests\/(bash|musl|perl|ruby|go|r|php|node|java|js|python)\/run\.mjs$/, []],
  [/^tests\/browser\/helpers\.mjs$/, SYSTEM],
  [/^tests\/browser\/(\w+)\.test\.mjs$/, m => [m[1]]],
  [/^tests\/browser\/javafx\//, ['javafx']],
  [/^tests\/conformance\//, ['conformance']], [/^tests\/shell\//, ['shell']], [/^tests\/js\//, ['js']],
  [/^tests\/fixtures\/(\w+)/, m => files.filter(f => fs.readFileSync(path.join(ROOT, `tests/browser/${f}.test.mjs`), 'utf8').includes(m[1]))],
  [/^sdk\/bash\//, ['children', 'bash', 'shell', 'unix', 'conformance', 'builtin', 'desktop', 'workspace', 'python', 'autotools', 'node:mt', 'perl:mt', 'ruby:mt', 'r:mt']],
  [/^crates\/xtask\/src\/(git|nano)\.rs/, ['git', 'builtin']],
  [/^sdk\/gnu\/|^tests\/fixtures\/tools/, ['tools', 'shell', 'unix', 'builtin', 'autotools', 'toolchain', 'cmake', 'children']],
  [/^sdk\/toybox\/|^sdk\/coreutils\/|^crates\/sh\//, ['children', 'bash', 'shell', 'unix', 'builtin', 'autotools', 'toolchain']],
  [/^sdk\/(java|jdk)/, JAVA], [/^sdk\/(javafx|openjfx|webkit)/, ['javafx', 'bluej']], [/^sdk\/gtk\/|^crates\/xtask\/src\/(gtk|gettext|icons)\.rs/, ['gtk', 'geany']], [/^crates\/xterm\//, ['desktop', 'geany']], [/^sdk\/(\w+)/, m => files.includes(m[1]) ? [m[1]] : null],
  [/^crates\/web\/src\/desktop\//, ['desktop', 'windows', 'workspace', 'clipboard', 'fullscreen', 'modes', 'browser', 'x11', 'firefox', 'java:mt', 'jedit:mt']],
  [/^crates\/(kernel\/src\/(socket|net)|wisp)/, ['network', 'browser', 'unix', 'linux', 'go', 'node', 'python', 'java:mt']],
  [/^crates\/kernel\/src\/window|^crates\/kernel\/src\/clipboard/, ['windows', 'clipboard', 'x11', 'javafx:mt', 'java', 'desktop']],
  [/^crates\/js\//, ['js', 'node', 'toolchain']], [/^crates\/rust\//, ['rust']], [/^crates\/cc\//, ['toolchain', 'linux', 'dl', 'unix', 'autotools', 'builtin']], [/^crates\/pkg\//, ['builtin', 'workspace', 'desktop', 'java:mt']],
  [/^crates\/\w+\/tests\//, []],
  [/^crates\/(kernel|runtime|vfs|usi|web)\//, SYSTEM],
];
const missing = new Set();
function touched() {
  const since = json('passed.json', null)?.commit; let l;
  try { l = [...git('diff', '--name-only', since ?? 'main').split('\n'), ...git('ls-files', '--others', '--exclude-standard').split('\n')].filter(Boolean); } catch { return files; }
  const names = new Set();
  for (const f of l) {
    const hit = CONCERNS.map(([re, to]) => { const m = re.exec(f); return m && (typeof to === 'function' ? to(m) : to); }).find(t => t);
    if (hit) hit.forEach(n => names.add(n)); else { missing.add(f); files.forEach(n => names.add(n)); }
  }
  return [...names];
}
/** Most files test both builds in one loop, and these run apart. */
const splits = f => { const t = fs.readFileSync(path.join(ROOT, `tests/browser/${f}.test.mjs`), 'utf8').split('\n').filter(l => /^(for \(const|describe\(|test\()/.test(l)); return t.every(l => /^for \(const build of .*describe\(`[^`]*(, |\()\$\{build\}/.test(l) || /^describe\('[^']*, (st|mt)'/.test(l)); };
const names = wanted.flatMap(w => w === 'full' ? files : w === 'quick' ? QUICK : w === 'changed' ? touched() : [w]);
const jobs = new Map();
for (const n of names) {
  const [f, b] = n.split(':'); if (!files.includes(f)) { console.error(`there is no tests/browser/${f}.test.mjs`); process.exit(2); }
  for (const build of splits(f) ? (b ? [b] : ['st', 'mt']) : ['all']) jobs.set(`${f} ${build}`, { f, build });
}
const times = json('times.json', {}), failedBefore = new Set(json('failed.json', []));
// Each of these keeps several cores busy. More than four at once took nearly twice as long each, and ran out of time.
// So do those that install packages: thousands of files each.
const HEAVY = new Set([...JAVA, 'dotnet', ...files.filter(f => fs.readFileSync(path.join(ROOT, `tests/browser/${f}.test.mjs`), 'utf8').includes('pkg install'))]), weight = j => HEAVY.has(jobs.get(j).f) ? 1.5 : 1;
// These measure times, or need the screen for themselves.
const ALONE = new Set(['desktop', 'jgrasp', 'firefox']);
const order = [...jobs.keys()].sort((a, b) => failedBefore.has(b) - failedBefore.has(a) || (times[b] ?? 120) - (times[a] ?? 120));
if (missing.size) console.log(`no rule for ${[...missing].slice(0, 5).join(', ')}: everything runs`);
const sum = order.reduce((s, j) => s + (times[j] ?? 120), 0);
console.log(`${order.length} of ${files.reduce((n, f) => n + (splits(f) ? 2 : 1), 0)} jobs, about ${Math.round(sum / 60)} minutes of browsers`);
if (list) { console.log(order.join('\n')); process.exit(); }
if (!order.length) { console.log('nothing to test'); process.exit(); }

// ---- The copy ----
/** Sources, `dist` and the compilers are copied. Downloads and finished builds are shared: they are never changed once they are there. */
function freeze() {
  const lock = path.join(STATE, 'running'); try { process.kill(+fs.readFileSync(lock, 'utf8'), 0); console.error('another run is using the copy'); process.exit(2); } catch (e) { if (e.code === 'EPERM') throw e; }
  fs.writeFileSync(lock, String(process.pid)); process.on('exit', () => fs.rmSync(lock, { force: true }));
  fs.mkdirSync(path.join(COPY, 'target'), { recursive: true });
  for (const d of ['crates', 'sdk', 'tests', 'dist', 'target/system', 'target/testing']) fs.rmSync(path.join(COPY, d), { recursive: true, force: true });
  // With their times, so that cargo builds only what is new.
  const l = git('ls-files', '-z', '--cached', '--others', '--exclude-standard').split('\0').filter(f => f && !f.startsWith('Docs/') && fs.lstatSync(path.join(ROOT, f), { throwIfNoEntry: false })).join('\0');
  execFileSync('xargs', ['-0', 'cp', '--parents', '-Pp', '-t', COPY], { cwd: ROOT, input: l, stdio: ['pipe', 'inherit', 'inherit'] });
  fs.mkdirSync(path.join(COPY, 'dist')); for (const n of fs.readdirSync(path.join(ROOT, 'dist'))) if (n.endsWith('.html') || n.endsWith('.urepkg')) fs.copyFileSync(path.join(ROOT, 'dist', n), path.join(COPY, 'dist', n));
  // `target/testing` is the build for the conformance tests.
  for (const d of ['system', 'testing']) if (fs.existsSync(path.join(ROOT, 'target', d))) execFileSync('cp', ['-a', `target/${d}`, path.join(COPY, 'target/')], { cwd: ROOT, stdio: 'inherit' });
  // The compilers are scripts that say where they are.
  for (const n of fs.readdirSync(path.join(COPY, 'target/system'))) { const f = path.join(COPY, 'target/system', n), st = fs.lstatSync(f); if (!st.isFile() || st.size > 65536) continue; const t = fs.readFileSync(f, 'utf8'); if (t.startsWith('#!')) fs.writeFileSync(f, t.replaceAll(`${ROOT}/target/system`, `${COPY}/target/system`).replaceAll(`${ROOT}/target/debug`, `${COPY}/target/debug`).replaceAll(`${ROOT}/sdk`, `${COPY}/sdk`)); }
  for (const s of ['node_modules', 'reference', 'target/downloads', 'target/unix', 'target/fixtures', 'target/go', 'target/make']) if (fs.existsSync(path.join(ROOT, s)) && !fs.existsSync(path.join(COPY, s))) fs.symlinkSync(path.join(ROOT, s), path.join(COPY, s));
  execFileSync('nice', ['cargo', 'build', '--quiet', '-p', 'xtask'], { cwd: COPY, stdio: 'inherit', env: { ...process.env, CARGO_TARGET_DIR: path.join(COPY, 'target') } });
  return COPY;
}
const began = Date.now(), commit = git('rev-parse', 'HEAD').trim(), clean = !git('status', '--porcelain').trim(), dir = here ? ROOT : freeze();
if (!here) console.log(`copied in ${Math.round((Date.now() - began) / 1000)} s; work and builds can go on`);

/** A folder in which URE has unpacked its built-in programs. Each test gets a copy (`boot` in helpers.mjs), which takes 2 s instead of 15 to 20. */
async function prepare() {
  const { boot, tempFolder } = await import(path.join(dir, 'tests/browser/helpers.mjs')), folder = tempFolder(), ready = path.join(STATE, here ? 'prepared-here' : 'prepared');
  const b = await boot({ build: 'st', folder, packages: true, fresh: true });
  try {
    for (const end = Date.now() + 300000; !fs.existsSync(path.join(folder, 'var/state/builtin.json'));) { if (Date.now() > end) throw new Error('the built-in programs were not unpacked in five minutes'); await new Promise(r => setTimeout(r, 200)); }
    // What URE itself still saves.
    await new Promise(r => setTimeout(r, 2000));
  } finally { await b.close(); }
  fs.rmSync(ready, { recursive: true, force: true }); fs.cpSync(folder, ready, { recursive: true, preserveTimestamps: true });
  // Each test says for itself whether it has a network.
  fs.rmSync(path.join(ready, 'etc/wisp.conf'), { force: true }); fs.rmSync(folder, { recursive: true, force: true });
  return ready;
}
const ready = await prepare(); console.log(`${Math.round((Date.now() - began) / 1000)} s: the built-in programs are unpacked`);

// ---- Running ----
const out = path.join(STATE, here ? 'out-here' : 'out'); fs.rmSync(out, { recursive: true, force: true }); fs.mkdirSync(out);
const clock = () => { const s = Math.round((Date.now() - began) / 1000); return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`; };
const children = new Set();
// The tests close their browsers then.
for (const sig of ['SIGTERM', 'SIGINT']) process.on(sig, () => { for (const p of children) p.kill('SIGTERM'); setTimeout(() => process.exit(130), 3000); });
function run(job, again) {
  const { f, build } = jobs.get(job), file = path.join(out, `${f}-${build}${again ? '-again' : ''}.tap`), start = Date.now(), fd = fs.openSync(file, 'w');
  const pick = build === 'all' ? [] : [`--test-name-pattern=(, |\\()${build}\\b`];
  const p = spawn('node', ['--test', '--test-concurrency=1', '--test-reporter=tap', ...pick, `tests/browser/${f}.test.mjs`], { cwd: dir, stdio: ['ignore', fd, fd], env: { ...process.env, URE_PREPARED: ready } });
  children.add(p);
  let told = 0;
  const failures = () => {
    const all = [...fs.readFileSync(file, 'utf8').matchAll(/^( *)not ok \d+ - (.*)\n\1  ---\n([\s\S]*?)\n\1  \.\.\./gm)].filter(m => !/subtestsFailed|cancelledByParent/.test(m[3]));
    for (const m of all.slice(told)) console.log(`${clock()} FAIL ${job}: ${m[2]}\n${m[3].split('\n').filter(l => !/duration_ms|type:|location:|failureType|^\s*$/.test(l)).slice(0, 14).map(l => `       ${l.trim().slice(0, 160)}`).join('\n')}`);
    told = all.length;
  };
  const watch = setInterval(failures, 3000);
  // A test that failed may leave something open that keeps it from ending.
  // Firefox writes thousands of small files slowly, and its test allows for that.
  const most = Math.max(job.startsWith('firefox') ? 800 : 300, 3 * (times[job] ?? 200)), limit = setTimeout(() => { console.log(`${clock()} FAIL ${job}: stopped after ${most} s`); p.kill('SIGTERM'); setTimeout(() => p.kill('SIGKILL'), 10000).unref(); }, most * 1000);
  return new Promise(done => p.on('close', code => {
    clearInterval(watch); clearTimeout(limit); children.delete(p); fs.closeSync(fd); failures();
    const tap = fs.readFileSync(file, 'utf8'), n = k => +(tap.match(new RegExp(`^# ${k} (\\d+)`, 'm'))?.[1] ?? 0), s = Math.round((Date.now() - start) / 1000);
    const ok = code === 0 && n('pass') + n('skipped') > 0 && !n('fail') && !n('cancelled'); if (ok) times[job] = s;
    console.log(`${clock()} ${ok ? 'ok  ' : 'FAIL'} ${job}, ${s} s, ${n('pass')} passed${n('skipped') ? `, ${n('skipped')} skipped` : ''}`);
    if (ok) failedBefore.delete(job); else failedBefore.add(job); keep('failed.json', [...failedBefore]); keep('times.json', times);
    done(ok);
  }));
}
// How much of the processors was free in the last seconds. The load average also counts what waits for the few that a build may use.
const spent = () => os.cpus().reduce((a, { times: t }) => [a[0] + t.idle, a[1] + t.idle + t.user + t.nice + t.sys + t.irq], [0, 0]);
let before = spent(), free = 1; setInterval(() => { const now = spent(); if (now[1] > before[1]) free = (now[0] - before[0]) / (now[1] - before[1]); before = now; }, 3000).unref();
/** Room for one more: tests that wait for a busy computer fail for no reason. */
const room = n => n < 2 || free > 0.15 && +fs.readFileSync('/proc/meminfo', 'utf8').match(/MemAvailable:\s+(\d+)/)[1] > 5 << 20;
const failed = [], waiting = order.filter(j => !ALONE.has(jobs.get(j).f)), running = new Set(); let used = 0;
while (waiting.length || running.size) {
  const next = waiting.findIndex(j => used + weight(j) <= most);
  if (next >= 0 && room(running.size)) { const [j] = waiting.splice(next, 1); used += weight(j); const p = run(j).then(ok => { running.delete(p); used -= weight(j); if (!ok) failed.push(j); }); running.add(p); await new Promise(r => setTimeout(r, 3000)); }
  else await Promise.race([...running, new Promise(r => setTimeout(r, 5000))]);
}
for (const j of order.filter(j => ALONE.has(jobs.get(j).f))) if (!await run(j)) failed.push(j);
const still = [], alone = [];
for (const j of failed) (await run(j, true) ? alone : still).push(j);
if (wanted.includes('full') && !still.length && clean) keep('passed.json', { commit });
console.log(`${clock()} ${order.length - failed.length} of ${order.length} jobs passed${alone.length ? `; passed only alone: ${alone.join(', ')}` : ''}${still.length ? `; FAILED: ${still.join(', ')}` : ''}`);
process.exitCode = still.length ? 1 : alone.length ? 3 : 0;
