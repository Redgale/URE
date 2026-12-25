// Runs CPython's own tests in URE: node tests/python/run.mjs [st|mt] [names…]
// Needs the files in dist/, and what `cargo xtask build` left in target/. What the tests print goes to target/python-suite/.
// WORKERS: how many browsers at once (4). LIMIT: seconds for one test file (300). DIST: another folder with the HTML files.
import fs from 'node:fs';
import path from 'node:path';
import { ROOT, boot, sh, tempFolder, terminal, until } from '../browser/helpers.mjs';

const args = process.argv.slice(2), build = ['st', 'mt'].includes(args[0]) ? args.shift() : 'st', { WORKERS = 4, LIMIT = 300, DIST } = process.env;
const UNIX = path.join(ROOT, 'target/unix'), made = fs.readdirSync(UNIX).filter(d => /^python-[0-9a-f]{16}$/.test(d)).map(d => path.join(UNIX, d, 'test')).sort((a, b) => fs.statSync(b).mtimeMs - fs.statSync(a).mtimeMs)[0];
const out = path.join(ROOT, 'target/python-suite', build), queue = args.length ? args : fs.readdirSync(made).filter(f => /^test_/.test(f)).map(f => f.replace(/\.py$/, '')).sort(), result = {};
fs.mkdirSync(out, { recursive: true });

async function worker() {
  let o, folder, used = 0;
  const start = async () => {
    folder = tempFolder(); o = await boot({ build, folder, packages: true, ...(DIST && { dir: path.resolve(DIST) }), viewport: { width: 1200, height: 800 } });
    await until(() => fs.existsSync(path.join(folder, 'var/state/builtin.json')), 'the built-in packages', 120000);
    const test = path.join(folder, 'usr/lib/python3.15/test'), support = path.join(test, 'support/__init__.py');
    fs.cpSync(made, test, { recursive: true }); fs.mkdirSync(path.dirname(support), { recursive: true });
    // The programs lie in one place, and only what is changed is a file of its own.
    await terminal(o.page); await sh(o.page, 'cat /usr/lib/python3.15/test/support/__init__.py > support.py; sync', 60000);
    // Its tests expect a WASI without processes, where running out of stack cannot be noticed. Neither is so in URE.
    const before = fs.readFileSync(path.join(folder, 'home/user/support.py'), 'utf8'), after = before.replace('return unittest.skipIf(is_wasi, "Exhausts stack on WASI")', 'return unittest.skipIf(False, "")').replace(/(has_subprocess_support = not \([^]*?is_emscripten\n)    or is_wasi\n/, '$1').replace(/(has_socket_support = not \(\n    is_emscripten\n)    or is_wasi\n/, '$1');
    if (after.length > before.length - 30) throw new Error('test.support has changed');
    fs.writeFileSync(support, after); fs.mkdirSync(path.join(folder, 'home/user/out')); used = 0;
  };
  const stop = async () => { await o.close().catch(() => {}); fs.rmSync(folder, { recursive: true, force: true }); };
  await start();
  for (let n; (n = queue.shift());) {
    const at = path.join(folder, 'home/user/out', n), t = Date.now(); let ended = true;
    await o.page.keyboard.type(`clear; timeout --foreground ${LIMIT} python3 -m test -W ${n} > out/${n}.part 2>&1 < /dev/null; echo "exit $?" >> out/${n}.part; mv out/${n}.part out/${n}\n`);
    try { await until(() => fs.existsSync(at) && /exit \d+\s*$/.test(fs.readFileSync(at, 'utf8')), n, (+LIMIT + 30) * 1000); } catch { ended = false; }
    const text = fs.readFileSync(fs.existsSync(at) ? at : `${at}.part`, 'utf8'), says = /^Result: (.*)/m.exec(text)?.[1];
    result[n] = !ended ? 'does not end' : says === 'SUCCESS' ? (/\d+ tests? OK/.test(text) ? 'ok' : 'skipped') : says ?? /exit \d+\s*$/.exec(text)?.[0].trim();
    fs.writeFileSync(path.join(out, n), text); console.log(`${result[n].padEnd(12)} ${n} ${Date.now() - t} ms`);
    if (!ended || ++used > 40) { await stop(); await start(); }
  }
  await stop();
}
await Promise.all(Array.from({ length: Math.min(+WORKERS, queue.length) }, worker));
fs.writeFileSync(path.join(out, 'summary.json'), JSON.stringify(Object.fromEntries(Object.entries(result).sort()), null, 1));
const count = {}; for (const r of Object.values(result)) count[r] = (count[r] ?? 0) + 1; console.log(count);
process.exit(0);
