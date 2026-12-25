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
