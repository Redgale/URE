// C and C++ inside URE: the compilers that come with it, used from the terminal. Needs `cargo xtask build`.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { removedList, ROOT, app, boot, file, screen, sh, tempFolder, terminal, until, win } from './helpers.mjs';

const C = {
  'stack.h': '#pragma once\n#include <stddef.h>\ntypedef struct { double v[64]; size_t n; } stack;\nint push(stack *, double);\nint pop(stack *, double *);\n',
  'stack.c': '#include "stack.h"\nint push(stack *s, double x) { return s->n < 64 ? (s->v[s->n++] = x, 1) : 0; }\nint pop(stack *s, double *x) { return s->n ? (*x = s->v[--s->n], 1) : 0; }\n',
  'rpn.c': `#include "stack.h"
#include <errno.h>
#include <math.h>
#include <setjmp.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static jmp_buf fail;
static volatile sig_atomic_t raised;
static void note(int s) { raised = s; }
static double need(stack *s) { double x; if (!pop(s, &x)) longjmp(fail, 1); return x; }
int main(void) {
  char line[256];
  signal(SIGUSR1, note);
  while (fgets(line, sizeof line, stdin)) {
    stack s = {0};
    if (setjmp(fail)) { raise(SIGUSR1); fprintf(stderr, "not enough operands (signal %d)\\n", (int)raised); continue; }
    for (char *t = strtok(line, " \\n"); t; t = strtok(NULL, " \\n")) {
      char *end; double v = strtod(t, &end);
      if (*end == 0) push(&s, v);
      else if (!strcmp(t, "sqrt")) push(&s, sqrt(need(&s)));
      else { double b = need(&s), a = need(&s); push(&s, *t == '+' ? a + b : *t == '-' ? a - b : *t == '*' ? a * b : a / b); }
    }
    printf("%.4g\\n", need(&s));
  }
  FILE *f = fopen("log/last.txt", "w"); if (!f) { perror("log"); return 1; } fprintf(f, "done\\n"); return fclose(f);
}
`,
};
const CPP = `#include <algorithm>
#include <filesystem>
#include <format>
#include <fstream>
#include <iostream>
#include <map>
#include <memory>
#include <ranges>
#include <regex>
#include <stdexcept>
struct Guard { ~Guard() { std::cout << "unwound\\n"; } };
static int parse(const std::string &s) { Guard g; return std::stoi(s); }
int main(int argc, char **argv) {
  std::map<std::string, int> words; std::ifstream in(argv[1]); std::string w; std::regex letters("[a-z]+");
  while (in >> w) if (std::regex_match(w, letters)) words[w]++;
  std::vector<std::pair<std::string, int>> v(words.begin(), words.end());
  std::ranges::stable_sort(v, std::greater{}, &std::pair<std::string, int>::second);
  for (auto &[k, n] : v | std::views::take(2)) std::cout << std::format("{:>6} {}", k, n) << "\\n";
  try { parse("x"); } catch (const std::invalid_argument &e) { std::cout << "caught " << typeid(e).name() << "\\n"; }
  std::cout << std::filesystem::file_size(argv[1]) << " bytes, " << std::make_unique<int>(argc).operator*() << " args\\n";
}
`;
const line = s => s.replaceAll('\n', '');

