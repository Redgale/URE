// The package `git`: histories in the folder, and repositories on a server. Needs `cargo xtask build`, `cargo xtask packages git`, and Git on this computer, which serves.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import fs from 'node:fs';
import https from 'node:https';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { ROOT, boot, screen, sh, tempFolder, terminal, until, wispAt } from './helpers.mjs';
import { certificate, wisp } from './wisp.mjs';

const WHO = 'export GIT_AUTHOR_NAME=Ada GIT_AUTHOR_EMAIL=ada@ure.test GIT_COMMITTER_NAME=Ada GIT_COMMITTER_EMAIL=ada@ure.test GIT_AUTHOR_DATE="2026-01-02T03:04:05Z" GIT_COMMITTER_DATE="2026-01-02T03:04:05Z" GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=~/gitconfig\ngit config --global init.defaultBranch main\n';
/// The same commands give the same hashes everywhere, as these are made of the contents.
const LOCAL = `${WHO}git init -q r; cd r; printf 'one\\ntwo\\nthree\\n' > a; mkdir d; echo b > d/b; ln -s a l; echo '#!/bin/sh' > run; chmod +x run; git add .; git commit -qm first; git ls-files -s
echo four >> a; git diff --stat; git commit -qam second; git checkout -qb side HEAD~1; sed -i s/one/ONE/ a; git commit -qam side; git checkout -q main; git merge -q side -m merged; cat a; git log --graph --format='%h %s'
echo x > a; git stash -q; git status --short; git stash pop -q; git status --short; git checkout -q a; git tag -a v1 -m tag; git describe; echo y > c; git add c; git commit -qm third; git rebase -q HEAD~1; git rm -q c; git commit -qm fourth; git revert --no-edit HEAD > /dev/null; git show --stat --format=%s | cat
git checkout -qb clash HEAD~4; echo w > a; git commit -qam clash; git merge main | sort; cat a; git merge --abort; git bisect start -q main HEAD 2>&1 | tail -n 1; git blame -s run; git gc -q; git fsck; git count-objects -v | grep in-pack:; git grep -n two main -- a; git archive main d | tar tf -; git worktree add -q ../w side; ls ../w; git rev-parse main\n`;
for (const build of ['st', 'mt']) describe(`git, ${build}`, { timeout: 300000 }, () => {
  let b, folder, web, server, origin;
  const user = (...p) => path.join(folder, 'home/user', ...p);
  const script = async (text, ms = 120000) => { fs.writeFileSync(user('run.sh'), text); await sh(b.page, 'cd; bash run.sh > said 2>&1; sync', ms); return fs.readFileSync(user('said'), 'utf8'); };
  before(async () => {
    origin = tempFolder(); const g = (...a) => execFileSync('git', ['-C', path.join(origin, 'p.git'), ...a]);
    execFileSync('git', ['init', '-q', '--bare', '-b', 'main', path.join(origin, 'p.git')]); g('config', 'http.receivepack', 'true');
    const { ca, key, cert } = certificate('git.test');
    web = https.createServer({ key, cert }, (q, r) => {
      const u = new URL(q.url, 'https://git.test'), cgi = spawn('git', ['http-backend'], { env: { PATH: process.env.PATH, GIT_PROJECT_ROOT: origin, GIT_HTTP_EXPORT_ALL: '1', REQUEST_METHOD: q.method, PATH_INFO: u.pathname, QUERY_STRING: u.search.slice(1), CONTENT_TYPE: q.headers['content-type'] ?? '', HTTP_CONTENT_ENCODING: q.headers['content-encoding'] ?? '', GIT_PROTOCOL: q.headers['git-protocol'] ?? '', REMOTE_USER: 'ada', REMOTE_ADDR: '127.0.0.1' } });
      const all = []; cgi.stdout.on('data', d => all.push(d)); q.pipe(cgi.stdin); cgi.stdin.on('error', () => {});
      cgi.on('close', () => { const out = Buffer.concat(all), end = out.indexOf('\r\n\r\n'), head = out.subarray(0, end).toString().split('\r\n').map(l => l.split(/: (.*)/s)); let code = 200; for (const [k, v] of head) if (k === 'Status') code = parseInt(v); else r.setHeader(k, v); r.writeHead(code).end(out.subarray(end + 4)); });
    });
    web.on('tlsClientError', () => {}); await new Promise(ok => web.listen(0, '127.0.0.1', ok));
    server = await wisp({ tcp: { '192.0.2.3:443': web.address().port }, names: { 'git.test': '192.0.2.3' } });
    folder = tempFolder(); b = await boot({ build, folder, packages: true, online: true, viewport: { width: 1200, height: 800 } });
    wispAt(folder, `${server.url}\n`); fs.writeFileSync(user('ca.pem'), ca); fs.copyFileSync(path.join(ROOT, 'dist/git.urepkg'), user('git.urepkg'));
    await terminal(b.page); assert.match(await sh(b.page, 'pkg install git.urepkg', 60000), /Installed git 2\.56\.1/);
  });
  after(async () => { await b?.close(); server?.close(); web?.close(); for (const f of [folder, origin]) fs.rmSync(f, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0).filter(e => !e.includes('WebSocket connection to')), [], 'the page reported no errors'));

  test('histories are the same as on Linux', async () => {
    const dir = tempFolder();
    try {
      fs.writeFileSync(path.join(dir, 'l.sh'), LOCAL);
      const want = execFileSync('bash', ['-c', 'cd ~; bash l.sh 2>&1'], { env: { HOME: dir, PATH: process.env.PATH, LC_ALL: 'C.UTF-8' }, encoding: 'utf8' });
      assert.equal(await script(LOCAL), want);
    } finally { fs.rmSync(dir, { recursive: true, force: true }); }
  });
  // Counted, because times depend on what else the computer does.
  test('many files are added with few questions to the browser', async () => {
    const wrap = () => { if (!self.FileSystemDirectoryHandle || self.asked) return; self.asked = {};
      for (const [P, names] of [[FileSystemDirectoryHandle, ['getFileHandle', 'getDirectoryHandle', 'removeEntry', 'entries']], [FileSystemFileHandle, ['getFile', 'createWritable', 'move']]]) for (const n of names) {
        const f = P.prototype[n]; P.prototype[n] = function (...a) { self.asked[n] = (self.asked[n] ?? 0) + 1; return f.apply(this, a); }; } };
    // Workers of programs may sleep and never answer. The kernel's always does.
    const ask = f => Promise.all(b.page.workers().map(w => Promise.race([w.evaluate(f).catch(() => null), new Promise(ok => setTimeout(ok, 3000, null))])));
    const counts = async () => { const all = {}; for (const c of await ask(() => { const a = self.asked; if (a) self.asked = {}; return a ?? null; })) for (const [k, v] of Object.entries(c ?? {})) all[k] = (all[k] ?? 0) + v; return all; };
    await script(`${WHO}git init -q many; cd many; mkdir src; for i in $(seq 200); do echo "many $i" > src/f$i; done`);
    await ask(wrap);
    await counts(); assert.equal(await script('cd many; git add . && git ls-files | wc -l'), '200\n');
    const all = await counts(), each = Object.values(all).reduce((x, y) => x + y, 0) / 200;
    assert.ok(all.createWritable >= 200, `the objects were written: ${JSON.stringify(all)}`); assert.ok(each < 14, `${each} questions for each file: ${JSON.stringify(all)}`);
  });
  test('clone, push, fetch and pull with a server', async () => {
    assert.equal(await script(`${WHO}export GIT_SSL_CAINFO=~/ca.pem
git clone -q https://git.test/p.git p 2>&1 | grep -v empty; cd p; mkdir src; for i in $(seq 200); do echo "file $i" > src/f$i; done; git add .; git commit -qm many; git push -q origin main; echo "pushed $?"
cd; git clone -q https://git.test/p.git q; cd q; ls src | wc -l; echo more > src/f1; git commit -qam more; git push -q; cd ../p; git pull -q; cat src/f1; git log --format=%s; git ls-remote origin main | wc -l
cd; git clone -q --depth 1 https://git.test/p.git s; git -C s log --format=%s; git clone -q https://git.test/none.git; echo $?; unset GIT_SSL_CAINFO; git ls-remote https://git.test/p.git 2>&1 | grep -c certificate\n`),
      "pushed 0\n200\nmore\nmore\nmany\n1\nmore\nfatal: repository 'https://git.test/none.git/' not found\n128\n1\n");
    assert.equal(execFileSync('git', ['-C', path.join(origin, 'p.git'), 'log', '--format=%s %an', 'main'], { encoding: 'utf8' }), 'more Ada\nmany Ada\n');
  });
  test('messages are written in an editor, and long histories read page by page', async () => {
    const { page } = b, until2 = (re, what) => until(async () => re.test(await screen(page)), async () => `${what}: ${await screen(page)}`, 20000);
    await sh(page, 'cd ~/p; git config user.name Ada; git config user.email ada@ure.test; echo e > e; git add e; export GIT_EDITOR=nano');
    await page.keyboard.type('git commit\n'); await until2(/GNU nano/, 'the editor'); await page.keyboard.type('Written in nano'); await page.keyboard.press('Control+o'); await page.keyboard.press('Enter'); await until2(/Wrote \d+ lines?/, 'the message saved'); await page.keyboard.press('Control+x'); await until2(/\[main \w+\] Written in nano/, 'the commit');
    await page.keyboard.type('clear; git show HEAD~2\n'); await until2(/^commit [0-9a-f]{40}[^]*\n:/m, 'the first page'); await page.keyboard.press('Space'); await until2(/^\+file \d+/m, 'the next page'); await page.keyboard.type('q'); await until2(/\$ $/, 'the prompt');
    assert.equal(await sh(page, 'git log --format=%s | head -n 1'), 'Written in nano');
  });
});
