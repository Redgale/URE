// Maven inside URE. Needs `cargo xtask packages java` and `cargo xtask packages maven`; skipped without those optional packages.
// The network is off here: Maven takes plugins and libraries from the repository that its package carries.
import assert from 'node:assert/strict';
import { after, afterEach, before, describe, test } from 'node:test';
import fs from 'node:fs';
import path from 'node:path';
import { BUILDS, ROOT, boot, sh, tempFolder, terminal, until } from './helpers.mjs';

const have = ['java', 'maven'].every(p => fs.existsSync(path.join(ROOT, `dist/${p}.urepkg`)));
// Needs a library that the repository does not have.
const MISSING = `<project xmlns="http://maven.apache.org/POM/4.0.0"><modelVersion>4.0.0</modelVersion>
  <groupId>demo</groupId><artifactId>missing</artifactId><version>1.0</version>
  <dependencies><dependency><groupId>com.example</groupId><artifactId>nowhere</artifactId><version>9.9</version></dependency></dependencies>
</project>
`;

for (const build of Object.keys(BUILDS)) describe(`Maven, ${build}`, { timeout: 1800000, skip: have ? false : 'dist/java.urepkg or dist/maven.urepkg was not built' }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p);
  const read = f => fs.existsSync(user(f)) ? fs.readFileSync(user(f), 'utf8') : '';
  // The folder on disk gets a file a little after the program that wrote it ends.
  const output = async (f, last) => { await until(() => read(f).includes(last), () => read(f).slice(-3000), 30000); return read(f); };
  before(async () => {
    folder = tempFolder(); b = await boot({ build, folder, packages: true, viewport: { width: 1200, height: 800 } }); await terminal(b.page);
    for (const p of ['java', 'maven']) { fs.copyFileSync(path.join(ROOT, `dist/${p}.urepkg`), user(`${p}.urepkg`)); assert.match(await sh(b.page, `pkg install ${p}.urepkg`, 300000), new RegExp(`^Installed ${p} `, 'm')); }
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('mvn clean install builds, tests and installs the example project, and its jar runs', async () => {
    fs.writeFileSync(user('build'), 'cp -r /usr/share/maven/examples/hello . && cd hello && mvn -B clean install > ../mvn.txt 2>&1\necho "[$?]"\n');
    assert.equal(await sh(b.page, 'sh build', 1500000), '[0]');
    const log = await output('mvn.txt', 'BUILD SUCCESS');
    assert.match(log, /Tests run: 1, Failures: 0, Errors: 0, Skipped: 0/);
    assert.doesNotMatch(log, /Download|WARNING|ERROR/, 'nothing is missing, and there are no warnings');
    // Maven makes a hard link where it can, so the folder on disk shows the jar under one of its names only (ADR 0041).
    fs.writeFileSync(user('kept'), 'cd ~/.m2/repository/demo/hello/1.0; stat -c %h *.jar; rm -r ~/hello/target; java -cp *.jar demo.Hello\n');
    assert.equal(await sh(b.page, 'sh kept', 120000), '2\nHello from Maven, 25');
    assert.ok(fs.existsSync(user('.m2/repository/demo/hello/1.0/hello-1.0.jar')), 'the last name has the file');
  });

  test('a project that needs what the repository lacks fails and says what is missing', async () => {
    fs.mkdirSync(user('missing')); fs.writeFileSync(user('missing/pom.xml'), MISSING);
    fs.writeFileSync(user('missing.sh'), 'cd missing && mvn -B -o package > ../missing.txt 2>&1\necho "[$?]"\n');
    assert.equal(await sh(b.page, 'sh missing.sh', 600000), '[1]');
    assert.match(await output('missing.txt', 'BUILD FAILURE'), /com\.example:nowhere:jar:9\.9/);
  });
});
