// JavaFX (ADR 0022): the javafx package, built for URE by JavaFX's own Gradle build.
import assert from 'node:assert/strict';
import { after, before, describe, test } from 'node:test';
import fs from 'node:fs';
import path from 'node:path';
import { BUILDS, ROOT, boot, sh, tempFolder, terminal } from './helpers.mjs';

const have = ['java', 'javafx'].every(p => fs.existsSync(path.join(ROOT, `dist/${p}.urepkg`)));
const LIB = '/usr/share/openjfx/lib';
// JavaFX's version, then each native library, loaded as JavaFX loads them: found next to the jars of the module path.
const LIBRARIES = ['prism_common', 'prism_sw', 'decora_sse', 'javafx_font', 'javafx_font_freetype', 'javafx_iio'];
const LOADS = `public class Loads {
  public static void main(String[] args) {
    System.out.println(com.sun.javafx.runtime.VersionInfo.getRuntimeVersion().split("[-+]")[0]);
    for (String l : new String[] {${LIBRARIES.map(l => `"${l}"`).join(', ')}}) { com.sun.glass.utils.NativeLibLoader.loadLibrary(l); System.out.println("loaded " + l); }
  }
}
`;

for (const build of Object.keys(BUILDS)) describe(`JavaFX, ${build}`, { timeout: 1800000, skip: have ? false : 'dist/java.urepkg or dist/javafx.urepkg was not built' }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p);
  before(async () => {
    folder = tempFolder(); b = await boot({ build, folder, packages: true }); await terminal(b.page);
    for (const p of ['java', 'javafx']) { fs.copyFileSync(path.join(ROOT, `dist/${p}.urepkg`), user(`${p}.urepkg`)); assert.match(await sh(b.page, `pkg install ${p}.urepkg`, 300000), new RegExp(`^Installed ${p} `, 'm')); }
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });

  test('the package: the jars of every module, and the native libraries, which JavaFX loads', async () => {
    const jars = ['javafx.base', 'javafx.controls', 'javafx.fxml', 'javafx.graphics', 'javafx.media', 'javafx.swing', 'javafx.web', 'jdk.jsobject', 'jfx.incubator.input', 'jfx.incubator.richtext'];
    assert.equal(await sh(b.page, `ls ${LIB} | grep -c '\\.jar$'`), String(jars.length));
    fs.writeFileSync(user('Loads.java'), LOADS);
    const exports = ['javafx.graphics/com.sun.glass.utils', 'javafx.base/com.sun.javafx.runtime'].map(e => `--add-exports ${e}=ALL-UNNAMED`).join(' ');
    fs.writeFileSync(user('loads.sh'), `java --module-path ${LIB} --add-modules javafx.graphics --enable-native-access=javafx.graphics ${exports} Loads.java 2>&1\n`);
    assert.equal(await sh(b.page, 'sh loads.sh', 300000), ['27', ...LIBRARIES.map(l => `loaded ${l}`)].join('\n'));
  });
});
