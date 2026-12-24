// Ruby as its authors publish it, with sdk/ruby/ure.patch. Needs `cargo xtask build` and `cargo xtask packages ruby`. Its own test suite: tests/ruby/run.mjs.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { BUILDS, ROOT, boot, sh, tempFolder, terminal, until } from './helpers.mjs';

const FIXTURES = path.join(ROOT, 'tests/fixtures/ruby'), read = n => fs.readFileSync(path.join(FIXTURES, n), 'utf8');
for (const build of Object.keys(BUILDS)) describe(`Ruby, ${build}`, { timeout: 600000 }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p);
  const run = async (script, ms = 60000) => { fs.writeFileSync(user('run.sh'), `${script}\n`); const code = await sh(b.page, 'bash run.sh > out 2>&1; echo $?; sync', ms); return [code, fs.readFileSync(user('out'), 'utf8')]; };
  before(async () => {
    folder = tempFolder(); b = await boot({ build, folder, packages: true, viewport: { width: 1200, height: 800 } }); await until(() => fs.existsSync(path.join(folder, 'var/state/builtin.json')), 'the built-in packages', 180000);
    fs.copyFileSync(path.join(ROOT, 'dist/ruby.urepkg'), user('ruby.urepkg')); await terminal(b.page); assert.match(await sh(b.page, 'pkg install ruby.urepkg | tail -1', 120000), /^Installed ruby 4\.0\.10/); await sh(b.page, 'sync', 120000); // Its 2,500 files take a while to be saved.
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('the standard library, children, signals, threads, fibers, sockets and deep recursion print the same as on Linux', async () => {
    fs.mkdirSync(user('all')); fs.writeFileSync(user('all/all.rb'), read('all.rb')); const [code, out] = await run('cd all; ruby all.rb one two'); assert.equal(out, read('all.txt')); assert.equal(code, '1');
  });
  test('scripts run by their first line; irb, rake, minitest and erb', async () => {
    fs.writeFileSync(user('b'), '#!/usr/bin/env ruby\nputs "script #{ARGV}"\n'); fs.writeFileSync(user('Rakefile'), 'task(:a) { puts "a" }\ntask(default: :a) { sh "echo b" }\n');
    fs.writeFileSync(user('t.rb'), 'require "minitest/autorun"\nclass T < Minitest::Test\n  def test_one = assert_equal(2, 1 + 1)\nend\n');
    const [code, out] = await run(`chmod +x b; ./b one two; rake; ruby t.rb | tail -1; echo '1 + 1' | irb -f --noprompt; echo '<%= 6 * 7 %>' | erb; printf 'b 2\\na 1\\n' | ruby -ane 'puts $F[1]'`);
    assert.equal(out, 'script ["one", "two"]\necho b\na\nb\n1 runs, 1 assertions, 0 failures, 0 errors, 0 skips\nSwitch to inspect mode.\n1 + 1\n2\n\n42\n2\n1\n'); assert.equal(code, '0');
  });
  test('a gem is built and installed, and Bundler uses it', async () => {
    const at = (...p) => user('greets', ...p); fs.mkdirSync(at('lib'), { recursive: true }); fs.mkdirSync(at('exe'));
    fs.writeFileSync(at('greets.gemspec'), 'Gem::Specification.new { |s| s.name = "greets"; s.version = "1.0"; s.summary = "Greets"; s.authors = ["URE"]; s.license = "MIT"; s.homepage = "https://example.org"; s.required_ruby_version = ">= 3.0"; s.files = Dir["lib/*", "exe/*"]; s.bindir = "exe"; s.executables = ["greet"] }\n');
    fs.writeFileSync(at('lib/greets.rb'), 'module Greets = def self.hello = "hello from a gem"\n'.replace(' = def', '; def').replace('\n', '; end\n')); fs.writeFileSync(at('exe/greet'), '#!/usr/bin/env ruby\nrequire "greets"; puts Greets.hello\n');
    fs.mkdirSync(user('app')); fs.writeFileSync(user('app/Gemfile'), 'gem "greets", "~> 1.0"\ngem "rake"\n'); fs.writeFileSync(user('app/a.rb'), 'require "bundler/setup"; require "greets"; puts Greets.hello, Gem.loaded_specs["greets"].version\n');
    const [code, out] = await run('(cd greets && gem build greets.gemspec) | grep File; gem install --local greets/greets-1.0.gem | grep Success; greet; cd app; bundle install --local | grep complete; bundle exec ruby a.rb; gem list | grep greets', 120000);
    assert.equal(out, '  File: greets-1.0.gem\nSuccessfully installed greets-1.0\nhello from a gem\nBundle complete! 2 Gemfile dependencies, 2 gems now installed.\nhello from a gem\n1.0\ngreets (1.0)\n'); assert.equal(code, '0');
  });
});
