// Perl as its authors publish it. Needs `cargo xtask build` and `cargo xtask packages perl`. Its own test suite: tests/perl/run.mjs.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { BUILDS, ROOT, boot, sh, tempFolder, terminal, until } from './helpers.mjs';

const PROGRAM = String.raw`use strict; use warnings; use utf8; use List::Util qw(sum); use Data::Dumper; use JSON::PP; use Digest::SHA qw(sha256_hex); use Time::HiRes qw(time); use Storable qw(dclone); use Compress::Zlib; use POSIX qw(floor); use IO::Socket;
$| = 1; $Data::Dumper::Sortkeys = $Data::Dumper::Indent = 1; my $d = { a => [1, 2, { b => undef }] }; print Dumper(dclone $d), encode_json([sum(1 .. 10), "\x{e9}"]), "\n", sha256_hex("abc"), " $^O ", floor(-1.5), "\n";
my $pid = fork // die "fork: $!"; if (!$pid) { print "child\n"; exit 3 } waitpid $pid, 0; print "parent: ", $? >> 8, "\n";
print ` + '`echo from sh`' + String.raw`; open my $p, '-|', 'seq', 3 or die $!; print "seq $_" while <$p>; close $p;
$SIG{ALRM} = sub { die "alarm\n" }; eval { alarm 1; select undef, undef, undef, 9; }; print "waiting: $@"; eval { alarm 1; 1 while 1; }; print "computing: $@";
my $l = IO::Socket::INET->new(Listen => 1, LocalAddr => '127.0.0.1') or die "listen: $@"; if (!fork) { my $c = IO::Socket::INET->new(PeerAddr => '127.0.0.1', PeerPort => $l->sockport) or die; print $c "hello\n"; print "client: ", scalar <$c>; exit } my $c = $l->accept; print "server: ", scalar <$c>; print $c "good day\n"; close $c; wait;
print length(Compress::Zlib::memGunzip(Compress::Zlib::memGzip("x" x 1000))), "\n"; (my $t = "The quick brown fox") =~ s/(\w+)/\u\L$1/g; print "$t\n"; print "é ü\n" =~ s/é/e/r eq "e ü\n" ? "utf8\n" : "bad\n"; warn "to stderr\n"; die { code => 1 } if @ARGV; print eval "1 +" // "syntax error\n";
`;
const PRINTS = `$VAR1 = {
  'a' => [
    1,
    2,
    {
      'b' => undef
    }
  ]
};
[55,"é"]
ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad linux -2
child
parent: 3
from sh
seq 1
seq 2
seq 3
waiting: alarm
computing: alarm
server: hello
client: good day
1000
The Quick Brown Fox
utf8
to stderr
syntax error
`;
for (const build of Object.keys(BUILDS)) describe(`Perl, ${build}`, { timeout: 300000 }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p);
  before(async () => {
    folder = tempFolder(); b = await boot({ build, folder, packages: true, viewport: { width: 1200, height: 800 } }); await until(() => fs.existsSync(path.join(folder, 'var/state/builtin.json')), 'the built-in packages', 180000);
    fs.copyFileSync(path.join(ROOT, 'dist/perl.urepkg'), user('perl.urepkg')); await terminal(b.page); assert.match(await sh(b.page, 'pkg install perl.urepkg | tail -1', 60000), /^Installed perl 5\.44\.0/);
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('modules, children, signals, sockets and compression', async () => {
    fs.writeFileSync(user('a.pl'), PROGRAM); assert.equal(await sh(b.page, 'perl a.pl > out 2>&1; echo $?; sync', 40000), '0'); assert.equal(fs.readFileSync(user('out'), 'utf8'), PRINTS);
  });
  test('scripts run by their first line; perldoc, prove and one-liners', async () => {
    fs.writeFileSync(user('b'), '#!/usr/bin/env perl\nprint "script @ARGV\\n";\n'); assert.equal(await sh(b.page, 'chmod +x b; ./b one two'), 'script one two');
    assert.equal(await sh(b.page, "printf 'b 2\\na 1\\n' | perl -lane 'print $F[1] * 2; END { print $. }'"), '4\n2\n2'); assert.match(await sh(b.page, 'perldoc -T -f splice | head -2', 30000), /splice ARRAY,OFFSET,LENGTH,LIST/);
    fs.mkdirSync(user('t')); fs.writeFileSync(user('t/one.t'), 'use Test::More tests => 2; ok 1; is 1 + 1, 2;\n'); assert.match(await sh(b.page, 'prove t', 40000), /All tests successful\./);
  });
  test('a module is built, tested and installed as those from CPAN are', async () => {
    const at = (...p) => user('Hello', ...p); fs.mkdirSync(at('lib'), { recursive: true }); fs.mkdirSync(at('t'));
    fs.writeFileSync(at('Makefile.PL'), "use ExtUtils::MakeMaker; WriteMakefile(NAME => 'Hello', VERSION_FROM => 'lib/Hello.pm');\n"); fs.writeFileSync(at('MANIFEST'), 'MANIFEST\nMakefile.PL\nlib/Hello.pm\nt/a.t\n');
    fs.writeFileSync(at('lib/Hello.pm'), "package Hello;\nour $VERSION = '1.0';\nsub world { 'hello from a module' } 1;\n\n=head1 NAME\n\nHello - greets\n\n=cut\n"); fs.writeFileSync(at('t/a.t'), "use Test::More tests => 1; use Hello; is Hello::world(), 'hello from a module';\n");
    fs.writeFileSync(user('module.sh'), '(cd Hello && perl Makefile.PL && make && make test && make install) > log 2>&1; echo $?\nperl -MHello -e "print Hello::world, chr 10, Hello->VERSION, chr 10"; sync\n');
    assert.equal(await sh(b.page, 'bash module.sh', 90000), '0\nhello from a module\n1.0', fs.existsSync(user('log')) ? fs.readFileSync(user('log'), 'utf8') : ''); assert.doesNotMatch(fs.readFileSync(user('log'), 'utf8'), /WARNING/);
  });
  test('a module with C is compiled in URE and loaded; its code throws, calls Perl, and is there in children', async () => {
    const at = (...p) => user('Fast', ...p); fs.mkdirSync(at('lib'), { recursive: true }); fs.mkdirSync(at('t'));
    fs.writeFileSync(at('Makefile.PL'), "use ExtUtils::MakeMaker; WriteMakefile(NAME => 'Fast', VERSION_FROM => 'lib/Fast.pm');\n"); fs.writeFileSync(at('MANIFEST'), 'MANIFEST\nMakefile.PL\nFast.xs\nlib/Fast.pm\nt/a.t\n');
    fs.writeFileSync(at('lib/Fast.pm'), "package Fast;\nour $VERSION = '1.0';\nrequire XSLoader; XSLoader::load('Fast', $VERSION); 1;\n\n=head1 NAME\n\nFast - computes\n\n=cut\n");
    fs.writeFileSync(at('Fast.xs'), String.raw`#define PERL_NO_GET_CONTEXT
#include "EXTERN.h"
#include "perl.h"
#include "XSUB.h"
static int calls;
MODULE = Fast  PACKAGE = Fast

int
add(int a, int b)
  CODE:
    calls++; RETVAL = a + b;
  OUTPUT:
    RETVAL

int
calls()
  CODE:
    RETVAL = calls;
  OUTPUT:
    RETVAL

void
fails(char *why)
  CODE:
    croak("no: %s", why);

void
each_of(SV *code, ...)
  PPCODE:
    {
      I32 i, n = 0;
      for (i = 1; i < items; i++) {
        dSP; int count;
        ENTER; SAVETMPS; PUSHMARK(SP); XPUSHs(ST(i)); PUTBACK;
        count = call_sv(code, G_SCALAR); SPAGAIN; if (count == 1) n += POPi; PUTBACK; FREETMPS; LEAVE;
      }
      SPAGAIN; XSRETURN_IV(n);
    }
`);
    fs.writeFileSync(at('t/a.t'), `use strict; use Test::More; use Fast;
is Fast::add(2, 3), 5; eval { Fast::fails('why') }; like $@, qr/^no: why at /; is Fast::each_of(sub { $_[0] * 2 }, 1, 2, 3), 12;
eval { Fast::each_of(sub { die "inside\\n" }, 1) }; is $@, "inside\\n";
my $pid = open my $child, '-|'; die unless defined $pid; if (!$pid) { Fast::add(1, 1); print Fast::calls(), Fast::each_of(sub { $_[0] }, 7); exit } is <$child>, '27'; close $child; is Fast::calls(), 1;
is Fast::each_of(sub { my $said = \`echo $_[0]\`; $said + 1 }, 4), 5;
done_testing;
`);
    fs.writeFileSync(user('fast.sh'), "(cd Fast && perl Makefile.PL && make && make test && make install) > log2 2>&1; echo $?; perl -MFast -e 'print Fast::add(20, 22), chr 10'; sync\n");
    assert.equal(await sh(b.page, 'bash fast.sh', 120000), '0\n42', fs.readFileSync(user('log2'), 'utf8')); assert.doesNotMatch(fs.readFileSync(user('log2'), 'utf8'), /WARNING/i);
  });
});
