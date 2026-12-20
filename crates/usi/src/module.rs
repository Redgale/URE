//! The binary format of programs, as far as URE reads or changes it itself.

/// Reads the binary format of WebAssembly.
pub struct Reader<'a>(pub &'a [u8]);
impl<'a> Reader<'a> {
    pub fn byte(&mut self) -> Option<u8> { let (b, r) = self.0.split_first()?; self.0 = r; Some(*b) }
    pub fn leb(&mut self) -> Option<u64> { let (mut v, mut s) = (0u64, 0); loop { let b = self.byte()?; if s > 63 { return None; } v |= ((b & 127) as u64) << s; if b < 128 { return Some(v); } s += 7; } }
    pub fn take(&mut self, n: usize) -> Option<&'a [u8]> { let (a, b) = self.0.split_at_checked(n)?; self.0 = b; Some(a) }
    pub fn name(&mut self) -> Option<&'a [u8]> { let n = self.leb()? as usize; self.take(n) }
    /// Skips the expression that gives a global its value.
    pub fn constant(&mut self) -> Option<()> {
        loop {
            match self.byte()? {
                0x0b => return Some(()),
                0x23 | 0x41 | 0x42 | 0xd0 | 0xd2 => { while self.byte()? & 128 != 0 {} }
                0x43 => { self.take(4)?; }
                0x44 => { self.take(8)?; }
                0x6a..=0x6c | 0x7c..=0x7e => {}
                _ => return None,
            }
        }
    }
    pub fn limits(&mut self) -> Option<(u8, u64, u64)> { let f = self.byte()?; let min = self.leb()?; Some((f, min, if f & 1 != 0 { self.leb()? } else { min })) }
}
/// What a library exports its `__tls_base` as. A linker that reads a library's exports, as it does when something is linked against
/// the library, takes every global there for an address in its data: under its own name, it would clash with the `__tls_base` of what
/// is being linked, if that has thread-local variables too. The name has the same length, so nothing else in the file moves.
pub const LIBRARY_TLS: &[u8; 10] = b"__tls_ours";
/// Gives threads their own variables (sdk/libc/threads.c). Compiled code finds such variables relative to `__tls_base`, which the linker makes
/// a constant in programs without shared memory. Here it becomes a variable, for the runtime to set when another thread has its turn.
/// A library (one with a dylink.0 section) exports it as [`LIBRARY_TLS`] from then on.
pub fn own_variables(wasm: &mut [u8]) {
    let Some((mutable, name)) = variables(wasm) else { return };
    wasm[mutable] = 1;
    if let Some(at) = name { wasm[at..at + LIBRARY_TLS.len()].copy_from_slice(LIBRARY_TLS); }
}
/// Where a module says whether its thread-local variables' base can change, and in a library, where the name it exports it under is.
fn variables(wasm: &[u8]) -> Option<(usize, Option<usize>)> {
    let (mut r, mut imported, mut globals, mut library) = (Reader(wasm.get(8..)?), 0, None, false);
    let at = |s: &[u8]| s.as_ptr() as usize - wasm.as_ptr() as usize;
    loop {
        let (id, len) = (r.byte()?, r.leb()? as usize);
        let mut s = Reader(r.take(len)?);
        match id {
            0 => library |= s.name()? == b"dylink.0",
            2 => for _ in 0..s.leb()? {
                s.name()?; s.name()?;
                match s.byte()? { 0 => { s.leb()?; } 1 => { s.byte()?; s.limits()?; } 2 => { s.limits()?; } 3 => { s.take(2)?; imported += 1; } 4 => { s.byte()?; s.leb()?; } _ => return None }
            },
            6 => globals = Some(s),
            7 => for _ in 0..s.leb()? {
                let (n, kind, index) = (s.name()?, s.byte()?, s.leb()?);
                if !(n == b"__tls_base" || library && n == LIBRARY_TLS) || kind != 3 { continue; }
                let mut g = globals?;
                g.leb()?;
                for _ in imported..index { g.take(2)?; g.constant()?; }
                // What is left of the section says where this entry starts. After its type comes the byte in question.
                let mutable = Some(at(g.0) + 1).filter(|m| *m < wasm.len())?;
                return Some((mutable, library.then(|| at(n))));
            },
            10 => return None,
            _ => {}
        }
    }
}
