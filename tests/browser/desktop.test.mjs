// The whole system as a user meets it: the released files, real Chrome, and a real folder on disk. Needs `cargo xtask build`.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { app, boot, choose, file, screen, sh, tempFolder, terminal, until, win } from './helpers.mjs';

for (const build of ['st', 'mt']) describe(`desktop, ${build}`, { timeout: 180000 }, () => {
  let b, folder;
  const disk = (...p) => path.join(folder, ...p), read = (...p) => fs.readFileSync(disk(...p), 'utf8');
  before(async () => { folder = tempFolder(); b = await boot({ build, folder }); await terminal(b.page); });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('a new folder gets the documented layout', async () => {
    for (const d of ['.ure', 'system/bin', 'usr', 'apps', 'opt', 'tmp', 'var', 'home/user/Projects']) assert.ok(fs.statSync(disk(d)).isDirectory(), d);
    assert.equal(JSON.parse(read('.ure/install.json')).complete, true);
    // The system's own files come from the page, and are none of the folder (ADR 0062).
    assert.equal(await sh(b.page, 'head -c 4 /system/bin/ls; test -s /system/share/licenses/THIRD_PARTY.txt; echo $?'), '#!ur0'); assert.ok(!fs.existsSync(disk('system/bin/ls')));
  });
  test('programs read files, write files and pipe into each other', async () => {
    assert.equal(await sh(b.page, 'seq 1 100 > n.txt; sort -rn n.txt | head -n 2; wc -l < n.txt'), '100\n99\n100');
    await until(() => fs.existsSync(disk('home/user/n.txt')) && read('home/user/n.txt').endsWith('100\n'), 'the file on disk');
  });
  test('standard error and exit codes arrive separately from output', async () => {
    assert.equal(await sh(b.page, 'cat /nope > out.txt; echo "code $?"; wc -c < out.txt'), 'cat: /nope: No such file or directory\ncode 1\n0');
  });
  test('standard input comes from the keyboard until Ctrl-D', async () => {
    const { page } = b;
    await page.keyboard.type('clear\n'); await page.keyboard.type('cat > typed.txt\n');
    await page.waitForTimeout(400); await page.keyboard.type('first\nsecond\n'); await page.keyboard.press('Control+d');
    await until(() => fs.existsSync(disk('home/user/typed.txt')) && read('home/user/typed.txt') === 'first\nsecond\n', 'typed text on disk');
  });
  test('Ctrl-C ends an endless flood of output, and the desktop stays usable meanwhile', async () => {
    const { page } = b;
    await page.keyboard.type('clear\n'); await page.keyboard.type('yes flood\n');
    await until(async () => (await screen(page)).includes('flood\nflood'), 'output');
    const t = Date.now(); await app(page, 'Settings'); await win(page, 'settings').locator('.close').click(); const took = Date.now() - t;
    await win(page, 'terminal').locator('.term').click(); await page.keyboard.press('Control+c');
    await until(async () => /\$\s*$/.test((await screen(page)).trimEnd()), 'the prompt');
    assert.equal(await sh(page, 'echo alive'), 'alive');
    // Only now: the output has to end before the next test in any case.
    assert.ok(took < 1500, `opening and closing a window took ${took} ms`);
  });
  test('the system monitor shows running programs and stops them', async () => {
    const { page } = b;
    await page.keyboard.type('clear\n'); await page.keyboard.type('sleep 500\n');
    await app(page, 'System Monitor');
    const row = win(page, 'monitor').locator('tr:has-text("sleep 500")');
    await row.waitFor(); assert.match(await row.innerText(), /running/);
    await row.click(); await win(page, 'monitor').locator('button:has-text("Force stop")').click();
    await until(async () => (await row.count()) === 0 || /KILL/.test(await row.innerText()), 'the process to stop');
    await win(page, 'monitor').locator('.close').click();
    await until(async () => /\$\s*$/.test((await screen(page)).trimEnd()), 'the prompt');
  });
  test('programs open terminals with xterm, which ends when the window is closed', async () => {
    const { page } = b, at = f => disk('home/user', f), seen = async (f, what) => { await until(() => fs.existsSync(at(f)) && fs.readFileSync(at(f), 'utf8') === what, () => `${f} with ${what}`); }, all = page.locator('.window[data-app=terminal]'), before = await all.count();
    fs.writeFileSync(at('x.sh'), 'xterm -T Asks -e "read a; echo \\$a \\$TERM > ~/x1"; echo "over $?" > ~/x2\nx-terminal-emulator -hold -title Held -e false; echo "over $?" > ~/x3\n');
    // Not through `sh`, which looks at the terminal in front.
    await page.keyboard.type('cd; sh x.sh &\n'); const w = page.locator('.window[aria-label="Asks"]'); await w.locator('.term-input').waitFor({ state: 'attached' }); assert.equal(fs.existsSync(at('x2')), false, 'it waits');
    await w.locator('.term-input').focus(); await page.keyboard.type('yes\n'); await seen('x2', 'over 0\n'); await seen('x1', 'yes xterm-256color\n');
    const h = page.locator('.window[aria-label="Held"]'); await h.getByText('ended with code 1').waitFor(); await h.locator('.term-input').focus(); await page.keyboard.press('Enter'); await seen('x3', 'over 0\n'); assert.equal(await all.count(), before, 'the windows are closed');
    // The shell tells at a prompt that the script is over. Not in the middle of what comes next.
    await until(async () => { if (/done +sh x\.sh/.test(await screen(page))) return true; await page.keyboard.press('Enter'); await page.waitForTimeout(300); return false; }, 'the shell to say so');
  });
  test('programs cannot change the system or reach outside their grants', async () => {
    assert.match(await sh(b.page, 'echo x > /system/bin/ls'), /[Pp]ermission denied/);
    assert.match(await sh(b.page, 'rm /.ure/install.json'), /[Pp]ermission denied/);
    assert.match(await sh(b.page, 'confine /home/user/Projects -- cat /home/user/n.txt'), /denied|not permitted|No such file|apabilities/i);
    assert.match(await sh(b.page, 'cat /system/bin/ls'), /ure-applet/); assert.ok(fs.existsSync(disk('.ure/install.json')));
    // The folder's parent does not exist as far as programs can tell.
    assert.equal(await sh(b.page, 'ls ../../../../../../ | sort | head -n 2'), 'apps\netc');
  });
  test('what another program changes in the folder shows at once, however often URE has looked', async () => {
    const { page } = b;
    const at = (...n) => disk(path.join('home/user/shared', ...n)), look = 'for f in a b new sub/deep sub2/deep; do [ -e shared/$f ] && echo "$f: $(cat shared/$f 2>/dev/null)" || echo "$f -"; done; ls shared | tr "\\n" " "; echo';
    fs.mkdirSync(at('sub'), { recursive: true }); fs.writeFileSync(at('a'), 'one'); fs.writeFileSync(at('b'), 'two'); fs.writeFileSync(at('sub/deep'), 'three');
    fs.writeFileSync(disk('home/user/look.sh'), look); const seen = () => sh(page, 'sh look.sh');
    // Chrome begins to tell of changes once URE has been quiet for about two seconds after it starts (ADR 0002). Until then URE
    // asks again after a second, so that one right answer says little, but not five in a row, which take longer.
    await page.waitForTimeout(4000);
    let right = 0; await until(async () => {
      const name = `probe${Date.now()}`; await sh(page, `ls shared; cat shared/${name} 2>/dev/null; echo`); fs.writeFileSync(at(name), 'told');
      const told = await sh(page, `cat shared/${name} 2>/dev/null; echo`) === 'told'; fs.rmSync(at(name)); right = told ? right + 1 : 0; return right === 5;
    }, 'Chrome to tell of changes', 30000);
    for (let i = 0; i < 3; i++) assert.equal(await seen(), 'a: one\nb: two\nnew -\nsub/deep: three\nsub2/deep -\na b sub ');
    fs.writeFileSync(at('a'), 'uno'); fs.rmSync(at('b')); fs.writeFileSync(at('new'), 'here'); fs.renameSync(at('sub'), at('sub2'));
    assert.equal(await seen(), 'a: uno\nb -\nnew: here\nsub/deep -\nsub2/deep: three\na new sub2 ');
    fs.writeFileSync(at('sub2/deep'), 'four'); fs.rmSync(at('a')); fs.mkdirSync(at('a')); fs.mkdirSync(at('sub')); fs.writeFileSync(at('sub/deep'), 'five');
    assert.equal(await seen(), 'a: \nb -\nnew: here\nsub/deep: five\nsub2/deep: four\na new sub sub2 ');
    // URE's own changes and others' in turn.
    assert.equal(await sh(page, 'echo mine > shared/b; rm shared/new; cat shared/b; ls shared | tr "\\n" " "; echo'), 'mine\na b sub sub2 '); await until(() => fs.existsSync(at('b')) && fs.readFileSync(at('b'), 'utf8') === 'mine\n', 'b on disk');
    fs.writeFileSync(at('b'), 'theirs'); fs.writeFileSync(at('new'), 'again'); assert.match(await seen(), /^a: .*\nb: theirs\nnew: again\n/); fs.rmSync(at(), { recursive: true }); assert.equal(await sh(page, 'ls shared 2>/dev/null; echo $?'), '2');
  });
  test('files changed outside are seen by programs and by Files', async () => {
    const { page } = b;
    fs.writeFileSync(disk('home/user/outside.txt'), 'from outside');
    assert.equal(await sh(page, 'cat outside.txt; echo'), 'from outside');
    await app(page, 'Files'); await file(page, 'outside.txt').waitFor();
    fs.rmSync(disk('home/user/outside.txt'));
    await until(async () => (await file(page, 'outside.txt').count()) === 0, 'the file to disappear');
  });
  test('Files creates, renames and deletes, and the editor saves to disk', async () => {
    const { page } = b, f = win(page, 'files'), dialog = page.locator('dialog');
    await f.locator('.view').click({ button: 'right', position: { x: 300, y: 330 } }); await choose(page, null, 'Create new', 'Text file…'); await dialog.locator('input').fill('note.txt'); await dialog.locator('.primary').click();
    await file(page, 'note.txt').dblclick();
    await win(page, 'editor').locator('textarea').fill('Grüße ✓\n'); await page.keyboard.press('Control+s');
    await until(() => fs.existsSync(disk('home/user/note.txt')) && read('home/user/note.txt') === 'Grüße ✓\n', 'the note on disk');
    fs.writeFileSync(disk('home/user/note.txt'), 'changed elsewhere'); fs.utimesSync(disk('home/user/note.txt'), new Date(), new Date(Date.now() + 5000));
    await win(page, 'editor').locator('textarea').fill('mine'); await page.keyboard.press('Control+s');
    await dialog.locator('h2:has-text("Overwrite?")').waitFor(); await dialog.locator('button:has-text("Cancel")').click();
    assert.equal(read('home/user/note.txt'), 'changed elsewhere');
    await win(page, 'editor').locator('.close').click(); await dialog.locator('button:has-text("Discard")').click();
    await file(page, 'note.txt').click(); await page.keyboard.press('F2'); await f.locator('input.rename').fill('renamed.txt'); await page.keyboard.press('Enter');
    await until(() => fs.existsSync(disk('home/user/renamed.txt')) && !fs.existsSync(disk('home/user/note.txt')), 'the rename on disk');
    fs.mkdirSync(disk('home/user/old/deep'), { recursive: true }); fs.writeFileSync(disk('home/user/old/deep/x'), 'x');
    await file(page, 'old').click(); await page.keyboard.press('Shift+Delete'); await dialog.locator('button.primary').click();
    await until(() => !fs.existsSync(disk('home/user/old')), 'the folder to be deleted from disk');
    await f.locator('.close').click();
  });
  test('windows move, snap, maximize, resize and minimize', async () => {
    const { page } = b, w = win(page, 'terminal'), box = () => w.boundingBox(), drag = async (x1, y1, x2, y2) => { await page.mouse.move(x1, y1); await page.mouse.down(); await page.mouse.move((x1 + x2) / 2, (y1 + y2) / 2); await page.mouse.move(x2, y2); await page.mouse.up(); };
    let a = await box(); await drag(a.x + 200, a.y + 15, a.x + 260, a.y + 55); let c = await box();
    assert.deepEqual([Math.round(c.x - a.x), Math.round(c.y - a.y)], [60, 40]);
    await page.waitForTimeout(50); assert.equal(await sh(page, 'echo still typing'), 'still typing');
    await drag(c.x + c.width - 6, c.y + c.height - 6, c.x + c.width + 44, c.y + c.height + 24); a = await box();
    assert.deepEqual([Math.round(a.width - c.width), Math.round(a.height - c.height)], [50, 30]);
    await drag(a.x + 200, a.y + 15, 2, 300); c = await box(); assert.deepEqual([c.x, c.width], [0, 640], 'snapped left');
    await page.keyboard.press('Alt+Shift+ArrowUp'); c = await box(); assert.deepEqual([c.x, c.y, c.width], [0, 0, 1280]);
    await page.keyboard.press('Alt+Shift+ArrowUp'); c = await box(); assert.equal(c.width, a.width);
    await page.keyboard.press('Alt+Shift+ArrowDown'); assert.equal(await w.isVisible(), false);
    await page.click('.task:has-text("Terminal")'); assert.equal(await w.isVisible(), true);
    await page.waitForTimeout(50); assert.equal(await sh(page, 'echo focus is back'), 'focus is back');
  });
  test('clicking a field in a background window puts the keyboard there', async () => {
    const { page } = b; await app(page, 'Files'); await win(page, 'terminal').locator('.titlebar').click(); await page.waitForTimeout(50);
    await win(page, 'files').locator('.crumbs').click({ position: { x: 300, y: 15 } }); await page.waitForTimeout(50);
    assert.equal(await page.evaluate(() => document.activeElement.className), 'address');
    await page.keyboard.press('Control+a'); await page.keyboard.type('/system/bin\n'); await file(page, 'b2sum').waitFor();
    await win(page, 'files').locator('.close').click(); assert.equal(await sh(page, 'echo typed at once'), 'typed at once');
  });
  test('a write-protected folder is reported, and nothing is lost once it works again', async () => {
    const { page } = b, dir = disk('home/user/locked');
    fs.mkdirSync(dir); fs.writeFileSync(path.join(dir, 'keep.txt'), 'old\n'); fs.chmodSync(path.join(dir, 'keep.txt'), 0o444); fs.chmodSync(dir, 0o555);
    await sh(page, 'echo new > locked/keep.txt');
    await page.locator('.banner:has-text("cannot be saved")').waitFor();
    assert.equal(fs.readFileSync(path.join(dir, 'keep.txt'), 'utf8'), 'old\n');
    fs.chmodSync(dir, 0o755); fs.chmodSync(path.join(dir, 'keep.txt'), 0o644);
    await page.click('.banner button');
    await until(() => fs.readFileSync(path.join(dir, 'keep.txt'), 'utf8') === 'new\n', 'the change on disk');
    await page.locator('.banner').waitFor({ state: 'hidden' });
  });
  test('a second tab cannot open the same folder', async () => {
    const p = await b.context.newPage(); await p.goto(b.url);
    await p.locator('.boot-status:has-text("already open in another tab")').waitFor(); await p.close();
  });
  test('reloading reopens the same folder with its files and window places', async () => {
    const { page } = b, was = await win(page, 'terminal').boundingBox();
    await page.waitForTimeout(700);
    await page.reload(); await page.waitForSelector('.taskbar'); await terminal(page);
    assert.equal(await sh(page, 'cat typed.txt'), 'first\nsecond');
    assert.equal((await win(page, 'terminal').boundingBox()).width, was.width);
  });
});

