// Makes linux.png: Picture.java drawn by JavaFX 27 on Linux (x64, from Maven Central, pinned) with Temurin 25 (the JDK that builds
// URE's), by Prism's software pipeline, with the font that URE's Java has, and linux-web.png, Web.java's page in a WebView.
// javafx.test.mjs compares URE's pictures with them.
//   node tests/browser/javafx/reference.mjs [path to DejaVuSans.ttf]
// It needs cargo xtask packages java first: that downloads the JDK and builds the font into target/.
import { execFileSync } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const HERE = path.dirname(fileURLToPath(import.meta.url)), ROOT = path.resolve(HERE, '../../..'), DOWNLOADS = path.join(ROOT, 'target/downloads');
const JARS = {
  base: '47442adf4d186e5459d8f5468e941e226826d87b1ff4198c2bca3fe0547a281d',
  graphics: '93a8a1159b0acf3ec9a6823baf62381805e54ebec0e5a528785246865ea2d6b0',
  controls: '6669666e3ecd2700f2fcba7f1dce5ed83f240dd8781da7bfcafe487204d672a8',
  media: 'b0c4acef3c6945c59e71a15677bb727646ea57719173037bec1119f870a7e656',
  web: '242c480d459e05e483a6a2c86dd9e77da611aaebecb3402f9fedefd16aeb21f0',
};
// The boot JDK of crates/xtask/src/java.rs, as cargo xtask unpacks it.
const BOOT = '760f91b22c3efc9bd1b64ff950598231be82928cc807e30691a0e7a2995a62c0';

const jars = path.join(DOWNLOADS, 'javafx-27-linux');
fs.mkdirSync(jars, { recursive: true });
for (const [m, sha] of Object.entries(JARS)) {
  const at = path.join(jars, `javafx-${m}-27-linux.jar`);
  if (!fs.existsSync(at)) {
    const r = await fetch(`https://repo1.maven.org/maven2/org/openjfx/javafx-${m}/27/javafx-${m}-27-linux.jar`);
    if (!r.ok) throw new Error(`${m}: ${r.status}`);
    fs.writeFileSync(at, Buffer.from(await r.arrayBuffer()));
  }
  const got = crypto.createHash('sha256').update(fs.readFileSync(at)).digest('hex');
  if (got !== sha) { fs.rmSync(at); throw new Error(`javafx-${m}: SHA-256 ${got}, not ${sha}`); }
}
const boot = path.join(DOWNLOADS, `${BOOT}.d`), jdk = path.join(boot, fs.readdirSync(boot)[0]);
const font = process.argv[2] ?? (() => {
  const unix = path.join(ROOT, 'target/unix'), built = fs.readdirSync(unix).filter(d => d.startsWith('java-')).map(d => path.join(unix, d, 'files/usr/lib/jvm/java-25-openjdk/lib/fonts/DejaVuSans.ttf')).filter(f => fs.existsSync(f));
  if (!built.length) throw new Error('no DejaVuSans.ttf: run cargo xtask packages java, or name the font');
  return built.sort((a, b) => fs.statSync(b).mtimeMs - fs.statSync(a).mtimeMs)[0];
})();
// And linux-web.png, the page of Web.java in a WebView.
for (const [program, modules, out] of [['Picture.java', 'javafx.controls', 'linux.png'], ['Web.java', 'javafx.web', 'linux-web.png']]) {
  process.stdout.write(execFileSync(path.join(jdk, 'bin/java'), ['--module-path', jars, '--add-modules', modules, '--enable-native-access=javafx.graphics,javafx.web',
    '-Dglass.platform=headless', '-Dprism.order=sw', path.join(HERE, program), font, path.join(HERE, 'picture.png'), path.join(HERE, out)], { encoding: 'utf8' }));
}
