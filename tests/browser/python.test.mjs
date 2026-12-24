// Python and pip in URE. basics.py must print the same as in the CPython of the same version that the build made for this computer.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { ROOT, boot, choose, file, files, screen, sh, tempFolder, terminal, until, win } from './helpers.mjs';

const FIXTURES = path.join(ROOT, 'tests/fixtures/python'), UNIX = path.join(ROOT, 'target/unix');
const host = fs.readdirSync(UNIX).filter(d => /^python-host-[0-9a-f]{16}$/.test(d)).map(d => path.join(UNIX, d, 'usr/bin/python3'))[0];
const FOREIGN = 'fast-1.0-cp315-cp315-manylinux_2_28_x86_64.whl';
for (const build of ['st', 'mt']) describe(`Python, ${build}`, { timeout: 400000 }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p), text = f => fs.readFileSync(user(f), 'utf8');
  /** Runs commands as a script, and returns what they print. Long commands would wrap in the terminal. */
  const script = async (commands, ms) => { fs.writeFileSync(user('run.sh'), commands); assert.equal(await sh(b.page, 'bash run.sh > out 2>&1; sync; echo', ms), '', ''); return text('out').trimEnd(); };
  before(async () => { folder = tempFolder(); b = await boot({ build, folder, packages: true, viewport: { width: 1200, height: 800 } }); await terminal(b.page); fs.cpSync(FIXTURES, user(), { recursive: true }); });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('the standard library does the same as on Linux', async () => {
    const want = execFileSync(host, ['basics.py'], { cwd: FIXTURES, encoding: 'utf8', env: { PATH: process.env.PATH, LANG: 'C.UTF-8', PYTHONDONTWRITEBYTECODE: '1' } });
    assert.equal(await script('python3 basics.py', 180000), want.trimEnd());
  });
  test('threads do the same as on Linux, and Ctrl-C reaches a program that waits for one', async () => {
    const want = execFileSync(host, ['threads.py'], { cwd: FIXTURES, encoding: 'utf8', env: { PATH: process.env.PATH, LANG: 'C.UTF-8', PYTHONDONTWRITEBYTECODE: '1' } });
    assert.equal(await script('python3 threads.py', 60000), want.trimEnd());
    const { page } = b, shows = re => until(async () => re.test((await screen(page)).trimEnd()), () => screen(page));
    await page.keyboard.type('clear\npython3 -c "import threading, time; t = threading.Thread(target=time.sleep, args=(60,), daemon=True); t.start(); print(chr(114) + chr(117) + chr(110)); t.join()"\n'); await shows(/^run$/m);
    await page.keyboard.press('Control+c'); await shows(/KeyboardInterrupt[^]*\$$/);
  });
  test('scripts, pipes, exit codes and options', async () => {
    fs.writeFileSync(user('tool'), '#!/usr/bin/env python3\nimport sys\nprint("tool", sys.argv[1:], sys.platform)\nsys.exit(4)\n');
    assert.equal(await script('./tool a "b c"; echo $?\nseq 3 | python -c "import sys; print(sum(map(int, sys.stdin)))"\nyes | python3 -c "print(input())"\npython3 -m json.tool <<< "[1]"; python3 -c "import nothing" 2>&1 | tail -1; pydoc3 math.hypot | head -1'),
      "tool ['a', 'b c'] wasi\n4\n6\ny\n[\n    1\n]\nModuleNotFoundError: No module named 'nothing'\nHelp on built-in function hypot in math:");
  });
  test('the interactive prompt', async () => {
    const { page } = b, k = page.keyboard, shows = re => until(async () => re.test((await screen(page)).trimEnd()), () => screen(page)), ready = () => shows(/>>> *$/);
    await k.type('clear\npython3\n'); await ready(); await k.type('import os\n'); await ready(); await k.type('os.getc'); await k.press('Tab'); await shows(/os\.getcwd/); await k.type('()\n'); await shows(/'\/home\/user'\n>>> *$/);
    await k.type('while True: pass\n\n'); await page.waitForTimeout(700); await k.press('Control+c'); await shows(/KeyboardInterrupt\n>>> *$/); await k.press('ArrowUp'); await k.press('ArrowUp'); await shows(/>>> os\.getcwd\(\)$/); await k.type('[1:5]\n'); await shows(/'home'\n>>> *$/); await k.press('Control+d'); await shows(/\$$/);
    await k.type('clear\npython3\n'); await ready(); await k.press('ArrowUp'); await shows(/>>> os\.getcwd\(\)\[1:5\]$/); await k.press('Control+c'); await ready(); await k.type('exit\n'); await shows(/\$$/);
  });
  test('a project with C code: environment, building, installing, its tests', async () => {
    const start = Date.now(); fs.writeFileSync(user(FOREIGN), '');
    const log = await script(`set -e\npython3 -m venv v; . v/bin/activate\npip wheel -q --no-deps -w wheels ./greeting ./inventory; ls wheels\npip install -q --find-links wheels 'inventory[test]'\ninventory --db x.db load inventory/parts.csv; inventory --db x.db list; inventory hello\npip list --format freeze\ncd inventory; python -m pytest -q -p no:cacheprovider | sed 's/ in .*//'\npip uninstall -y greeting; pip check || true\n`, 240000);
    assert.equal(log, ['greeting-1.2-py3-none-any.whl', 'inventory-0.3.0-cp315-cp315-wasi_0_0_0_wasm32.whl', '3 parts', '  40 x bolt            12.50 g', '  40 x nut              3.10 g', '   2 x plate, größe 3   250.00 g', 'total 1124.00 g', 'Hello, parts!',
      'greeting==1.2', 'iniconfig==2.3.1', 'inventory==0.3.0', 'packaging==26.4', 'pip==26.3', 'pluggy==1.7.0', 'Pygments==2.21.0', 'pytest==9.2.0', '............                                                             [100%]', '12 passed',
      'Found existing installation: greeting 1.2', 'Uninstalling greeting-1.2:', '  Successfully uninstalled greeting-1.2', 'inventory 0.3.0 requires greeting, which is not installed.'].join('\n'));
    console.log(`${build}: Python project: ${Date.now() - start} ms`);
  });
  test('pip explains what cannot be installed', async () => {
    const log = await script(`pip install requests; echo $?\npip install ./${FOREIGN}\npip install --find-links . fast`, 60000);
    assert.match(log, /URE's network is off\. Turn it on in Settings, or download requests and what it needs elsewhere, from https:\/\/pypi\.org\/project\/requests\/#files, .*pip install --find-links FOLDER requests.*\nERROR: No matching distribution found for requests\n1\n/);
    assert.equal(log.match(/fast-1\.0-\S+ contains machine code for another system, which URE cannot run\. Wheels have to end in -none-any\.whl or -wasi_0_0_0_wasm32\.whl\. Source archives/g)?.length, 2, log);
  });
  test('a script runs from its menu in Files', async () => {
    const { page } = b; fs.writeFileSync(user('hello.py'), 'print("6 * 7 =", 6 * 7)\n'); await files(page, '/home/user'); await file(page, 'hello.py').waitFor(); await choose(page, file(page, 'hello.py'), 'Run in a terminal');
    await until(async () => (await screen(page)).includes('6 * 7 = 42'), () => screen(page)); await win(page, 'terminal').locator('.close').click();
    await choose(page, file(page, 'hello.py'), 'Create shortcut on desktop'); await until(() => fs.existsSync(user('Desktop/hello.desktop')) && /^Exec=\/usr\/bin\/python3 \/home\/user\/hello\.py$/m.test(text('Desktop/hello.desktop')), 'the shortcut');
  });
});