// A second of a 440 Hz tone, louder on the left, written as fast as the sound lets the program (ADR 0026).
const TONE = String.raw`#include <ure.h>
#include <math.h>
#include <stdio.h>
#include <time.h>
#include <unistd.h>
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec / 1e9; }
int main(void) {
  int s = ure_sound_open(48000, 2, URE_SOUND_S16);
  if (s < 0) { printf("no sound: %d\n", s); return 1; }
  static int16_t pcm[2 * 1000]; long frame = 0; double start = now();
  for (int piece = 0; piece < 48; piece++) {
    for (int f = 0; f < 1000; f++, frame++) { double v = sin(2 * M_PI * 440 * frame / 48000.0); pcm[2 * f] = (int16_t) (v * 16384); pcm[2 * f + 1] = (int16_t) (v * 8192); }
    for (const char *p = (const char *) pcm, *end = p + sizeof pcm; p < end; ) { ssize_t n = write(s, p, end - p); if (n <= 0) { perror("write"); return 1; } p += n; }
  }
  double wrote = now() - start; int queued = ure_sound_control(s, URE_SOUND_QUEUED, 0);
  printf("ahead by a quarter second at most: %s\n", queued > 0 && queued <= 12000 ? "yes" : "no");
  if (ure_sound_control(s, URE_SOUND_DRAIN, 0) < 0) return 2;
  double heard = now() - start;
  fprintf(stderr, "wrote in %.3f s, heard in %.3f s\n", wrote, heard);
  printf("the writes took as long as the sound: %s\n", wrote > 0.7 && heard >= 0.95 ? "yes" : "no");
  printf("left after draining: %d\n", ure_sound_control(s, URE_SOUND_QUEUED, 0));
  return close(s);
}
`;
// What the page gives the browser's sound: every buffer started, as the program's sound reaches the speakers.
const HEAR = () => {
  const heard = window.heardByTest = [], start = AudioBufferSourceNode.prototype.start;
  AudioBufferSourceNode.prototype.start = function (...a) { const b = this.buffer; if (b) heard.push({ rate: b.sampleRate, channels: b.numberOfChannels, left: Array.from(b.getChannelData(0)), right: Array.from(b.getChannelData(1)) }); return start.apply(this, a); };
};
const heard = page => page.evaluate(() => {
  const h = window.heardByTest, left = h.flatMap(b => b.left), right = h.flatMap(b => b.right);
  // The tone's frequency, from the time between its first and last upward crossings of zero.
  const rising = []; for (let i = 1; i < left.length; i++) if (left[i - 1] < 0 && left[i] >= 0) rising.push(i);
  const peak = a => Math.round(a.reduce((m, v) => Math.max(m, Math.abs(v)), 0) * 100) / 100;
  return { rates: [...new Set(h.map(b => b.rate))], channels: [...new Set(h.map(b => b.channels))], frames: left.length, hz: Math.round((rising.length - 1) * 48000 / (rising.at(-1) - rising[0])), left: peak(left), right: peak(right) };
});

