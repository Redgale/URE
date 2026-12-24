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
    folder = tempFolder(); b = await boot({ build, folder, packages: true, viewport: { width: 1200, height: 800 } }); await until(() => fs.existsSync(path.join(folder, 'var/state/builtin.json')), 'the built-in packages', 60000);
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
});
