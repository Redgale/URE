// Runs the test suite of GNU Bash in URE: node tests/bash/run.mjs [st|mt] [names…]
// Needs the files in dist/, and what `cargo xtask build` left in target/. Differences go to target/bash-suite/.
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { ROOT, boot, screen, sh, tempFolder, terminal, until } from '../browser/helpers.mjs';

const args = process.argv.slice(2), build = ['st', 'mt'].includes(args[0]) ? args.shift() : 'st';
const ARCHIVE = path.join(ROOT, 'target/downloads/0d5cd86965f869a26cf64f4b71be7b96f90a3ba8b3d74e27e8e9d9d5550f31ba.d/bash-5.3');
// With the official patches, which change some tests as well.
const built = fs.readdirSync(path.join(ROOT, 'target/unix')).map(d => path.join(ROOT, 'target/unix', d)).filter(d => /bash-[0-9a-f]{16}$/.test(d) && fs.existsSync(path.join(d, 'tests'))).sort((a, b) => fs.statSync(b).mtimeMs - fs.statSync(a).mtimeMs)[0];
const out = path.join(ROOT, 'target/bash-suite', build), folder = tempFolder(), at = (...p) => path.join(folder, ...p), home = (...p) => at('home/user', ...p);
const o = await boot({ build, folder, packages: true, viewport: { width: 1500, height: 900 } });
await until(() => fs.existsSync(at('var/state/builtin.json')), 'the built-in packages', 300000);
fs.mkdirSync(at('usr/bin'), { recursive: true });
for (const f of ['recho', 'zecho', 'xcase']) execFileSync(path.join(ROOT, 'target/system/ure-cc'), ['-w', '-std=gnu17', path.join(built, 'support', `${f}.c`), '-o', at('usr/bin', f)]);
fs.cpSync(path.join(built, 'tests'), home('tests'), { recursive: true });
fs.mkdirSync(home('out'));
// Three large files that one test reads.
for (const f of ['y.tab.c', 'config.h.in', 'version.c']) fs.copyFileSync(path.join(ARCHIVE, f), home({ 'config.h.in': 'config.h', 'version.c': 'version.h' }[f] ?? f));
fs.writeFileSync(home('one.sh'), `cd ~/tests; export THIS_SH=/usr/bin/bash TMPDIR=/tmp BUILD_DIR=.. BASH_TSTOUT=/home/user/out/$1 PATH=.:$PATH
unset BASH_ENV ENV COLUMNS LINES
timeout --foreground 300 bash ./run-$1 > ~/out/$1.diff 2>&1 < /dev/null
`);
const all = fs.readdirSync(home('tests')).filter(f => /^run-/.test(f) && !['run-all', 'run-minimal', 'run-gprof'].includes(f)).map(f => f.slice(4)), names = args.length ? args : all, failed = []; let ran = 0;
await terminal(o.page);
// The folder does not keep modes, so what the archive says of them is said again.
const started = fs.readdirSync(home('tests')).filter(f => fs.statSync(path.join(ARCHIVE, 'tests', f), { throwIfNoEntry: false })?.mode & 0o100);
fs.writeFileSync(home('modes.sh'), `cd ~/tests; chmod +x ${started.join(' ')}\n`); await sh(o.page, 'bash modes.sh');
for (const n of names) {
  const start = Date.now(); ran++;
  try { await sh(o.page, `bash one.sh ${n}; sync`, 330000); } catch { console.log(`${n} does not end:\n${await screen(o.page)}`); failed.push(n); break; }
  // Each test removes its output when that is as expected.
  const ok = fs.existsSync(home('out', `${n}.diff`)) && !fs.existsSync(home('out', n));
  if (!ok) failed.push(n);
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${n} (${Date.now() - start} ms)`);
}
fs.rmSync(out, { recursive: true, force: true }); fs.cpSync(home('out'), out, { recursive: true });
console.log(`${ran - failed.length} of ${names.length} passed${failed.length ? `; failed: ${failed.join(' ')}` : ''}${ran < names.length ? `; not run: ${names.length - ran}` : ''}`);
await o.close(); fs.rmSync(folder, { recursive: true, force: true });
