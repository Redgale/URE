//! Linux's system calls as a 64-bit processor with the generic table has them (as RISC-V), for programs whose pointers and `long`
//! have 64 bits though the memory is WebAssembly's usual one: Go (ADR 0052). Where the structures and numbers agree with those of
//! `linux.rs`, the call goes there.
use crate::{Core, linux::{self, Out}};
use std::rc::Rc;
use usi::{Code, Req, Result};

/// Its number here, for calls that 32 bits have under another one because of the size of their times.
fn other(n: u32) -> u32 { match n { 72 => 413, 73 => 414, 86 => 411, 87 => 410, 88 => 412, 112 => 404, 113 => 403, 114 => 406, 115 => 407, 137 => 421, n => n } }
fn device((major, minor): (u32, u32)) -> u64 { let (a, b) = (major as u64, minor as u64); (a & 0xffff_f000) << 32 | (a & 0xfff) << 8 | (b & 0xffff_ff00) << 12 | b & 0xff }

/// `at` has the six arguments. The result takes the place of the first, and the second tells whether signals wait for the program,
/// which has no handlers that URE could call.
pub async fn call(c: &Rc<Core>, n: u32, at: u32) -> i32 {
    c.linux.set(true);
    c.wide.set(true);
    let r = answer(c, n, at).await.unwrap_or_else(|e| -(linux::errno(e.code) as i64));
    c.memory.put(at, &[r.to_le_bytes(), (c.signals_wait.take() as u64).to_le_bytes()].concat()).map_or(-1, |_| 0)
}
async fn answer(c: &Rc<Core>, n: u32, at: u32) -> Result<i64> {
    let m = &c.memory;
    let mut a = [0u64; 6];
    for (i, v) in a.iter_mut().enumerate() { *v = m.u64(at + i as u32 * 8)?; }
    let s = a.map(|v| v as u32);
    let pass = async |n: u32, s: [u32; 6]| linux::answer(c, n, s).await.map(i64::from);
    let (low, high) = (|i: usize| a[i] as u32, |i: usize| (a[i] >> 32) as u32);
    match n {
        // Offsets are one argument.
        45 => pass(n, [s[0], low(1), high(1), 0, 0, 0]).await,
        46 => pass(n, [s[0], low(1), high(1), 0, 0, 0]).await,
        47 => pass(n, [s[0], s[1], low(2), high(2), low(3), high(3)]).await,
        67..=70 => pass(n, [s[0], s[1], s[2], low(3), high(3), 0]).await,
        62 => linux::seek(c, s[0], a[1] as i64, s[2]).await.map(|v| v as i64),
        // F_GETLK, F_SETLK, F_SETLKW: with 64 bits they are what 32 bits call F_GETLK64 and so on.
        25 if matches!(s[1], 5..=7) => pass(n, [s[0], s[1] + 7, s[2], 0, 0, 0]).await,
        79 | 80 => {
            let (node, to) = if n == 79 { (linux::node(c, s[0], s[1], s[3]).await?, s[2]) } else { (linux::Node::open(&c.info(s[0]).await?), s[1]) };
            let mut o = Out::default().u64(1).u64(node.ino).u32(node.mode).u32(node.links).u32(linux::UID).u32(linux::UID).u64(device(node.device)).u64(0).u64(node.size).u32(4096).u32(0).u64(node.size.div_ceil(512));
            for ms in [node.atime_ms, node.mtime_ms, node.mtime_ms] { o = o.time(ms); }
            m.put(to, &o.u64(0).0).map(|_| 0)
        }
        43 | 44 => {
            let (kind, blocks, free) = linux::file_system(c, n, s).await?;
            let mut o = Out::default().u64(kind as u64).u64(4096).u64(blocks).u64(free).u64(free).u64(0).u64(0).u64(0).u64(255).u64(4096).0;
            o.resize(120, 0);
            m.put(s[1], &o).map(|_| 0)
        }
        95 => {
            // The parts about the child begin where a pointer could.
            let r = pass(n, [s[0], s[1], s[2], s[3], 0, 0]).await?;
            if s[2] != 0 { let b = m.get(s[2] + 12, 12)?; m.put(s[2] + 12, &[&[0; 4], &b[..]].concat())?; m.put(s[2] + 28, &[0; 100])?; }
            if s[4] != 0 { m.put(s[4], &[0; 144])?; }
            Ok(r)
        }
        260 => { let r = pass(n, [s[0], s[1], s[2], 0, 0, 0]).await?; if s[3] != 0 && r != 0 { m.put(s[3], &[0; 144])?; } Ok(r) }
        153 => {
            let (own, children) = c.sys(Req::Times).await?.span()?;
            let ticks = |ms: f64| (ms / 10.0) as u64;
            if s[0] != 0 { m.put(s[0], &Out::default().u64(ticks(own)).u64(0).u64(ticks(children)).u64(0).0)?; }
            Ok(ticks(linux::uptime_ms(c)) as i64)
        }
        165 => {
            let (own, children) = c.sys(Req::Times).await?.span()?;
            let ms = match s[0] as i32 { 0 | 1 => own, -1 => children, _ => return Err(Code::EINVAL.into()) };
            let mut o = Out::default().u64((ms / 1e3) as u64).u64((ms % 1e3 * 1e3) as u64).0;
            o.resize(144, 0);
            m.put(s[1], &o).map(|_| 0)
        }
        // gettimeofday, which has no time zone to tell.
        169 => {
            let ms = js_sys::Date::now() as u64;
            if s[0] != 0 { m.put(s[0], &Out::default().u64(ms / 1000).u64(ms % 1000 * 1000).0)?; }
            if s[1] != 0 { m.put(s[1], &[0; 8])?; }
            Ok(0)
        }
        179 => {
            let y = c.sys(Req::System).await?.system()?;
            let mut o = Out::default().u64((y.uptime_ms / 1e3) as u64);
            for l in y.loads { o = o.u64((l * 65536.0) as u64); }
            o = o.u64(y.memory).u64(y.memory - y.used).u64(0).u64(0).u64(0).u64(0).u64(y.processes as u16 as u64).u64(0).u64(0).u64(1);
            m.put(s[0], &o.0).map(|_| 0)
        }
        // SO_RCVTIMEO and SO_SNDTIMEO, whose old form has 64-bit times here.
        208 | 209 if s[1] == 1 && matches!(s[2], 20 | 21) => pass(n, [s[0], s[1], s[2] + 46, s[3], s[4], 0]).await,
        163 => pass(261, [0, s[0], 0, s[1], 0, 0]).await,
        164 => pass(261, [0, s[0], s[1], 0, 0, 0]).await,
        // One thread, whose signal mask is not kept here: only the kernel's mask counts, and nothing is blocked.
        124 => Ok(0),
        135 if s[1] == 0 => { if s[2] != 0 { m.put(s[2], &vec![0; s[3].min(8) as usize])?; } Ok(0) }
        n => pass(other(n), s).await,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn devices_have_linuxs_numbers() { assert_eq!((device((136, 1)), device((1, 3)), device((0, 1))), (0x8801, 0x103, 1)); }
}
