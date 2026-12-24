// Runs Ruby's own tests in URE: node tests/ruby/run.mjs [st|mt] [files or folders, as test/ruby or test/test_time.rb…]
// Needs the files in dist/, with ruby.urepkg. Each file also runs with the same Ruby on this computer (made by `cargo xtask packages ruby`, or
// NATIVE=path), so that what differs is URE's. What the tests print goes to target/ruby-suite/.
// WORKERS: how many browsers at once (4). LIMIT: seconds for one test file (240).
import { execFileSync, spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { ROOT, boot, sh, tempFolder, terminal, until } from '../browser/helpers.mjs';

const args = process.argv.slice(2), build = ['st', 'mt'].includes(args[0]) ? args.shift() : 'st', { WORKERS = 4, LIMIT = 240 } = process.env;
const base = path.join(ROOT, 'target/ruby-suite'), out = path.join(base, build), linux = path.join(base, 'linux'), tree = path.join(base, 'tree');
const made = path.join(ROOT, 'target/unix'), native = process.env.NATIVE ?? fs.readdirSync(made).filter(n => n.startsWith('ruby-native-')).map(n => path.join(made, n, 'usr/bin/ruby')).find(p => fs.existsSync(p));
const archive = execFileSync('cargo', ['xtask', 'fixture', 'ruby'], { cwd: ROOT, encoding: 'utf8' }).trim().split('\n').at(-1);
fs.rmSync(tree, { recursive: true, force: true }); for (const d of [tree, out, linux]) fs.mkdirSync(d, { recursive: true });
execFileSync('tar', ['xf', archive, '-C', tree, '--strip-components=1']);
// Left out: what needs Ruby's source beside it or other systems, compilers of machine code, and extensions made only for tests.
const other = /^test\/(-ext-|dtrace|mkmf|mmtk|win32|ruby\/test_(yjit|zjit|rubyvm_mjit|shapes)|rubygems|openssl\/fixtures|test_(extlibs|bundled_gems))/;
const find = p => fs.statSync(path.join(tree, p)).isDirectory() ? fs.readdirSync(path.join(tree, p)).sort().flatMap(n => find(path.join(p, n))) : /(^|\/)test_[^/]*\.rb$/.test(p) ? [p] : [];
const queue = (args.length ? args.flatMap(find) : find('test').filter(f => !other.test(f))), result = {};
const COMMAND = f => ['test/runner.rb', '-v', '--color=never', '--tty=no', f];

/** Each test's name and how it ended (`.`, F, E or S), and the last line's sum. Lines tell which ran, a list at the end which did not pass. */
function judge(text) {
  const tests = new Map([...text.matchAll(/^\[ *\d+\/\d+\] (\S+#test.*?) = [\d.]+ s/gm)].map(m => [m[1], '.']));
  for (const [, how, name] of text.matchAll(/^ +\d+\) (Failure|Error|Timeout|Skipped):\n(\S+#test.*?)(?: \[|:?$)/gm)) tests.set(name, how === 'Skipped' ? 'S' : 'F');
  return { tests, sum: /^\d+ tests.*$/m.exec(text)?.[0] ?? null };
}
const slot = Array.from({ length: 8 }, () => Promise.resolve()); let turn = 0;
/** What this computer's Ruby says, kept for the next time. */
function here(f) {
  const at = path.join(linux, f.replaceAll('/', '_')); if (fs.existsSync(at)) return Promise.resolve(judge(fs.readFileSync(at, 'latin1')));
  const n = turn++ % slot.length; return slot[n] = slot[n].then(() => new Promise(r => {
    const home = fs.mkdtempSync(path.join(base, 'home-')), p = spawn('timeout', ['-k', '5', LIMIT, native, ...COMMAND(f)], { cwd: tree, env: { PATH: `${path.dirname(native)}:/usr/bin:/bin`, HOME: home, LANG: 'C.UTF-8' }, stdio: ['ignore', 'pipe', 'pipe'] }), all = [];
    p.stdout.on('data', d => all.push(d)); p.stderr.on('data', d => all.push(d)); p.on('close', () => { fs.rmSync(home, { recursive: true, force: true }); const b = Buffer.concat(all); fs.writeFileSync(at, b); r(judge(b.toString('latin1'))); });
  }));
}
async function worker() {
  let o, folder, used;
  const start = async () => {
    folder = tempFolder(); o = await boot({ build, folder, packages: true, viewport: { width: 1200, height: 800 } }); used = 0;
    await until(() => fs.existsSync(path.join(folder, 'var/state/builtin.json')), 'the built-in packages', 120000);
    const user = path.join(folder, 'home/user'); fs.copyFileSync(path.join(ROOT, 'dist/ruby.urepkg'), path.join(user, 'ruby.urepkg'));
    await terminal(o.page); await sh(o.page, 'pkg install ruby.urepkg > installed; sync', 240000);
    for (const d of ['test', 'tool', 'lib', 'libexec', 'sample']) fs.cpSync(path.join(tree, d), path.join(user, 'ruby', d), { recursive: true });
    fs.mkdirSync(path.join(user, 'out')); await o.page.waitForTimeout(1500);
  };
  const stop = async () => { await o.close().catch(() => {}); fs.rmSync(folder, { recursive: true, force: true }); };
  await start();
  for (let f; (f = queue.shift());) {
    const name = f.replaceAll('/', '_'), at = path.join(folder, 'home/user/out', name), t = Date.now(), wanted = here(f); let ended = true;
    await o.page.keyboard.type(`clear; cd ~/ruby; timeout -k 5 ${LIMIT} ruby ${COMMAND(f).join(' ')} > ~/out/${name}.part 2>&1 < /dev/null; echo "exit $?" >> ~/out/${name}.part; cd; mv out/${name}.part out/${name}\n`);
    try { await until(() => fs.existsSync(at) && /exit \d+\s*$/.test(fs.readFileSync(at, 'latin1')), f, (+LIMIT + 60) * 1000); } catch { ended = false; }
    const from = [at, `${at}.part`].find(p => fs.existsSync(p)), text = from ? fs.readFileSync(from, 'latin1') : '', r = judge(text), w = await wanted; fs.writeFileSync(path.join(out, name), text, 'latin1');
    const passed = [...w.tests].filter(([, s]) => s === '.').map(([n]) => n), not = passed.filter(n => r.tests.get(n) !== '.'), skipped = not.filter(n => r.tests.get(n) === 'S');
    result[f] = { here: w.tests.size, passed: passed.length, same: passed.length - not.length, skipped: skipped.length, not: not.filter(n => !skipped.includes(n)), sum: r.sum };
    const x = result[f]; x.alone = w.tests.size ? [] : [...r.tests].filter(([, s]) => s === 'F').map(([n]) => n); // This computer's Ruby has no OpenSSL.
    console.log(`${(r.sum ? x.not.length || x.alone.length ? 'differs' : 'ok' : 'did not end').padEnd(12)} ${f} ${x.same} of ${x.passed}${x.skipped ? `, ${x.skipped} skipped` : ''}${x.not.length ? `; not: ${x.not.slice(0, 8).join(' ')}${x.not.length > 8 ? ' …' : ''}` : ''}${w.tests.size ? '' : `, only here: ${r.tests.size}${x.alone.length ? `, not: ${x.alone.slice(0, 8).join(' ')}` : ''}`} ${Date.now() - t} ms`);
    if (!ended || ++used > 60) { await stop(); await start(); }
  }
  await stop();
}
await Promise.all(Array.from({ length: Math.min(+WORKERS, queue.length) }, worker));
fs.writeFileSync(path.join(out, 'summary.json'), JSON.stringify(Object.fromEntries(Object.entries(result).sort()), null, 1));
const all = Object.values(result), total = k => all.reduce((n, r) => n + (r[k].length ?? r[k]), 0);
console.log(`${all.length} files; of ${total('passed')} tests that pass on this computer, ${total('same')} pass, ${total('skipped')} are skipped, ${total('not')} do not pass; ${all.filter(r => !r.sum).length} files did not end`);
process.exit(0);
