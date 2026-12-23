//! `forgive in out`: changes one program.
fn main() { let a: Vec<String> = std::env::args().collect(); let b = std::fs::read(&a[1]).unwrap(); let b = if b.starts_with(b"\0asm") { b } else { wat::parse_bytes(&b).unwrap().into_owned() }; std::fs::write(a[1].replace(".wat", ".wasm"), &b).unwrap(); std::fs::write(&a[2], casts::program(&b).unwrap()).unwrap(); }
