// Rust inside URE (multithreaded build only: the compiler needs threads). Needs `cargo xtask packages rust`; skipped without that optional package.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { ROOT, boot, sh, tempFolder, terminal } from './helpers.mjs';

const FILES = {
  'words.rs': `use std::{collections::BTreeMap, fs, io::{self, BufRead}, rc::Rc};
mod count;
#[derive(Debug, Clone, PartialEq)] enum Kind { Short, Long(usize) }
trait Describe { fn describe(&self) -> String; }
impl Describe for Kind { fn describe(&self) -> String { match self { Kind::Short => "short".into(), Kind::Long(n) => format!("long {n}") } } }
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let lines: Vec<String> = io::stdin().lock().lines().collect::<Result<_, _>>()?;
    let all: BTreeMap<String, usize> = count::words(&lines);
    for (w, n) in &all { let k: Rc<dyn Describe> = Rc::new(if w.len() > 3 { Kind::Long(w.len()) } else { Kind::Short }); println!("{w} {n} {}", k.describe()); }
    fs::write("../total.txt", format!("{:.3}\\n", all.values().sum::<usize>() as f64 / 7.0))?;
    println!("{:?} {:?}", std::env::args().skip(1).collect::<Vec<_>>(), Kind::Long(1));
    let n: i32 = std::env::args().nth(1).unwrap_or_default().parse()?;
    std::process::exit(n)
}
`,
  'count.rs': 'use std::{collections::BTreeMap};\npub fn words(l: &[String]) -> BTreeMap<String, usize> { let mut m = BTreeMap::new(); for w in l.iter().flat_map(|l| l.split_whitespace()) { *m.entry(w.to_lowercase()).or_default() += 1; } m }\n',
  'shapes.rs': '#![crate_type = "lib"]\npub fn area(w: f64, h: f64) -> f64 { w * h }\n#[test] fn works() { assert_eq!(area(2.0, 3.0), 6.0); }\n#[test] fn fails() { assert_eq!(area(1.0, 1.0), 2.0); }\n',
  'use.rs': 'fn main() { println!("{}", shapes::area(3.0, 4.5)); let v: Vec<i32> = vec![]; println!("{}", v[std::env::args().count()]); }\n',
  'bad.rs': 'fn main() {\n    let s = String::from("a");\n    drop(s);\n    println!("{s}");\n}\n',
};
const have = fs.existsSync(path.join(ROOT, 'dist/rust.urepkg'));
describe('Rust, mt', { timeout: 400000, skip: have ? false : 'dist/rust.urepkg was not built' }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p);
  // Long output wraps on the screen, so it goes through a file.
  const run = async c => { fs.writeFileSync(user('run.sh'), `${c}\n`); const end = await sh(b.page, 'sh ../run.sh > ../log 2>&1; echo $?; sync', 120000); return `${fs.readFileSync(user('log'), 'utf8')}${end}`; };
  before(async () => {
    folder = tempFolder(); b = await boot({ build: 'mt', folder, packages: true, viewport: { width: 1200, height: 800 } }); await terminal(b.page); fs.mkdirSync(user('w')); for (const [n, t] of Object.entries(FILES)) fs.writeFileSync(user('w', n), t);
    for (const p of ['rust']) { fs.copyFileSync(path.join(ROOT, `dist/${p}.urepkg`), user(`${p}.urepkg`)); assert.match(await sh(b.page, `pkg install ${p}.urepkg`, 120000), new RegExp(`^Installed ${p} `, 'm')); } await sh(b.page, 'cd w');
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('a program with a module, files, input and an exit code', async () => {
    fs.writeFileSync(user('in'), 'The cat saw the other\ncat twice\n'); const t = Date.now();
    assert.equal(await run('rustc -O words.rs'), '0'); console.log(`rustc -O words.rs: ${Date.now() - t} ms, ${fs.statSync(user('w/words')).size} bytes`);
    assert.equal(await sh(b.page, './words 7 x < ../in; echo $?; sync'), 'cat 2 short\nother 1 long 5\nsaw 1 short\nthe 2 short\ntwice 1 long 5\n["7", "x"] Long(1)\n7'); assert.equal(fs.readFileSync(user('total.txt'), 'utf8'), '1.000\n');
    assert.deepEqual(fs.readdirSync(user('w')).sort(), [...Object.keys(FILES), 'words'].sort(), 'nothing is left behind'); assert.equal(await sh(b.page, 'ls /tmp'), '');
  });
  test('libraries, tests and panics', async () => {
    assert.equal(await run('mkdir ../out; rustc --out-dir ../out shapes.rs && rustc -L ../out --extern shapes -o ../out/use use.rs'), '0');
    const r = await run('../out/use'); assert.match(r, /^13\.5\n/); assert.match(r, /panicked at use\.rs:1:/); assert.match(r, /index out of bounds: the len is 0 but the index is 1/); assert.match(r, /\n134$/);
    const s = await run('rustc --test shapes.rs -o ../out/t && ../out/t works'); assert.match(s, /test works \.\.\. ok/); assert.match(s, /1 passed; 0 failed/); assert.match(s, /\n0$/);
  });
  test('mistakes are explained, and nothing is written', async () => {
    const r = await run('rustc bad.rs'); assert.match(r, /error\[E0382\]: borrow of moved value: `s`/); assert.match(r, /--> bad\.rs:4:/); assert.match(r, /\n1$/); assert.ok(!fs.existsSync(user('w/bad'))); assert.equal(await sh(b.page, 'ls /tmp'), '');
    assert.match(await run('rustc --version'), /^rustc 1\./); assert.match(await run('rustc --crate-type proc-macro bad.rs'), /not available.*\n1$/s);
  });
});
describe('Rust, st', { timeout: 200000, skip: have ? false : 'dist/rust.urepkg was not built' }, () => {
  test('the single-threaded build explains why it cannot run the compiler', async () => {
    const folder = tempFolder(), b = await boot({ build: 'st', folder });
    try { await terminal(b.page); fs.copyFileSync(path.join(ROOT, 'dist/rust.urepkg'), path.join(folder, 'home/user/rust.urepkg')); await sh(b.page, 'pkg install rust.urepkg', 120000); assert.match((await sh(b.page, 'rustc --version; echo $?')).replaceAll('\n', ''), /needs? the multi-?threaded build of URE1$/); } finally { await b.close(); fs.rmSync(folder, { recursive: true, force: true }); }
  });
});
