// R as its authors publish it, with sdk/r. Needs `cargo xtask build` and `cargo xtask packages r`. Its own test suite: tests/r/run.mjs.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { BUILDS, ROOT, boot, sh, tempFolder, terminal, until } from './helpers.mjs';

const FIXTURES = path.join(ROOT, 'tests/fixtures/r'), read = n => fs.readFileSync(path.join(FIXTURES, n), 'utf8');
for (const build of Object.keys(BUILDS)) describe(`R, ${build}`, { timeout: 600000 }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p);
  const run = async (script, ms = 60000) => { fs.writeFileSync(user('run.sh'), `${script}\n`); const code = await sh(b.page, 'bash run.sh > out 2> err; echo $?; sync', ms); return [code, fs.readFileSync(user('out'), 'utf8'), fs.readFileSync(user('err'), 'utf8')]; };
  before(async () => {
    folder = tempFolder(); b = await boot({ build, folder, packages: true, viewport: { width: 1200, height: 800 } }); await until(() => fs.existsSync(path.join(folder, 'var/state/builtin.json')), 'the built-in packages', 180000);
    fs.copyFileSync(path.join(ROOT, 'dist/r.urepkg'), user('r.urepkg')); await terminal(b.page); assert.match(await sh(b.page, 'pkg install r.urepkg | tail -1', 120000), /^Installed r 4\.6\.2/); await sh(b.page, 'sync', 120000);
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('models, linear algebra, text, dates, classes, files and plots print the same as on Linux', async () => {
    fs.writeFileSync(user('tour.R'), read('tour.R')); const [code, out] = await run('TZ=UTC Rscript --vanilla tour.R'); assert.equal(out, read('tour.txt')); assert.equal(code, '0');
  });
  test('scripts run by their first line, with arguments, input and an exit status; R CMD BATCH; the prompt', async () => {
    fs.writeFileSync(user('s'), '#!/usr/bin/env Rscript\ncat("script", commandArgs(TRUE), sum(scan(file("stdin"), quiet = TRUE)), "\\n"); quit(status = 3)\n'); fs.writeFileSync(user('b.R'), 'x <- 6 * 7\nx\n');
    const [code, out] = await run('chmod +x s; echo 1 2 3 | ./s one "two words"; echo $?; R CMD BATCH --vanilla --no-timing b.R; tail -4 b.Rout; echo "1 + 1" | R --vanilla --quiet; R --version | head -1; Rscript -e "stop(\'no\')"');
    assert.equal(out, 'script one two words 6 \n3\n> x <- 6 * 7\n> x\n[1] 42\n> \n> 1 + 1\n[1] 2\n> \nR version 4.6.2 (2026-10-29)\n'.replace('R version 4.6.2 (2026-10-29)', /^R version 4\.6\.2.*$/m.exec(out)?.[0])); assert.equal(code, '1');
  });
  test('a package written in R is built, installed and used', async () => {
    const at = (...p) => user('greets', ...p); fs.mkdirSync(at('R'), { recursive: true }); fs.mkdirSync(at('man'));
    fs.writeFileSync(at('DESCRIPTION'), 'Package: greets\nVersion: 1.0\nTitle: Greets\nDescription: Greets people.\nAuthor: URE\nMaintainer: URE <ure@example.org>\nLicense: MIT\n'); fs.writeFileSync(at('NAMESPACE'), 'export(hello)\n');
    fs.writeFileSync(at('R/hello.R'), 'hello <- function(who) paste("hello", who)\n'); fs.writeFileSync(at('man/hello.Rd'), '\\name{hello}\n\\alias{hello}\n\\title{Greet}\n\\description{Greets.}\n\\usage{hello(who)}\n\\arguments{\\item{who}{whom}}\n');
    const [code, out, err] = await run('R CMD build greets > built; Rscript -e \'install.packages("greets_1.0.tar.gz", repos = NULL)\' 2> installed; Rscript -e \'library(greets); cat(hello("you"), "\\n"); cat(as.character(packageVersion("greets")), "\\n")\'', 180000);
    assert.equal(out, 'hello you \n1.0 \n', err + fs.readFileSync(user('installed'), 'utf8')); assert.equal(code, '0');
  });
  test('a package with C and C++ is compiled in URE; its code calls R, raises errors, and is passed by R\'s errors', async () => {
    const at = (...p) => user('fast', ...p); fs.mkdirSync(at('R'), { recursive: true }); fs.mkdirSync(at('src'));
    fs.writeFileSync(at('DESCRIPTION'), 'Package: fast\nVersion: 1.0\nTitle: Fast\nDescription: Computes.\nAuthor: URE\nMaintainer: URE <ure@example.org>\nLicense: MIT\n'); fs.writeFileSync(at('NAMESPACE'), 'useDynLib(fast, .registration = TRUE)\nexport(add, fails, calls, twice, solves, words)\n');
    fs.writeFileSync(at('R/fast.R'), 'add <- function(a, b) .Call(C_add, a, b)\nfails <- function(a) .Call(C_fails, a)\ncalls <- function(f) .Call(C_calls, f, environment())\ntwice <- function(x) .C(C_twice, x = as.double(x), length(x))$x\nsolves <- function(a, b) .Call(C_solves, a, b)\nwords <- function(s) .Call(C_words, s)\n');
    // As stringi and curl do, it asks R for the compiler and tries it.
    fs.writeFileSync(at('configure'), '#!/bin/sh\nCC=$("$R_HOME/bin/R" CMD config CC) && echo "int main(void) { return 0; }" > try.c && $CC try.c -o try && ./try || exit 1\nrm -f try try.c\necho "PKG_CFLAGS = -DCONFIGURED" > src/Makevars\n', { mode: 0o755 });
    fs.writeFileSync(at('src/fast.c'), String.raw`#ifndef CONFIGURED
#error not configured
#endif
#include <R.h>
#include <Rinternals.h>
#include <R_ext/Lapack.h>
#include <R_ext/Rdynload.h>
#include <math.h>
SEXP words(SEXP);
static SEXP add(SEXP a, SEXP b) { SEXP r = PROTECT(allocVector(REALSXP, XLENGTH(a))); for (R_xlen_t i = 0; i < XLENGTH(a); i++) REAL(r)[i] = REAL(a)[i] + sqrt(REAL(b)[i]); UNPROTECT(1); return r; }
static SEXP fails(SEXP a) { error("no: %s", CHAR(STRING_ELT(a, 0))); return a; }
static SEXP calls(SEXP f, SEXP env) { SEXP e = PROTECT(lang2(f, ScalarInteger(21))), r = eval(e, env); UNPROTECT(1); return r; }
static void twice(double *x, int *n) { for (int i = 0; i < *n; i++) x[i] *= 2; }
static SEXP solves(SEXP a, SEXP b) { int n = nrows(a), one = 1, info, *p = (int *)R_alloc(n, sizeof(int)); a = PROTECT(duplicate(a)); b = PROTECT(duplicate(b)); F77_CALL(dgesv)(&n, &one, REAL(a), &n, p, REAL(b), &n, &info); UNPROTECT(2); return b; }
static const R_CallMethodDef call[] = {{"C_add", (DL_FUNC)&add, 2}, {"C_fails", (DL_FUNC)&fails, 1}, {"C_calls", (DL_FUNC)&calls, 2}, {"C_solves", (DL_FUNC)&solves, 2}, {"C_words", (DL_FUNC)&words, 1}, {NULL}};
static const R_CMethodDef c[] = {{"C_twice", (DL_FUNC)&twice, 2}, {NULL}};
void R_init_fast(DllInfo *d) { R_registerRoutines(d, c, call, NULL, NULL); R_useDynamicSymbols(d, FALSE); }
`);
    fs.writeFileSync(at('src/words.cpp'), '#include <map>\n#include <sstream>\n#include <stdexcept>\n#include <string>\n#include <R.h>\n#include <Rinternals.h>\nextern "C" SEXP words(SEXP s) {\n  int n = 0;\n  try { std::map<std::string, int> seen; std::istringstream in(CHAR(STRING_ELT(s, 0))); for (std::string w; in >> w;) seen[w]++; if (seen.empty()) throw std::runtime_error("none"); n = (int)seen.size(); } catch (const std::exception &e) { n = -1; }\n  return ScalarInteger(n);\n}\n');
    const [code, out, err] = await run('R CMD INSTALL fast > installed 2>&1; tail -1 installed; Rscript -e \'library(fast); print(add(c(1, 2), c(4, 9))); print(tryCatch(fails("why"), error = conditionMessage)); print(calls(function(x) x * 2L)); print(tryCatch(calls(function(x) stop("inside")), error = conditionMessage)); print(twice(1:3)); print(solves(matrix(c(2, 0, 0, 4), 2), c(2, 2))); print(words("a b a")); print(words(""))\'', 180000);
    assert.equal(out, '* DONE (fast)\n[1] 3 5\n[1] "no: why"\n[1] 42\n[1] "inside"\n[1] 2 4 6\n[1] 1.0 0.5\n[1] 2\n[1] -1\n', err + fs.readFileSync(user('installed'), 'utf8')); assert.equal(code, '0');
  });
});
