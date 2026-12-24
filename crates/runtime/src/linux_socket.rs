//! Linux's sockets and event descriptors for programs built with musl (linux.rs). An address becomes a name for the kernel:
//! `host:port`, a path, or `@name` for one beside the file system. Only this computer can be reached.
use crate::{Core, interfaces::{self, NETLINK}, linux::{O_CLOEXEC, O_NONBLOCK, UID, done, keep, number, span_ms}, wasi};
use std::net::Ipv6Addr;
use usi::{Code, EpollChange, Error, Fd, FdKind, Interest, Req, Result, TimerSetting, Val, Want};

// Error numbers that the kernel has no need of.
const EPROTONOSUPPORT: i32 = 93;
const EAFNOSUPPORT: i32 = 97;
const EADDRNOTAVAIL: i32 = 99;
const ENETUNREACH: i32 = 101;
const ENOPROTOOPT: i32 = 92;
const UNIX: u16 = 1;
const INET: u16 = 2;
const INET6: u16 = 10;
const NETLINK_FAMILY: u16 = 16;
const RAW: u32 = 3;
const STREAM: u32 = 1;
const DATAGRAM: u32 = 2;
const PACKETS: u32 = 5;
const PEEK: u32 = 2;
const TRUNC: u32 = 0x20;
const CTRUNC: u32 = 8;
const DONTWAIT: u32 = 0x40;
const WAITALL: u32 = 0x100;
const NOSIGNAL: u32 = 0x4000;
const CMSG_CLOEXEC: u32 = 0x4000_0000;
/// Hints that change nothing here: MORE, CONFIRM and DONTROUTE.
const HINTS: u32 = 0x8000 | 0x800 | 4;

/// A result, or an error number that `Code` does not have.
type Or<T> = Result<std::result::Result<T, i32>>;

/// Reads `struct sockaddr`. `to` is whether to go there or to be there.
async fn name_of(c: &Core, ptr: u32, len: u32, to: bool) -> Or<String> {
    if !(2..=128).contains(&len) { return Err(Code::EINVAL.into()); }
    let b = c.memory.get(ptr, len)?;
    let (family, port) = (u16::from_le_bytes([b[0], b[1]]), b.get(2..4).map_or(0, |p| u16::from_be_bytes([p[0], p[1]])));
    let elsewhere = if to { ENETUNREACH } else { EADDRNOTAVAIL };
    match family {
        INET => {
            let h: [u8; 4] = b.get(4..8).filter(|_| b.len() >= 16).ok_or(Code::EINVAL)?.try_into().expect("4 bytes");
            let any = h == [0; 4];
            if h[0] != 127 && !any && !to { return Ok(Err(elsewhere)); }
            let h = if any && to { [127, 0, 0, 1] } else { h };
            Ok(Ok(format!("{}.{}.{}.{}:{port}", h[0], h[1], h[2], h[3])))
        }
        INET6 => {
            let h = Ipv6Addr::from(<[u8; 16]>::try_from(b.get(8..24).ok_or(Code::EINVAL)?).expect("16 bytes"));
            // An IPv4 address in an IPv6 one.
            if let Some(four) = h.to_ipv4_mapped() { return Ok(if to && four.is_unspecified() { Ok(format!("[::ffff:127.0.0.1]:{port}")) } else if to || four.is_loopback() || four.is_unspecified() { Ok(format!("[::ffff:{four}]:{port}")) } else { Err(elsewhere) }); }
            if !h.is_unspecified() && !h.is_loopback() { return Ok(Err(elsewhere)); }
            Ok(Ok(format!("[{}]:{port}", if h.is_unspecified() && !to { "::" } else { "::1" })))
        }
        UNIX => {
            let path = &b[2..];
            if path.is_empty() { return Err(Code::EINVAL.into()); }
            if path[0] == 0 { return Ok(Ok(format!("@{}", usi::text_of(&path[1..])))); }
            let path = usi::text_of(path.split(|c| *c == 0).next().unwrap_or(path));
            Ok(Ok(if path.starts_with('/') { path } else { let cwd = c.sys(Req::Getcwd).await?.text()?; format!("{}/{path}", cwd.trim_end_matches('/')) }))
        }
        _ => Ok(Err(EAFNOSUPPORT)),
    }
}
fn address(name: &str) -> Vec<u8> {
    let with = |family: u16, rest: &[u8]| [&family.to_le_bytes()[..], rest].concat();
    // From the kernel, whose number is 0.
    if name.starts_with(NETLINK) { return with(NETLINK_FAMILY, &[0; 10]); }
    if let Some(n) = name.strip_prefix('@') { return with(UNIX, &[&[0], &usi::bytes_of(n)[..]].concat()); }
    if name.starts_with('/') { return with(UNIX, &[&usi::bytes_of(name)[..], &[0]].concat()); }
    let Some((host, port)) = name.rsplit_once(':') else { return with(UNIX, &[]) };
    let port = port.parse::<u16>().unwrap_or(0).to_be_bytes();
    match host.strip_prefix('[') {
        Some(h) => with(INET6, &[&port[..], &[0; 4], &h.trim_end_matches(']').parse::<Ipv6Addr>().unwrap_or(Ipv6Addr::UNSPECIFIED).octets(), &[0; 4]].concat()),
        None => with(INET, &[&port[..], &host.parse::<std::net::Ipv4Addr>().unwrap_or(std::net::Ipv4Addr::UNSPECIFIED).octets(), &[0; 8]].concat()),
    }
}
/// Writes an address as far as there is room, and its whole length.
fn put_address(c: &Core, name: &str, to: u32, len: u32) -> Result<()> {
    if to == 0 || len == 0 { return Ok(()); }
    let b = address(name);
    let room = c.memory.u32(len)?;
    if room as i32 >= 0 { c.memory.put(to, &b[..b.len().min(room as usize)])?; c.memory.put_u32(len, b.len() as u32) } else { Err(Code::EINVAL.into()) }
}
async fn made(c: &Core, fd: Fd, flags: u32) -> Result<i32> {
    c.forget(fd);
    if flags & O_NONBLOCK != 0 { c.sys(Req::SetFdFlags { fd, append: false, nonblock: true }).await?; }
    keep(c, fd as i32, flags).await
}
/// The name that a netlink socket has here, and its number.
async fn netlink(c: &Core, fd: Fd) -> Result<Option<(String, u32)>> {
    let own = c.sys(Req::SocketName { fd, peer: false }).await?.text()?;
    let port = own.strip_prefix(NETLINK).and_then(|n| n.parse().ok());
    Ok(port.map(|p| (own, p)))
}
async fn packets(c: &Core, fd: Fd) -> Result<bool> { Ok(c.info(fd).await?.kind == FdKind::Packets) }
async fn socket(c: &Core, fd: Fd) -> Result<bool> { match c.info(fd).await?.kind { FdKind::Socket | FdKind::Packets => Ok(false), FdKind::Datagram => Ok(true), _ => Err(Code::ENOTSOCK.into()) } }
/// Whether a call that must not wait would.
async fn would_wait(c: &Core, fd: Fd, want: Want) -> Result<bool> { Ok(c.sys(Req::Poll { subs: vec![(fd, want)], timeout_ms: Some(0.0) }).await?.ready()?.is_empty()) }

