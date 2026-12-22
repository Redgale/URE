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
            if e.kind == NodeKind::Link { z.add_symlink(&p[base..], leads(c, &p).await?, SimpleFileOptions::default()).map_err(bad)?; continue; }
            if e.kind == NodeKind::Dir { z.add_directory(&p[base..], SimpleFileOptions::default()).map_err(bad)?; todo.push(p); continue; }
            z.start_file(&p[base..], SimpleFileOptions::default()).map_err(bad)?;
            z.write_all(&c.read_file(&p).await?).map_err(bad)?;
        }
    }
    Ok(z.finish().map_err(bad)?.into_inner())
}
async fn leads(c: &Client, link: &str) -> Result<String> { c.call(Req::LinkRead { at: link.into() }).await?.text() }
/// The given files and folders, under their own names.
pub async fn pack(c: &Client, paths: &[String]) -> Result<Vec<u8>> {
    let mut z = ZipWriter::new(Cursor::new(vec![]));
    let mut todo: Vec<(String, String)> = paths.iter().map(|p| (p.clone(), vfs::path::basename(p).to_string())).collect();
    while let Some((path, name)) = todo.pop() {
        let kind = c.call(Req::LinkStat { at: path.as_str().into() }).await?.stat()?.kind;
        if kind == NodeKind::Link { z.add_symlink(&name, leads(c, &path).await?, SimpleFileOptions::default()).map_err(bad)?; continue; }
        if kind == NodeKind::Dir {
            z.add_directory(&name, SimpleFileOptions::default()).map_err(bad)?;
            todo.extend(c.list(&path).await?.into_iter().map(|e| (format!("{path}/{}", e.name), format!("{name}/{}", e.name))));
            continue;
        }
        z.start_file(&name, SimpleFileOptions::default()).map_err(bad)?;
        z.write_all(&c.read_file(&path).await?).map_err(bad)?;
    }
    Ok(z.finish().map_err(bad)?.into_inner())
}
/// The name of the one folder that holds everything in an archive, if there is one.
pub fn only_folder(zip: &[u8]) -> Result<Option<String>> {
    let mut z = ZipArchive::new(Cursor::new(zip)).map_err(bad)?;
    let mut top = None::<String>;
    for i in 0..z.len() {
        let f = z.by_index(i).map_err(bad)?;
        let Some(rel) = f.enclosed_name() else { return Ok(None) };
        let rel = rel.to_string_lossy();
        let (first, rest) = rel.split_once('/').unwrap_or((&rel, ""));
        if (rest.is_empty() && !f.is_dir()) || top.as_deref().is_some_and(|t| t != first) { return Ok(None); }
        top = Some(first.into());
    }
    Ok(top)
}
/// Unpacks into a folder, optionally without the outermost folder of every path. Returns the number of files. Entries that
/// point outside it are refused.
pub async fn import(c: &Client, zip: Vec<u8>, dir: &str, strip: bool) -> Result<usize> {
    let mut z = ZipArchive::new(Cursor::new(zip)).map_err(bad)?;
    // Links are made last, so that no entry can be written to where another one leads.
    let (mut n, mut links) = (0, vec![]);
    for i in 0..z.len() {
        let (path, data, link) = {
            let mut f = z.by_index(i).map_err(bad)?;
            let link = f.is_symlink();
            let rel = f.enclosed_name().ok_or_else(|| Error::new(Code::EPERM, format!("entry {i} points outside the folder")))?.to_string_lossy().into_owned();
            let rel = if strip { rel.split_once('/').map_or(String::new(), |r| r.1.to_string()) } else { rel };
            let path = format!("{}/{rel}", dir.trim_end_matches('/'));
            if f.is_dir() { (path + "/", None, link) } else { let mut b = vec![]; f.read_to_end(&mut b).map_err(bad)?; (path, Some(b), link) }
        };
        let mut at = String::new();
        let parents = &path[..path.rfind('/').unwrap_or(0)];
        for part in parents.split('/').filter(|s| !s.is_empty()) { at = format!("{at}/{part}"); match c.call(Req::Mkdir { at: at.as_str().into() }).await { Err(e) if e.code != Code::EEXIST => return Err(e), _ => {} } }
        if let (Some(d), true) = (&data, link) { links.push((path, usi::text_of(d))); n += 1; continue; }
        if let Some(d) = data { c.write_file(&path, &d).await?; n += 1; }
    }
    for (path, target) in links {
        let make = || c.call(Req::LinkMake { target: target.clone(), at: path.as_str().into() });
        // As with files, what is there is replaced.
        match make().await { Err(e) if e.code == Code::EEXIST => { c.call(Req::Unlink { at: path.as_str().into() }).await?; make().await?; } r => { r?; } }
    }
    Ok(n)
}
