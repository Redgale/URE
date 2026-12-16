//! Whole folders as ZIP files, for moving data in and out of URE.
use crate::client::Client;
use std::io::{Cursor, Read, Write};
use usi::{Code, Error, NodeKind, Req, Result};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

fn bad(e: impl std::fmt::Display) -> Error { Error::new(Code::EIO, e.to_string()) }

/// The folder's contents, without URE's own programs when exporting everything.
pub async fn export(c: &Client, dir: &str) -> Result<Vec<u8>> {
    let mut z = ZipWriter::new(Cursor::new(vec![]));
    let mut todo = vec![dir.trim_end_matches('/').to_string()];
    let base = todo[0].len() + 1;
    while let Some(d) = todo.pop() {
        for e in c.list(if d.is_empty() { "/" } else { &d }).await? {
            let p = format!("{d}/{}", e.name);
            if matches!(p.as_str(), "/system" | "/.ure" | "/tmp") { continue; }
            if e.kind == NodeKind::Dir { z.add_directory(&p[base..], SimpleFileOptions::default()).map_err(bad)?; todo.push(p); continue; }
            z.start_file(&p[base..], SimpleFileOptions::default()).map_err(bad)?;
            z.write_all(&c.read_file(&p).await?).map_err(bad)?;
        }
    }
    Ok(z.finish().map_err(bad)?.into_inner())
}
/// Unpacks into a folder. Returns the number of files. Entries that point outside it are refused.
pub async fn import(c: &Client, zip: Vec<u8>, dir: &str) -> Result<usize> {
    let mut z = ZipArchive::new(Cursor::new(zip)).map_err(bad)?;
    let mut n = 0;
    for i in 0..z.len() {
        let (path, data) = {
            let mut f = z.by_index(i).map_err(bad)?;
            let rel = f.enclosed_name().ok_or_else(|| Error::new(Code::EPERM, format!("entry {i} points outside the folder")))?.to_string_lossy().into_owned();
            let path = format!("{}/{rel}", dir.trim_end_matches('/'));
            if f.is_dir() { (path + "/", None) } else { let mut b = vec![]; f.read_to_end(&mut b).map_err(bad)?; (path, Some(b)) }
        };
        let mut at = String::new();
        let parents = &path[..path.rfind('/').unwrap_or(0)];
        for part in parents.split('/').filter(|s| !s.is_empty()) { at = format!("{at}/{part}"); match c.call(Req::Mkdir { at: at.as_str().into() }).await { Err(e) if e.code != Code::EEXIST => return Err(e), _ => {} } }
        if let Some(d) = data { c.write_file(&path, &d).await?; n += 1; }
    }
    Ok(n)
}
