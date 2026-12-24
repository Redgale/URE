#!/bin/sh
# gems.sh <Ruby's source>: programs for Linux cannot load libraries yet, so the C code of the gems that come with Ruby becomes a part of Ruby.
# Their own instructions to build it are replaced by ones that have nothing to do: then RubyGems knows that nothing is missing.
set -e
cd "$1"
G=.bundle/gems
version() { set -- "$G/$1"-[0-9]*; echo "${1##*-}"; }
cp -r $G/bigdecimal-*/ext/bigdecimal $G/nkf-*/ext/nkf $G/syslog-*/ext/syslog $G/debug-*/ext/debug $G/rbs-*/ext/rbs_extension ext/
mkdir -p ext/racc
cp -r $G/racc-*/ext/racc/cparse ext/racc/
cp -r $G/rbs-*/src $G/rbs-*/include ext/rbs_extension/
sed -i "s/^require_relative.*//; s/#{Racc::VERSION}/$(version racc)/" ext/racc/cparse/extconf.rb
sed -i "s/^require_relative.*//; s/#{DEBUGGER__::VERSION}/$(version debug)/" ext/debug/extconf.rb
sed -i "s|(srcdir)/../../|(srcdir)/|; s|File.expand_path('../../../', __FILE__)|__dir__|; s|root_dir}/ext/rbs_extension/|root_dir}/|" ext/rbs_extension/extconf.rb
# The last two need libffi and Windows: they are left out of the package (crates/xtask/src/ruby.rs).
for g in bigdecimal nkf syslog debug rbs racc fiddle win32ole; do
  find $G/$g-*/ext -name extconf.rb | while read -r f; do echo '# Its code is a part of this Ruby.
require "mkmf"
File.write("Makefile", dummy_makefile($srcdir).join)' > "$f"; done
done
# Ruby's tests of itself.
rm -r ext/-test- ext/win32
