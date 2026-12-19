// jEdit inside URE. Needs `cargo xtask packages java` and `cargo xtask packages jedit`; skipped without those optional packages.
// jEdit is the release that its project publishes, run unchanged by URE's Java.
import assert from 'node:assert/strict';
import { after, afterEach, before, describe, test } from 'node:test';
import fs from 'node:fs';
import path from 'node:path';
import { BUILDS, ROOT, app, boot, sh, tempFolder, terminal, until } from './helpers.mjs';

const have = ['java', 'jedit'].every(p => fs.existsSync(path.join(ROOT, `dist/${p}.urepkg`)));

for (const build of Object.keys(BUILDS)) describe(`jEdit, ${build}`, { timeout: 1800000, skip: have ? false : 'dist/java.urepkg or dist/jedit.urepkg was not built' }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p);
  const named = t => b.page.locator('.window[data-app=program]', { hasText: t });
  before(async () => {
    folder = tempFolder(); b = await boot({ build, folder, packages: true, viewport: { width: 1400, height: 900 } }); await terminal(b.page);
    for (const p of ['java', 'jedit']) { fs.copyFileSync(path.join(ROOT, `dist/${p}.urepkg`), user(`${p}.urepkg`)); assert.match(await sh(b.page, `pkg install ${p}.urepkg`, 300000), new RegExp(`^Installed ${p} `, 'm')); }
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('the programs menu has jEdit, which opens its view and, the first time, its help', async () => {
    const t0 = Date.now();
    await app(b.page, 'jEdit');
    await named('jEdit - Untitled-1').waitFor({ timeout: 400000 });
    await named('jEdit Help').waitFor({ timeout: 120000 });
    console.log(`jEdit's view after ${Math.round((Date.now() - t0) / 1000)} s`);
    // Its settings go to the user's folder, as on Linux.
    await until(() => fs.existsSync(user('.jedit/activity.log')), 'jEdit\'s settings in ~/.jedit', 30000);
  });
});
