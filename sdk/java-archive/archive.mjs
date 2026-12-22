// node archive.mjs <java package without an archive> <where the archive goes>: Java in URE writes the archive of classes it starts from.
// The classes are those that the programs beside this file use, and the compiler. Needs dist/ure.html and Chrome.
import fs from 'node:fs';
import path from 'node:path';
import { boot, screen, sh, tempFolder, terminal } from '../../tests/browser/helpers.mjs';

const [pkg, to] = process.argv.slice(2), folder = tempFolder(), user = (...n) => path.join(folder, 'home/user', ...n);
const b = await boot({ build: 'st', folder, packages: true });
let failed;
try {
  fs.copyFileSync(pkg, user('java.urepkg')); fs.mkdirSync(user('training'));
  for (const f of ['Common.java', 'Windows.java']) fs.copyFileSync(path.join(import.meta.dirname, f), user('training', f));
  fs.writeFileSync(user('go.sh'), `set -e; pkg install java.urepkg; cd training
list() { echo "-XX:DumpLoadedClassList=$1.list"; }
javac -J$(list compiler) *.java
java $(list common) Common; java $(list source) Common.java; java $(list windows) Windows; jar -J$(list jar) cf a.jar *.class
grep -vhE '^#|^@cp|source:|Common|Windows([$ ;]|$)' *.list | sed 's, id:.*,,' | sort -u > classes
java -Xshare:dump -XX:SharedClassListFile=classes -XX:SharedArchiveFile=$HOME/classes.jsa; sync
`);
  await terminal(b.page);
  if (await sh(b.page, 'sh go.sh > log 2>&1; echo "ended $?"', 300000) !== 'ended 0' || !fs.existsSync(user('classes.jsa'))) throw new Error(fs.readFileSync(user('log'), 'utf8').slice(-3000));
  fs.copyFileSync(user('classes.jsa'), to);
} catch (e) { failed = e; console.error(`${e.message}\n${(await screen(b.page).catch(() => '')).trim().slice(-1500)}`); }
await b.close(); fs.rmSync(folder, { recursive: true, force: true });
process.exit(failed ? 1 : 0);
