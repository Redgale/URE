// Runs Node's own tests in URE: node tests/node/run.mjs [st|mt] [directory/test-name.js…]
// Needs dist/ with node.urepkg, and what `cargo xtask packages node` left in target/. Results and output go to target/node-suite/.
// The rule: every test-*.js, .mjs and .cjs of Node's test/parallel, test/sequential and test/es-module, with the flags it asks for.
// What fails is compared with failures.json, which `UPDATE=1` writes anew (a few names given: only those).
// WORKERS: browsers at once (4). JOBS: tests at once in each (2). LIMIT: seconds for one test (60). PART: `2/8` runs the second of eight parts.
import fs from 'node:fs';
import path from 'node:path';
import { ROOT, boot, tempFolder, terminal, sh, until } from '../browser/helpers.mjs';

const args = process.argv.slice(2), build = ['st', 'mt'].includes(args[0]) ? args.shift() : 'st', { WORKERS = 4, JOBS = 2, LIMIT = 60, PART, UPDATE } = process.env;
const UNIX = path.join(ROOT, 'target/unix'), made = fs.readdirSync(UNIX).filter(d => /^node-[0-9a-f]{16}$/.test(d) && fs.existsSync(path.join(UNIX, d, 'test'))).map(d => path.join(UNIX, d, 'test')).sort((a, b) => fs.statSync(b).mtimeMs - fs.statSync(a).mtimeMs)[0];
const all = ['parallel', 'sequential', 'es-module'].flatMap(d => fs.readdirSync(path.join(made, d)).filter(f => /^test-.*\.(js|mjs|cjs)$/.test(f)).map(f => `${d}/${f}`)).sort();
const [part, parts] = (PART ?? '1/1').split('/').map(Number), names = args.length ? args : all.filter((_, i) => i % parts === part - 1);
const out = path.join(ROOT, 'target/node-suite', build), list = path.join(import.meta.dirname, 'failures.json'), known = fs.existsSync(list) ? JSON.parse(fs.readFileSync(list, 'utf8')) : {}, queue = [...names], result = {};
fs.mkdirSync(out, { recursive: true });
const id = n => n.replace('/', '-'), flags = n => [...fs.readFileSync(path.join(made, n), 'utf8').matchAll(/^\/\/ Flags:(.*)$/gm)].map(m => m[1].trim()).join(' ');
// One job: takes the next line of the list until there is none. Lines are `id flags… file`.
const JOB = `cd ~/node; j=$1; export TEST_THREAD_ID=$j TEST_SERIAL_ID=$j NODE_TEST_DIR=/home/user/tmp
while read -r id line; do
  timeout -s KILL ${LIMIT} node $line > ../out/$id.part 2>&1 < /dev/null & t=$!; wait $t; echo "exit $?" >> ../out/$id.part
  # Some leave processes behind, on Linux too. They are of the group that timeout made.
  kill -KILL -- -$t 2>/dev/null; rm -rf ~/tmp/.tmp.$j; mv ../out/$id.part ../out/$id
done < ~/list$j
`;

async function worker() {
  let o, folder;
  const at = (...p) => path.join(folder, 'home/user', ...p);
  const start = async () => {
    folder = tempFolder(); o = await boot({ build, folder, packages: true, viewport: { width: 1200, height: 800 } });
    await until(() => fs.existsSync(path.join(folder, 'var/state/builtin.json')), 'the built-in packages', 120000);
    fs.copyFileSync(path.join(ROOT, 'dist/node.urepkg'), at('node.urepkg')); await terminal(o.page); await sh(o.page, 'pkg install node.urepkg > /dev/null; node -v', 90000);
    fs.cpSync(made, at('node/test'), { recursive: true }); for (const d of ['out', 'tmp']) fs.mkdirSync(at(d)); fs.writeFileSync(at('job.sh'), JOB);
  };
  const stop = async () => { await o.close().catch(() => {}); fs.rmSync(folder, { recursive: true, force: true }); };
  await start();
  // Those of `sequential` may not run beside others; they come last.
  const alone = n => n.startsWith('sequential/');
  for (let some; queue.length;) {
    const jobs = alone(queue[0]) ? 1 : +JOBS, next = queue.findIndex(n => alone(n) !== alone(queue[0])); some = queue.splice(0, Math.min(20 * jobs, next < 0 ? Infinity : next));
    for (let j = 1; j <= jobs; j++) fs.writeFileSync(at(`list${j}`), some.filter((_, i) => i % jobs === j - 1).map(n => `${id(n)} ${flags(n)} test/${n}\n`).join(''));
    let ended = true;
    try { await sh(o.page, `clear; for j in $(seq ${jobs}); do bash ~/job.sh $j 2>/dev/null & done; wait; sync`, (20 * LIMIT + 60) * 1000); } catch { ended = false; }
    for (const n of some) {
      const f = [at('out', id(n)), at('out', `${id(n)}.part`)].find(fs.existsSync), text = f ? fs.readFileSync(f, 'utf8') : '', code = /exit (\d+)\n$/.exec(text)?.[1];
      result[n] = !code ? 'does not end' : code === '137' ? 'too slow' : code !== '0' ? `exit ${code}` : /^1\.\.0 # Skip/im.test(text) ? 'skipped' : 'ok';
      fs.writeFileSync(path.join(out, id(n)), text); if (!['ok', 'skipped'].includes(result[n]) && !known[n]) console.log(`FAIL ${n}: ${result[n]}: ${text.split('\n').find(l => /Error|Assertion|Uncaught|FATAL|bad option/.test(l))?.trim().slice(0, 160) ?? ''}`);
    }
    if (!ended) { await stop(); await start(); }
  }
  await stop();
}
await Promise.all(Array.from({ length: Math.min(+WORKERS, Math.ceil(queue.length / 20)) }, worker));
const bad = Object.keys(result).filter(n => !['ok', 'skipped'].includes(result[n])).sort(), count = r => Object.values(result).filter(v => v === r).length;
fs.writeFileSync(path.join(out, 'summary.json'), JSON.stringify(Object.fromEntries(Object.entries(result).sort()), null, 1));
if (UPDATE) { for (const n of names) delete known[n]; for (const n of bad) known[n] = result[n]; fs.writeFileSync(list, `${JSON.stringify(Object.fromEntries(Object.entries(known).sort()), null, 1)}\n`); }
const news = bad.filter(n => !known[n]), now = names.filter(n => known[n] && !bad.includes(n));
console.log(`${build}: ${count('ok')} passed, ${count('skipped')} skipped themselves, ${bad.length} failed, ${news.length} of those are not known, of ${names.length}`);
if (now.length) console.log(`pass now, although they are in failures.json: ${now.join(' ')}`);
process.exit(news.length ? 1 : 0);