async fn send(c: &Core, fd: Fd, parts: &[(u32, u32)], flags: u32, to: (u32, u32)) -> Or<i32> {
    if flags & !(DONTWAIT | NOSIGNAL | HINTS) != 0 { return Err(Code::ENOTSUP.into()); }
    let datagram = socket(c, fd).await?;
    if flags & DONTWAIT != 0 && would_wait(c, fd, Want::Write).await? { return Err(Code::EAGAIN.into()); }
    let mut data = vec![];
    for (p, n) in parts { data.extend(c.memory.get(*p, *n)?); }
    let n = if datagram {
        // A netlink socket hears from itself what the kernel would say.
        if (to.0 == 0 || to.1 >= 2 && c.memory.get(to.0, 2)? == NETLINK_FAMILY.to_le_bytes()) && let Some((own, port)) = netlink(c, fd).await? {
            for data in interfaces::answers(&data, port) { c.sys(Req::SendTo { fd, to: Some(own.clone()), data }).await?; }
            return Ok(Ok(data.len() as i32));
        }
        let to = if to.0 == 0 { None } else { match name_of(c, to.0, to.1, true).await? { Ok(n) => Some(n), Err(e) => return Ok(Err(e)) } };
        match number(c, Req::SendTo { fd, to: to.clone(), data }).await {
            // No socket has this path. Is there a file?
            Err(e) if e.code == Code::ECONNREFUSED && let Some(path) = to.filter(|t| t.starts_with('/')) => { c.sys(Req::Stat { at: path.as_str().into() }).await?; return Err(e); }
            r => r?,
        }
    } else if packets(c, fd).await? {
        number(c, Req::Pass { fd, to: None, data, fds: vec![], quiet: flags & NOSIGNAL != 0 }).await?
    } else {
        let mut sent = 0;
        // A connection takes any amount, a part at a time.
        loop {
            let part = data[sent..].iter().take(usi::MAX_IO).copied().collect::<Vec<_>>();
            let n = part.len();
            let req = if flags & NOSIGNAL != 0 { Req::WriteQuietly { fd, data: part } } else { Req::Write { fd, data: part, at: None } };
            match number(c, req).await { Ok(w) => { sent += w as usize; if (w as usize) < n || sent == data.len() { break; } } Err(_) if sent > 0 => break, Err(e) => return Err(e) }
        }
        sent as i32
    };
    Ok(Ok(n))
}
/// The size of `struct cmsghdr`.
fn head(c: &Core) -> u32 { if c.wide.get() { 16 } else { 12 } }
/// The descriptors in the extra data of a message.
async fn passed(c: &Core, at: u32, len: u32) -> Result<Vec<Fd>> {
    let b = c.memory.get(at, len)?;
    let n = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().expect("4 bytes"));
    let (mut out, mut i) = (vec![], 0);
    let head = head(c) as usize;
    while i + head <= b.len() {
        let l = n(i) as usize;
        if l < head || i + l > b.len() { return Err(Code::EINVAL.into()); }
        match (n(i + head - 8), n(i + head - 4)) {
            (SOL_SOCKET, 1) => out.extend((i + head..i + l - 3).step_by(4).map(n)),
            // Who sends. Nobody may say that it was somebody else.
            (SOL_SOCKET, 2) => {
                if l != head + 12 { return Err(Code::EINVAL.into()); }
                if [n(i + head), n(i + head + 4), n(i + head + 8)] != [number(c, Req::Getpid).await? as u32, UID, UID] { return Err(Code::EPERM.into()); }
            }
            _ => return Err(Code::ENOTSUP.into()),
        }
        i += l.next_multiple_of(if head == 16 { 8 } else { 4 });
    }
    if out.len() > 253 { return Err(Code::EINVAL.into()); }
    Ok(out)
}
async fn pass(c: &Core, fd: Fd, parts: &[(u32, u32)], flags: u32, to: (u32, u32), fds: Vec<Fd>) -> Or<i32> {
    if flags & !(DONTWAIT | NOSIGNAL | HINTS) != 0 { return Err(Code::ENOTSUP.into()); }
    let datagram = socket(c, fd).await?;
    if flags & DONTWAIT != 0 && would_wait(c, fd, Want::Write).await? { return Err(Code::EAGAIN.into()); }
    let mut data = vec![];
    for (p, n) in parts { data.extend(c.memory.get(*p, *n)?); }
    let to = if to.0 == 0 { None } else { match name_of(c, to.0, to.1, true).await? { Ok(n) => Some(n), Err(e) => return Ok(Err(e)) } };
    // Without a byte nothing goes through a connection.
    let whole = datagram || packets(c, fd).await?;
    if data.is_empty() && !whole { return Ok(Ok(0)); }
    let to = to.filter(|_| datagram);
    let quiet = flags & NOSIGNAL != 0;
    let rest = if whole { vec![] } else { data.split_off(data.len().min(usi::MAX_IO)) };
    let (all, first) = (data.len() + rest.len(), number(c, Req::Pass { fd, to, data: data.clone(), fds, quiet }).await? as usize);
    let mut sent = first;
    // A program that waits gets everything written.
    if !whole && sent < all && flags & DONTWAIT == 0 && !c.info(fd).await?.flags.nonblock {
        data.extend(rest);
        while sent < all {
            let part = data[sent..].iter().take(usi::MAX_IO).copied().collect::<Vec<_>>();
            match number(c, if quiet { Req::WriteQuietly { fd, data: part } } else { Req::Write { fd, data: part, at: None } }).await { Ok(n) => sent += n as usize, Err(_) => break }
        }
    }
    Ok(Ok(sent as i32))
}
/// How much came, the flags about it, and from where.
async fn receive(c: &Core, fd: Fd, parts: &[(u32, u32)], flags: u32) -> Result<(i32, u32, String)> {
    if flags & !(PEEK | TRUNC | DONTWAIT | WAITALL | NOSIGNAL | CMSG_CLOEXEC | HINTS) != 0 { return Err(Code::ENOTSUP.into()); }
    let whole = socket(c, fd).await? || packets(c, fd).await?;
    let room: usize = parts.iter().map(|p| p.1 as usize).sum();
    let mut all = vec![];
    let (mut from, mut length) = (String::new(), 0);
    loop {
        if flags & DONTWAIT != 0 && would_wait(c, fd, Want::Read).await? { if all.is_empty() { return Err(Code::EAGAIN.into()); } break; }
        // A datagram comes whole, so that its length is known although it may not fit.
        let len = if whole { usi::MAX_IO } else { (room - all.len()).min(usi::MAX_IO) };
        let got = c.sys(Req::ReceiveFrom { fd, len: len as u32, peek: flags & PEEK != 0 }).await;
        let Val::Received { data, from: name } = (match got { Err(e) if !all.is_empty() => { let _: Error = e; break; } r => r? }) else { return Err(Code::EIO.into()) };
        (from, length) = (name, length + data.len());
        let end = data.is_empty();
        all.extend(data);
        if end || whole || flags & WAITALL == 0 || flags & PEEK != 0 || all.len() >= room { break; }
    }
    let cut = all.len() > room;
    all.truncate(room);
    let mut at = 0;
    for (p, n) in parts { let end = (at + *n as usize).min(all.len()); c.memory.put(*p, &all[at..end])?; at = end; }
    Ok((if flags & TRUNC != 0 && whole { length } else { all.len() } as i32, if cut { TRUNC } else { 0 }, from))
}
/// `struct msghdr`: name, its length, parts, their number, extra data, its length, flags.
async fn message(c: &Core, fd: Fd, at: u32, flags: u32, sending: bool) -> Or<i32> {
    let wide = c.wide.get();
    let places = if wide { [0, 8, 16, 24, 32, 40, 48] } else { [0, 4, 8, 12, 16, 20, 24] };
    let f = places.iter().map(|i| c.memory.u32(at + i)).collect::<Result<Vec<_>>>()?;
    let parts = c.iovs(f[2], f[3])?.0;
    if sending {
        let fds = if f[4] != 0 && f[5] != 0 { passed(c, f[4], f[5]).await? } else { vec![] };
        if !fds.is_empty() { return pass(c, fd, &parts, flags, (f[0], f[1]), fds).await; }
        return send(c, fd, &parts, flags, (f[0], f[1])).await;
    }
    let whole = socket(c, fd).await? || packets(c, fd).await?;
    let own = if flags & PEEK == 0 { c.sys(Req::SocketName { fd, peer: false }).await?.text()? } else { "-".into() };
    // Only between programs of this computer descriptors come along.
    let (n, about, from, mut fds, by) = if (own.is_empty() || own.starts_with(['/', '@'])) && !own.starts_with(NETLINK) {
        if flags & !(TRUNC | DONTWAIT | WAITALL | NOSIGNAL | CMSG_CLOEXEC | HINTS) != 0 { return Err(Code::ENOTSUP.into()); }
        if flags & DONTWAIT != 0 && would_wait(c, fd, Want::Read).await? { return Err(Code::EAGAIN.into()); }
        let room: usize = parts.iter().map(|p| p.1 as usize).sum();
        let most = if f[4] == 0 { 0 } else { f[5].saturating_sub(head(c)) / 4 };
        let Val::Passed { mut data, from, fds, lost, by } = c.sys(Req::ReceiveWith { fd, len: if whole { usi::MAX_IO as u32 } else { room.min(usi::MAX_IO) as u32 }, most, cloexec: flags & CMSG_CLOEXEC != 0 }).await? else { return Err(Code::EIO.into()) };
        for fd in &fds { c.forget(*fd); }
        let length = data.len();
        if flags & WAITALL != 0 && !whole && fds.is_empty() && length > 0 && length < room && !c.info(fd).await?.flags.nonblock {
            // The rest, as far as it comes without descriptors.
            while data.len() < room { let more = c.sys(Req::Read { fd, len: (room - data.len()).min(usi::MAX_IO) as u32, at: None }).await?.data()?; if more.is_empty() { break; } data.extend(more); }
        }
        let cut = data.len() > room;
        data.truncate(room);
        let mut at = 0;
        for (p, n) in &parts { let end = (at + *n as usize).min(data.len()); c.memory.put(*p, &data[at..end])?; at = end; }
        (if flags & TRUNC != 0 && whole { length } else { data.len() } as i32, if cut { TRUNC } else { 0 } | if lost { CTRUNC } else { 0 }, from, fds, by)
    } else { let (n, about, from) = receive(c, fd, &parts, flags).await?; (n, about, from, vec![], None) };
    if f[0] != 0 { if from.is_empty() { c.memory.put_u32(at + places[1], 0)?; } else { put_address(c, &from, f[0], at + places[1])?; } }
    let (mut about, mut control, room) = (about, vec![], if f[4] == 0 { 0 } else { f[5] });
    // SCM_CREDENTIALS come first: `struct ucred`. What was written before anybody asked is from nobody.
    if let Some(by) = by {
        let len = head(c) + 12;
        if room < len { about |= CTRUNC; } else {
            let user = if by == 0 { 65534 } else { UID };
            control = if wide { vec![len, 0] } else { vec![len] }.iter().chain(&[SOL_SOCKET, 2, by, user, user]).flat_map(|n| n.to_le_bytes()).collect();
            control.resize(control.len().next_multiple_of(if wide { 8 } else { 4 }).min(room as usize), 0);
        }
        // What has no room any more.
        let fit = (room.saturating_sub(control.len() as u32 + head(c)) / 4) as usize;
        for fd in fds.split_off(fit.min(fds.len())) { about |= CTRUNC; c.sys(Req::Close { fd }).await?; }
    }
    // `struct cmsghdr`: its length, SOL_SOCKET, SCM_RIGHTS.
    control.extend(if fds.is_empty() { vec![] } else { let len = head(c) + 4 * fds.len() as u32; if wide { vec![len, 0] } else { vec![len] }.iter().chain(&[SOL_SOCKET, 1]).chain(&fds).flat_map(|n| n.to_le_bytes()).collect::<Vec<u8>>() });
    if !control.is_empty() { c.memory.put(f[4], &control)?; }
    c.memory.put_u32(at + places[5], control.len() as u32)?;
    // Linux tells that this was asked for.
    c.memory.put_u32(at + places[6], about | flags & CMSG_CLOEXEC)?;
    Ok(Ok(n))
}