for (const build of ['st', 'mt']) describe(`C and C++, ${build}`, { timeout: 400000 }, () => {
  let b, folder;
  const disk = (...p) => path.join(folder, ...p), put = (files, dir) => { for (const [n, s] of Object.entries(files)) { fs.mkdirSync(path.dirname(disk('home/user', dir, n)), { recursive: true }); fs.writeFileSync(disk('home/user', dir, n), s); } };
  const timed = async (what, f) => { const t = Date.now(), r = await f(); console.log(`${build}: ${what}: ${Date.now() - t} ms`); return r; };
  before(async () => {
    folder = tempFolder(); b = await boot({ build, folder, packages: true, viewport: { width: 1500, height: 900 }, init: HEAR }); const { page } = b;
    await terminal(page); await page.keyboard.press('Alt+Shift+ArrowUp');
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('the installed package is complete', async () => { assert.equal(await sh(b.page, 'pkg check; clang --version | head -n 1 | cut -d " " -f 1-3', 180000), 'bash: ok\nbrowser: ok\nclang: ok\ngnu: ok\njs: ok\nlua: ok\nmake: ok\nnano: ok\npkgconf: ok\npython: ok\nterminfo: ok\ntoybox: ok\ntzdata: ok\nunzip: ok\nzlib: ok\nclang version 22.1.6'); });
  test('a C project with a static library builds, runs, and reads the keyboard', async () => {
    const { page } = b; put(C, 'rpn'); fs.mkdirSync(disk('home/user/rpn/log'));
    await timed('C project', async () => assert.equal(await sh(page, 'cd rpn; clang -Wall -Werror -O2 -c stack.c && ar rcs libstack.a stack.o && clang -Wall -Werror -O2 rpn.c -L. -lstack -lm -o rpn; echo "built $?"', 60000), 'built 0'));
    assert.equal(await sh(page, 'echo "3 4 * 4 + sqrt" | ./rpn; cat log/last.txt'), '4\ndone');
    assert.equal(await sh(page, 'echo "1 +" | ./rpn'), 'not enough operands (signal 10)');
    assert.deepEqual(fs.readdirSync(disk('tmp')), [], 'no temporary files are left'); assert.match(await sh(page, 'nm libstack.a; cd ..'), /T pop\n.*T push/);
  });
  test('modern C++ with exceptions, regular expressions and files', async () => {
    const { page } = b; put({ 'words.cc': CPP, 'in.txt': 'the cat and the dog and the Bird 42\n' }, 'words');
    await timed('C++ project', async () => assert.equal(await sh(page, 'cd words; clang++ -std=c++23 -Wall -Werror -O1 words.cc -o words; echo "built $?"', 120000), 'built 0'));
    assert.equal(await sh(page, './words in.txt; cd ..'), '   the 3\n   and 2\nunwound\ncaught St16invalid_argument\n36 bytes, 2 args');
  });
  test('mistakes are explained, and nothing is left behind', async () => {
    const { page } = b; put({ 'bad.c': 'int main(void) { return undeclared; }\n', 'missing.c': 'int other(void); int main(void) { return other(); }\n' }, '');
    const out = await sh(page, 'clang bad.c -o bad; echo "code $?"', 60000); assert.match(out, /bad\.c:1:25: error: use of undeclared identifier 'undeclared'/); assert.match(out, /code 1$/); assert.equal(fs.existsSync(disk('home/user/bad')), false);
    assert.match(line(await sh(page, 'clang missing.c -o missing; echo "code $?"', 60000)), /undefined symbol: other.*code 1$/); assert.deepEqual(fs.readdirSync(disk('tmp')), []);
  });
  test('source from standard input, preprocessing into a pipe, and interrupting', async () => {
    const { page } = b;
    assert.equal(await sh(page, `echo 'int puts(const char*); int main(){puts("from a pipe");}' | clang -x c - -o piped && ./piped`, 60000), 'from a pipe');
    assert.equal(await sh(page, `echo '__STDC_VERSION__ __wasm__' | clang -E -P -x c -`, 60000), '201710L 1');
    put({ 'slow.cc': `#include <regex>\n${Array.from({ length: 40 }, (_, i) => `template<int N> struct F${i} { static const int v = F${i}<N-1>::v + 1; }; template<> struct F${i}<0> { static const int v = 0; }; int x${i} = F${i}<900>::v;`).join('\n')}\nint main(){}\n` }, '');
    await page.keyboard.type('clear\nclang++ slow.cc -o slow\n'); await page.waitForTimeout(2500); await page.keyboard.press('Control+c'); await until(async () => /\$\s*$/.test((await screen(page)).trimEnd()), 'the prompt');
    const left = (await sh(page, 'ps -ef')).split('\n').filter(l => /cc1|slow\.cc/.test(l) && !/ended|exit|INT/i.test(l)); assert.deepEqual(left, [], 'the compiler behind the driver stopped too');
  });
  test('every form of main works, and a missing one is noticed when linking', async () => {
    const { page } = b; put({ 'm0.c': 'int main(void) { return 3; }', 'm2.c': 'int main(int c, char **v) { return c; }', 'm3.c': 'int main(int c, char **v, char **e) { return c + (*e != 0); }', 'none.c': 'int f(void) { return 1; }', 'm2.cc': 'int main(int c, char **v, char **) { return c; }' }, 'mains');
    assert.equal(await sh(page, 'cd mains; for f in m0.c m2.c m3.c m2.cc; do cc $f -o m && ./m x; echo "$f $?"; done; cc none.c -o none 2>&1 | head -n 1; cd ..', 60000), 'm0.c 3\nm2.c 2\nm3.c 3\nm2.cc 2\nwasm-ld: error: /usr/lib/wasm32-linux-musl/libstart.a(main_argc_argv.o): undefined symbol: main');
  });
  for (const target of ['', ' --target=wasm32-wasip1']) for (const [name, flags = ''] of [['processes'], ['posix'], ['linux'], ['ffi', '-lffi']]) test(`${name}.c does the same as on Linux${target}`, async () => {
    const { page } = b, source = path.join(ROOT, `tests/fixtures/${name}.c`), dir = tempFolder(); execFileSync('cc', ['-o', path.join(dir, 'p'), source, ...flags.split(' ').filter(Boolean)]); const want = execFileSync('./p', { cwd: dir, encoding: 'utf8' }); fs.rmSync(dir, { recursive: true });
    put({ 'p.c': fs.readFileSync(source, 'utf8') }, name); assert.equal(await sh(page, `cd ${name}; clang${target} -Wall -Werror p.c ${flags} -o p; echo "built $?"`, 60000), 'built 0'); assert.equal(await sh(page, './p > log 2>&1; cd ..; echo; sync', 60000), ''); assert.equal(fs.readFileSync(disk(`home/user/${name}/log`), 'utf8'), want);
  });
  // Clang writes this word by word: it took a minute.
  test('the text of a large header comes quickly, however it is taken', async () => {
    put({ 'all.cc': '#include <iostream>\nint last;\n' }, 'text'); await sh(b.page, 'cd ~/text; c++ -E all.cc > warm', 90000);
    const t = Date.now(); assert.equal(await sh(b.page, 'c++ -E all.cc > a; c++ -E all.cc | cat > b; c++ -E all.cc -o c; cmp a b && cmp a c && tail -n 1 a; c++ -S all.cc && grep -c last: all.s; cd', 90000), 'int last;\n1'); assert.ok(Date.now() - t < 45000, `${Date.now() - t} ms`);
  });
  test('optimizing while linking, and variables that several files declare', async () => {
    put({ 'jump.c': '#include <setjmp.h>\n#include <stdio.h>\nstatic jmp_buf b; static void __attribute__((noinline)) go(int n) { longjmp(b, n); }\nint main(void) { volatile int v = 3; int r = setjmp(b); if (!r) go(4); printf("%d\\n", v + r); return 0; }\n',
      'throw.cc': '#include <cstdio>\n#include <stdexcept>\nint f(int n) { if (n) throw std::runtime_error("caught"); return n; }\nint main(int c, char **) { try { f(c); } catch (std::exception &e) { puts(e.what()); } }\n',
      'one.c': 'int shared, own = 5; char text[9]; void set(void) { shared = 37; text[8] = 1; }\n', 'two.c': '#include <stdio.h>\nint shared, own; char text[9]; void set(void); int main(void) { set(); printf("%d %d\\n", shared + own, text[8]); return 0; }\n',
      'attr.h': '__attribute__((__common__)) int each;\n', 'a1.c': '#include "attr.h"\nvoid set(void) { each = 6; }\n', 'a2.c': '#include "attr.h"\n#include <stdio.h>\nvoid set(void); int main(void) { set(); printf("%d\\n", each); return 0; }\n',
      'go.sh': 'cc -flto -O2 jump.c -o j && ./j; c++ -flto -O2 throw.cc -o t && ./t\nfor o in "" -flto; do cc -fcommon -O2 -MD $o one.c two.c -o c && ./c; cc $o a1.c a2.c -o a && ./a; done; cc -fcommon -MD -g -c one.c && cat one.d\ncc one.c two.c -o no 2>&1 | grep -c "duplicate symbol"\n' }, 'common');
    assert.equal(await sh(b.page, 'cd ~/common; sh go.sh; cd', 90000), '7\ncaught\n42 1\n6\n42 1\n6\none.o: one.c\n3');
  });
  test('an object file is replaced as a whole, or not at all', async () => {
    put({ 'one.c': 'int f(void) { return 1; }\n', 'two.c': 'int f(void) { return 2; }\n', 'bad.c': 'int f(void) { return x; }\n', 'three.s': '.globl f\nf:\n.functype f () -> (i32)\ni32.const 3\nend_function\n', 'main.c': '#include <stdio.h>\nint f(void); int main(void) { printf("%d\\n", f()); }\n',
      'go.sh': 'cc -c main.c; cc -c one.c -o f.o; ln f.o kept.o; cc -c two.c -o f.o; cc f.o main.o -o t && ./t; cc kept.o main.o -o t && ./t\ncc -c bad.c -o f.o 2>/dev/null; echo "bad $?"; cc f.o main.o -o t && ./t; cc -c bad.c 2>/dev/null; ls bad.o 2>/dev/null\ncc -c one.c -o /dev/null; echo "null $?"; test -c /dev/null && echo device\ncc -c three.s && cc three.o main.o -o t && ./t\ncc -c -MD -MF - one.c; cc -c one.c -o - | cmp - one.o && echo same; cc -c one.c -o no/one.o 2>/dev/null; echo "folder $?"; ls *.tmp 2>/dev/null; true\n' }, 'objects');
    assert.equal(await sh(b.page, 'cd ~/objects; sh go.sh; cd', 90000), '2\n1\nbad 1\n2\nnull 0\ndevice\n3\none.o: one.c\nsame\nfolder 1');
  });
  test('files that are compiled alike share one plan, and what is wrong is still said each time', async () => {
    put({ 'one.c': '#include "n.h"\nint one(void) { return N; }\n', 'sub/two.c': '#include "n.h"\nint two(void) { return N + 1; }\n', 'main.c': '#include <stdio.h>\nint one(void), two(void);\nint main(void) { printf("%d %d\\n", one(), two()); }\n', 'a/n.h': '#define N 1\n', 'b/n.h': '#define N 5\n', 'bad.c': 'int f(void) { return x; }\n',
      'go.sh': `rm -rf ~/.cache/cc-plans
for i in a b; do cc -I$i -MMD -MF one.d -c one.c -o one.o && cc -I$i -MMD -MF two.d -c sub/two.c -o two.o && cc -c main.c && cc one.o two.o main.o -o p && ./p; cat two.d | tr -d '\\\\\\n' | tr -s ' '; echo; done
ls ~/.cache/cc-plans | wc -l
cc -Ia -c sub/two.c && ls two.o
for i in 1 2; do cc -c bad.c 2>&1 | grep -c "bad.c:1:.*undeclared"; cc -c none.c 2>&1 | grep -c "no such file"; cc -Wl,-x -c main.c 2>&1 | grep -c unused; done
C_INCLUDE_PATH=b cc -c one.c && echo found; cc -c one.c 2>/dev/null || echo missing
`.trim() + '\n' }, 'plans');
    assert.equal(await sh(b.page, 'cd ~/plans; bash go.sh; cd', 90000), '1 2\ntwo.o: sub/two.c a/n.h\n5 6\ntwo.o: sub/two.c b/n.h\n3\ntwo.o\n1\n1\n1\n1\n1\n1\nfound\nmissing');
  });
  // What the C library calls in URE is none of the program's business: these are names that it had taken once.
  test('a program has all names for itself that do not belong to C or POSIX', async () => {
    const functions = 'alarm_computing alarm_real borrow call_ure computed_ms deeper exit_thread interrupt_thread poll_signals start_thread take_signals tell_kernel wait_for wait_for_signal wait_thread wake_thread yield_thread'.split(' ');
    put({ 'names.c': `#include <pthread.h>\n#include <signal.h>\n#include <stdio.h>\n#include <sys/wait.h>\n#include <unistd.h>\nlong fill = -8, start_size = 3; static int mine;\n${functions.map(f => `int ${f}(void) { return ++mine; }`).join('\n')}\nstatic void *run(void *a) { usleep(1000); return a; }\nstatic void note(int n) { }\nint main(void) { pthread_t t; void *r = 0; int s = 0; signal(SIGALRM, note); alarm(1); pause(); pthread_create(&t, 0, run, &t); pthread_join(t, &r); pid_t p = fork(); if (!p) _exit(7); waitpid(p, &s, 0); printf("%d %d %d %ld\\n", mine, r == &t, WEXITSTATUS(s), fill + start_size); return ${functions.map(f => `${f}()`).join(' + ')} != 153; }\n` }, 'names');
    assert.equal(await sh(b.page, 'cd ~/names; cc -pthread names.c -o names && ./names; echo "ended $?"; cd', 60000), '0 1 7 -5\nended 0');
  });
  test('pkg-config says what a library needs', async () => {
    put({ 'lib/pkgconfig/pear.pc': 'prefix=/home/user/pc\nName: pear\nDescription: A fruit\nVersion: 2.5\nCflags: -I${prefix}/include -DPEARS=3\nLibs: -L${prefix}/lib -lpear\nLibs.private: -lm\nRequires.private: libffi\n', 'include/pear.h': 'int pear(void);\n', 'pear.c': 'int pear(void) { return 14 * PEARS; }\n',
      'main.c': '#include <pear.h>\n#include <stdio.h>\nint main(void) { printf("%d\\n", pear()); }\n',
      'go.sh': 'export PKG_CONFIG_PATH=~/pc/lib/pkgconfig\npkg-config --modversion pear\npkg-config --exists "pear >= 3" || echo older\npkg-config --exists libffi && echo ffi\npkg-config --exists curious || echo none\npkg-config --libs --static pear\ncc -c pear.c $(pkg-config --cflags pear) && ar rcs lib/libpear.a pear.o && cc main.c $(pkg-config --cflags --libs pear) -o main && ./main\nunset PKG_CONFIG_PATH; export LIBRARY_PATH=~/pc/lib; rm main; pkg-config --libs ~/pc/lib/pkgconfig/pear.pc; cc main.c -Iinclude -lpear -o main && ./main\n' }, 'pc');
    assert.equal(await sh(b.page, 'cd ~/pc; sh go.sh; cd', 60000), '2.5\nolder\nffi\nnone\n-L/home/user/pc/lib -lpear -lm -lffi\n42\n-lpear\n42');
  });
  // Children that go on beside their parent, from wherever `fork` was called.
  for (const optimize of ['', ' -O2']) test(`forks.c does the same as on Linux${optimize}`, async () => {
    const { page } = b, source = path.join(ROOT, 'tests/fixtures/linux/forks.c'), dir = tempFolder(), name = `forks${optimize.trim()}`; execFileSync('cc', ['-w', '-D_GNU_SOURCE', '-o', path.join(dir, 'p'), source]); fs.mkdirSync(path.join(dir, 'work')); const want = execFileSync('../p', { cwd: path.join(dir, 'work'), encoding: 'utf8' }); fs.rmSync(dir, { recursive: true });
    put({ 'p.c': fs.readFileSync(source, 'utf8'), 'work/none': '' }, name); assert.equal(await sh(page, `cd ~/${name}; cc -w -D_GNU_SOURCE${optimize} p.c -o p; echo "built $?"`, 60000), 'built 0');
    assert.equal(await sh(page, 'cd work; rm none; ../p > ../log 2>&1; echo "ended $?"; cd; sync', 60000), 'ended 0'); assert.equal(fs.readFileSync(disk(`home/user/${name}/log`), 'utf8'), want);
  });
  for (const target of ['', ' --target=wasm32-wasip1']) for (const [name, native] of [['threads.c', 'cc'], ['threads.cc', 'c++']]) test(`${name} does the same as on Linux${target}`, async () => {
    const { page } = b, source = path.join(ROOT, 'tests/fixtures', name), dir = tempFolder(), sorted = s => s.split('\n').sort().join('\n'); execFileSync(native, ['-w', '-pthread', '-o', path.join(dir, 'p'), source]); const want = execFileSync('./p', { cwd: dir, encoding: 'utf8' }); fs.rmSync(dir, { recursive: true });
    put({ [name]: fs.readFileSync(source, 'utf8') }, 'threads'); assert.equal(await sh(page, `cd threads; ${native}${target} -O2 -Wall -Werror -pthread ${name} -o p; echo "built $?"`, 120000), 'built 0');
    const t = Date.now(); assert.equal(await sh(page, './p > log 2>&1; echo "code $?"; cd ..; sync', 60000), 'code 0', fs.existsSync(disk('home/user/threads/log')) ? fs.readFileSync(disk('home/user/threads/log'), 'utf8') : ''); console.log(`${build}: ${name}: ${Date.now() - t} ms`); assert.equal(sorted(fs.readFileSync(disk('home/user/threads/log'), 'utf8')), sorted(want));
  });
  test('GNU make does the same as on Linux, and builds C projects', async () => {
    const { page } = b, dir = tempFolder(), project = path.join(ROOT, 'tests/fixtures/make'), plain = s => s.replace(/directory '.*?\/make/g, "directory 'make").replace(/time \d+ s/g, 'time N s');
    assert.match(execFileSync('make', ['--version'], { encoding: 'utf8' }), /^GNU Make 4\.4\.1\n/, 'the reference is the same version'); fs.cpSync(project, path.join(dir, 'make'), { recursive: true }); const want = execFileSync('/bin/bash', ['--posix', 'run.sh'], { cwd: path.join(dir, 'make'), encoding: 'utf8', env: { PATH: '/usr/bin', HOME: '/' } }); fs.rmSync(dir, { recursive: true });
    fs.cpSync(project, disk('home/user/make'), { recursive: true });
    assert.equal(await sh(page, 'cd make; sh run.sh > log; cd ..; sync; echo ready', 120000), 'ready'); assert.equal(plain(fs.readFileSync(disk('home/user/make/log'), 'utf8')), plain(want));
    put({ ...C, 'Makefile': 'CFLAGS = -O2 -Wall\nrpn: rpn.o stack.o\nrpn.o stack.o: stack.h\n' }, 'built'); assert.equal(await sh(page, 'cd built; make LDLIBS=-lm; mkdir -p log; echo 2 3 + | ./rpn; make; touch stack.c; sleep 0.1; make -j2 | head -n 1; cd ..', 120000), 'cc -O2 -Wall   -c -o rpn.o rpn.c\ncc -O2 -Wall   -c -o stack.o stack.c\ncc   rpn.o stack.o  -lm -o rpn\n5\nmake: \'rpn\' is up to date.\ncc -O2 -Wall   -c -o stack.o stack.c');
  });
  test('the Paint example builds, draws what the mouse does, and closes', async () => {
    const { page } = b; assert.equal(await sh(page, 'clang -Wall -Wextra -Werror -O2 /usr/share/ure/examples/paint.c -o paint; echo "built $?"', 60000), 'built 0');
    await page.keyboard.type('clear\n./paint\n'); const w = win(page, 'program'); await w.waitFor(); const c = w.locator('canvas'); await until(async () => (await c.getAttribute('width')) === '480', 'the first picture'); const at = await c.boundingBox(), px = (x, y) => c.evaluate((c, [x, y]) => [...c.getContext('2d').getImageData(x, y, 1, 1).data].join(), [x, y]);
    await page.mouse.move(at.x + 100, at.y + 100); await page.mouse.down(); await page.mouse.move(at.x + 200, at.y + 150, { steps: 5 }); await page.mouse.up(); await until(async () => (await px(150, 125)) === '29,38,48,255', () => px(150, 125)); assert.equal(await px(300, 300), '255,255,255,255');
    await page.keyboard.press('2'); await page.mouse.click(at.x + 300, at.y + 300); await until(async () => (await px(300, 300)) === '229,99,80,255', () => px(300, 300)); await w.locator('.close').click(); await w.waitFor({ state: 'detached' }); await until(async () => (await screen(page)).includes('480 by 320'), () => screen(page));
  });
  // OpenGL ES over WebGL2 (ADR 0025): a red triangle on blue, read back by the program and seen on the page.
  test('the OpenGL ES example builds, draws with the GPU, and shows it in its window', async () => {
    const { page } = b; assert.equal(await sh(page, 'clang -Wall -Wextra -Werror -O2 /usr/share/ure/examples/triangle.c -o triangle; echo "built $?"', 60000), 'built 0');
    await page.keyboard.type('clear\n./triangle\n'); const w = win(page, 'program'); await w.waitFor(); const c = w.locator('canvas');
    await until(async () => (await screen(page)).includes('error 0x'), () => screen(page), 30000);
    const said = await screen(page);
    assert.match(said, /EGL 1\.4\nGL OpenGL ES 3\.0 URE \(WebGL 2\.0\)\nfound glClear by name: yes\nmiddle 255,0,0,255\ncorner 0,0,255,255\nerror 0x0/);
    const px = (x, y) => c.evaluate((c, [x, y]) => [...c.getContext('2d').getImageData(x, y, 1, 1).data].join(), [x, y]), mid = () => c.evaluate(c => [...c.getContext('2d').getImageData(c.width >> 1, c.height >> 1, 1, 1).data].join());
    await until(async () => (await mid()) === '255,0,0,255', mid); assert.equal(await px(2, 2), '0,0,255,255');
    const size = await c.evaluate(c => `${c.width} by ${c.height}`);
    await w.locator('.close').click(); await w.waitFor({ state: 'detached' }); await until(async () => (await screen(page)).includes(size), () => screen(page));
  });
  // What WebGL lacks and gl.js makes: BGRA textures (Prism's), and pixels skipped by glPixelStorei.
  test('OpenGL ES: BGRA textures and skipped pixels, read back from a framebuffer', async () => {
    put({ 'bgra.c': String.raw`#include <EGL/egl.h>
#include <GLES2/gl2ext.h>
#include <stdio.h>
#include <string.h>
int main(void) {
  EGLDisplay d = eglGetDisplay(EGL_DEFAULT_DISPLAY); EGLConfig c; EGLint n;
  const EGLint want[] = { EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_NONE }, size[] = { EGL_WIDTH, 4, EGL_HEIGHT, 4, EGL_NONE }, version[] = { EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE };
  if (!eglInitialize(d, NULL, NULL) || !eglChooseConfig(d, want, &c, 1, &n)) return 1;
  EGLSurface s = eglCreatePbufferSurface(d, c, size);
  if (!eglMakeCurrent(d, s, s, eglCreateContext(d, c, EGL_NO_CONTEXT, version))) return 2;
  printf("BGRA: %s\n", strstr((const char *) glGetString(GL_EXTENSIONS), "GL_EXT_texture_format_BGRA8888") ? "yes" : "no");
  /* Three BGRA pixels, of which the first is skipped. */
  const unsigned char bgra[] = { 9, 9, 9, 9, 1, 2, 3, 255, 10, 20, 30, 255 };
  GLuint t, f; unsigned char out[12] = { 0 };
  glGenTextures(1, &t); glBindTexture(GL_TEXTURE_2D, t);
  glPixelStorei(GL_UNPACK_SKIP_PIXELS, 1);
  glTexImage2D(GL_TEXTURE_2D, 0, GL_BGRA_EXT, 2, 1, 0, GL_BGRA_EXT, GL_UNSIGNED_BYTE, bgra);
  glPixelStorei(GL_UNPACK_SKIP_PIXELS, 0);
  glGenFramebuffers(1, &f); glBindFramebuffer(GL_FRAMEBUFFER, f); glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0);
  glPixelStorei(GL_PACK_SKIP_PIXELS, 1);
  glReadPixels(0, 0, 2, 1, GL_RGBA, GL_UNSIGNED_BYTE, out);
  for (int i = 0; i < 12; i++) printf("%d%s", out[i], i == 11 ? "\n" : i % 4 == 3 ? " " : ",");
  printf("error 0x%x\n", glGetError());
}
` }, 'gl');
    assert.equal(await sh(b.page, 'cd gl; clang -Wall -Werror bgra.c -o bgra && ./bgra; cd ..', 60000), 'BGRA: yes\n0,0,0,0 3,2,1,255 30,20,10,255\nerror 0x0');
  });
  test('sound: a program plays a tone at the pace it is heard, and the page plays what it wrote', async () => {
    put({ 'tone.c': TONE }, 'sound');
    assert.equal(await sh(b.page, 'cd sound; clang -Wall -Werror tone.c -o tone && ./tone 2>time.txt; echo "exit $?"; cd ..', 60000), 'ahead by a quarter second at most: yes\nthe writes took as long as the sound: yes\nleft after draining: 0\nexit 0');
    console.log(`${build}: ${fs.readFileSync(disk('home/user/sound/time.txt'), 'utf8').trim()}`);
    assert.deepEqual(await heard(b.page), { rates: [48000], channels: [2], frames: 48000, hz: 440, left: 0.5, right: 0.25 });
  });
  // Browsers start sound only once the user has touched the page; until then programs must not stop.
  test('sound: where the browser will not play, a program still keeps time, silently', async () => {
    const never = () => { const Real = AudioContext; window.AudioContext = function () { const c = new Real(); c.suspend(); c.resume = () => Promise.resolve(); Object.defineProperty(c, 'state', { get: () => 'suspended' }); return c; }; };
    const other = tempFolder(), n = await boot({ build, folder: other, init: never });
    try {
      await terminal(n.page); fs.mkdirSync(path.join(other, 'home/user/sound')); fs.copyFileSync(disk('home/user/sound/tone'), path.join(other, 'home/user/sound/tone'));
      assert.equal(await sh(n.page, 'sound/tone 2>/dev/null; echo "exit $?"', 30000), 'ahead by a quarter second at most: yes\nthe writes took as long as the sound: yes\nleft after draining: 0\nexit 0');
    } finally { await n.close(); fs.rmSync(other, { recursive: true, force: true }); }
  });
  test('without WebGL2 the example is told there is no GPU', async () => {
    const other = tempFolder(), n = await boot({ build, folder: other, args: ['--disable-gpu', '--disable-software-rasterizer'] });
    try {
      await terminal(n.page); fs.copyFileSync(disk('home/user/triangle'), path.join(other, 'home/user/triangle'));
      assert.equal(await sh(n.page, './triangle; echo "exit $?"', 30000), 'no GPU: EGL error 0x3001\nexit 2');
    } finally { await n.close(); fs.rmSync(other, { recursive: true, force: true }); }
  });
  test('removing the package leaves the projects', async () => {
    assert.match(await sh(b.page, 'pkg remove pkgconf python make lua clang js browser gnu nano toybox bash tzdata terminfo zlib unzip; pkg list; ls rpn/rpn', 60000), /^Removed pkgconf\.\nRemoved python\.\nRemoved make\.\nRemoved lua\.\nRemoved clang\.\nRemoved js\.\nRemoved browser\.\nRemoved gnu\.\nRemoved nano\.\nRemoved toybox\.\nRemoved bash\.\nRemoved tzdata\.\nRemoved terminfo\.\nRemoved zlib\.\nRemoved unzip\.\nNo packages are installed\.\nrpn\/rpn$/); await until(() => /^\/usr\/bin\/cc$/m.test(fs.readFileSync(removedList(disk('')), 'utf8')), 'the note of what is gone', 30000);
  });
});
