// Loading shared libraries. They and the programs are compiled inside URE.
import assert from 'node:assert/strict';
import { after, before, describe, test } from 'node:test';
import fs from 'node:fs';
import path from 'node:path';
import { boot, sh, tempFolder, terminal, until } from './helpers.mjs';

const FILES = {
  'build.sh': 'set -e\nfor n in plugin base:libbase bad; do cc -shared -fPIC ${n%:*}.c -o ${n#*:}.so; done\ncc -shared -fPIC user.c -L. -lbase -o libuser.so\ncc -rdynamic main.c -ldl -o main\n',
  'plugin.c': String.raw`#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
int counter = 1; static int hidden = 7; extern int shared; extern int twice(int); extern int missing(void) __attribute__((weak));
static int add_hidden(int a) { return a + hidden; }
int (*own)(int) = add_hidden; int (*from_c)(const char *) = puts; int *pointer = &counter;
__attribute__((constructor)) static void first(void) { counter += 10; }
int same(int (*f)(const char *)) { return f == from_c && f == puts; }
int work(int a) { char *s = strdup("text"); counter += a; *pointer += 1; errno = 3; shared = own(a); printf("%s %d %d\n", s, twice(counter), missing ? 1 : 0); free(s); return shared; }
int waits(void) { int p[2]; char b; pipe(p); if (write(p[1], "x", 1) != 1 || read(p[0], &b, 1) != 1) return -1; usleep(20000); return b; }
`,
  'base.c': 'int base_value = 5; int base(void) { return base_value; }\n',
  'user.c': 'extern int base(void), base_value; int use(void) { base_value++; return base() * 10; }\n',
  'bad.c': 'extern int nobody(void); int f(void) { return nobody(); }\n',
  'main.c': String.raw`#include <dlfcn.h>
#include <errno.h>
#include <stdio.h>
int shared = 1; int twice(int a) { return 2 * a; }
#define SYM(h, n) ({ void *p = dlsym(h, n); if (!p) { printf("%s\n", dlerror()); return 1; } p; })
int main(void) {
  void *h = dlopen("./plugin.so", RTLD_NOW); if (!h) { printf("%s\n", dlerror()); return 1; }
  int *counter = SYM(h, "counter"), (*work)(int) = SYM(h, "work"), (*same)(int (*)(const char *)) = SYM(h, "same"), (*waits)(void) = SYM(h, "waits");
  printf("%d\n", *counter); fflush(stdout); int r = work(4); printf("%d %d %d %d\n", r, shared, errno, *counter); printf("%d %c\n", same(puts), waits());
  printf("%d %d\n", dlopen("plugin.so", RTLD_NOW) != NULL, dlopen("../user/plugin.so", RTLD_NOW) == h);
  printf("%d %s\n", dlsym(h, "nothing") == NULL, dlerror()); printf("%d %d\n", dlerror() == NULL, dlsym(dlopen(NULL, 0), "twice") == (void *)twice);
  h = dlopen("./libuser.so", RTLD_LAZY); if (!h) { printf("%s\n", dlerror()); return 1; } int (*use)(void) = SYM(h, "use"); printf("%d\n", use()); printf("%d\n", dlsym(RTLD_DEFAULT, "use") == NULL);
  for (int i = 0; i < 3; i++) { const char *n[] = {"./none.so", "./main.c", "./bad.so"}; printf("%d %s\n", dlopen(n[i], RTLD_NOW) == NULL, dlerror()); }
}
`,
};
for (const build of ['st', 'mt']) for (const target of ['WASI', 'Linux']) describe(`shared libraries for ${target} (${build})`, () => {
  let o, page, folder;
  const home = f => path.join(folder, 'home/user', f);
  // The programs and libraries of a target only fit each other.
  const write = (n, t) => fs.writeFileSync(home(n), target === 'Linux' && n.endsWith('.sh') ? t.replace(/(?<![\w.])(cc|c\+\+) (?=-|plain|[\w]+\.c)/g, '$1 --target=wasm32-linux-musl ') : t);
  before(async () => { folder = tempFolder(); o = await boot({ build, folder, packages: true }); page = o.page; await until(() => fs.existsSync(path.join(folder, 'var/state/builtin.json')), 'the packages', 180000); await terminal(page); for (const [n, t] of Object.entries(FILES)) write(n, t); });
  after(() => o?.close());

  test('compiling them', async () => {
    assert.equal(await sh(page, 'sh build.sh; echo $?', 60000), '0');
  });
  test('a program uses what they contain, and they use what the program contains', async () => {
    assert.equal(await sh(page, './main'), ['11', 'text 32 0', '11 11 3 16', '1 x', '0 1', '1 /home/user/plugin.so: undefined symbol: nothing', '1 1', '60', '1', '1 ./none.so: No such file or directory', '1 ./main.c: not a WebAssembly library', '1 ./bad.so: undefined symbol: nobody'].join('\n'));
  });
  // As on Linux, `cc main.c -lname` finds libname.so, and the program loads it before anything of its own runs. None of the program is
  // compiled for that: it has its own copies of the library's variables, and one address for each function.
  if (target === 'Linux') test('programs that are linked with shared libraries by name', async () => {
    fs.mkdirSync(home('named/lib'), { recursive: true });
    write('named/base.c', 'int depth = 3; int base(int a) { return a * depth; }\n');
    write('named/first.c', String.raw`#include <stdio.h>
int count = 7; char title[20] = "library"; extern char heading[20] __attribute__((weak, alias("title"))); static int inner = 3; const char *const names[] = {"zero", "one"}; _Thread_local int each = 5;
extern int base(int);
__attribute__((constructor)) static void begin(void) { printf("library, "); count++; }
int first(int a) { count++; return base(a) + inner; }
double half(double a, long long b) { return (a + b) / 2; }
int (*address(void))(int) { return first; } int *place(void) { return &count; } int next(void) { return ++each; }
int ask(int (*f)(int)) { return f(1) * 10 + (f == first); }
`);
    write('named/main.c', String.raw`#include <pthread.h>
#include <stdio.h>
#include <sys/wait.h>
#include <unistd.h>
extern int count; extern char title[], heading[]; extern const char *const names[]; int first(int), ask(int (*)(int)), next(void); double half(double, long long); int (*address(void))(int); int *place(void);
int (*table[])(int) = {first}; int *pointer = &count; static int own(int a) { return a + 1; }
__attribute__((constructor)) static void begin(void) { printf("program %d\n", count); }
static void *run(void *a) { printf("%d\n", next()); return a; }
int main(void) {
  int r = first(2); printf("%d %d %s %s %.1f\n", r, count, title, names[1], half(1, 4)); count = 40; first(0); title[0] = 'L';
  printf("%d %d %d %s\n", count, place() == &count && pointer == &count, address() == first && table[0] == first, heading);
  printf("%d %d %d\n", ask(first), ask(table[0]), ask(own)); next(); pthread_t t; pthread_create(&t, 0, run, 0); pthread_join(t, 0); fflush(stdout);
  if (!vfork()) _exit(first(1));
  int s; wait(&s); printf("%d %d\n", WEXITSTATUS(s), count);
}
`);
    write('named/build.sh', `cd named; cc -shared -fPIC base.c -o lib/libbase.so && cc -shared -fPIC first.c -Llib -lbase '-Wl,-rpath,$ORIGIN' -o lib/libfirst.so && cc -Wall -Werror main.c -Llib -lfirst '-Wl,-rpath,$ORIGIN/lib' -Wl,-rpath-link,lib -o main && ./main; echo "$?"
cc main.c -Llib -lfirst -Wl,-rpath-link,lib -o plain; ./plain; echo $?; LD_LIBRARY_PATH=lib ./plain | tail -n 1; cp lib/libbase.so lib/libfirst.so; ./main 2>&1 | cut -c1-100; ls
echo 'int first(int a) { return 99; } int count;' > static.c; cc -c static.c && ar rcs lib/libtwo.a static.o; echo 'int first(int); int main() { return first(0); }' > two.c; cc two.c -Llib -ltwo -o two; ./two; echo $?
cp lib/libbase.so lib/libtwo.so; cc two.c -Llib -ltwo -o two 2>&1 | grep -o 'undefined.*'; cc -static two.c -Llib -ltwo -o two; ./two; echo $?\n`);
    assert.equal(await sh(page, '(sh named/build.sh) > named.log 2>&1; sync', 90000), ''); assert.equal(fs.readFileSync(home('named.log'), 'utf8'), `library, program 8
9 9 library one 2.5
41 1 1 Library
61 61 20
6
6 44
0
./plain: error while loading shared libraries: libfirst.so: cannot open shared object file: No such file or directory
127
6 44
./main: symbol lookup error: ./main: undefined symbol: first
base.c
build.sh
first.c
lib
main
main.c
plain
99
undefined symbol: first
99
`);
  });
  // Each thread starts with the values that the library was loaded with, also when the thread is older than the library.
  test('thread-local variables: each thread has its own, in the program, in code for libraries, and in a library', async () => {
    const own = 'static int other[3] = {1, 2, 3}; static _Thread_local int big[40], n = 41; _Thread_local int seen = 5; int *NAME(void) { n++; seen++; big[7] = other[1]; return &n; }\n';
    write('lib.c', own.replace('NAME', 'next')); write('part.c', own.replace('NAME', 'part'));
    write('tls.c', '#include <dlfcn.h>\n#include <pthread.h>\n#include <stdio.h>\n#include <unistd.h>\nint *part(void); static int *(*next)(void), fds[2];\nstatic void *run(void *a) { int *p = part(), *q = next(); printf("%d %d\\n", *p, *q); return p; }\nstatic void *early(void *a) { char c; read(fds[0], &c, 1); printf("early %d\\n", *next()); return 0; }\nint main(void) { pthread_t e, t; pipe(fds); pthread_create(&e, 0, early, 0); void *h = dlopen("./lib.so", 2), *a = part(), *b; next = dlsym(h, "next"); next(); for (int i = 0; i < 2; i++) { pthread_create(&t, 0, run, 0); pthread_join(t, &b); printf("%d\\n", a != b); } run(0); fflush(stdout); write(fds[1], "x", 1); pthread_join(e, 0); }\n');
    write('tls.sh', 'cc -shared -fPIC lib.c -o lib.so && cc -fPIC -c part.c && cc -rdynamic -pthread tls.c part.o -o tls && ./tls\n');
    assert.equal(await sh(page, 'sh tls.sh', 60000), '42 42\n1\n42 42\n1\n43 43\nearly 42');
  });
  // As on Linux: a weak function, such as an inline one in C++, is the library's own unless the program or an earlier library has it.
  // It may wait, as a call into Java from JNI code may.
  test("a library's weak functions: its own, unless the program has one", async () => {
    write('weak.c', '#include <unistd.h>\n__attribute__((weak)) int helper(void) { usleep(1000); return 7; } __attribute__((weak)) int twice(int a) { return -1; }\nint (*where(void))(void) { return helper; } int use_weak(void) { return helper() * 100 + twice(3); }\n');
    write('weakmain.c', '#include <dlfcn.h>\n#include <stdio.h>\nint twice(int a) { return 2 * a; }\nint main(void) { void *h = dlopen("./weak.so", 2); if (!h) { printf("%s\\n", dlerror()); return 1; } int (*use)(void) = dlsym(h, "use_weak"); void *(*where)(void) = dlsym(h, "where"); printf("%d %d\\n", use(), where() == dlsym(h, "helper")); }\n');
    write('weak.sh', 'cc -shared -fPIC weak.c -o weak.so && cc -rdynamic weakmain.c -o weakmain && ./weakmain\n');
    assert.equal(await sh(page, 'sh weak.sh', 60000), '706 1');
  });
  // The linker in URE (LLD 22) misplaces a library's constants when thread-local variables that start at zero come first in its data.
  test('a library whose thread-local variables all start at zero reads its own constants', async () => {
    write('zero.c', 'static _Thread_local int calls; const char *f(void) { calls++; return calls == 1 ? "first" : "again"; }\n');
    write('zeromain.c', '#include <dlfcn.h>\n#include <stdio.h>\nint main(void) { void *h = dlopen("./zero.so", 2); const char *(*f)(void) = dlsym(h, "f"); printf("%s ", f()); printf("%s\\n", f()); }\n');
    write('zero.sh', 'cc -shared -fPIC zero.c -o zero.so && cc -rdynamic zeromain.c -o zeromain && ./zeromain\n');
    assert.equal(await sh(page, 'sh zero.sh', 60000), 'first again');
  });
  // Each C++ library contains its own copy of the C++ runtime, made for libraries.
  if (target === 'Linux') test('functions are called through pointers of another type, within a library and between it and the program', async () => {
    write('kinds.c', `#include <stdio.h>
typedef void (*Each)(void *item, void *data);
static void one(void *a) { printf("one %s\\n", (char *)a); } static void none(void) { puts("none"); }
void each(void **l, Each f, void *data) { for (; *l; l++) f(*l, data); }
void own(void **l) { each(l, (Each)one, l); each(l, (Each)none, l); }
int (*give(void))(int, int) { return (int (*)(int, int))none; }\n`);
    write('calls.c', `#include <stdio.h>
void each(void **, void (*)(void *, void *), void *); void own(void **); int (*give(void))(int, int);
static int count; static int mine(char *s) { printf("mine %s\\n", s); return ++count; }
int main(void) { void *l[] = {"a", "b", 0}; own(l); each(l, (void (*)(void *, void *))mine, l); printf("%d %d\\n", count, give()(1, 2)); }\n`);
    write('calls.sh', 'cc -shared -fPIC kinds.c -o libkinds.so && cc -w calls.c -L. -Wl,-rpath,. -lkinds -o calls && ./calls\n');
    assert.equal(await sh(page, 'sh calls.sh', 60000), 'one a\none b\nnone\nnone\nmine a\nmine b\nnone\n2 0');
  });
  test('a C++ library: strings, and exceptions it throws and catches itself', async () => {
    write('cxx.cc', '#include <stdexcept>\n#include <string>\nextern "C" int parse(const char *s) { try { return std::stoi(s); } catch (const std::invalid_argument &e) { return -1; } }\nextern "C" const char *name(void) { static std::string n = std::string("lib") + "cxx"; return n.c_str(); }\n');
    write('cxxmain.c', '#include <dlfcn.h>\n#include <stdio.h>\nint main(void) { void *h = dlopen("./libcxx.so", 2); if (!h) { printf("%s\\n", dlerror()); return 1; } int (*parse)(const char *) = dlsym(h, "parse"); const char *(*name)(void) = dlsym(h, "name"); printf("%s %d %d\\n", name(), parse("42"), parse("x")); }\n');
    write('cxx.sh', 'c++ -shared -fPIC cxx.cc -o libcxx.so && cc -rdynamic cxxmain.c -o cxxmain && ./cxxmain\n');
    assert.equal(await sh(page, 'sh cxx.sh', 60000), 'libcxx 42 -1');
  });
  // A C++ library has thread-local variables of its own (its exceptions are one), and so may a library it is linked with: the linker
  // must not take the other's for its own, and each thread has its own in both.
  test('a C++ library linked with a library: both have thread-local variables, which are each thread\'s own', async () => {
    write('count.c', '__thread int counted = 100;\nint count(void) { return ++counted; }\n');
    write('counter.cc', '#include <stdexcept>\nextern "C" int count(void);\nstatic thread_local int mine = 5;\nextern "C" int both(void) { try { if (count() < 0) throw std::runtime_error("no"); return ++mine * 1000 + count(); } catch (const std::exception &) { return -1; } }\n');
    write('countmain.c', '#include <dlfcn.h>\n#include <pthread.h>\n#include <stdio.h>\nstatic int (*both)(void);\nstatic void *run(void *a) { printf("thread %d\\n", both()); return a; }\nint main(void) { void *h = dlopen("./libcounter.so", 2); if (!h) { printf("%s\\n", dlerror()); return 1; } both = dlsym(h, "both"); printf("main %d\\n", both()); pthread_t t; pthread_create(&t, 0, run, 0); pthread_join(t, 0); printf("main %d\\n", both()); }\n');
    write('count.sh', 'cc -shared -fPIC count.c -o libcount.so && c++ -shared -fPIC counter.cc -L. -lcount -o libcounter.so && cc -rdynamic -pthread countmain.c -o countmain && ./countmain\n');
    assert.equal(await sh(page, 'sh count.sh', 120000), 'main 6102\nthread 6102\nmain 7104');
  });
  // Built with headers other than URE's, a library asks for GL's and EGL's functions by name alone (ADR 0025).
  // Taking a function's address, as GL loaders do, needs a place for it in the program's table.
  test('a library built with other GL headers gets them from URE, by call and by address', async () => {
    write('gl.c', '#include <EGL/egl.h>\nextern int eglGetError(void); extern unsigned glGetError(void); extern void glClearColor(float, float, float, float);\nunsigned (*volatile error)(void) = glGetError; void (*volatile clear)(float, float, float, float) = glClearColor;\nint probe(void) { clear(0, 0, 0, 1); EGLint (*e)(void) = (EGLint (*)(void))eglGetProcAddress("eglGetError"); return e() * 10 + (int)error() + (error == (void *)glGetError) * 1000000; }\n');
    write('glmain.c', '#include <dlfcn.h>\n#include <stdio.h>\nint main(void) { void *h = dlopen("./libgl-user.so", 2); if (!h) { printf("%s\\n", dlerror()); return 1; } int (*probe)(void) = dlsym(h, "probe"); printf("%d\\n", probe()); }\n');
    write('gl.sh', 'cc -shared -fPIC gl.c -o libgl-user.so && cc -rdynamic glmain.c -o glmain && ./glmain\n');
    assert.equal(await sh(page, 'sh gl.sh', 60000), String(1000000 + 0x3000 * 10));
  });
  // Ruby's and Python's interfaces for foreign functions ask for it by name.
  test('the C library is in the program, whatever file one asks for', async () => {
    write('c.c', '#include <dlfcn.h>\n#include <stdio.h>\n#include <string.h>\nint main(void) { const char *names[] = {"libc.so.6", "libm.so.6", "libpthread.so.0"}; for (int i = 0; i < 3; i++) { void *h = dlopen(names[i], RTLD_LAZY); size_t (*len)(const char *) = h ? dlsym(h, "strlen") : 0; printf("%d %d\\n", h != 0, len ? (int) len("hello") : -1); } printf("%d\\n", dlopen("libcurious.so", 1) == 0); }\n');
    write('c.sh', 'cc -rdynamic c.c -o c && ./c\n'); assert.equal(await sh(page, 'sh c.sh', 30000), '1 5\n1 5\n1 5\n1');
  });
  test('a program that asked the loader in vain can fork', async () => {
    write('vain.c', '#include <dlfcn.h>\n#include <stdio.h>\n#include <sys/wait.h>\n#include <unistd.h>\nint main(void) {\n  int s; void *l = dlopen("nowhere.so", RTLD_NOW); printf("%d %d\\n", !l, !!dlerror()); fflush(stdout);\n  if (!fork()) { printf("child\\n"); fflush(stdout); _exit(3); }\n  wait(&s); printf("ended %d\\n", WEXITSTATUS(s)); return 0;\n}\n');
    assert.equal(await sh(page, 'cc vain.c -o vain && ./vain', 60000), '1 1\nchild\nended 3');
  });
  test('an ordinary program says why it cannot load any', async () => {
    write('plain.c', '#include <dlfcn.h>\n#include <stdio.h>\nint main(void) { void *h = dlopen("./libbase.so", 2); printf("%d %s\\n", h == NULL, dlerror()); }\n');
    assert.match(await sh(page, `cc ${target === 'Linux' ? '--target=wasm32-linux-musl ' : ''}plain.c -o plain && ./plain`, 30000), /^1 \.\/libbase\.so: .*-rdynamic/);
  });
});