const SOL_SOCKET: u32 = 1;
/// Waits as long as SO_RCVTIMEO or SO_SNDTIMEO let a call wait. EAGAIN: longer than that.
pub async fn in_time(c: &Core, fd: Fd, writing: bool) -> Result<()> {
    let limit = c.options.borrow().get(&(fd, SOL_SOCKET, if writing { 67 } else { 66 })).map(|b| { let n = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().expect("8 bytes")); n(0) as f64 * 1e3 + n(8) as f64 / 1e3 });
    let Some(ms) = limit.filter(|ms| *ms > 0.0) else { return Ok(()) };
    if socket(c, fd).await.is_err() || c.info(fd).await?.flags.nonblock { return Ok(()); }
    let end = wasi::performance_now() + ms;
    loop {
        let left = (end - wasi::performance_now()).max(0.0);
        match c.sys(Req::Poll { subs: vec![(fd, if writing { Want::Write } else { Want::Read })], timeout_ms: Some(left) }).await { Err(e) if e.code == Code::EINTR && c.spurious() => {} r => return if r?.ready()?.is_empty() { Err(Code::EAGAIN.into()) } else { Ok(()) } }
    }
}
async fn option(c: &Core, fd: Fd, level: u32, name: u32) -> Or<Vec<u8>> {
    let datagram = socket(c, fd).await?;
    let own = c.sys(Req::SocketName { fd, peer: false }).await?.text()?;
    let family = if own.starts_with(NETLINK) { NETLINK_FAMILY } else if own.is_empty() || own.starts_with(['/', '@']) { UNIX } else if own.starts_with('[') { INET6 } else { INET };
    let kept = Some(c.sys(Req::SocketOption { fd, level, name, to: None }).await?.data()?).filter(|v| !v.is_empty());
    let number = |n: u32| Ok(Ok(n.to_le_bytes().to_vec()));
    if level == SOL_SOCKET {
        return match name {
            3 => number(if datagram { DATAGRAM } else if packets(c, fd).await? { PACKETS } else { STREAM }),
            4 => { let why = c.sys(Req::SocketError { fd }).await?.num()?; number(Code::from_number(why).map_or(0, |e| crate::linux::errno(e) as u32)) }
            7 | 8 => Ok(Ok(kept.unwrap_or(212_992u32.to_le_bytes().to_vec()))),
            38 => number(if matches!(family, UNIX | NETLINK_FAMILY) { 0 } else if datagram { 17 } else { 6 }),
            39 => number(family as u32),
            // Who is at the other end.
            17 => Ok(Ok(kept.unwrap_or([0, u32::MAX, u32::MAX].iter().flat_map(|n| n.to_le_bytes()).collect()))),
            // The C library uses the two with 64-bit times.
            13 | 66 | 67 => Ok(Ok(kept.unwrap_or(vec![0; if name == 13 { 8 } else { 16 }]))),
            2 | 5 | 6 | 9 | 10 | 12 | 15 | 16 | 18 | 29 | 30 | 35 | 37 | 63 => Ok(Ok(kept.unwrap_or(vec![0; 4]))),
            _ => Ok(Err(ENOPROTOOPT)),
        };
    }
    if family == UNIX { return Ok(Err(95)); }
    // TCP_CONGESTION.
    if (level, name) == (6, 13) { return Ok(Ok(kept.unwrap_or(b"cubic\0\0\0\0\0\0\0\0\0\0\0".to_vec()))); }
    // Those for keeping a connection alive, as Linux has them. IP_TTL, IP_MULTICAST_TTL and IP_MULTICAST_LOOP; IPV6_UNICAST_HOPS, IPV6_MULTICAST_HOPS and IPV6_MULTICAST_LOOP.
    let usual: u32 = match (level, name) { (6, 4) => 7200, (6, 5) => 75, (6, 6) => 9, (0, 2) | (41, 16) => 64, (0, 33 | 34) | (41, 18 | 19) => 1, _ => 0 };
    Ok(Ok(kept.unwrap_or(usual.to_le_bytes().to_vec())))
}

