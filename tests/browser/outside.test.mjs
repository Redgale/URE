// What other programs of the computer change in the folder, URE sees soon, also while the browser is late in telling.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { BUILDS, boot, sh, tempFolder, terminal } from './helpers.mjs';

for (const build of Object.keys(BUILDS)) describe(`changes from outside, ${build}`, { timeout: 240000 }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p);
  before(async () => { folder = tempFolder(); b = await boot({ build, folder }); await terminal(b.page); });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));
  const seen = async (command, want, ms) => { const t = Date.now(); let last; do { last = await sh(b.page, command, 60000); if (last === want) return; await b.page.waitForTimeout(100); } while (Date.now() - t < ms); assert.equal(last, want, `after ${ms} ms`); };

  test('files that appear, change and go', async () => {
    fs.mkdirSync(user('look')); await seen('ls look | wc -l', '0', 5000); fs.writeFileSync(user('look/a'), 'one\n'); await seen('cat look/a', 'one', 5000);
    fs.writeFileSync(user('look/a'), 'two two\n'); await seen('cat look/a', 'two two', 5000); fs.rmSync(user('look/a')); await seen('ls look | wc -l', '0', 5000);
  });
  test('a file deleted as soon as it is saved stays deleted', async () => {
    // Looks without a pause, so that it is deleted right after it appears.
    let back = 0, met = 0;
    for (let i = 0; i < 40; i++) {
      const f = user(`gone${i}`); await b.page.keyboard.type(`echo ${i} > gone${i}; sync\n`);
      for (const end = Date.now() + 30000; Date.now() < end;) { let size = 0; try { size = fs.statSync(f).size; } catch {} if (size) { fs.rmSync(f); met++; break; } if (Date.now() % 20 === 0) await new Promise(ok => setImmediate(ok)); }
      await b.page.waitForTimeout(150);
    }
    await b.page.waitForTimeout(3000); for (let i = 0; i < 40; i++) if (fs.existsSync(user(`gone${i}`))) back++;
    assert.deepEqual({ met, back }, { met: 40, back: 0 }); assert.equal(await sh(b.page, 'echo gone*'), 'gone*');
  });
  test('also after many new folders beside a large tree', async () => {
    // For each of these, Chrome looks through all of `big` again, which takes it over half a minute.
    for (let i = 0; i < 4000; i++) fs.mkdirSync(user('big', `d${i % 40}`, `e${i}`), { recursive: true });
    await b.page.waitForTimeout(5000); await seen('ls look | wc -l; ls big | wc -l', '0\n40', 40000);
    for (let i = 0; i < 500; i++) fs.mkdirSync(user('big', `new${i}`));
    fs.writeFileSync(user('look/late'), 'x\n'); await seen('ls look', 'late', 8000);
  });
});
