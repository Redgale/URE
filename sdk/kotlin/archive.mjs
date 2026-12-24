// node archive.mjs <java package> <kotlin package without an archive> <where the archive goes>: Kotlin's compiler in URE writes the archive of its own
// classes, which it then starts from, on top of Java's. The classes are those that Training.kt needs. Needs dist/ure.html and Chrome.
import fs from 'node:fs';
import path from 'node:path';
import { boot, screen, sh, tempFolder, terminal } from '../../tests/browser/helpers.mjs';

const [java, kotlin, to] = process.argv.slice(2), folder = tempFolder(), user = (...n) => path.join(folder, 'home/user', ...n);
const b = await boot({ build: 'st', folder, packages: true });
let failed;
try {
  fs.copyFileSync(java, user('java.urepkg')); fs.copyFileSync(kotlin, user('kotlin.urepkg')); fs.copyFileSync(path.join(import.meta.dirname, 'Training.kt'), user('Training.kt'));
  fs.writeFileSync(user('go.sh'), 'set -e; pkg install java.urepkg; pkg install kotlin.urepkg\nJAVA_OPTS=-XX:ArchiveClassesAtExit=$HOME/kotlinc.jsa kotlinc Training.kt -include-runtime -d a.jar; java -jar a.jar; sync\n');
  await terminal(b.page);
  if (await sh(b.page, 'bash go.sh > log 2>&1; echo "ended $?"', 600000) !== 'ended 0' || !fs.existsSync(user('kotlinc.jsa'))) throw new Error(fs.readFileSync(user('log'), 'utf8').slice(-3000));
  fs.copyFileSync(user('kotlinc.jsa'), to);
} catch (e) { failed = e; console.error(`${e.message}\n${(await screen(b.page).catch(() => '')).trim().slice(-1500)}`); }
await b.close(); fs.rmSync(folder, { recursive: true, force: true });
process.exit(failed ? 1 : 0);
