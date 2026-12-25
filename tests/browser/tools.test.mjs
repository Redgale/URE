// GNU's tools (ADR 0061): about 250 calls must print the same in URE as those of this computer.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { after, before, describe, test } from 'node:test';
import { ROOT, boot, sh, tempFolder, terminal } from './helpers.mjs';

const SCRIPT = path.join(ROOT, 'tests/fixtures/tools.sh');
function reference() {
  const dir = tempFolder();
  try { const r = spawnSync('/bin/bash', [SCRIPT], { cwd: dir, env: { PATH: '/usr/bin', HOME: '/home/user', LC_ALL: 'C.UTF-8' }, encoding: 'latin1' }); return `${r.stdout}code ${r.status}\n`; } finally { fs.rmSync(dir, { recursive: true, force: true }); }
}
for (const build of ['st', 'mt']) describe(`tools, ${build}`, { timeout: 180000 }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p);
  before(async () => { folder = tempFolder(); b = await boot({ build, folder, packages: true, viewport: { width: 1200, height: 800 } }); await terminal(b.page); });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });

  test("GNU's tools, xz and bzip2 do the same as on Linux", async () => {
    fs.mkdirSync(user('work')); fs.copyFileSync(SCRIPT, user('tools.sh'));
    fs.writeFileSync(user('all.sh'), 'cd work\nbash ../tools.sh > ../said 2> ../err\necho "code $?" >> ../said\nsync\n');
    assert.equal(await sh(b.page, 'bash all.sh; echo ran', 100000), 'ran');
    assert.equal(fs.readFileSync(user('said'), 'latin1'), reference(), fs.readFileSync(user('err'), 'utf8'));
  });
  test("they are GNU's, and what goes by another name works", async () => {
    fs.writeFileSync(user('names.sh'), `for p in ls grep sed awk find diff tar gzip patch; do $p --version | head -n 1 | grep -o 'GNU [a-zA-Z]*\\|gzip'; done
echo packed > p; for z in 'gzip gunzip zcat gz' 'bzip2 bunzip2 bzcat bz2' 'xz unxz xzcat xz' 'lzma unlzma lzcat lzma'; do set -- $z; $1 p; $3 p.$4; $2 p.$4; done; cat p\n`);
    assert.equal(await sh(b.page, 'bash names.sh', 30000), ['coreutils', 'grep', 'sed', 'Awk', 'findutils', 'diffutils', 'tar'].map(n => `GNU ${n}\n`).join('') + 'gzip\nGNU patch' + '\npacked'.repeat(5));
  });
});
