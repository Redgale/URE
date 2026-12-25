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
  test('modules in C are compiled here and loaded with require', async () => {
    fs.mkdirSync(user('cmod')); fs.writeFileSync(user('cmod/vec.c'), `#include <lua.h>
#include <lauxlib.h>
#include <math.h>
#include <string.h>
static int calls;
static int len(lua_State *l) { double *v = luaL_checkudata(l, 1, "vec"); lua_pushnumber(l, sqrt(v[0] * v[0] + v[1] * v[1])); calls++; return 1; }
static int each(lua_State *l) { double *v = luaL_checkudata(l, 1, "vec"); for (int i = 0; i < 2; i++) { lua_pushvalue(l, 2); lua_pushnumber(l, v[i]); lua_call(l, 1, 0); } return 0; }
static int gone(lua_State *l) { calls = -1; return 0; }
static int new(lua_State *l) { double *v = lua_newuserdatauv(l, 2 * sizeof *v, 0); v[0] = luaL_checknumber(l, 1); v[1] = luaL_checknumber(l, 2); luaL_setmetatable(l, "vec"); return 1; }
static int count(lua_State *l) { lua_pushinteger(l, calls); return 1; }
int luaopen_vec(lua_State *l) {
  luaL_newmetatable(l, "vec"); lua_pushvalue(l, -1); lua_setfield(l, -2, "__index");
  luaL_setfuncs(l, (luaL_Reg[]){ { "len", len }, { "each", each }, { "__gc", gone }, { 0, 0 } }, 0);
  luaL_newlib(l, ((luaL_Reg[]){ { "new", new }, { "count", count }, { 0, 0 } })); return 1;
}
`);
    fs.writeFileSync(user('cmod/go.sh'), 'cc -O2 -shared -fPIC vec.c -o vec.so && lua a.lua > ../cmod.log 2>&1; echo "ended $?"\n');
    fs.writeFileSync(user('cmod/a.lua'), `local vec = require "vec"; local v = vec.new(3, 4); print(v:len(), vec.count()); v:each(function(x) io.write(x, ";") end) print()
print(pcall(vec.new, 1, {})); print(pcall(v.each, v, function() error("from Lua, through C", 0) end)); print(select(2, pcall(require, "nowhere")):match("no file '/usr/local/lib/lua/5.5/nowhere.so'") ~= nil)
print(coroutine.wrap(function() v:each(math.abs) return v:len() end)()); v = nil; collectgarbage(); print(vec.count()); print(select(3, package.loadlib("./vec.so", "nothing")))\n`);
    assert.equal(await sh(b.page, 'cd ~/cmod; bash go.sh; cd; sync', 60000), 'ended 0');
    assert.equal(fs.readFileSync(user('cmod.log'), 'utf8'), "5.0\t1\n3.0;4.0;\nfalse\tbad argument #2 to 'vec.new' (number expected, got table)\nfalse\tfrom Lua, through C\ntrue\n5.0\n-1\ninit\n");
  });
  test('Lua\'s official tests, as its authors tell users to run them', { skip: fs.existsSync(OFFICIAL) ? false : 'cargo xtask fixture lua has not run' }, async () => {
    fs.cpSync(OFFICIAL, user('official'), { recursive: true });
    // musl takes every name of a locale, but only knows the point. The tests believe the name.
    fs.writeFileSync(user('official/all.sh'), `lua -e '_U = true; local set = os.setlocale; os.setlocale = function(l, ...) if l ~= "pt_BR" and l ~= "ptb" then return set(l, ...) end end' all.lua > ../all.log 2>&1; echo "ended $?"\n`);
    assert.equal(await sh(b.page, 'cd official; sh all.sh; cd; sync', 120000), 'ended 0'); assert.match(fs.readFileSync(user('all.log'), 'utf8'), /final OK !!!/);
  });
});
