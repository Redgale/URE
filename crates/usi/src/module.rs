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
/// Gives threads their own variables (sdk/libc/threads.c). Compiled code finds such variables relative to `__tls_base`, which the linker makes
/// a constant in programs without shared memory. Here it becomes a variable, for the runtime to set when another thread has its turn.
pub fn own_variables(wasm: &mut [u8]) { if let Some(at) = mutability(wasm, b"__tls_base") { wasm[at] = 1; } }
/// Where a module says whether the global that it exports under this name can change.
fn mutability(wasm: &[u8], name: &[u8]) -> Option<usize> {
    let (mut r, mut imported, mut globals) = (Reader(wasm.get(8..)?), 0, None);
    loop {
        let (id, len) = (r.byte()?, r.leb()? as usize);
        let mut s = Reader(r.take(len)?);
        match id {
            2 => for _ in 0..s.leb()? {
                s.name()?; s.name()?;
                match s.byte()? { 0 => { s.leb()?; } 1 => { s.byte()?; s.limits()?; } 2 => { s.limits()?; } 3 => { s.take(2)?; imported += 1; } 4 => { s.byte()?; s.leb()?; } _ => return None }
            },
            6 => globals = Some(s),
            7 => for _ in 0..s.leb()? {
                let (n, kind, index) = (s.name()?, s.byte()?, s.leb()?);
                if n != name || kind != 3 { continue; }
                let mut g = globals?;
                g.leb()?;
                for _ in imported..index { g.take(2)?; g.constant()?; }
                // What is left of the section says where this entry starts. After its type comes the byte in question.
                return Some(g.0.as_ptr() as usize - wasm.as_ptr() as usize + 1).filter(|at| *at < wasm.len());
            },
            10 => return None,
            _ => {}
        }
    }
}
