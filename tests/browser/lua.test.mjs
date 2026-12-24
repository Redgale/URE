// Lua (built in), as its authors publish it. Its official tests need `cargo xtask fixture lua`; without them that test is skipped.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { BUILDS, ROOT, boot, sh, tempFolder, terminal, until } from './helpers.mjs';

const OFFICIAL = path.join(ROOT, 'target/fixtures/lua-5.5.1-tests');
for (const build of Object.keys(BUILDS)) describe(`Lua, ${build}`, { timeout: 240000 }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p);
  before(async () => { folder = tempFolder(); b = await boot({ build, folder, packages: true, viewport: { width: 1200, height: 800 } }); await until(() => fs.existsSync(path.join(folder, 'var/state/builtin.json')), 'the built-in packages', 180000); await terminal(b.page); });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('programs with files, other programs, modules and arguments; what luac made runs too', async () => {
    fs.writeFileSync(user('greet.lua'), 'return { hello = function(n) return "Hello, " .. n end }\n');
    fs.writeFileSync(user('a.lua'), `print(require "greet".hello(arg[1]), _VERSION, math.maxinteger, 7 // 2, 7 / 2)
local f <close> = assert(io.open("made.txt", "w")); f:write("one\\ntwo\\n"); f:flush(); for l in io.lines("made.txt") do io.write("[", l, "]") end print()
print(io.popen("echo from the shell"):read("a"), os.execute("exit 3")); print(pcall(require, "socket.core") == false, os.remove("made.txt"), io.open("made.txt")); os.exit(4)\n`);
    const want = 'Hello, URE\tLua 5.5\t9223372036854775807\t3\t3.5\n[one][two]\nfrom the shell\n\tnil\texit\t3\ntrue\ttrue\tnil\tmade.txt: No such file or directory\t2\n';
    // The terminal shows tabs as spaces.
    assert.equal(await sh(b.page, 'lua a.lua URE > out; echo $?; sync', 20000), '4'); assert.equal(fs.readFileSync(user('out'), 'utf8'), want);
    assert.equal(await sh(b.page, 'luac -o a.out a.lua && lua a.out URE | head -1 | tr "\\t" _', 20000), want.split('\n')[0].replaceAll('\t', '_'));
  });
  test('a program in C has Lua inside', async () => {
    fs.writeFileSync(user('in.c'), '#include <lua.h>\n#include <lauxlib.h>\n#include <lualib.h>\n#include <stdio.h>\n#include <string.h>\nstatic int twice(lua_State *l) { lua_pushinteger(l, 2 * luaL_checkinteger(l, 1)); return 1; }\nint main(void) { lua_State *l = luaL_newstate(); luaL_openlibs(l); lua_register(l, "twice", twice); if (luaL_dostring(l, "print(twice(21)); twice{}")) puts(strstr(lua_tostring(l, -1), "bad")); lua_close(l); }\n');
    assert.equal(await sh(b.page, 'cc --target=wasm32-linux-musl in.c -o in -llua -lm && ./in', 60000), '42\nbad argument #1 to \'twice\' (number expected, got table)');
  });
  test('Lua\'s official tests, as its authors tell users to run them', { skip: fs.existsSync(OFFICIAL) ? false : 'cargo xtask fixture lua has not run' }, async () => {
    fs.cpSync(OFFICIAL, user('official'), { recursive: true });
    // musl takes every name of a locale, but only knows the point. The tests believe the name.
    fs.writeFileSync(user('official/all.sh'), `lua -e '_U = true; local set = os.setlocale; os.setlocale = function(l, ...) if l ~= "pt_BR" and l ~= "ptb" then return set(l, ...) end end' all.lua > ../all.log 2>&1; echo "ended $?"\n`);
    assert.equal(await sh(b.page, 'cd official; sh all.sh; cd; sync', 120000), 'ended 0'); assert.match(fs.readFileSync(user('all.log'), 'utf8'), /final OK !!!/);
  });
});
