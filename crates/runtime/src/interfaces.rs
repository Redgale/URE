//! The network interfaces that Linux programs see: `lo`, and no other, because connections to the internet go through a wisp server
//! and leave this computer from no address of URE's own. Asked for by netlink (`getifaddrs`, `ip`) and by `ioctl`.
use usi::{Code, Result};

/// What a netlink socket is bound to in the kernel, followed by its number. It sends itself the answers.
pub const NETLINK: &str = "@\u{1}netlink-";
/// UP, LOOPBACK, RUNNING; and LOWER_UP, which only netlink tells.
const FLAGS: u32 = 0x49;
const LOWER_UP: u32 = 0x1_0000;
const MTU: u32 = 65536;
const LOOPBACK: u16 = 772;
const ENODEV: i32 = 19;
const EPERM: i32 = 1;
const ENOTSUP: i32 = 95;

fn attribute(out: &mut Vec<u8>, kind: u16, value: &[u8]) {
    out.extend((value.len() as u16 + 4).to_le_bytes());
    out.extend(kind.to_le_bytes());
    out.extend(value);
    out.resize(out.len().next_multiple_of(4), 0);
}
fn message(kind: u16, flags: u16, seq: u32, port: u32, body: &[u8]) -> Vec<u8> {
    [&(16 + body.len() as u32).to_le_bytes()[..], &kind.to_le_bytes(), &flags.to_le_bytes(), &seq.to_le_bytes(), &port.to_le_bytes(), body].concat()
}
fn link() -> Vec<u8> {
    let mut b = [&[0, 0][..], &LOOPBACK.to_le_bytes(), &1u32.to_le_bytes(), &(FLAGS | LOWER_UP).to_le_bytes(), &0u32.to_le_bytes()].concat();
    // Address, broadcast, name, MTU, queue discipline, queue length, state (unknown), mode, group.
    for (kind, value) in [(1, &[0; 6][..]), (2, &[0; 6]), (3, b"lo\0"), (4, &MTU.to_le_bytes()), (6, b"noqueue\0"), (13, &1000u32.to_le_bytes()), (16, &[0]), (17, &[0]), (27, &[0; 4])] { attribute(&mut b, kind, value); }
    b
}
fn address(six: bool) -> Vec<u8> {
    let at: &[u8] = if six { &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1] } else { &[127, 0, 0, 1] };
    // Family, length of the network's part, permanent, and only for this host.
    let mut b = vec![if six { 10 } else { 2 }, if six { 128 } else { 8 }, 0x80, 254, 1, 0, 0, 0];
    attribute(&mut b, 1, at);
    if !six { attribute(&mut b, 2, at); attribute(&mut b, 3, b"lo\0"); }
    b
}
/// The datagrams that answer a program's requests.
pub fn answers(mut asked: &[u8], port: u32) -> Vec<Vec<u8>> {
    let mut out = vec![];
    while asked.len() >= 16 {
        let n = |i: usize| u32::from_le_bytes(asked[i..i + 4].try_into().expect("4 bytes"));
        let (len, kind, flags, seq) = (n(0) as usize, n(4) as u16, (n(4) >> 16) as u16, n(8));
        if len < 16 || len > asked.len() { break; }
        let (body, dump) = (&asked[16..len], flags & 0x300 == 0x300);
        let error = |code: i32| message(2, 0, seq, port, &[&(-code).to_le_bytes()[..], &asked[..16]].concat());
        let family = body.first().copied().unwrap_or(0);
        let all = match kind {
            18 if dump => Some(vec![(16, link())]),
            22 if dump => Some([(2, false), (10, true)].into_iter().filter(|(f, _)| family == 0 || family == *f).map(|(_, six)| (20, address(six))).collect()),
            // Routes, neighbours and rules: none.
            26 | 30 | 34 if dump => Some(vec![]),
            _ => None,
        };
        match (all, kind) {
            (Some(all), _) => { for (k, b) in all { out.push(message(k, 2, seq, port, &b)); } out.push(message(3, 2, seq, port, &[0; 4])); }
            (None, 18) => {
                let index = body.get(4..8).map_or(0, |b| u32::from_le_bytes(b.try_into().expect("4 bytes")));
                let mut named = false;
                let mut rest = body.get(16..).unwrap_or_default();
                while rest.len() >= 4 {
                    let l = u16::from_le_bytes([rest[0], rest[1]]) as usize;
                    if l < 4 || l > rest.len() { break; }
                    named |= rest[2] == 3 && rest[4..l].strip_suffix(&[0]).unwrap_or(&rest[4..l]) == b"lo";
                    rest = &rest[l.next_multiple_of(4).min(rest.len())..];
                }
                out.push(if index == 1 || index == 0 && named { message(16, 0, seq, port, &link()) } else { error(ENODEV) });
            }
            // To change something takes rights that nobody has here.
            (None, k) if k & 3 != 2 => out.push(error(EPERM)),
            _ => out.push(error(ENOTSUP)),
        }
        asked = &asked[len.next_multiple_of(4).min(asked.len())..];
    }
    out
}
/// `ioctl` with a `struct ifreq`: what is written behind the name, or an error's number. None: not a request about interfaces.
pub fn ask(request: u32, ifreq: &[u8; 32]) -> Option<std::result::Result<[u8; 32], i32>> {
    let mut out = *ifreq;
    let index = u32::from_le_bytes(ifreq[16..20].try_into().expect("4 bytes"));
    if request == 0x8910 { if index != 1 { return Some(Err(ENODEV)); } out[..16].fill(0); out[..2].copy_from_slice(b"lo"); return Some(Ok(out)); }
    let inet = |at: [u8; 4]| [&[2, 0, 0, 0][..], &at].concat();
    let value = match request {
        0x8913 => (FLAGS as u16).to_le_bytes().to_vec(),
        0x8915 | 0x8917 => inet([127, 0, 0, 1]),
        0x8919 => inet([0; 4]),
        0x891b => inet([255, 0, 0, 0]),
        0x891d => vec![0; 4],
        0x8921 => MTU.to_le_bytes().to_vec(),
        0x8927 => LOOPBACK.to_le_bytes().to_vec(),
        0x8933 => 1u32.to_le_bytes().to_vec(),
        0x8942 => 1000u32.to_le_bytes().to_vec(),
        0x8914 | 0x8916 | 0x891a | 0x891c | 0x8922 | 0x8924 => return Some(Err(EPERM)),
        _ => return None,
    };
    if ifreq[..16].split(|b| *b == 0).next() != Some(b"lo") { return Some(Err(ENODEV)); }
    out[16..].fill(0);
    out[16..16 + value.len()].copy_from_slice(&value);
    Some(Ok(out))
}
/// All of them with their addresses, as SIOCGIFCONF lists them.
pub fn list() -> Result<[u8; 32]> {
    let mut one = [0; 32];
    one[..2].copy_from_slice(b"lo");
    ask(0x8915, &one).and_then(|r| r.ok()).ok_or(Code::EIO.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request(kind: u16, flags: u16, body: &[u8]) -> Vec<u8> { message(kind, flags, 7, 0, body) }
    fn kinds(v: &[Vec<u8>]) -> Vec<u16> { v.iter().map(|m| { assert_eq!(u32::from_le_bytes(m[..4].try_into().unwrap()) as usize, m.len()); assert_eq!(m[8], 7); u16::from_le_bytes([m[4], m[5]]) }).collect() }
    #[test] fn lists_end_and_errors_say_which() {
        assert_eq!(kinds(&answers(&request(18, 0x301, &[0; 4]), 5)), [16, 3]); assert_eq!(kinds(&answers(&request(22, 0x301, &[0; 4]), 5)), [20, 20, 3]);
        assert_eq!(kinds(&answers(&request(22, 0x301, &[2, 0, 0, 0]), 5)), [20, 3]); assert_eq!(kinds(&answers(&request(26, 0x301, &[0; 12]), 5)), [3]);
        let one = |i: u32| [&[0; 4][..], &i.to_le_bytes(), &[0; 8]].concat();
        assert_eq!(kinds(&answers(&request(18, 1, &one(1)), 5)), [16]); let e = answers(&request(18, 1, &one(9)), 5); assert_eq!(kinds(&e), [2]); assert_eq!(e[0][16..20], (-19i32).to_le_bytes());
        let mut named = one(0); attribute(&mut named, 3, b"lo\0"); assert_eq!(kinds(&answers(&request(18, 1, &named), 5)), [16]);
        assert_eq!(answers(&request(16, 1, &one(1)), 5)[0][16..20], (-1i32).to_le_bytes()); assert_eq!(kinds(&answers(&[request(18, 0x301, &[0; 4]), request(22, 0x301, &[2, 0, 0, 0])].concat(), 5)), [16, 3, 20, 3]);
        assert!(answers(&[1, 2, 3], 0).is_empty()); assert!(answers(&[0xff; 40], 0).is_empty());
    }
}
