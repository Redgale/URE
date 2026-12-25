//! Lua, as its authors publish it, built for Linux (ADR 0032).
use crate::{Res, packages::{Files, Source, add}, python::quiet, unix::{contents, kept, unpack}};
use pkg::Manifest;
use std::{path::PathBuf, process::Command};

const LUA: Source = Source { url: "https://www.lua.org/ftp/lua-5.5.1.tar.gz", sha256: "1c4b4068d67061f2a2231ad2b5422e77acea1487ea9890f6320af614f4373dce" };

fn files() -> Res<PathBuf> {
    let (cc, libc) = (crate::musl::compiler()?, crate::musl::musl()?);
    kept("lua", &[LUA.sha256.as_bytes(), &contents(&libc)?, include_bytes!("lua.rs")], |dir| {
        unpack(&LUA, dir)?;
        let source = dir.join("lua-5.5.1");
        let make = |c: &mut Command| quiet(c.arg(format!("INSTALL_TOP={}", dir.join("usr").display())), &source);
        // As its own `make linux`, but for readline: `require` also loads libraries in C, which use Lua's functions.
        make(Command::new("make").args([format!("-j{}", std::thread::available_parallelism()?), "posix".into(), format!("CC={}", cc.display()), "AR=llvm-ar rcu".into(), "RANLIB=llvm-ranlib".into(), "MYCFLAGS=-DLUA_USE_DLOPEN".into(), "MYLDFLAGS=-Wl,-E -Wl,--strip-debug".into()]))?;
        // luac loads nothing.
        std::fs::remove_file(source.join("src/luac"))?;
        make(Command::new("make").args([format!("-j{}", std::thread::available_parallelism()?), "-C".into(), "src".into(), "luac".into(), format!("CC={}", cc.display()), "AR=llvm-ar rcu".into(), "RANLIB=llvm-ranlib".into(), "MYCFLAGS=-DLUA_USE_DLOPEN".into(), "MYLDFLAGS=-Wl,--strip-debug".into()]))?;
        make(Command::new("make").arg("install"))?;
        // The licence is in a comment at the end of lua.h.
        let h = std::fs::read_to_string(source.join("src/lua.h"))?;
        let licence = &h[h.rfind("Copyright (C)").ok_or("no licence in lua.h")?..h.rfind("*****").ok_or("no end of the licence")?];
        std::fs::write(dir.join("LICENSE"), licence.replace("\n* ", "\n").replace("\n*", "\n").trim())?;
        Ok(std::fs::remove_dir_all(&source)?)
    })
}
pub fn lua() -> Res<(Manifest, Files)> {
    let dir = files()?;
    let mut f = Files::new();
    add(&mut f, &dir.join("usr/bin"), "/usr/bin", &|_| true)?;
    add(&mut f, &dir.join("usr/include"), "/usr/include/wasm32-linux-musl", &|_| true)?;
    add(&mut f, &dir.join("usr/lib"), "/usr/lib/wasm32-linux-musl", &|p| p.ends_with(".a"))?;
    f.push(("/usr/share/licenses/lua/LICENSE".into(), std::fs::read(dir.join("LICENSE"))?));
    Ok((Manifest {
        name: "lua".into(), version: "5.5.1".into(), title: "Lua".into(),
        description: "The Lua language: lua runs programs, luac checks and compiles them. Programs in C built for Linux can have it inside: cc program.c -llua. `require` also loads libraries in C: cc -shared -fPIC module.c -o module.so.".into(),
        license: "MIT".into(), homepage: "https://www.lua.org".into(), ..Manifest::default()
    }, f))
}

const LUAROCKS: Source = Source { url: "https://luarocks.github.io/luarocks/releases/luarocks-3.13.0.tar.gz", sha256: "245bf6ec560c042cb8948e3d661189292587c5949104677f1eecddc54dbe7e37" };
/// What its `configure` would write, which wants to run the Lua that it finds. Packages cannot write in /etc.
const CONFIGURED: &str = "prefix=/usr\nsysconfdir=/usr/share\nrocks_tree=/usr/local\nLUA_VERSION=5.5\nLUA=/usr/bin/lua\nLUA_DIR=/usr\nLUA_BINDIR=/usr/bin\nLUA_INCDIR=/usr/include/wasm32-linux-musl\nLUA_LIBDIR=/usr/lib/wasm32-linux-musl\n";
/// Where the compiler has the libraries of other packages.
const PLACES: &str = "external_deps_dirs = { \"/usr/local\", \"/usr\" }\nexternal_deps_subdirs = { bin = \"bin\", lib = { \"lib/wasm32-linux-musl\", \"lib\" }, include = { \"include/wasm32-linux-musl\", \"include\" } }\n";
/// Lua's package manager, unchanged.
pub fn luarocks() -> Res<(Manifest, Files)> {
    let dir = kept("luarocks", &[LUAROCKS.sha256.as_bytes(), include_bytes!("lua.rs")], |dir| {
        unpack(&LUAROCKS, dir)?;
        let source = dir.join("luarocks-3.13.0");
        std::fs::write(source.join("config.unix"), CONFIGURED)?;
        quiet(Command::new("make").arg(format!("DESTDIR={}", dir.display())).arg("install"), &source)?;
        std::fs::copy(source.join("COPYING"), dir.join("COPYING"))?;
        let config = dir.join("usr/share/luarocks/config-5.5.lua");
        std::fs::write(&config, std::fs::read_to_string(&config)? + PLACES)?;
        Ok(std::fs::remove_dir_all(&source)?)
    })?;
    let mut f = Files::new();
    add(&mut f, &dir.join("usr"), "/usr", &|_| true)?;
    f.push(("/usr/share/licenses/luarocks/COPYING".into(), std::fs::read(dir.join("COPYING"))?));
    Ok((Manifest {
        name: "luarocks".into(), version: "3.13.0".into(), title: "LuaRocks".into(),
        description: "The package manager of Lua: luarocks install inspect. Modules in C are compiled here. Needs the package curl to download.".into(),
        license: "MIT".into(), homepage: "https://luarocks.org".into(), ..Manifest::default()
    }, f))
}
