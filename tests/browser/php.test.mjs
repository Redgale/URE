// PHP as its authors publish it, with sdk/php/ure.patch, and Composer. Needs `cargo xtask build` and `cargo xtask packages php`. Its own test suite: tests/php/run.mjs.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { BUILDS, ROOT, boot, sh, tempFolder, terminal, until } from './helpers.mjs';

const read = n => fs.readFileSync(path.join(ROOT, 'tests/fixtures/php', n), 'utf8');
for (const build of Object.keys(BUILDS)) describe(`PHP, ${build}`, { timeout: 600000 }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p);
  const run = async (script, ms = 60000) => { fs.writeFileSync(user('run.sh'), `${script}\n`); const code = await sh(b.page, 'bash run.sh > out 2>&1; echo $?; sync', ms); return [code, fs.readFileSync(user('out'), 'utf8')]; };
  before(async () => {
    folder = tempFolder(); b = await boot({ build, folder, packages: true, viewport: { width: 1200, height: 800 } }); await until(() => fs.existsSync(path.join(folder, 'var/state/builtin.json')), 'the built-in packages', 180000);
    fs.copyFileSync(path.join(ROOT, 'dist/php.urepkg'), user('php.urepkg')); await terminal(b.page); assert.match(await sh(b.page, 'pkg install php.urepkg | tail -1; sync', 120000), /^Installed php 8\.6\.1/);
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('the language, its extensions, fibers, children, signals, sockets and time limits print the same as on Linux', async () => {
    fs.mkdirSync(user('all')); fs.writeFileSync(user('all/all.php'), read('all.php')); const [code, out] = await run('cd all; php all.php 2> errors'); assert.equal(out, read('all.txt')); assert.equal(code, '255');
  });
  test('scripts run by their first line, from standard input and from the command line', async () => {
    fs.writeFileSync(user('a'), '#!/usr/bin/env php\n<?php echo "script ", implode(",", array_slice($argv, 1)), "\\n"; exit(4);\n');
    const [code, out] = await run(`chmod +x a; ./a one two; echo $?; echo '<?= 6 * 7, "\\n" ?>text' | php; printf 'b 2\\na 1\\n' | php -R 'echo explode(" ", $argn)[1], "\\n";'; php -l a; php -m | grep -c .`);
    assert.match(out, /^script one,two\n4\n42\ntext\n2\n1\nNo syntax errors detected in a\n\d\d\n$/); assert.equal(code, '0');
  });
  test('its web server answers other programs', async () => {
    fs.mkdirSync(user('site')); fs.writeFileSync(user('site/index.php'), '<?php session_start(); header("X-From: php"); echo $_SERVER["REQUEST_METHOD"], " ", $_GET["q"] ?? "", " ", $_POST["p"] ?? "", " ", $_SERVER["REQUEST_URI"];'); fs.writeFileSync(user('site/plain.txt'), 'a file\n');
    fs.writeFileSync(user('ask.php'), `<?php
      for ($i = 0; $i < 50 && !($c = @fsockopen("127.0.0.1", 8123)); $i++) usleep(100000);
      echo file_get_contents("http://127.0.0.1:8123/plain.txt"), file_get_contents("http://127.0.0.1:8123/some/where?q=1"), "\\n"; echo in_array("X-From: php", http_get_last_response_headers()) ? "header\\n" : "";
      $c = curl_init("http://127.0.0.1:8123/"); curl_setopt_array($c, [CURLOPT_POSTFIELDS => "p=posted", CURLOPT_RETURNTRANSFER => true]); echo curl_exec($c), " ", curl_getinfo($c, CURLINFO_HTTP_CODE), "\\n";`);
    const [code, out] = await run('php -S 127.0.0.1:8123 -t site > log 2>&1 & php ask.php; kill %1; wait; true'); assert.equal(out, 'a file\nGET 1  /some/where?q=1\nheader\nPOST  posted / 200\n'); assert.equal(code, '0');
  });
  test('Composer installs a package from a folder, and its autoloader finds it', async () => {
    const at = (...p) => user('greets', ...p); fs.mkdirSync(at('src'), { recursive: true }); fs.mkdirSync(at('bin'));
    fs.writeFileSync(at('composer.json'), JSON.stringify({ name: 'ure/greets', version: '1.2.0', autoload: { 'psr-4': { 'Greets\\': 'src/' } }, bin: ['bin/greet'], require: { php: '>=8.1' } })); fs.writeFileSync(at('src/Hello.php'), '<?php namespace Greets; class Hello { static function say() { return "hello from a package"; } }');
    fs.writeFileSync(at('bin/greet'), '#!/usr/bin/env php\n<?php require $_composer_autoload_path; echo Greets\\Hello::say(), "\\n";'); fs.mkdirSync(user('app'));
    fs.writeFileSync(user('app/composer.json'), JSON.stringify({ repositories: [{ type: 'path', url: '../greets' }, { packagist: false }], require: { 'ure/greets': '^1.0' }, scripts: { hi: 'greet' } })); fs.writeFileSync(user('app/a.php'), '<?php require "vendor/autoload.php"; echo Greets\\Hello::say(), "\\n", Composer\\InstalledVersions::getVersion("ure/greets"), "\\n";');
    const [code, out] = await run('cd app; composer -n install 2>&1 | grep -E "Installing ure|Generating"; php a.php; vendor/bin/greet; composer run hi 2>&1; composer validate --no-check-all --no-check-publish 2>&1 | head -1', 120000);
    assert.match(out, /Installing ure\/greets \(1\.2\.0\): Symlinking from \.\.\/greets\nGenerating autoload files\nhello from a package\n1\.2\.0\.0\nhello from a package\n> greet\nhello from a package\n\.\/composer\.json is valid, but with a few warnings\n$/); assert.equal(code, '0');
  });
  test('an extension in C is compiled in URE and loaded; it calls PHP, throws, and is there in children', async () => {
    fs.writeFileSync(user('fast.c'), String.raw`#include "php.h"
#include "zend_exceptions.h"
static int calls;
ZEND_BEGIN_ARG_INFO_EX(any, 0, 0, 0) ZEND_END_ARG_INFO()
PHP_FUNCTION(fast_add) { zend_long a, b; ZEND_PARSE_PARAMETERS_START(2, 2) Z_PARAM_LONG(a) Z_PARAM_LONG(b) ZEND_PARSE_PARAMETERS_END(); calls++; RETURN_LONG(a + b); }
PHP_FUNCTION(fast_calls) { RETURN_LONG(calls); }
PHP_FUNCTION(fast_fails) { zend_throw_exception(NULL, "no: thrown", 3); }
PHP_FUNCTION(fast_each) {
  zend_fcall_info f; zend_fcall_info_cache c; HashTable *h; zval *v, r;
  ZEND_PARSE_PARAMETERS_START(2, 2) Z_PARAM_FUNC(f, c) Z_PARAM_ARRAY_HT(h) ZEND_PARSE_PARAMETERS_END();
  array_init(return_value);
  ZEND_HASH_FOREACH_VAL(h, v) { f.params = v; f.param_count = 1; f.retval = &r; if (zend_call_function(&f, &c) == FAILURE || Z_ISUNDEF(r)) return; add_next_index_zval(return_value, &r); } ZEND_HASH_FOREACH_END();
}
static const zend_function_entry all[] = { PHP_FE(fast_add, any) PHP_FE(fast_calls, any) PHP_FE(fast_fails, any) PHP_FE(fast_each, any) PHP_FE_END };
zend_module_entry fast_module_entry = { STANDARD_MODULE_HEADER, "fast", all, NULL, NULL, NULL, NULL, NULL, "1.0", STANDARD_MODULE_PROPERTIES };
ZEND_GET_MODULE(fast)
`);
    fs.writeFileSync(user('fast.php'), `<?php echo fast_add(2, 3), " ", phpversion("fast"), "\\n"; try { fast_fails(); } catch (Exception $e) { echo $e->getMessage(), $e->getCode(), "\\n"; }
echo implode(",", fast_each(fn($a) => $a * 2, [1, 2, 3])), "\\n"; try { fast_each(function ($a) { throw new Error("inside"); }, [1]); } catch (Error $e) { echo $e->getMessage(), "\\n"; }
$p = pcntl_fork(); if (!$p) { fast_add(1, 1); echo "child ", fast_calls(), "\\n"; exit(0); } pcntl_waitpid($p, $s); echo "parent ", fast_calls(), " ", implode(fast_each(fn($a) => shell_exec("echo $a"), ["below"]));
`);
    const [code, out] = await run('cc -shared -fPIC -O2 $(php-config --includes) fast.c -o fast.so --target=wasm32-linux-musl && mkdir -p $(php-config --extension-dir) && cp fast.so $(php-config --extension-dir) && php -d extension=fast fast.php', 90000);
    assert.equal(out, '5 1.0\nno: thrown3\n2,4,6\ninside\nchild 2\nparent 1 below\n'); assert.equal(code, '0');
  });
});
