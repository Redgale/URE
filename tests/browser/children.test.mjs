// The programs that a script starts, against what GNU Bash 5.3 does on Linux (tests/fixtures/bash/children.txt). URE starts most of them
// without copying the shell (ADR 0060).
import assert from 'node:assert/strict';
import { after, before, describe, test } from 'node:test';
import fs from 'node:fs';
import path from 'node:path';
import { boot, ROOT, screen, sh, tempFolder, terminal, until } from './helpers.mjs';

const from = n => fs.readFileSync(path.join(ROOT, 'tests/fixtures/bash', n));
for (const build of ['st', 'mt']) describe(`Children of scripts, ${build}`, () => {
  let b, folder, home;
  before(async () => { folder = tempFolder(); b = await boot({ build, folder, packages: true }); await terminal(b.page); home = path.join(folder, 'home/user'); fs.writeFileSync(path.join(home, 'children.sh'), from('children.sh')); });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });

  test('programs, pipes, redirections and signals', async () => {
    const said = await sh(b.page, 'bash children.sh > said 2> errors; echo "exit $?"', 60000); assert.match(said, /exit 0/);
    await until(() => fs.existsSync(path.join(home, 'said')) && fs.readFileSync(path.join(home, 'said'), 'utf8').endsWith('end\n'), 'the output');
    assert.equal(fs.readFileSync(path.join(home, 'said'), 'utf8'), from('children.txt').toString());
  });
  test('Ctrl+C ends a script whose child waits', async () => {
    fs.writeFileSync(path.join(home, 'waits.sh'), 'mkfifo p; echo waiting; /bin/cat < p; echo went on\n');
    for (const args of ['', '-x ']) {
      await sh(b.page, 'rm -f p'); await b.page.keyboard.type(`bash ${args}waits.sh\n`); await until(async () => /^waiting$/m.test(await screen(b.page)), 'the script'); await b.page.waitForTimeout(300); await b.page.keyboard.press('Control+c');
      const s = await sh(b.page, 'echo "back $?"'); assert.match(s, /back/); assert.doesNotMatch(s, /went on/);
    }
    assert.doesNotMatch(await sh(b.page, 'ps'), /cat|waits/);
  });
  test('thousands of programs, and memory stays as it is', async () => {
    fs.writeFileSync(path.join(home, 'many.sh'), 'i=0; while [ $i -lt 1000 ]; do /bin/true; /bin/true | /bin/true; i=$((i+1)); [ $((i%500)) = 0 ] && grep VmSize /proc/$$/status; done; echo "did $i"\n');
    const s = await sh(b.page, 'bash many.sh', 120000); assert.match(s, /did 1000/);
    const [half, all] = [...s.matchAll(/VmSize:\s+(\d+)/g)].map(m => +m[1]); if (half) assert.ok(all <= half + 1024, `${half} kB, then ${all} kB`);
  });
});