describe('a browser that dies with unsaved changes', { timeout: 60000 }, () => {
  for (const build of ['st', 'mt']) test(build, async () => {
    const folder = tempFolder(), profile = tempFolder(); let b = await boot({ build, folder, profile });
    try {
      await terminal(b.page);
      // Holds the write back as a slow or disconnected disk would, so the crash certainly comes first.
      fs.writeFileSync(path.join(folder, 'home/user/work.txt'), 'before\n'); fs.chmodSync(path.join(folder, 'home/user'), 0o555); fs.chmodSync(path.join(folder, 'home/user/work.txt'), 0o444);
      assert.equal(await sh(b.page, 'echo precious > work.txt; cat work.txt'), 'precious'); await b.page.locator('.banner').waitFor({ timeout: 20000 });
      const pid = Number(fs.readlinkSync(path.join(profile, 'SingletonLock')).split('-').at(-1)); process.kill(pid, 'SIGKILL');
      await b.close().catch(() => {});
      fs.chmodSync(path.join(folder, 'home/user'), 0o755); fs.chmodSync(path.join(folder, 'home/user/work.txt'), 0o644);
      for (const f of ['SingletonLock', 'SingletonSocket', 'SingletonCookie']) fs.rmSync(path.join(profile, f), { force: true });
      assert.equal(fs.readFileSync(path.join(folder, 'home/user/work.txt'), 'utf8'), 'before\n');
      // The journal belongs to the address, so it has to stay the same.
      b = await boot({ build, folder, profile, port: b.server && Number(new URL(b.server.origin).port) });
      await b.page.locator('.toast:has-text("Restored: /home/user/work.txt")').waitFor();
      await until(() => fs.readFileSync(path.join(folder, 'home/user/work.txt'), 'utf8') === 'precious\n', 'the restored file');
    } finally { await b.close().catch(() => {}); fs.chmodSync(path.join(folder, 'home/user'), 0o755); fs.rmSync(folder, { recursive: true, force: true }); fs.rmSync(profile, { recursive: true, force: true }); }
  });
});
