// The package `luarocks` with a server of its own, and what it calls: `gcc` and `unzip`, both built in, and `curl`. Needs `cargo xtask build` and `cargo xtask packages curl` and `luarocks`.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import https from 'node:https';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { ROOT, boot, sh, tempFolder, terminal, until } from './helpers.mjs';
import { certificate, wisp } from './wisp.mjs';

/** Two rocks: `twice`, with a module in C, comes as an archive for `tar`; `greet`, which needs it, as one for `unzip`. */
function rocks() {
  const dir = tempFolder(), at = (...p) => path.join(dir, ...p), files = {};
  const spec = (name, archive, more, modules) => `rockspec_format = "3.0"\npackage = "${name}"\nversion = "1.0-1"\nsource = { url = "https://rocks.test/${archive}", dir = "${name}-1.0" }\ndescription = { summary = "A test", license = "MIT" }\ndependencies = { "lua >= 5.4"${more} }\nbuild = { type = "builtin", modules = { ${modules} } }\n`;
  try {
    for (const n of ['twice-1.0', 'greet-1.0']) fs.mkdirSync(at(n));
    fs.writeFileSync(at('twice-1.0/twice.c'), '#include <lua.h>\n#include <lauxlib.h>\nstatic int twice(lua_State *l) { lua_pushinteger(l, 2 * luaL_checkinteger(l, 1)); return 1; }\nint luaopen_twice(lua_State *l) { lua_pushcfunction(l, twice); return 1; }\n');
    fs.writeFileSync(at('greet-1.0/greet.lua'), 'return function(n) return "Hello " .. require "twice"(n) end\n');
    execFileSync('tar', ['czf', 'twice-1.0.tar.gz', 'twice-1.0'], { cwd: dir }); execFileSync('python3', ['-I', '-m', 'zipfile', '-c', 'greet-1.0.zip', 'greet-1.0'], { cwd: dir });
    for (const n of ['twice-1.0.tar.gz', 'greet-1.0.zip']) files[`/${n}`] = fs.readFileSync(at(n));
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
  files['/twice-1.0-1.rockspec'] = spec('twice', 'twice-1.0.tar.gz', '', 'twice = "twice.c"'); files['/greet-1.0-1.rockspec'] = spec('greet', 'greet-1.0.zip', ', "twice >= 1.0"', 'greet = "greet.lua"');
  files['/manifest-5.5'] = 'commands = {}\nmodules = {}\nrepository = { greet = { ["1.0-1"] = { { arch = "rockspec" } } }, twice = { ["1.0-1"] = { { arch = "rockspec" } } } }\n';
  return files;
}

for (const build of ['st', 'mt']) describe(`LuaRocks, ${build}`, { timeout: 300000 }, () => {
  let b, folder, web, server;
  const user = (...p) => path.join(folder, 'home/user', ...p);
  const script = async (text, ms = 120000) => { fs.writeFileSync(user('run.sh'), text); await sh(b.page, 'cd; bash run.sh > said 2>&1; sync', ms); return fs.readFileSync(user('said'), 'utf8'); };
  before(async () => {
    const { ca, key, cert } = certificate('rocks.test'), files = rocks();
    web = https.createServer({ key, cert }, (q, r) => files[q.url] ? r.end(files[q.url]) : r.writeHead(404).end()); web.on('tlsClientError', () => {}); await new Promise(ok => web.listen(0, '127.0.0.1', ok));
    server = await wisp({ tcp: { '192.0.2.4:443': web.address().port }, names: { 'rocks.test': '192.0.2.4' } });
    folder = tempFolder(); b = await boot({ build, folder, packages: true, online: true, viewport: { width: 1200, height: 800 } }); await until(() => fs.existsSync(path.join(folder, 'var/state/builtin.json')), 'the built-in packages', 120000);
    fs.writeFileSync(path.join(folder, 'etc/wisp.conf'), `${server.url}\n`); fs.writeFileSync(user('ca.pem'), ca);
    await terminal(b.page);
  });
  after(async () => { await b?.close(); server?.close(); web?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0).filter(e => !e.includes('WebSocket connection to')), [], 'the page reported no errors'));

  test('gcc and g++ are the compiler too', async () => {
    fs.writeFileSync(user('a.c'), '#include <stdio.h>\nint main(void) { puts("C"); }\n'); fs.writeFileSync(user('a.cc'), '#include <iostream>\nint main() { std::cout << "C++\\n"; }\n');
    assert.equal(await script('gcc -O2 a.c -o a && ./a; g++ a.cc -o b && ./b'), 'C\nC++\n');
  });
  test('unzip lists, unpacks, and says what is wrong', async () => {
    fs.mkdirSync(user('z/in/deep'), { recursive: true }); fs.writeFileSync(user('z/in/one.txt'), 'one\n'); fs.writeFileSync(user('z/in/deep/two.txt'), 'two\n'.repeat(1000)); execFileSync('python3', ['-I', '-m', 'zipfile', '-c', 'a.zip', 'in'], { cwd: user('z') }); fs.writeFileSync(user('z/bad.zip'), 'no archive');
    assert.equal(await script('cd z; unzip -q a.zip -d out; echo $?; cat out/in/one.txt; wc -l < out/in/deep/two.txt; echo changed > out/in/one.txt; unzip -qn a.zip -d out; cat out/in/one.txt; unzip -qo a.zip -d out; cat out/in/one.txt; unzip -p a.zip in/one.txt; unzip -Z1 a.zip | sort; unzip -tq a.zip > /dev/null; echo $?; unzip -q bad.zip 2> /dev/null; test $? -ne 0 && echo refused'),
      '0\none\n1000\nchanged\none\none\nin/\nin/deep/\nin/deep/two.txt\nin/one.txt\n0\nrefused\n');
  });
  test('a rock with a module in C comes with the one that needs it', async () => {
    for (const p of ['curl', 'luarocks']) fs.copyFileSync(path.join(ROOT, `dist/${p}.urepkg`), user(`${p}.urepkg`));
    const said = await script('pkg install curl.urepkg luarocks.urepkg\nexport CURL_CA_BUNDLE=~/ca.pem\nluarocks --server=https://rocks.test install greet; echo "ended $?"\nlua -e \'print(require "greet"(21))\'\nluarocks list --porcelain\nluarocks remove greet > /dev/null; lua -e \'print(pcall(require, "greet") == false)\'\n');
    assert.match(said, /greet 1\.0-1 is now installed in \/usr\/local [^]*ended 0\nHello 42\ngreet\t1\.0-1\tinstalled\t\S+\ntwice\t1\.0-1\tinstalled\t\S+\ntrue\n$/);
  });
});
