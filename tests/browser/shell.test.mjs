// The shell language: the scripts in tests/shell must print the same in URE as in `bash --posix` on this machine.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { ROOT, boot, screen, sh, tempFolder, terminal, until } from './helpers.mjs';

const SCRIPTS = path.join(ROOT, 'tests/shell'), names = fs.readdirSync(SCRIPTS).filter(n => n.endsWith('.sh'));
/// What the reference shell prints, with `sh` in scripts meaning the same shell.
function reference(name) {
  const dir = tempFolder(), bin = path.join(dir, 'bin'), work = path.join(dir, 'work'); fs.mkdirSync(bin); fs.mkdirSync(work); fs.writeFileSync(path.join(bin, 'sh'), '#!/bin/bash\nexec /bin/bash --posix "$@"\n', { mode: 0o755 }); fs.copyFileSync(path.join(SCRIPTS, name), path.join(work, name));
  try { const r = spawnSync('/bin/bash', ['--posix', name, 'A', 'B C'], { cwd: work, env: { PATH: `${bin}:/usr/bin`, HOME: '/home/user', LC_ALL: 'C.UTF-8' }, encoding: 'utf8' }); return `${r.stdout}code ${r.status}\n`; } finally { fs.rmSync(dir, { recursive: true, force: true }); }
}
const SAFE = fs.readFileSync(new URL('../../crates/web/src/storage.rs', import.meta.url), 'utf8').match(/const MOVABLE: &str = "([^"]+)"/)?.[1];
for (const build of ['st', 'mt']) describe(`shell language, ${build}`, { timeout: 180000 }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p);
  before(async () => { folder = tempFolder(); b = await boot({ build, folder, viewport: { width: 1200, height: 800 } }); fs.writeFileSync(user('t'), 'cd "$1"\nsh "$1.sh" A "B C" > ../$1.out 2> ../$1.err\necho "code $?" >> ../$1.out\nsync\necho finished\n'); await terminal(b.page); });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  for (const name of names) test(`${name} does the same as the reference shell`, async () => {
    const dir = name.replace('.sh', ''); fs.mkdirSync(user(dir)); fs.copyFileSync(path.join(SCRIPTS, name), user(dir, name)); const want = reference(name), t = Date.now();
    assert.equal(await sh(b.page, `sh t ${dir}`, 60000), 'finished'); console.log(`${build}: ${name}: ${Date.now() - t} ms`);
    assert.equal(fs.readFileSync(user(`${dir}.out`), 'utf8'), want, fs.readFileSync(user(`${dir}.err`), 'utf8')); assert.deepEqual(fs.readdirSync(path.join(folder, 'tmp')), [], 'nothing is left in /tmp');
  });
  test('commands over several lines can be typed, and abandoned', async () => {
    const { page } = b; await page.keyboard.type('clear\nfor i in 1 2\ndo echo "n$i"\ndone\n'); await until(async () => /> done\nn1\nn2\n~ \$$/.test((await screen(page)).trimEnd()), () => screen(page));
    await page.keyboard.type('clear\nif true\n'); await until(async () => /> *$/.test((await screen(page)).trimEnd()), () => screen(page)); await page.keyboard.press('Control+c'); assert.equal(await sh(page, 'f() { echo "from f $1"; }; f x'), 'from f x'); assert.equal(await sh(page, 'fi'), 'sh: syntax error: unexpected fi');
  });
  test('Ctrl-C ends loops, with or without a program running', async () => {
    const { page } = b, again = async () => { await page.waitForTimeout(500); await page.keyboard.press('Control+c'); await until(async () => /\$$/.test((await screen(page)).trimEnd()), () => screen(page)); };
    for (const loop of ['while :; do :; done', /* Often presses Ctrl-C just as a program ends. */ ...Array(8).fill('while true; do sleep 0.01; done'), 'f() { f2; }; f2() { while :; do x=$((x+1)); done; }; f', 'yes | while read x; do :; done', 'read x']) { await page.keyboard.type(`clear\n${loop}\n`); await again(); await page.keyboard.type('echo "code $?"\n'); await until(async () => /^code 130$/m.test(await screen(page)), () => screen(page)); }
  });
  // Chrome never answers when it is asked to move some kinds of files, so URE copies those. The first list is what URE lets Chrome move.
  test('files with any ending can be moved', async () => {
    const { page } = b, all = `${SAFE} desktop sh py jar deb run pl rb rpm class swf csh ksh bash out exe bat js html tar.xz`.split(' ');
    fs.mkdirSync(user('from')); for (const e of all) fs.writeFileSync(user(`from/f.${e}`), e); fs.writeFileSync(user('from/plain'), 'plain');
    assert.equal(await sh(page, 'mkdir to; mv from/* to; ls from | wc -l', 60000), '0');
    assert.equal(fs.readFileSync(user('to/plain'), 'utf8'), 'plain'); for (const e of all) assert.equal(fs.readFileSync(user(`to/f.${e}`), 'utf8'), e);
  });
  // Chrome refuses names that end in ~ (editors' backups), in a dot, or that Windows keeps for devices. Programs can use them all the same.
  test('names that the browser refuses work: Hello.java~, end., aux.c, what?', async () => {
    const { page } = b, names = ['Hello.java~', 'a~', 'end.', 'aux.c', 'what?'];
    fs.writeFileSync(user('odd.sh'), `mkdir odd && cd odd\nfor n in ${names.map(n => `'${n}'`).join(' ')}; do echo "$n" > "$n" || echo "refused $n"; done\nls -1 | cat; cat 'Hello.java~'; mv 'a~' 'b~' && ls 'b~'\n`);
    assert.equal(await sh(page, 'sh odd.sh 2>&1', 60000), [...names].sort().join('\n') + '\nHello.java~\nb~');
  });
  // Chrome keeps pages from making a .git, whose hooks and settings the Git of this computer would run. URE's own have a name in the folder
  // that no Git outside knows. One that is there already stays the only one, and as Chrome protects it.
  test('.git can be made, under a name that no program outside takes for a repository', async () => {
    const { page } = b, there = fs.readdirSync(user()).length;
    fs.writeFileSync(user('own.sh'), 'mkdir own; cd own; mkdir .git && echo hook > .git/hook; mkdir .hg; echo gitdir: x > x; mkdir w; mv x w/.git; ls -A | sort; ls -A w; cat .git/hook w/.git; mkdir .git; rm -r w; mv .git b; ls -A | sort; mv b .git; ls .git; sync\n');
    assert.equal(await sh(page, 'sh own.sh 2>&1', 60000), ".git\n.hg\nw\n.git\nhook\ngitdir: x\nmkdir: .git: File exists\n.hg\nb\nhook"); assert.ok(there > 0);
    assert.deepEqual(fs.readdirSync(user('own')).sort(), ['.gi\u{f074}', '.h\u{f067}']); assert.equal(fs.readFileSync(user('own/.gi\u{f074}/hook'), 'utf8'), 'hook\n');
  });
  test('in a .git from outside, only what Chrome allows can be written, and it gets no second one beside it', async () => {
    const { page } = b; fs.mkdirSync(user('theirs/.git'), { recursive: true }); fs.writeFileSync(user('theirs/.git/config'), 'theirs\n'); fs.mkdirSync(user('file')); fs.writeFileSync(user('file/.git'), 'gitdir: y\n');
    fs.writeFileSync(user('theirs.sh'), 'cd theirs; cat .git/config; mkdir .git 2>/dev/null || echo there; (echo evil > .git/config) 2>/dev/null || echo refused; (echo evil > .git/hook) 2>/dev/null || echo refused; echo ref > .git/HEAD; cd ../file; cat .git; echo evil > e; mv e .git 2>/dev/null || echo refused; mkdir .git 2>/dev/null || echo there; sync\n');
    assert.equal(await sh(page, 'sh theirs.sh', 60000), 'theirs\nthere\nrefused\nrefused\ngitdir: y\nrefused\nthere');
    assert.deepEqual([fs.readdirSync(user('theirs')), fs.readdirSync(user('theirs/.git')).sort(), fs.readFileSync(user('theirs/.git/config'), 'utf8'), fs.readdirSync(user('file')).sort(), fs.readFileSync(user('file/.git'), 'utf8')], [['.git'], ['HEAD', 'config'], 'theirs\n', ['.git', 'e'], 'gitdir: y\n']);
  });
  // URE has no permission bits, so setting them succeeds and changes nothing, in C programs and in the Rust ones like cp.
  test('cp -r copies a tree without complaint', async () => {
    const { page } = b; fs.mkdirSync(user('tree/a/b'), { recursive: true }); fs.writeFileSync(user('tree/a/b/f'), 'deep');
    assert.equal(await sh(page, 'cp -r tree copy 2>&1; cp -rp tree kept 2>&1; echo "[$?]"', 60000), '[0]');
    // The folder on disk gets the files a little later.
    const read = f => fs.existsSync(user(f)) ? fs.readFileSync(user(f), 'utf8') : '';
    for (const f of ['copy/a/b/f', 'kept/a/b/f']) await until(() => read(f) === 'deep', () => `${f}: ${read(f)}`);
  });
  test('executable scripts, deep recursion and large output', async () => {
    const { page } = b; fs.writeFileSync(user('hi'), '#!/bin/sh\necho "hi $1 from $0"\n'); fs.writeFileSync(user('env'), '#!/usr/bin/env sh\necho env $#\n'); assert.equal(await sh(page, './hi you; ./env a b'), 'hi you from ./hi\nenv 2');
    assert.equal(await sh(page, 'd() { [ $1 = 0 ] && echo bottom || d $(($1 - 1)); }; d 150', 60000), 'bottom'); assert.match(await sh(page, 'r() { r; }; r', 60000), /functions call each other too deeply/); assert.equal(await sh(page, 'x=$(seq 1 100000); echo ${#x}; unset x', 60000), '588894');
    assert.equal(await sh(page, 'help | true; jobs | cat; history | tail -n 1 | cut -c 8-', 60000), 'help | true; jobs | cat; history | tail -n 1 | cut -c 8-'); assert.equal(await sh(page, '(sleep 0.2; echo late) & wait; echo all', 60000).then(s => s.replace(/^\[1\] \d+\n/, '')), 'late\nall');
  });
});
