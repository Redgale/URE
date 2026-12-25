// Programs for Linux, compiled inside URE from their unmodified source with musl and Linux's headers (ADR 0032). Needs `cargo xtask build`.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { ROOT, boot, screen, sh, tempFolder, terminal, until } from './helpers.mjs';

const FIXTURES = path.join(ROOT, 'tests/fixtures/linux'), read = n => fs.readFileSync(path.join(FIXTURES, n), 'utf8');
const LINUX = 'cc --target=wasm32-linux-musl';
/** What a fixture prints on this computer, in an empty directory. */
const native = (name, cc = ['cc', '-w', '-std=gnu17']) => {
  const dir = tempFolder(), work = path.join(dir, 'work'); fs.mkdirSync(work);
  try { execFileSync(cc[0], [...cc.slice(1), '-pthread', '-o', path.join(dir, 'p'), path.join(FIXTURES, name)]); return execFileSync('../p', { cwd: work, encoding: 'utf8' }); } finally { fs.rmSync(dir, { recursive: true }); }
};

for (const build of ['st', 'mt']) describe(`Linux programs, ${build}`, { timeout: 400000 }, () => {
  let b, folder;
  const disk = (...p) => path.join(folder, ...p), put = (files, dir) => { fs.mkdirSync(disk('home/user', dir), { recursive: true }); for (const [n, s] of Object.entries(files)) fs.writeFileSync(disk('home/user', dir, n), s); };
  before(async () => { folder = tempFolder(); b = await boot({ build, folder, packages: true, viewport: { width: 1500, height: 900 } }); await terminal(b.page); await b.page.keyboard.press('Alt+Shift+ArrowUp'); });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('the compiler knows Linux', async () => {
    // In a new folder the first compilation waits until URE has set up the compiler there: 12 s alone, over a minute beside seven other browsers.
    assert.equal(await sh(b.page, `echo '__linux__ __unix__ __wasm32__ __wasi__' | ${LINUX} -E -P -x c -`, 180000), '1 1 1 __wasi__');
  });
  test('every form of main gets its arguments and environment', async () => {
    put({ 'mains.c': read('mains.c'), 'all.sh': `for n in 0 2 3; do\n  ${LINUX} -Wall -Werror -DN=$n "-DFORM=\\"main$n\\"" mains.c -o m$n && GIVEN=yes ./m$n word\n  echo "code $?"\ndone\n` }, 'mains');
    assert.equal(await sh(b.page, 'cd ~/mains; sh all.sh', 60000), 'main0 0 - yes\ncode 0\nmain2 2 word yes\ncode 2\nmain3 2 word yes\ncode 2');
  });
  for (const name of ['files', 'links', 'processes', 'events', 'threads', 'system', 'interfaces', 'watches', 'passing', 'rights', 'modes', 'places', 'fifo', 'hardlinks', 'refusals', 'large', 'shared', 'splice', 'names', 'packets', 'senders', 'scheduling', 'clocks', 'convert', 'append']) test(`${name}.c does the same as on Linux`, async () => {
    const { page } = b, want = native(`${name}.c`); put({ 'p.c': read(`${name}.c`) }, name); fs.mkdirSync(disk('home/user', name, 'work'));
    assert.equal(await sh(page, `cd ~/${name}; ${LINUX} -Wall -Werror p.c -o p; echo "built $?"`, 60000), 'built 0');
    assert.equal(await sh(page, 'cd work; ../p > ../log 2>&1; cd; sync; echo ran', 60000), 'ran');
    // On this computer another program may just have the port that one of these gets: then what it did here is no measure.
    const said = fs.readFileSync(disk('home/user', name, 'log'), 'utf8'); assert.equal(said, said === want ? want : native(`${name}.c`));
  });
  for (const name of ['forks', 'threads', 'pty']) test(`a program with true children does the same as on Linux: ${name}.c`, async () => {
    const cc = execFileSync('cargo', ['xtask', 'linux-cc'], { cwd: ROOT, encoding: 'utf8' }).trim().split('\n').find(l => l.endsWith('/linux-cc')), dir = disk('home/user/prepared', name), p = path.join(dir, 'p'); fs.mkdirSync(path.join(dir, 'work'), { recursive: true });
    execFileSync(cc, ['-D_GNU_SOURCE', '-w', path.join(FIXTURES, `${name}.c`), '-o', p]);
    assert.equal(await sh(b.page, `cd ~/prepared/${name}/work; ../p > ../log 2>&1; echo "ended $?"; cd; sync`, 60000), 'ended 0'); assert.equal(fs.readFileSync(path.join(dir, 'log'), 'utf8'), native(`${name}.c`, ['cc', '-w', '-D_GNU_SOURCE']));
  });
  test('children have the libraries that their parent loaded', async () => {
    const cc = execFileSync('cargo', ['xtask', 'linux-cc'], { cwd: ROOT, encoding: 'utf8' }).trim().split('\n').find(l => l.endsWith('/linux-cc')), dir = disk('home/user/children'), here = tempFolder();
    const make = (cc, to) => { fs.mkdirSync(to, { recursive: true }); for (const [n, number] of [['one', 100], ['two', 500]]) execFileSync(cc, ['-shared', '-fPIC', '-w', `-DNUMBER=${number}`, path.join(FIXTURES, 'loaded.c'), '-o', path.join(to, `${n}.so`)]); execFileSync(cc, ['-rdynamic', '-w', '-pthread', path.join(FIXTURES, 'children.c'), '-o', path.join(to, 'p')]); };
    make('cc', here); make(cc, dir);
    assert.equal(await sh(b.page, 'cd ~/children; ./p > log 2>&1; echo "ended $?"; cd; sync', 60000), 'ended 0');
    assert.equal(fs.readFileSync(path.join(dir, 'log'), 'utf8'), execFileSync('./p', { cwd: here, encoding: 'utf8' })); fs.rmSync(here, { recursive: true });
  });
  // An optimizer believes what a program says of itself, also which of its globals never change.
  test('a program can be optimized after it was linked', async () => {
    const cc = execFileSync('cargo', ['xtask', 'linux-cc'], { cwd: ROOT, encoding: 'utf8' }).trim().split('\n').find(l => l.endsWith('/linux-cc')), dir = disk('home/user/prepared/optimized'), p = path.join(dir, 'p'); fs.mkdirSync(path.join(dir, 'work'), { recursive: true });
    execFileSync(cc, ['-D_GNU_SOURCE', '-w', path.join(FIXTURES, 'forks.c'), '-o', `${p}1`]); execFileSync('cargo', ['xtask', 'optimize', `${p}1`, p], { cwd: ROOT }); fs.chmodSync(p, 0o755);
    assert.equal(await sh(b.page, 'cd ~/prepared/optimized/work; timeout 20 ../p > ../log 2>&1; echo "ended $?"; cd; sync', 60000), 'ended 0'); assert.equal(fs.readFileSync(path.join(dir, 'log'), 'utf8'), native('forks.c', ['cc', '-w', '-D_GNU_SOURCE']));
  });
  // As Ruby is built: what a function has on the browser's stack also moves the C stack, before the child's memory is cut to size.
  test('a program that sees the frames of the browser has true children as well', async () => {
    const cc = execFileSync('cargo', ['xtask', 'linux-cc'], { cwd: ROOT, encoding: 'utf8' }).trim().split('\n').find(l => l.endsWith('/linux-cc')), dir = disk('home/user/prepared/frames'), p = path.join(dir, 'p'); fs.mkdirSync(path.join(dir, 'work'), { recursive: true });
    execFileSync(cc, ['-D_GNU_SOURCE', '-w', '-fstack-protector-all', path.join(FIXTURES, 'forks.c'), '-o', `${p}1`]); execFileSync('cargo', ['xtask', 'frames', `${p}1`, p], { cwd: ROOT }); fs.chmodSync(p, 0o755);
    assert.equal(await sh(b.page, 'cd ~/prepared/frames/work; ../p > ../log 2>&1; echo "ended $?"; cd; sync', 60000), 'ended 0'); assert.equal(fs.readFileSync(path.join(dir, 'log'), 'utf8'), native('forks.c', ['cc', '-w', '-D_GNU_SOURCE']));
  });
  test('functions called through pointers of other types run as on Linux', async () => {
    put({ 'casts.c': read('casts.c') }, 'casts');
    assert.equal(await sh(b.page, `cd ~/casts; ${LINUX} -w -pthread casts.c -o p && ./p > log; echo "ended $?"; cd; sync`, 60000), 'ended 0');
    assert.equal(fs.readFileSync(disk('home/user/casts/log'), 'utf8'), native('casts.c'));
  });
  test('C++ for Linux, with options for ELF that builds pass', async () => {
    put({ 'cxx.cc': read('cxx.cc') }, 'cxx');
    assert.equal(await sh(b.page, `cd ~/cxx; c++ --target=wasm32-linux-musl -std=c++20 -pthread -Wl,--as-needed -Wl,--start-group cxx.cc -Wl,--end-group -o p && ./p > log; echo "ended $?"; cd; sync`, 120000), 'ended 0');
    assert.equal(fs.readFileSync(disk('home/user/cxx/log'), 'utf8'), native('cxx.cc', ['c++', '-std=c++20']));
  });
  test('C++ that includes <unistd.h> inside a namespace', async () => {
    put({ 'namespace.cc': read('namespace.cc') }, 'namespace');
    assert.equal(await sh(b.page, `cd ~/namespace; c++ --target=wasm32-linux-musl namespace.cc -o p && ./p > log; echo "ended $?"; cd; sync`, 120000), 'ended 0');
    assert.equal(fs.readFileSync(disk('home/user/namespace/log'), 'utf8'), native('namespace.cc', ['c++']));
  });
  test('a program hears what others change in the folder', async () => {
    put({ 'p.c': `#include <stdio.h>\n#include <sys/inotify.h>\n#include <unistd.h>\nint main(void) { char b[4096] __attribute__((aligned(8))); int w = inotify_init(); inotify_add_watch(w, ".", IN_CREATE | IN_CLOSE_WRITE | IN_DELETE); fopen("ready", "w"); alarm(20);
      for (;;) { ssize_t n = read(w, b, sizeof b); for (char *p = b; p < b + n; p += sizeof(struct inotify_event) + ((struct inotify_event *)p)->len) { struct inotify_event *e = (void *)p; if (*e->name == 'x') printf("%x %s\\n", e->mask, e->name); if (e->mask & IN_DELETE) return 0; } } }\n` }, 'heard');
    assert.equal(await sh(b.page, `cd ~/heard; ${LINUX} p.c -o p; echo "built $?"`, 60000), 'built 0');
    const ended = sh(b.page, './p; cd', 40000), there = f => disk('home/user/heard', f), pause = ms => new Promise(r => setTimeout(r, ms));
    while (!fs.existsSync(there('ready'))) await pause(100);
    await pause(500); fs.writeFileSync(there('x'), 'one'); await pause(1000); fs.writeFileSync(there('x'), 'another'); await pause(1000); fs.unlinkSync(there('x'));
    assert.equal(await ended, '100 x\n8 x\n8 x\n200 x');
  });
  test('tmux, unmodified: a server in the background, terminals inside of the terminal', async () => {
    const program = execFileSync('cargo', ['xtask', 'fixture', 'tmux'], { cwd: ROOT, encoding: 'utf8' }).trim().split('\n').at(-1), { page } = b;
    fs.mkdirSync(disk('home/user/tm')); fs.copyFileSync(program, disk('home/user/tm/tmux'));
    fs.writeFileSync(disk('home/user/tm/go.sh'), `./tmux -V; ./tmux -f /dev/null new-session -d -s one -x 80 -y 24 'exec bash --norc'; echo "new $?"
for i in 1 2 3 4 5 6 7 8 9 10; do ./tmux capture-pane -p -t one | grep -q '[$]' && break; sleep 0.5; done
./tmux send-keys -t one 'echo $((6*7)); stty size; ./tmux display -p "in #S"' Enter; for i in {1..30}; do ./tmux capture-pane -p -t one | grep -q '^in one' && break; sleep 0.5; done; ./tmux capture-pane -p -t one | grep -v '[$]' | grep .
./tmux split-window -h -t one 'sleep 100'; ./tmux list-panes -t one -F '#{pane_index} #{pane_width}x#{pane_height}'
./tmux kill-server; echo "kill $?"; sleep 1; ./tmux ls; echo "ls $?"\n`);
    assert.equal(await sh(page, 'cd ~/tm; bash go.sh 2>&1; cd', 60000), 'tmux 3.6\nnew 0\n42\n24 80\nin one\n0 40x24\n1 39x24\nkill 0\nno server running on /tmp/tmux-1000/default\nls 1');
    // In the window: the status line, then a command, then away from it while it goes on.
    await page.keyboard.type('clear; cd ~/tm; ./tmux -f /dev/null new -s two "bash --norc"\n'); await until(async () => /\[two\] 0:/.test(await screen(page)), () => screen(page), 30000);
    await page.keyboard.type('echo $((40+3))\n'); await until(async () => /^43$/m.test(await screen(page)), () => screen(page), 15000);
    await page.keyboard.press('Control+b'); await page.keyboard.type('d'); await until(async () => /\[detached \(from session two\)\]/.test(await screen(page)), () => screen(page), 15000);
    assert.match(await sh(page, './tmux ls; ./tmux kill-server; cd', 20000), /^two: 1 windows/);
  });
  test('fastfetch, unmodified, tells the truth about URE', async () => {
    const program = execFileSync('cargo', ['xtask', 'fixture', 'fastfetch'], { cwd: ROOT, encoding: 'utf8' }).trim().split('\n').at(-1);
    fs.mkdirSync(disk('home/user/ff')); fs.copyFileSync(program, disk('home/user/ff/fastfetch'));
    assert.equal(await sh(b.page, 'cd ~/ff; ./fastfetch --pipe --logo none > out 2> err; echo "ended $?"; cd; sync', 60000), 'ended 0');
    const out = fs.readFileSync(disk('home/user/ff/out'), 'utf8'), line = n => out.split('\n').find(l => l.startsWith(`${n}: `))?.slice(n.length + 2);
    const page = await b.page.evaluate(() => ({ cores: navigator.hardwareConcurrency, chrome: navigator.userAgent.match(/Chrome\/(\d+)/)[1], memory: navigator.deviceMemory }));
    assert.equal(line('OS'), `URE ${fs.readFileSync(path.join(ROOT, 'Cargo.toml'), 'utf8').match(/^version = "(.*)"/m)[1]} wasm32`, out);
    assert.equal(line('Kernel'), 'Linux 6.18.0-ure');
    assert.equal(line('Shell'), 'bash 5.3.20');
    assert.equal(line('CPU'), `WebAssembly in Chrome ${page.chrome} (${page.cores})`);
    assert.match(line('Memory'), new RegExp(`^[\\d.]+ MiB / ${page.memory}\\.00 GiB `));
    assert.match(line('Uptime'), /^\d+ (second|min)/);
    assert.equal(line('Swap'), 'Disabled');
    assert.match(line('Disk (/)'), / - ure$/);
    assert.equal(fs.readFileSync(disk('home/user/ff/err'), 'utf8'), '');
  });
  test('grep prints to the terminal, which it does not take for /dev/null', async () => {
    assert.equal(await sh(b.page, 'echo needle | grep needle; echo needle | grep needle > /dev/null; echo $?'), 'needle\n0');
  });
  test('says which system this is', async () => {
    put({ 'u.c': '#include <stdio.h>\n#include <sys/utsname.h>\n#include <unistd.h>\nint main(void) { struct utsname u; if (uname(&u)) return 1; printf("%s %s %s %s|%d %d\\n", u.sysname, u.release, u.machine, u.nodename, getuid(), getpid() > 0); }\n' }, 'uname');
    assert.equal(await sh(b.page, `cd ~/uname; ${LINUX} u.c -o u && ./u`, 60000), 'Linux 6.18.0-ure wasm32 ure|1000 1');
    assert.equal(await sh(b.page, 'uname -srmn; hostname; nproc'), `Linux ure 6.18.0-ure wasm32\nure\n${await b.page.evaluate(() => navigator.hardwareConcurrency)}`);
    put({ 'ask.sh': `${LINUX} -dumpmachine; ${LINUX} -v 2>&1 | grep Target; ld -v | grep -c 'compatible with GNU'; ld --help | grep -c 'supported targets:.* elf'; echo $CONFIG_SITE\n` }, 'uname');
    assert.equal(await sh(b.page, 'bash ~/uname/ask.sh'), 'wasm32-unknown-linux-musl\nTarget: wasm32-unknown-linux-musl\n1\n1\n/etc/config.site');
  });
  test('code compiled with -g -fPIC is linked into programs', async () => {
    put({ 'v.c': 'int v = 3;\n', 'f.c': 'int f(void) { return 7; }\n', 'm.c': '#include <stdio.h>\nint f(void);\nint main(void) { printf("%d\\n", f()); }\n' }, 'pic');
    assert.match(await sh(b.page, `cd ~/pic; ${LINUX} -g -fPIC -c v.c f.c && ${LINUX} m.c f.o v.o -o m && ./m`, 60000), /^clang: warning: linked without debugging information, over which the linker crashes\s+7$/);
  });
  test('assembler is compiled, with and without the preprocessor', async () => {
    put({ 'a.S': '#define ANSWER 42\n\t.globl f\nf:\n\t.functype f () -> (i32)\n\ti32.const ANSWER\n\tend_function\n', 'b.s': '\t.globl g\ng:\n\t.functype g () -> (i32)\n\ti32.const 1\n\tend_function\n', 'm.c': '#include <stdio.h>\nint f(void), g(void);\nint main(void) { printf("%d\\n", f() + g()); }\n' }, 'asm');
    assert.equal(await sh(b.page, `cd ~/asm; ${LINUX} a.S b.s m.c -o m && ./m`, 60000), '43');
  });
});
