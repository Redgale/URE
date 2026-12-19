// Runs a part of OpenJDK's own tests (tests/java/tests.json) in URE: node tests/java/run.mjs [st|mt] [paths…]
// Needs dist/java.urepkg, and the source and boot JDK that `cargo xtask packages java` downloaded into target/downloads.
// Each test is compiled here by the boot JDK (the same version), run here as well, and then run by URE's java.
// Like jtreg's `main` action, a test passes when it ends with 0. What they print goes to target/java-suite/.
// WORKERS: how many browsers at once (4). LIMIT: seconds for one test (300). DIST: another folder with the HTML files.
import { execFileSync, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { ROOT, boot, sh, tempFolder, terminal, until } from '../browser/helpers.mjs';

const args = process.argv.slice(2), build = ['st', 'mt'].includes(args[0]) ? args.shift() : 'st', { WORKERS = 4, LIMIT = 300, DIST } = process.env;
const SOURCE = 'b4a28f325bc5f38f87c13489a5825613bba78a0e55ebe4202a993e982c62922e', BOOT = '760f91b22c3efc9bd1b64ff950598231be82928cc807e30691a0e7a2995a62c0';
const list = JSON.parse(fs.readFileSync(path.join(ROOT, 'tests/java/tests.json'), 'utf8')).tests.filter(t => !args.length || args.includes(t.path));
const work = path.join(ROOT, 'target/java-suite'), out = path.join(work, build), src = path.join(work, 'src'), classes = path.join(work, 'classes');
const downloads = path.join(ROOT, 'target/downloads'), boots = path.join(downloads, `${BOOT}.d`);
const jdk = path.join(boots, fs.readdirSync(boots)[0], 'bin');
fs.mkdirSync(out, { recursive: true });

// The tests' directories, from the source archive.
if (!fs.existsSync(src)) {
  fs.mkdirSync(`${src}.part`, { recursive: true });
  // A directory brings those within it, and tar refuses a pattern that nothing is left for.
  const all = [...new Set(list.map(t => path.dirname(t.path)))], dirs = all.filter(d => !all.some(e => d.startsWith(`${e}/`))).map(d => `*/test/jdk/${d}`);
  execFileSync('tar', ['xzf', path.join(downloads, SOURCE), '-C', `${src}.part`, '--strip-components=3', '--wildcards', '--no-wildcards-match-slash', ...dirs]);
  fs.renameSync(`${src}.part`, src);
}
const exports = t => t.exports.flatMap(e => ['--add-exports', `${e}=ALL-UNNAMED`]);
const result = {}, linux = {}, queue = [];
for (const t of list) {
  const to = path.join(classes, t.path.replace(/\.java$/, ''));
  if (!fs.existsSync(path.join(to, `${t.main}.class`))) {
    fs.mkdirSync(to, { recursive: true });
    // Only the test's own file, as jtreg compiles it; one that needs others is left out.
    const c = spawnSync(path.join(jdk, 'javac'), ['-nowarn', '-XDignore.symbol.file', ...exports(t), '-d', to, path.join(src, t.path)], { encoding: 'utf8' });
    if (c.status) { result[t.path] = 'needs other files'; fs.rmSync(to, { recursive: true }); continue; }
  }
  // As with jtreg, a test works in an empty directory of its own, here and in URE.
  const scratch = fs.mkdtempSync(path.join(work, 'scratch-'));
  const r = spawnSync(path.join(jdk, 'java'), [...exports(t), '-cp', to, t.main, ...t.args], { cwd: scratch, encoding: 'utf8', timeout: 300000 });
  fs.rmSync(scratch, { recursive: true, force: true });
  linux[t.path] = r.status === 0;
  queue.push(t);
}

async function worker() {
  let o, folder, used = 0;
  const start = async () => {
    folder = tempFolder(); o = await boot({ build, folder, packages: true, ...(DIST && { dir: path.resolve(DIST) }), viewport: { width: 1200, height: 800 } });
    await terminal(o.page);
    fs.copyFileSync(path.join(ROOT, 'dist/java.urepkg'), path.join(folder, 'home/user/java.urepkg'));
    if (!/^Installed java /m.test(await sh(o.page, 'pkg install java.urepkg && rm java.urepkg', 300000))) throw new Error('java did not install');
    fs.cpSync(classes, path.join(folder, 'home/user/classes'), { recursive: true }); fs.mkdirSync(path.join(folder, 'home/user/out')); used = 0;
  };
  const stop = async () => { await o.close().catch(() => {}); fs.rmSync(folder, { recursive: true, force: true }); };
  await start();
  for (let t; (t = queue.shift());) {
    const name = t.path.replace(/\.java$/, '').replaceAll('/', '.'), at = path.join(folder, 'home/user/out', name), dir = `~/classes/${t.path.replace(/\.java$/, '')}`, time = Date.now(); let ended = true;
    const command = ['java', ...exports(t), '-cp', dir, t.main, ...t.args].join(' ');
    await o.page.keyboard.type(`clear; (mkdir -p ~/scratch/${name} && cd ~/scratch/${name} && timeout --foreground ${LIMIT} ${command}) > out/${name}.part 2>&1 < /dev/null; echo "exit $?" >> out/${name}.part; mv out/${name}.part out/${name}\n`);
    try { await until(() => fs.existsSync(at) && /exit \d+\s*$/.test(fs.readFileSync(at, 'utf8')), name, (+LIMIT + 30) * 1000); } catch { ended = false; }
    const text = fs.readFileSync(fs.existsSync(at) ? at : `${at}.part`, 'utf8'), code = /exit (\d+)\s*$/.exec(text)?.[1];
    result[t.path] = !ended || code === '124' ? 'does not end' : code === '0' ? 'ok' : linux[t.path] ? `exit ${code}` : `exit ${code}, as on Linux`;
    fs.writeFileSync(path.join(out, name), text); console.log(`${result[t.path].padEnd(20)} ${t.path} ${Date.now() - time} ms`);
    if (!ended || ++used > 60) { await stop(); await start(); }
  }
  await stop();
}
await Promise.all(Array.from({ length: Math.min(+WORKERS, queue.length) }, worker));
for (const t of list) if (result[t.path] === 'ok' && !linux[t.path]) result[t.path] = 'ok, fails on Linux';
fs.writeFileSync(path.join(out, 'summary.json'), JSON.stringify(Object.fromEntries(Object.entries(result).sort()), null, 1));
const count = {}; for (const r of Object.values(result)) count[r.replace(/^exit \d+$/, 'fails')] = (count[r.replace(/^exit \d+$/, 'fails')] ?? 0) + 1; console.log(count);
process.exit(0);