/// The calls of sockets, `epoll`, `timerfd` and `signalfd`. None: not one of them.
pub async fn answer(c: &Core, n: u32, a: [u32; 6]) -> Option<Result<i32>> {
    let r = calls(c, n, a).await;
    match r { Ok(Some(Ok(v))) => Some(Ok(v)), Ok(Some(Err(e))) => Some(Ok(-e)), Ok(None) => None, Err(e) => Some(Err(e)) }
}
async fn calls(c: &Core, n: u32, a: [u32; 6]) -> Result<Option<std::result::Result<i32, i32>>> {
    let (m, fd) = (&c.memory, a[0]);
    let ok = |v: i32| Ok(Some(Ok(v)));
    match n {
        198 | 199 => {
            let kind = a[1] & 0xf;
            if n == 198 && a[0] == NETLINK_FAMILY as u32 {
                if !matches!(kind, RAW | DATAGRAM) { return Ok(Some(Err(94))); }
                // Only NETLINK_ROUTE.
                if a[2] != 0 { return Ok(Some(Err(EPROTONOSUPPORT))); }
                let fd = number(c, Req::Datagram { unnamed: String::new() }).await? as Fd;
                // The first has the process's number, as on Linux.
                let mut port = c.init.pid;
                while let Err(e) = c.sys(Req::Bind { fd, name: format!("{NETLINK}{port}") }).await { if e.code != Code::EADDRINUSE { return Err(e); } port = port.wrapping_add(1 << 20); }
                return ok(made(c, fd, a[1]).await?);
            }
            if !matches!(a[0] as u16, UNIX | INET | INET6) || a[0] > 0xffff { return Ok(Some(Err(EAFNOSUPPORT))); }
            let inet = a[0] as u16 != UNIX;
            let fits = match kind { STREAM => a[2] == 0 || inet && a[2] == 6, DATAGRAM => a[2] == 0 || inet && a[2] == 17, PACKETS => !inet && a[2] == 0, _ => false };
            if !fits { return Ok(Some(Err(EPROTONOSUPPORT))); }
            if n == 199 {
                if inet { return Err(Code::ENOTSUP.into()); }
                let Val::Fds(x, y) = c.sys(if kind == DATAGRAM { Req::DatagramPair } else if kind == PACKETS { Req::Packets { pair: true } } else { Req::SocketPair }).await? else { return Err(Code::EIO.into()) };
                for (i, fd) in [x, y].into_iter().enumerate() { made(c, fd, a[1]).await?; m.put_u32(a[3] + i as u32 * 4, fd)?; }
                return ok(0);
            }
            let unnamed = match a[0] as u16 { INET => "0.0.0.0:0", INET6 => "[::]:0", _ => "" }.to_string();
            let fd = number(c, if kind == DATAGRAM { Req::Datagram { unnamed } } else if kind == PACKETS { Req::Packets { pair: false } } else { Req::Socket { unnamed } }).await?;
            ok(made(c, fd as Fd, a[1]).await?)
        }
        200 => {
            if socket(c, fd).await? && a[2] >= 2 && m.get(a[1], 2)? == NETLINK_FAMILY.to_le_bytes() { return if netlink(c, fd).await?.is_some() { ok(0) } else { Err(Code::EINVAL.into()) }; }
            if a[2] == 2 && m.get(a[1], 2)? == UNIX.to_le_bytes() {
                // The system chooses a name: five digits.
                if !c.sys(Req::SocketName { fd, peer: false }).await?.text()?.is_empty() { return ok(0); }
                let mut n = c.init.pid.wrapping_mul(0x9e5) ^ wasi::performance_now() as u32;
                loop { match done(c, Req::Bind { fd, name: format!("@{:05x}", n & 0xf_ffff) }).await { Err(e) if e.code == Code::EADDRINUSE => n = n.wrapping_add(1), r => return ok(r?) } }
            }
            let name = match name_of(c, a[1], a[2], false).await? { Ok(n) => n, Err(e) => return Ok(Some(Err(e))) };
            // A socket with a path shows there, as a file.
            let path = name.starts_with('/').then(|| usi::At::from(name.as_str()));
            if let Some(at) = &path {
                c.sys(Req::MakeSocket { at: at.clone(), mode: 0o777 }).await.map_err(|e| if e.code == Code::EEXIST { Code::EADDRINUSE.into() } else { e })?;
            }
            let r = done(c, Req::Bind { fd, name }).await;
            if r.is_err() && let Some(at) = path { c.sys(Req::Unlink { at }).await.ok(); }
            ok(r?)
        }
        201 => { socket(c, fd).await?; ok(done(c, Req::Listen { fd, backlog: a[1].min(4096) }).await?) }
        202 | 242 => {
            socket(c, fd).await?;
            let new = number(c, Req::Accept { fd }).await? as Fd;
            let new = made(c, new, if n == 242 { a[3] } else { 0 }).await?;
            c.same_limits(fd, new as Fd);
            if a[1] != 0 { let name = c.sys(Req::SocketName { fd: new as Fd, peer: true }).await?.text()?; put_address(c, &name, a[1], a[2])?; }
            ok(new)
        }
        203 => {
            let datagram = socket(c, fd).await?;
            if a[2] >= 2 && c.memory.get(a[1], 2)? == [0, 0] { return if datagram { ok(done(c, Req::Connect { fd, name: String::new() }).await?) } else { Err(Code::EINVAL.into()) }; }
            let name = match name_of(c, a[1], a[2], true).await? { Ok(n) => n, Err(e) => return Ok(Some(Err(e))) };
            let r = done(c, Req::Connect { fd, name: name.clone() }).await;
            // The file of a socket that nobody has any more.
            if let Err(e) = &r && e.code == Code::ENOENT && c.sys(Req::Stat { at: name.as_str().into() }).await.is_ok() { return Err(Code::ECONNREFUSED.into()); }
            if let Err(e) = &r && e.code == Code::ECONNREFUSED && name.starts_with('/') { c.sys(Req::Stat { at: name.as_str().into() }).await?; }
            ok(r?)
        }
        204 | 205 => {
            socket(c, fd).await?;
            let name = c.sys(Req::SocketName { fd, peer: n == 205 }).await?.text()?;
            put_address(c, &name, a[1], a[2])?;
            if let Some(port) = name.strip_prefix(NETLINK).and_then(|p| p.parse().ok()) && m.u32(a[2])? >= 8 { m.put_u32(a[1] + 4, port)?; }
            ok(0)
        }
        206 => Ok(Some(send(c, fd, &[(a[1], a[2])], a[3], (a[4], a[5])).await?)),
        207 => {
            let (n, _, from) = receive(c, fd, &[(a[1], a[2])], a[3]).await?;
            if a[4] != 0 && a[5] != 0 { if from.is_empty() { m.put_u32(a[5], 0)?; } else { put_address(c, &from, a[4], a[5])?; } }
            ok(n)
        }
        // Options about networks change nothing here. They are kept, to be told again.
        208 => {
            let was = match option(c, fd, a[1], a[2]).await? { Ok(v) => v, Err(e) => return Ok(Some(Err(e))) };
            if (a[4] as usize) < was.len().min(4) { return Err(Code::EINVAL.into()); }
            if a[1] == SOL_SOCKET && matches!(a[2], 66 | 67) && (a[4] < 16 || m.u64(a[3] + 8)? >= 1_000_000) { return if a[4] < 16 { Err(Code::EINVAL.into()) } else { Ok(Some(Err(33))) }; }
            // SO_REUSEADDR lets only sockets for datagrams share a port, SO_REUSEPORT all.
            if a[1] == SOL_SOCKET && (a[2] == 15 || a[2] == 2 && socket(c, fd).await?) {
                let on = m.u32(a[3])? != 0;
                c.sys(Req::Share { fd, how: if !on { usi::Share::Never } else if a[2] == 15 { usi::Share::Turns } else { usi::Share::Latest } }).await?;
            }
            let mut value = m.get(a[3], a[4].min(64))?;
            // Numbers may come as one byte.
            let n = if value.len() >= 4 { i32::from_le_bytes(value[..4].try_into().expect("4 bytes")) } else { value.first().map_or(0, |b| *b as i32) };
            match (a[1], a[2]) {
                // SO_LINGER. A time does not matter: what was written arrives.
                (SOL_SOCKET, 13) => { if value.len() < 8 { return Err(Code::EINVAL.into()); } c.sys(Req::Cuts { fd, on: n != 0 && value[4..8] == [0; 4] }).await?; }
                // As Linux does: twice the size, for its own needs, and not less than it needs.
                (SOL_SOCKET, 7 | 8) => value = (n.clamp(0, 212_992) as u32 * 2).max(if a[2] == 7 { 4608 } else { 2304 }).to_le_bytes().to_vec(),
                (0, 2) | (41, 16) | (0, 33) | (41, 18) => {
                    if !(-1..=255).contains(&n) || (a[1], a[2]) == (0, 2) && n == 0 { return Err(Code::EINVAL.into()); }
                    value = (if n >= 0 { n } else if matches!(a[2], 33 | 18) { 1 } else { 64 }).to_le_bytes().to_vec();
                }
                // Where multicast goes out: `struct in_addr`, `ip_mreq` or `ip_mreqn`; and a number.
                (0, 32) => {
                    let at = if value.len() >= 8 { &value[4..8] } else { &value[..] };
                    if at.len() != 4 { return Err(Code::EINVAL.into()); }
                    if at != [0; 4] && at[0] != 127 { return Ok(Some(Err(EADDRNOTAVAIL))); }
                    value = at.to_vec();
                }
                (6, 1) => value = ((n != 0) as u32).to_le_bytes().to_vec(),
                (6, 4 | 5) if !(1..=32767).contains(&n) => return Err(Code::EINVAL.into()),
                (6, 6) if !(1..=127).contains(&n) => return Err(Code::EINVAL.into()),
                (6, 18) if n < 0 => return Err(Code::EINVAL.into()),
                // TCP_DEFER_ACCEPT counts how often it would ask again: after 1, 3, 7 seconds and so on.
                (6, 9) => { let (mut span, mut wait, mut times) = (1, 1, 1); while n > span && times < 255 { times += 1; wait = (wait * 2).min(120); span += wait; } value = (if n > 0 { span } else { 0 }).to_le_bytes().to_vec(); }
                (6, 13) => { value.truncate(15); let name = value.split(|b| *b == 0).next().unwrap_or_default(); if !matches!(name, b"cubic" | b"reno") { return Err(Code::ENOENT.into()); } value = name.to_vec(); value.resize(16, 0); }
                (41, 17) if n > 1 => return Ok(Some(Err(19))),
                (41, 26) => {
                    if !c.sys(Req::SocketName { fd, peer: false }).await?.text()?.ends_with(":0") { return Err(Code::EINVAL.into()); }
                    c.sys(Req::OnlySix { fd, on: n != 0 }).await?;
                }
                _ => {}
            }
            if a[1] == SOL_SOCKET && matches!(a[2], 66 | 67) { c.options.borrow_mut().insert((fd, a[1], a[2]), value.clone()); }
            c.sys(Req::SocketOption { fd, level: a[1], name: a[2], to: Some(value) }).await?;
            ok(0)
        }
        209 => {
            let v = match option(c, fd, a[1], a[2]).await? { Ok(v) => v, Err(e) => return Ok(Some(Err(e))) };
            let n = v.len().min(m.u32(a[4])? as usize);
            m.put(a[3], &v[..n])?; m.put_u32(a[4], n as u32)?;
            ok(0)
        }
        210 => { if a[1] > 2 { return Err(Code::EINVAL.into()); } socket(c, fd).await?; ok(done(c, Req::Shutdown { fd, read: a[1] != 1, write: a[1] != 0 }).await?) }
        211 | 212 => Ok(Some(message(c, fd, a[1], a[2], n == 211).await?)),
        20 => { let fd = number(c, Req::Epoll).await?; ok(keep(c, fd, a[0]).await?) }
        21 => {
            // `struct epoll_event` has room before its data, which must lie at a multiple of 8.
            let interest = || Ok::<_, Error>(Interest { events: m.u32(a[3])?, data: m.u64(a[3] + 8)? });
            let change = match a[1] { 1 => EpollChange::Add(interest()?), 2 => EpollChange::Remove, 3 => EpollChange::Modify(interest()?), _ => return Err(Code::EINVAL.into()) };
            ok(done(c, Req::EpollControl { fd, of: a[2], change }).await?)
        }
        22 | 441 => {
            if a[2] as i32 <= 0 { return Err(Code::EINVAL.into()); }
            let timeout_ms = if n == 441 { span_ms(c, a[3])? } else { Some(a[3] as i32 as f64).filter(|ms| *ms >= 0.0) };
            let end = timeout_ms.map(|t| wasi::performance_now() + t);
            let events = loop {
                let left = end.map(|e| (e - wasi::performance_now()).max(0.0));
                match c.sys(Req::EpollWait { fd, most: a[2].min(4096), timeout_ms: left }).await { Err(e) if e.code == Code::EINTR && c.spurious() => {} r => break r?.events()? }
            };
            for (i, (events, data)) in events.iter().enumerate() { let at = a[1] + i as u32 * 16; m.put_u32(at, *events)?; m.put_u64(at + 8, *data)?; }
            ok(events.len() as i32)
        }
        85 => {
            if a[1] & !(O_NONBLOCK | O_CLOEXEC) != 0 { return Err(Code::EINVAL.into()); }
            let since_start = match a[0] { 0 | 8 => false, 1 | 7 | 9 => true, _ => return Err(Code::EINVAL.into()) };
            let fd = number(c, Req::Timer { since_start }).await?;
            ok(made(c, fd as Fd, a[1]).await?)
        }
        411 | 410 => {
            let span = |p: u32| Ok::<_, Error>((m.u64(p)? as i64 as f64 * 1e3, m.u64(p + 8)? as u32));
            let to = if n == 410 { None } else {
                let ((interval, i), (at, v)) = (span(a[2])?, span(a[2] + 16)?);
                if i > 999_999_999 || v > 999_999_999 || interval < 0.0 || at < 0.0 { return Err(Code::EINVAL.into()); }
                Some(TimerSetting { ms: at + v as f64 / 1e6, absolute: a[1] & 1 != 0, interval_ms: interval + i as f64 / 1e6 })
            };
            let Val::Span(left, interval) = c.sys(Req::TimerSet { fd, to }).await? else { return Err(Code::EIO.into()) };
            let out = if n == 410 { a[1] } else { a[3] };
            if out != 0 { for (at, ms) in [(out, interval), (out + 16, left)] { let ns = (ms * 1e6).round() as u64; m.put_u64(at, ns / 1_000_000_000)?; m.put_u64(at + 8, ns % 1_000_000_000)?; } }
            ok(0)
        }
        74 => {
            if a[2] != 8 { return Err(Code::EINVAL.into()); }
            let new = a[0] == u32::MAX;
            let fd = number(c, Req::SignalFd { fd: (!new).then_some(a[0]), set: m.u64(a[1])? }).await?;
            ok(if new { made(c, fd as Fd, a[3]).await? } else { fd })
        }
        _ => Ok(None),
    }
}
