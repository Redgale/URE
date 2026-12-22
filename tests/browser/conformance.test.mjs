// Runs the WASI Preview 1 test suite inside URE, in both builds. Needs `cargo xtask build --testing`.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, before, describe, test } from 'node:test';
import { ROOT, launch } from './helpers.mjs';

/** Tests that fail today, and why. A test listed here that starts passing is reported as a failure, so the list stays true. */
const HARD = 'the browser cannot create hard links in a folder, nor can URE keep two names for one file true (ADR 0037)';
const TIMES = 'browsers report file times in milliseconds, and the test needs nanoseconds';
const EXPECTED = {
  'rust/fd_filestat_set': TIMES, 'rust/path_filestat': TIMES, 'rust/symlink_filestat': TIMES, 'rust/path_link': HARD,
  'rust/symlink_create': 'it wants links to absolute paths refused; programs for Unix need them, and URE checks what a link leads to when it is followed',
  'rust/truncation_rights': 'URE does not track per-directory WASI rights, which later WASI versions removed; it enforces grants instead',
};

const suite = path.join(ROOT, 'tests/conformance/wasi-testsuite');
const tree = d => fs.readdirSync(d, { withFileTypes: true }).flatMap(e => e.isDirectory() ? [{ dir: path.join(d, e.name) }, ...tree(path.join(d, e.name))] : [{ file: path.join(d, e.name) }]);
const cases = ['assemblyscript', 'c', 'rust'].flatMap(lang => fs.readdirSync(path.join(suite, lang)).filter(f => f.endsWith('.wasm')).map(f => ({ lang, name: f.slice(0, -5) })));

for (const build of ['st', 'mt']) describe(`WASI Preview 1, ${build}`, () => {
  let b;
  before(async () => {
    b = await launch({ build, dir: path.join(ROOT, 'target/testing') });
    await b.page.waitForFunction(() => globalThis.ureTest, null, { timeout: 20000 });
    await b.page.evaluate(async () => { globalThis.kit = await ureTest(undefined); });
  });
  after(() => b?.close());
  for (const { lang, name } of cases) test(`${lang}/${name}`, { timeout: 30000 }, async () => {
    const base = path.join(suite, lang), spec = fs.existsSync(path.join(base, `${name}.json`)) ? JSON.parse(fs.readFileSync(path.join(base, `${name}.json`), 'utf8')) : {};
    const work = `/tmp/${lang}-${name}`, files = [[`/opt/${lang}/${name}.wasm`, fs.readFileSync(path.join(base, `${name}.wasm`)).toString('base64')]];
    if (spec.root) for (const e of tree(path.join(base, spec.root))) files.push(e.file ? [`${work}/${path.relative(path.join(base, spec.root), e.file)}`, fs.readFileSync(e.file).toString('base64')] : [`${work}/${path.relative(path.join(base, spec.root), e.dir)}/.made`, '']);
    files.push([`${work}/.made`, '']);
    const r = await b.page.evaluate(async ({ files, run }) => {
      for (const [p, d] of files) await kit.write(p, Uint8Array.from(atob(d), c => c.charCodeAt(0)));
      const un = files.filter(f => f[0].endsWith('/.made')).map(f => f[0]);
      if (un.length) await kit.run(JSON.stringify({ argv: ['/system/bin/rm', ...un] }));
      return kit.run(JSON.stringify(run));
    }, { files, run: { argv: [`/opt/${lang}/${name}.wasm`, ...(spec.args ?? [])], env: Object.entries(spec.env ?? {}), cwd: work, preopens: spec.root ? [['/', work]] : [] } });
    const check = () => {
      assert.equal(r.code, spec.exit_code ?? 0, `exit code ${r.code}, ${r.error ?? ''}\n${r.stderr}`);
      if (spec.stdout !== undefined) assert.equal(r.stdout, spec.stdout);
    };
    const reason = EXPECTED[`${lang}/${name}`];
    if (reason) assert.throws(check, undefined, 'listed as an expected failure, but it passes now'); else check();
  });
});
