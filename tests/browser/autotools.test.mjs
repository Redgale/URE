// Autoconf, Automake, Libtool, m4 and pkgconf in URE. Needs `cargo xtask build` and `cargo xtask packages autotools`, `perl` and `php`.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { BUILDS, ROOT, boot, sh, tempFolder, terminal, until } from './helpers.mjs';

for (const build of Object.keys(BUILDS)) describe(`Autotools, ${build}`, { timeout: 900000 }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p);
  const run = async (script, ms = 60000) => { fs.writeFileSync(user('run.sh'), `${script}\n`); const code = await sh(b.page, 'bash run.sh > out 2>&1; echo $?; sync', ms); return [code, fs.readFileSync(user('out'), 'utf8')]; };
  before(async () => {
    folder = tempFolder(); b = await boot({ build, folder, packages: true, viewport: { width: 1200, height: 800 } }); await until(() => fs.existsSync(path.join(folder, 'var/state/builtin.json')), 'the built-in packages', 180000);
    await terminal(b.page);
    for (const p of ['autotools', 'perl', 'php']) { fs.copyFileSync(path.join(ROOT, `dist/${p}.urepkg`), user(`${p}.urepkg`)); assert.match(await sh(b.page, `pkg install ${p}.urepkg | tail -1; sync`, 120000), new RegExp(`^Installed ${p} `)); }
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('a project with a library and a program: autoreconf, configure, make, make check, make install, pkg-config', async () => {
    fs.mkdirSync(user('p')); const w = (n, t) => fs.writeFileSync(user('p', n), t);
    w('configure.ac', 'AC_INIT([greets], [1.2])\nAM_INIT_AUTOMAKE([foreign subdir-objects])\nAC_CONFIG_MACRO_DIRS([m4])\nAC_CONFIG_HEADERS([config.h])\nAC_PROG_CC\nAM_PROG_AR\nLT_INIT\nAC_CANONICAL_HOST\nAC_CHECK_HEADERS([sys/epoll.h windows.h])\nAC_CHECK_FUNCS([fork CreateProcess])\nAC_CHECK_SIZEOF([long])\nAC_CONFIG_FILES([Makefile greets.pc])\nAC_OUTPUT\necho "host $host"\n');
    w('Makefile.am', 'ACLOCAL_AMFLAGS = -I m4\nlib_LTLIBRARIES = libgreets.la\nlibgreets_la_SOURCES = lib.c\nlibgreets_la_LDFLAGS = -version-info 1:0:0\ninclude_HEADERS = greets.h\nbin_PROGRAMS = greet\ngreet_SOURCES = main.c\ngreet_LDADD = libgreets.la\ngreet_LDFLAGS = -static\npkgconfigdir = $(libdir)/pkgconfig\npkgconfig_DATA = greets.pc\nTESTS = greet\n');
    w('greets.pc.in', 'prefix=@prefix@\nexec_prefix=@exec_prefix@\nlibdir=@libdir@\nincludedir=@includedir@\n\nName: greets\nDescription: Greets\nVersion: @VERSION@\nLibs: -L${libdir} -lgreets\nCflags: -I${includedir}\n');
    w('greets.h', 'const char *greeting(void);\n'); w('lib.c', '#include "greets.h"\nconst char *greeting(void) { return "hello"; }\n');
    w('main.c', '#include "config.h"\n#include "greets.h"\n#include <stdio.h>\nint main(void) {\n#if HAVE_SYS_EPOLL_H && HAVE_FORK && !defined HAVE_WINDOWS_H && !defined HAVE_CREATEPROCESS\n  printf("%s from %s %d\\n", greeting(), PACKAGE_STRING, SIZEOF_LONG);\n#endif\n}\n');
    fs.writeFileSync(user('use.c'), '#include <greets.h>\n#include <stdio.h>\nint main(void) { puts(greeting()); }\n');
    const [code, out] = await run(`set -e; cd p; exec 3>&1; exec > ../log 2>&1; trap 'tail -30 ../log >&3' ERR; autoreconf -i; ./configure --prefix=$HOME/i --enable-shared | tee made; make; make check | tee checked; make install
grep '^host' made >&3; grep '^# PASS' checked >&3; cd ..; i/bin/greet >&3; ls i/lib >&3; export PKG_CONFIG_PATH=$HOME/i/lib/pkgconfig; pkg-config --modversion greets >&3; cc --target=wasm32-linux-musl use.c $(pkg-config --cflags greets) i/lib/libgreets.a -o use; ./use >&3`, 300000);
    assert.equal(out, 'host wasm32-unknown-linux-musl\n# PASS:  1\nhello from greets 1.2 4\nlibgreets.a\nlibgreets.la\nlibgreets.so\nlibgreets.so.1\nlibgreets.so.1.0.0\npkgconfig\n1.2\nhello\n', fs.readFileSync(user('log'), 'utf8').slice(-3000)); assert.equal(code, '0');
  });
  test('phpize makes an extension of PHP', async () => {
    fs.mkdirSync(user('e')); const w = (n, t) => fs.writeFileSync(user('e', n), t);
    w('config.m4', 'PHP_ARG_ENABLE([tiny], [whether to enable tiny], [AS_HELP_STRING([--enable-tiny], [Enable tiny])])\nif test "$PHP_TINY" != "no"; then\n  PHP_NEW_EXTENSION([tiny], [tiny.c], [$ext_shared])\nfi\n');
    w('tiny.c', '#ifdef HAVE_CONFIG_H\n#include "config.h"\n#endif\n#include "php.h"\nZEND_BEGIN_ARG_INFO_EX(none, 0, 0, 0) ZEND_END_ARG_INFO()\nPHP_FUNCTION(tiny) { RETURN_STRING("made by phpize"); }\nstatic const zend_function_entry all[] = { PHP_FE(tiny, none) PHP_FE_END };\nzend_module_entry tiny_module_entry = { STANDARD_MODULE_HEADER, "tiny", all, NULL, NULL, NULL, NULL, NULL, "1.0", STANDARD_MODULE_PROPERTIES };\n#ifdef COMPILE_DL_TINY\nZEND_GET_MODULE(tiny)\n#endif\n');
    fs.mkdirSync(user('e/tests')); w('tests/a.phpt', '--TEST--\ntiny\n--EXTENSIONS--\ntiny\n--FILE--\n<?php echo tiny(); ?>\n--EXPECT--\nmade by phpize\n');
    const [code, out] = await run(`cd e; (phpize && ./configure && make && NO_INTERACTION=1 make test && make install) > ../log2 2>&1 || tail -40 ../log2; grep 'Tests passed' ../log2; php -d extension=tiny -r 'echo tiny(), "\\n";'`, 300000);
    assert.equal(out, 'Tests passed    :     1 (100.0%) (100.0%)\nmade by phpize\n'); assert.equal(code, '0');
  });
});
