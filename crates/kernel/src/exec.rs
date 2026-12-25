//! Recognising executable files.
use usi::{Code, Error, Result, module::Reader};

#[derive(Debug, PartialEq)]
#[derive(Clone)]
pub enum Program { Wasm, /** Multi-call binary; runs under the file's own name. */ Applet(String), /** `#!` line: interpreter and optional argument. */ Script(String, Option<String>) }

fn native(head: &[u8]) -> bool { head.starts_with(b"\x7fELF") || head.starts_with(b"MZ") || [b"\xcf\xfa\xed\xfe", b"\xca\xfe\xba\xbe"].iter().any(|m| head.starts_with(*m)) }
/// Also of programs that URE cannot run.
pub fn looks_like_program(head: &[u8]) -> bool { head.starts_with(b"#!") || head.starts_with(b"\0asm") || native(head) }

pub fn identify(path: &str, head: &[u8]) -> Result<Program> {
    let refuse = |why: &str| Err(Error::new(Code::ENOEXEC, format!("{path}: {why}")));
    if head.starts_with(b"\0asm\x01\0\0\0") { return Ok(Program::Wasm); }
    if head.starts_with(b"\0asm") && head.get(6) == Some(&1) { return refuse("this is a WebAssembly component; URE runs core WASI modules for now"); }
    if native(head) { return refuse("this is native machine code; URE never emulates CPUs, so it must be rebuilt for WebAssembly"); }
    if let Some(rest) = head.strip_prefix(b"#!") {
        let line = String::from_utf8_lossy(rest.split(|b| *b == b'\n').next().unwrap_or_default()).trim().to_string();
        let (cmd, arg) = line.split_once(' ').map_or((line.as_str(), None), |(c, a)| (c, Some(a.trim().to_string()).filter(|a| !a.is_empty())));
        return match (cmd, arg) { ("ure-applet", Some(target)) => Ok(Program::Applet(target)), ("", _) | ("ure-applet", None) => refuse("the #! line names no program"), (c, arg) => Ok(Program::Script(c.into(), arg)) };
    }
    refuse("not a WebAssembly program")
}

#[derive(Debug, Default, PartialEq)]
pub struct ModuleInfo { /** Imported shared memory limits, in pages: the program uses threads. */ pub shared_memory: Option<(u32, u32)>, /** Enters its working directory by itself (tools/ure-start.c). */ pub enters_cwd: bool, /** And then removes the variable that says which one it is. */ pub hides_cwd: bool, /** Looks for its directories at `usi::PREOPENS`. */ pub high_preopens: bool, /** Makes Linux's system calls (sdk/musl). */ pub linux: bool }

/// Reads the few facts the kernel needs. The engine does the real validation when compiling.
pub fn inspect(wasm: &[u8]) -> ModuleInfo {
    let mut info = ModuleInfo::default();
    let mut r = Reader(wasm.get(8..).unwrap_or_default());
    let mut sections = || -> Option<()> {
        loop {
            let (id, len) = (r.byte()?, r.leb()? as usize);
            let mut s = Reader(r.take(len)?);
            match id { 0 if s.name() == Some(b"ure.cwd") => { info.enters_cwd = true; info.high_preopens = matches!(s.0.first(), Some(b'2' | b'3')); info.hides_cwd = s.0.starts_with(b"3"); } 2 => { imports(s, &mut info); } _ => {} }
        }
    };
    sections();
    info
}
fn imports(mut s: Reader, info: &mut ModuleInfo) -> Option<()> {
    for _ in 0..s.leb()? {
        info.linux |= s.name()? == b"linux";
        s.name()?;
        match s.byte()? {
            0 => { s.leb()?; }
            1 => { s.byte()?; s.limits()?; }
            2 => { let (f, min, max) = s.limits()?; if f & 2 != 0 { info.shared_memory = Some((min as u32, max as u32)); } }
            3 => { s.take(2)?; }
            _ => return None,
        }
    }
    None
}
