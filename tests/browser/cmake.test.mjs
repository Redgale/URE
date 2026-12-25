// The package `cmake`: CMake with ctest, and Ninja. Needs `cargo xtask build` and `cargo xtask packages cmake`.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { ROOT, boot, sh, tempFolder, terminal, until } from './helpers.mjs';

for (const build of ['st', 'mt']) describe(`CMake, ${build}`, { timeout: 600000 }, () => {
  let b, folder;
  const user = (...p) => path.join(folder, 'home/user', ...p);
  const script = async (text, ms = 240000) => { fs.writeFileSync(user('run.sh'), text); await sh(b.page, 'cd; bash run.sh > said 2>&1; sync', ms); return fs.readFileSync(user('said'), 'utf8'); };
  before(async () => {
    folder = tempFolder(); b = await boot({ build, folder, packages: true, viewport: { width: 1200, height: 800 } }); await until(() => fs.existsSync(path.join(folder, 'var/state/builtin.json')), 'the built-in packages', 120000);
    fs.copyFileSync(path.join(ROOT, 'dist/cmake.urepkg'), user('cmake.urepkg')); fs.cpSync(path.join(ROOT, 'tests/fixtures/cmake'), user('shapes'), { recursive: true });
    await terminal(b.page); assert.equal(await sh(b.page, 'pkg install cmake.urepkg > /dev/null; echo $?', 120000), '0');
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  for (const [generator, tool] of [['Unix Makefiles', 'make'], ['Ninja', 'ninja']]) test(`a project is configured, built with ${tool}, tested and installed`, async () => {
    const said = await script(`cd shapes\ncmake -G "${generator}" -B ${tool} -DCMAKE_INSTALL_PREFIX=$HOME/${tool}-out && cmake --build ${tool} -j 4 && ctest --test-dir ${tool} && cmake --install ${tool}\necho "ended $?"\nmv ${tool} moved; ~/${tool}-out/bin/shapes 7; ~/${tool}-out/bin/shapes 12; ls ~/${tool}-out/*; mv moved ${tool}\n`);
    // It was linked to look for its library in the build folder, which was away when the installed program ran.
    assert.match(said, /-- The CXX compiler identification is Clang 22[^]*Looking for no_such_function - not found[^]*Found ZLIB: [^\n]*1\.4[^]*100% tests passed[^\n]* out of 2[^]*ended 0\n1\nshapes 1\.2 on Linux: area 49, corners 4 asked 1\nout of range: side\n/);
    for (const f of ['bin/shapes', 'lib/libarea.a', 'include/area.h', 'lib/libcorners.so.1.2']) assert.ok(fs.existsSync(user(`${tool}-out`, f)), f);
  });
  test('only what changed is built again', async () => {
    fs.appendFileSync(user('shapes/src/main.cc'), '// changed\n');
    assert.equal(await script('cd shapes; cmake --build make | grep -c "Building\\|Linking C"; cmake --build ninja | tail -1; cmake --build ninja'), '2\n[2/2] Linking CXX executable shapes\nninja: no work to do.\n');
  });
});
