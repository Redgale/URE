# What RubyGems reads first, for those who package Ruby. The gem `ffi` has a table of C's types for each computer it knows; WebAssembly is
# none of them. The one beside this file says what URE's headers say (crates/xtask/src/ruby.rs).
Gem.post_install do |installer|
  if installer.spec.name == "ffi"
    platforms = File.join(installer.gem_dir, "lib/ffi/platform"); own = File.join(platforms, "wasm32-linux")
    if File.directory?(platforms) && !File.exist?(own)
      Dir.mkdir(own); File.write(File.join(own, "types.conf"), File.read(File.join(__dir__, "ffi-types.conf")))
    end
  end
end
