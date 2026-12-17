//! Recognising executable files.
use usi::{Code, Error, Result};

#[derive(Debug, PartialEq)]
pub enum Program { Wasm, /** Multi-call binary; runs under the file's own name. */ Applet(String), /** `#!` line: interpreter and optional argument. */ Script(String, Option<String>) }

pub fn identify(path: &str, head: &[u8]) -> Result<Program> {
    let refuse = |why: &str| Err(Error::new(Code::ENOEXEC, format!("{path}: {why}")));
    if head.starts_with(b"\0asm\x01\0\0\0") { return Ok(Program::Wasm); }
    if head.starts_with(b"\0asm") && head.get(6) == Some(&1) { return refuse("this is a WebAssembly component; URE runs core WASI modules for now"); }
    if head.starts_with(b"\x7fELF") || head.starts_with(b"MZ") || [b"\xcf\xfa\xed\xfe", b"\xca\xfe\xba\xbe"].iter().any(|m| head.starts_with(*m)) { return refuse("this is native machine code; URE never emulates CPUs, so it must be rebuilt for WebAssembly"); }
    if let Some(rest) = head.strip_prefix(b"#!") {
        let line = String::from_utf8_lossy(rest.split(|b| *b == b'\n').next().unwrap_or_default()).trim().to_string();
        let (cmd, arg) = line.split_once(' ').map_or((line.as_str(), None), |(c, a)| (c, Some(a.trim().to_string()).filter(|a| !a.is_empty())));
        return match (cmd, arg) { ("ure-applet", Some(target)) => Ok(Program::Applet(target)), ("", _) | ("ure-applet", None) => refuse("the #! line names no program"), (c, arg) => Ok(Program::Script(c.into(), arg)) };
    }
    refuse("not a WebAssembly program")
}

#[derive(Debug, Default, PartialEq)]
pub struct ModuleInfo { /** Imported shared memory limits, in pages: the program uses threads. */ pub shared_memory: Option<(u32, u32)>, /** Enters its working directory by itself (tools/ure-start.c). */ pub enters_cwd: bool, /** And then removes the variable that says which one it is. */ pub hides_cwd: bool, /** Looks for its directories at `usi::PREOPENS`. */ pub high_preopens: bool }

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn byte(&mut self) -> Option<u8> { let (b, r) = self.0.split_first()?; self.0 = r; Some(*b) }
    fn leb(&mut self) -> Option<u64> { let (mut v, mut s) = (0u64, 0); loop { let b = self.byte()?; if s > 63 { return None; } v |= ((b & 127) as u64) << s; if b < 128 { return Some(v); } s += 7; } }
    fn take(&mut self, n: usize) -> Option<&'a [u8]> { let (a, b) = self.0.split_at_checked(n)?; self.0 = b; Some(a) }
    fn name(&mut self) -> Option<&'a [u8]> { let n = self.leb()? as usize; self.take(n) }
    fn limits(&mut self) -> Option<(u8, u64, u64)> { let f = self.byte()?; let min = self.leb()?; Some((f, min, if f & 1 != 0 { self.leb()? } else { min })) }
}
/// Reads the few facts the kernel needs. The engine does the real validation when compiling.
pub fn inspect(wasm: &[u8]) -> ModuleInfo {
    let mut info = ModuleInfo::default();
    let mut r = Reader(wasm.get(8..).unwrap_or_default());
    let mut sections = || -> Option<()> {
        loop {
            let (id, len) = (r.byte()?, r.leb()? as usize);
            let mut s = Reader(r.take(len)?);
            match id { 0 if s.name() == Some(b"ure.cwd") => { info.enters_cwd = true; info.high_preopens = matches!(s.0.first(), Some(b'2' | b'3')); info.hides_cwd = s.0.starts_with(b"3"); } 2 => info.shared_memory = shared_memory(s), _ => {} }
        }
    };
    sections();
    info
}
fn shared_memory(mut s: Reader) -> Option<(u32, u32)> {
    for _ in 0..s.leb()? {
        s.name()?; s.name()?;
        match s.byte()? {
            0 => { s.leb()?; }
            1 => { s.byte()?; s.limits()?; }
            2 => { let (f, min, max) = s.limits()?; if f & 2 != 0 { return Some((min as u32, max as u32)); } }
            3 => { s.take(2)?; }
            _ => return None,
        }
    }
    None
}
