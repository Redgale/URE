// Bash as the terminal's shell, and the tools that come with it.
import assert from 'node:assert/strict';
import { after, before, describe, test } from 'node:test';
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { boot, file, files, ROOT, screen, sh, tempFolder, terminal, until, win } from './helpers.mjs';

const D = '$', SCRIPT = String.raw`#!/bin/bash
# What small scripts are made of.
set -eo pipefail
declare -A count
while read -r word; do (( ++count[$word] )); done < <(printf '%s\n' pear fig pear plum pear fig)
for w in "${D}{!count[@]}"; do echo "$w ${D}{count[$w]}"; done | sort -k2 -nr
[[ "2026-12-16" =~ ^([0-9]+)-([0-9]+) ]] && echo "${D}{BASH_REMATCH[2]}/${D}{BASH_REMATCH[1]}"
cat <<END | sed 's/b/B/g' | tr -d '\n'; echo
a ${D}((6 * 7)) {b,c}
END
echo {1..3}{a,b}; x=file.tar.gz; echo "${D}{x%%.*} ${D}{x#*.} ${D}{x^^}"
trap 'echo "left with $?"' EXIT
f() { local n=$1; (( n < 2 )) && { echo 1; return; }; echo $(( n * $(f $((n - 1))) )); }; f 5
( exit 3 ) || echo "subshell $?"
sleep 0.2 & wait $!; echo waited
exit 4
`;
for (const build of ['st', 'mt']) describe(`Bash (${build})`, () => {
  let o, page, folder;
  const at = async (re, what, ms) => until(async () => re.test(await screen(page)), async () => `${what}:\n${await screen(page)}`, ms);
  const type = s => page.keyboard.type(s), press = k => page.keyboard.press(k), home = f => path.join(folder, 'home/user', f);
  before(async () => { folder = tempFolder(); o = await boot({ build, folder, packages: true }); page = o.page; await until(() => fs.existsSync(path.join(folder, 'usr/bin/awk')), 'the packages', 60000); await terminal(page); });
  after(() => o?.close());

  test('the terminal runs it', async () => assert.equal(await sh(page, 'echo $BASH_VERSION $- $0; type -t shopt'), '5.3.20(1)-release himBHs bash\nbuiltin'));
  test('scripts', async () => { fs.writeFileSync(home('s.sh'), SCRIPT); assert.equal(await sh(page, './s.sh; echo $?'), ['pear 3', 'fig 2', 'plum 1', '12/2026', 'a 42 {B,c}', '1a 1b 2a 2b 3a 3b', 'file tar.gz FILE.TAR.GZ', '120', 'subshell 3', 'waited', 'left with 4', '4'].join('\n')); });
  test('/bin/sh is Bash too', async () => assert.equal(await sh(page, `/bin/sh -c 'echo $0 $BASH_VERSION; shopt -qo posix && echo posix'`), '/bin/sh 5.3.20(1)-release\nposix'));
  test('text tools', async () => {
    fs.mkdirSync(home('t/d'), { recursive: true }); fs.writeFileSync(home('t/a.txt'), 'one 1\ntwo 2\nthree 3\n'); fs.writeFileSync(home('t/d/b.txt'), 'one 1\ntwo 22\nthree 3\n');
    assert.equal(await sh(page, `cd t; grep -rl two . | sort; awk '{ s += $2 } END { print s }' a.txt`), './a.txt\n./d/b.txt\n6'); assert.equal(await sh(page, `sed -n '2,$s/t/T/p' a.txt`), 'Two 2\nThree 3');
    assert.equal(await sh(page, 'diff a.txt d/b.txt | tail -n +3'), '@@ -1,3 +1,3 @@\n one 1\n-two 2\n+two 22\n three 3');
    assert.equal(await sh(page, "find . -name '*.txt' | sort | xargs wc -l"), ' 3 ./a.txt\n 3 ./d/b.txt\n 6 total');
    assert.equal(await sh(page, 'tar czf x.tgz a.txt d; tar tvzf x.tgz | awk "{ print \\$1, \\$NF }" | sort -k2'), '-rw-r--r-- a.txt\ndrwxr-xr-x d/\n-rw-r--r-- d/b.txt');
  });
  test('editing a line, history and completion', async () => {
    await sh(page, 'cd; echo first'); await type('echo lat'); await press('ArrowLeft'); await type('s'); await press('End'); await type('er\n'); await at(/^last?er|^laster/m, 'edited');
    await sh(page, 'true'); for (let i = 0; i < 5; i++) await press('ArrowUp'); await press('Control+u'); await type('cat t/a.t'); await press('Tab'); await type('| head -1\n'); await at(/^one 1$/m, 'completed');
    await press('Control+r'); await type('first'); await at(/reverse-i-search/, 'searches'); await press('Enter'); await at(/^first$/m, 'found');
  });
  test('Ctrl-C at the prompt, in a program and in a loop', async () => {
    await sh(page, 'true'); await type('abc'); await press('Control+c'); await type('echo $?\n'); await at(/^130$/m, 'a new line');
    await sh(page, 'true'); await type('sleep 60\n'); await at(/sleep 60/, 'typed'); await page.waitForTimeout(200); await press('Control+c'); await type('echo "<$?>"\n'); await at(/^<130>$/m, 'sleep ended');
    await sh(page, 'true'); await type('while :; do :; done\n'); await page.waitForTimeout(300); await press('Control+c'); await type('echo "[$?]"\n'); await at(/^\[130\]$/m, 'the loop ended');
  });
  test('Ctrl-Z, jobs, bg and fg', async () => {
    await sh(page, 'true'); await type('sleep 3\n'); await page.waitForTimeout(300); await press('Control+z'); await at(/\[1\]\+\s+Stopped\s+sleep 3/, 'stopped');
    assert.match(await sh(page, 'jobs; bg'), /Stopped\s+sleep 3\n\[1\]\+ sleep 3 &/); await type('fg\n'); await at(/^sleep 3\n[^\n]*\$\s*$/m, 'it ends by itself', 8000);
    assert.equal(await sh(page, 'jobs; echo none'), 'none');
  });
  test('what only the small shell had', async () => {
    assert.match(await sh(page, 'ps'), /COMMAND[^]*bash/); assert.match(await sh(page, 'sleep 9 & kill %1; wait; echo ok'), /ok$/);
    assert.match(await sh(page, 'confine --rw /tmp ls /home/user; echo $?'), /ermission denied|not allowed|Capabilities/);
  });
  test('symbolic links and copies are as on Linux', async () => {
    const script = path.join(ROOT, 'tests/fixtures/links.sh'), dir = tempFolder(); fs.mkdirSync(path.join(dir, 'w')); fs.mkdirSync(home('links/w'), { recursive: true }); fs.copyFileSync(script, home('links.sh'));
    let want; try { want = execFileSync('bash', [script], { cwd: path.join(dir, 'w'), encoding: 'utf8', env: { ...process.env, LC_ALL: 'C' } }); } finally { fs.rmSync(dir, { recursive: true, force: true }); }
    assert.equal(await sh(page, 'cd ~/links/w; bash ~/links.sh > ~/links.log; cd; sync; echo ran', 60000), 'ran'); assert.equal(fs.readFileSync(home('links.log'), 'utf8'), want);
  });
  test('modes, umask and named pipes are as on Linux', async () => {
    const script = path.join(ROOT, 'tests/fixtures/modes.sh'), dir = tempFolder(); fs.mkdirSync(path.join(dir, 'w')); fs.mkdirSync(home('modes/w'), { recursive: true }); fs.copyFileSync(script, home('modes.sh'));
    let want; try { want = execFileSync('bash', [script], { cwd: path.join(dir, 'w'), encoding: 'utf8', env: { ...process.env, LC_ALL: 'C' } }); } finally { fs.rmSync(dir, { recursive: true, force: true }); }
    assert.equal(await sh(page, 'cd ~/modes/w; bash ~/modes.sh > ~/modes.log; cd; sync; echo ran', 60000), 'ran'); assert.equal(fs.readFileSync(home('modes.log'), 'utf8'), want);
  });
  test('hard links and times are as on Linux', async () => {
    const script = path.join(ROOT, 'tests/fixtures/hardlinks.sh'), dir = tempFolder(); fs.mkdirSync(path.join(dir, 'w')); fs.mkdirSync(home('hardlinks/w'), { recursive: true }); fs.copyFileSync(script, home('hardlinks.sh'));
    let want; try { want = execFileSync('bash', [script], { cwd: path.join(dir, 'w'), encoding: 'utf8', env: { ...process.env, LC_ALL: 'C' } }); } finally { fs.rmSync(dir, { recursive: true, force: true }); }
    assert.equal(await sh(page, 'cd ~/hardlinks/w; bash ~/hardlinks.sh > ~/hardlinks.log; cd; sync; echo ran', 60000), 'ran'); assert.equal(fs.readFileSync(home('hardlinks.log'), 'utf8'), want);
  });
  test('Files shows a link and deletes only the link', async () => {
    await sh(page, 'mkdir far seen; echo kept > far/f'); assert.equal(await sh(page, 'ln -s ../far seen/near; readlink seen/near'), '../far');
    const w = await files(page, '/home/user/seen'); await file(page, 'near').locator('.mark').waitFor(); await file(page, 'near').click(); await page.keyboard.press('Shift+Delete'); await page.locator('.dialog button.primary').last().click();
    await file(page, 'near').waitFor({ state: 'detached' }); await w.locator('.close, [aria-label=Close]').first().click(); await win(page, 'terminal').click();
    assert.equal(await sh(page, 'cat far/f; ls seen; [ -L seen/near ] || echo gone'), 'kept\ngone');
  });
  test('history lasts, exit closes', async () => {
    await sh(page, 'echo remembered'); await type('exit\n'); await until(async () => await page.locator('.window[data-app=terminal]').count() === 0, 'the window closes');
    await terminal(page); await press('ArrowUp'); await press('ArrowUp'); await at(/echo remembered/, 'from before'); await press('Control+c');
    await win(page, 'terminal').locator('.close, [aria-label=Close]').first().click(); await until(() => /echo remembered/.test(fs.readFileSync(home('.bash_history'), 'utf8')), 'the file');
  });
  test('no errors in the page', () => assert.deepEqual(o.errors, []));
});
