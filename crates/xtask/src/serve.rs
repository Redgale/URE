//! Static server for dist/, on this computer only.
use crate::{Res, root};
use std::{fs, io::{BufRead, BufReader, Write}, net::{Ipv4Addr, TcpListener, TcpStream}};

pub fn serve(port: u16) -> Res {
    let l = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    println!("http://127.0.0.1:{0}/ure-mt.html (multithreaded)\nhttp://127.0.0.1:{0}/ure.html (single-threaded; also opens directly as a file)", l.local_addr()?.port());
    for s in l.incoming() { std::thread::spawn(move || s.map(|s| answer(s).ok())); }
    Ok(())
}
fn answer(mut s: TcpStream) -> Res {
    let mut line = String::new();
    BufReader::new(&s).read_line(&mut line)?;
    let name = line.split(' ').nth(1).unwrap_or("/").trim_start_matches('/').split('?').next().unwrap_or_default();
    let name = if name.is_empty() { "ure-mt.html" } else { name };
    let body = if matches!(name, "ure.html" | "ure-mt.html") { fs::read(root().join("dist").join(name)).ok() } else { None };
    let status = if body.is_some() { "200 OK" } else { "404 Not Found" };
    let body = body.unwrap_or_else(|| b"Not found. Run `cargo xtask build` first.".to_vec());
    write!(s, "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCross-Origin-Opener-Policy: same-origin\r\nCross-Origin-Embedder-Policy: require-corp\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len())?;
    s.write_all(&body)?;
    Ok(())
}
