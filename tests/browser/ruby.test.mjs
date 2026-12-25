// Ruby as its authors publish it, with sdk/ruby/ure.patch. Needs `cargo xtask build` and `cargo xtask packages ruby`. Its own test suite: tests/ruby/run.mjs.
import { execFileSync } from 'node:child_process';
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
  // It has a table of C's types for each computer, but none for WebAssembly: Ruby's package brings one (sdk/ruby/operating_system.rb).
  test('the gem ffi calls the C library, and is called by it', async () => {
    fs.copyFileSync(execFileSync('cargo', ['xtask', 'fixture', 'ffi'], { cwd: ROOT, encoding: 'utf8' }).trim().split('\n').at(-1), user('ffi-1.17.4.gem'));
    fs.writeFileSync(user('ffi.rb'), `require 'ffi'
module C
  extend FFI::Library; ffi_lib FFI::Library::LIBC
  callback :order, [:pointer, :pointer], :int
  attach_function :strlen, [:string], :size_t
  attach_function :snprintf, [:pointer, :size_t, :string, :varargs], :int
  attach_function :qsort, [:pointer, :size_t, :size_t, :order], :void
  attach_function :lseek, [:int, :off_t, :int], :off_t
end
p C.strlen('hello'), FFI.type_size(:time_t), FFI.type_size(:off_t), FFI.type_size(:long), FFI.type_size(:size_t)
m = FFI::MemoryPointer.new(:int, 4); m.write_array_of_int([3, 1, 4, 2]); C.qsort(m, 4, 4) { |a, b| a.read_int <=> b.read_int }; p m.read_array_of_int(4)
b = FFI::MemoryPointer.new(99); C.snprintf(b, 99, '%d %.2f %s %lld', :int, 7, :double, 2.5, :string, 'hi', :long_long, 1 << 40); p b.read_string
File.open('big', 'w') { |f| p C.lseek(f.fileno, 3 << 30, 0) }
`);
    const [code, out] = await run('gem install --local ./ffi-1.17.4.gem > log 2>&1 || cat log; ruby ffi.rb', 120000); assert.equal(out, '5\n8\n8\n4\n4\n[1, 2, 3, 4]\n"7 2.50 hi 1099511627776"\n3221225472\n'); assert.equal(code, '0');
  });
  test('a gem with C is compiled in URE; the garbage collector sees what its code holds; blocks, exceptions, children', async () => {
    const at = (...p) => user('fast', ...p); fs.mkdirSync(at('lib'), { recursive: true }); fs.mkdirSync(at('ext/fast'), { recursive: true });
    fs.writeFileSync(at('fast.gemspec'), 'Gem::Specification.new { |s| s.name = "fast"; s.version = "1.0"; s.summary = "Fast"; s.authors = ["URE"]; s.license = "MIT"; s.homepage = "https://example.org"; s.required_ruby_version = ">= 3.0"; s.files = Dir["lib/*", "ext/**/*"]; s.extensions = ["ext/fast/extconf.rb"] }\n');
    fs.writeFileSync(at('lib/fast.rb'), 'require "fast/fast"\n');
    fs.writeFileSync(at('ext/fast/extconf.rb'), 'require "mkmf"\nabort "wrong answers" unless have_func("rb_str_new_cstr", "ruby.h") && !have_func("rb_nothing_of_that_name") && have_header("stdint.h") && have_library("m", "sqrt")\n$srcs = ["fast.c", "more.cpp"]\ncreate_makefile "fast/fast"\n');
    fs.writeFileSync(at('ext/fast/more.cpp'), '#include <ruby.h>\n#include <string>\nextern "C" VALUE reversed(VALUE self, VALUE s) { std::string t(StringValueCStr(s)); return rb_str_new_cstr(std::string(t.rbegin(), t.rend()).c_str()); }\n');
    fs.writeFileSync(at('ext/fast/fast.c'), String.raw`#include <ruby.h>
VALUE reversed(VALUE, VALUE);
struct point { double x, y; };
static const rb_data_type_t type = {"point", {0, RUBY_DEFAULT_FREE, 0}, 0, 0, RUBY_TYPED_FREE_IMMEDIATELY};
static VALUE make(VALUE c) { struct point *p; return TypedData_Make_Struct(c, struct point, &type, p); }
static VALUE set(VALUE self, VALUE x, VALUE y) { struct point *p; TypedData_Get_Struct(self, struct point, &type, p); p->x = NUM2DBL(x); p->y = NUM2DBL(y); return self; }
static VALUE sum(VALUE self) { struct point *p; TypedData_Get_Struct(self, struct point, &type, p); return DBL2NUM(p->x + p->y); }
static VALUE fails(VALUE self, VALUE why) { rb_raise(rb_eArgError, "no: %s", StringValueCStr(why)); }
static VALUE each(int argc, VALUE *argv, VALUE self) { VALUE all = rb_ary_new(); for (int i = 0; i < argc; i++) rb_ary_push(all, rb_yield(argv[i])); return all; }
/* Nothing but this function knows of these two while others are made and thrown away. */
static VALUE holds(VALUE self) {
  VALUE a = rb_str_new_cstr("held one, long enough not to fit into its own object"), b = rb_ary_new_from_args(1, rb_str_new_cstr("held two"));
  for (int i = 0; i < 20000; i++) { rb_str_new_cstr("thrown away, long enough not to fit into its own object"); rb_ary_new_from_args(1, INT2FIX(i)); if (i % 2000 == 0) rb_gc_start(); }
  return rb_ary_new_from_args(2, a, b);
}
static VALUE ends(VALUE a) { rb_funcall(rb_cObject, rb_intern("puts"), 1, a); return Qnil; }
static VALUE surely(VALUE self) { return rb_ensure(rb_yield, Qnil, ends, rb_str_new_cstr("ensured")); }
void Init_fast(void) {
  VALUE m = rb_define_module("Fast"), c = rb_define_class_under(m, "Point", rb_cObject); rb_define_alloc_func(c, make); rb_define_method(c, "set", set, 2); rb_define_method(c, "sum", sum, 0);
  rb_define_module_function(m, "fails", fails, 1); rb_define_module_function(m, "each", each, -1); rb_define_module_function(m, "holds", holds, 0); rb_define_module_function(m, "surely", surely, 0); rb_define_module_function(m, "reversed", reversed, 1);
}
`);
    fs.writeFileSync(user('use.rb'), `require "fast"; $stdout.sync = true
puts Fast::Point.new.set(1, 2.5).sum, Fast.reversed("abc")
begin; Fast.fails("why"); rescue ArgumentError => e; puts e.message; end
p Fast.each(1, 2) { _1 * 2 }, Fast.each(1, 2) { break :left }, Fast.holds
begin; Fast.surely { raise "inside" }; rescue => e; puts e.message; end
Process.wait(fork { puts Fast.reversed("child"); p Fast.holds }); p Fast.each(1) { \`echo from below\` }
points = 5000.times.map { Fast::Point.new.set(_1, 1) }; GC.start; p points.sum(&:sum)
p Ractor.new { Fast.class }.value rescue p $!
GC.stress = true; p Fast.each("a", "b") { |s| s + "c" }
`);
    const [code, out] = await run('(cd fast && gem build fast.gemspec) > log 2>&1; gem install --local fast/fast-1.0.gem >> log 2>&1 || cat log /usr/lib/ruby/gems/*/extensions/*/*/fast-1.0/mkmf.log; ruby -W0 use.rb', 180000);
    assert.equal(out, '3.5\ncba\nno: why\n[2, 4]\n:left\n["held one, long enough not to fit into its own object", ["held two"]]\nensured\ninside\ndlihc\n["held one, long enough not to fit into its own object", ["held two"]]\n["from below\\n"]\n12502500.0\nModule\n["ac", "bc"]\n'); assert.equal(code, '0');
  });
});
