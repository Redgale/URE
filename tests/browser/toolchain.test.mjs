// C and C++ inside URE: the package is installed through Files, then used from the terminal. Needs `cargo xtask build` and `cargo xtask packages`.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { ROOT, app, boot, screen, sh, tempFolder, terminal, until, win } from './helpers.mjs';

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

for (const build of ['st', 'mt']) describe(`C and C++, ${build}`, { timeout: 400000 }, () => {
  let b, folder;
  const disk = (...p) => path.join(folder, ...p), put = (files, dir) => { fs.mkdirSync(disk('home/user', dir), { recursive: true }); for (const [n, s] of Object.entries(files)) fs.writeFileSync(disk('home/user', dir, n), s); };
  const timed = async (what, f) => { const t = Date.now(), r = await f(); console.log(`${build}: ${what}: ${Date.now() - t} ms`); return r; };
  before(async () => {
    folder = tempFolder(); b = await boot({ build, folder, viewport: { width: 1500, height: 900 } }); const { page } = b;
    fs.copyFileSync(path.join(ROOT, 'dist/clang.urepkg'), disk('home/user/clang.urepkg'));
    await app(page, 'Files'); await win(page, 'files').locator('.file:has-text("clang.urepkg")').dblclick();
    const d = page.locator('dialog'); await d.waitFor(); assert.match(await d.innerText(), /C and C\+\+ compiler \(Clang, LLD\).*22\.1\.6.*Apache-2\.0 WITH LLVM-exception/s);
    await d.locator('button:has-text("Install")').click();
    await timed('installing', () => page.locator('.term-screen:has-text("Installed clang 22.1.6")').waitFor({ timeout: 180000 }));
    await page.keyboard.press('Enter'); await win(page, 'files').locator('.close').click(); await terminal(page); await page.keyboard.press('Alt+Shift+ArrowUp');
    await until(() => fs.existsSync(disk('var/packages/clang.json')) && JSON.parse(fs.readFileSync(disk('var/packages/clang.json'), 'utf8')).complete, 'the package record', 60000);
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('the installed package is complete', async () => { assert.equal(await sh(b.page, 'pkg check; clang --version | head -n 1 | cut -d " " -f 1-3', 60000), 'clang: ok\nclang version 22.1.6'); });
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
    const left = (await sh(page, 'ps')).split('\n').filter(l => /cc1|slow\.cc/.test(l) && !/ended|exit|INT/i.test(l)); assert.deepEqual(left, [], 'the compiler behind the driver stopped too');
  });
  test('programs start, connect, wait for and stop other programs, as on Linux', async () => {
    const { page } = b, source = path.join(ROOT, 'tests/fixtures/processes.c'), dir = tempFolder(); execFileSync('cc', ['-o', path.join(dir, 'p'), source]); const want = execFileSync('./p', { cwd: dir, encoding: 'utf8' }); fs.rmSync(dir, { recursive: true });
    put({ 'p.c': fs.readFileSync(source, 'utf8') }, 'p'); assert.equal(await sh(page, 'cd p; clang -Wall -Werror p.c -o p; echo "built $?"', 60000), 'built 0'); assert.equal(await sh(page, './p > log 2>&1; cd ..; echo; sync', 60000), ''); assert.equal(fs.readFileSync(disk('home/user/p/log'), 'utf8'), want);
  });
  test('the Paint example builds, draws what the mouse does, and closes', async () => {
    const { page } = b; assert.equal(await sh(page, 'clang -Wall -Wextra -Werror -O2 /usr/share/ure/examples/paint.c -o paint; echo "built $?"', 60000), 'built 0');
    await page.keyboard.type('clear\n./paint\n'); const w = win(page, 'program'); await w.waitFor(); const c = w.locator('canvas'); await until(async () => (await c.getAttribute('width')) === '480', 'the first picture'); const at = await c.boundingBox(), px = (x, y) => c.evaluate((c, [x, y]) => [...c.getContext('2d').getImageData(x, y, 1, 1).data].join(), [x, y]);
    await page.mouse.move(at.x + 100, at.y + 100); await page.mouse.down(); await page.mouse.move(at.x + 200, at.y + 150, { steps: 5 }); await page.mouse.up(); await until(async () => (await px(150, 125)) === '29,38,48,255', () => px(150, 125)); assert.equal(await px(300, 300), '255,255,255,255');
    await page.keyboard.press('2'); await page.mouse.click(at.x + 300, at.y + 300); await until(async () => (await px(300, 300)) === '229,99,80,255', () => px(300, 300)); await w.locator('.close').click(); await w.waitFor({ state: 'detached' }); await until(async () => (await screen(page)).includes('480 by 320'), () => screen(page));
  });
  test('removing the package leaves the projects', async () => {
    assert.match(await sh(b.page, 'pkg remove clang; pkg list; ls rpn/rpn', 60000), /^Removed clang\.\nNo packages are installed\.\nrpn\/rpn$/); await until(() => !fs.existsSync(disk('usr/lib/llvm')), 'the files to be gone from disk', 30000); assert.ok(fs.existsSync(disk('usr/bin')));
  });
});
