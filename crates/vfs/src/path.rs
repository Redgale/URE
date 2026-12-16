use usi::{Code, Error, Result};

/// Absolute, without `.`, `..`, empty parts or a trailing slash. `..` at the root stays at the root.
pub fn normalize(path: &str) -> Result<String> {
    if path.contains('\0') { return Err(Error::new(Code::EINVAL, "path contains a NUL")); }
    let mut out: Vec<&str> = vec![];
    for part in path.split('/') { match part { "" | "." => {} ".." => { out.pop(); } p => out.push(p) } }
    Ok(format!("/{}", out.join("/")))
}
pub fn resolve(cwd: &str, path: &str) -> Result<String> { if path.starts_with('/') { normalize(path) } else { normalize(&format!("{cwd}/{path}")) } }
/// Resolves a path relative to a directory capability: absolute paths and any step above `dir` are refused.
/// The root is its own parent, as everywhere.
pub fn beneath(dir: &str, path: &str) -> Result<String> {
    let mut depth = 0i32;
    for part in path.split('/') { match part { "" | "." => {} ".." => depth -= 1, _ => depth += 1 } if depth < 0 { break; } }
    if (depth < 0 && dir != "/") || path.starts_with('/') { return Err(Error::new(Code::ENOTCAPABLE, path)); }
    resolve(dir, path)
}
pub fn join(dir: &str, name: &str) -> String { if dir == "/" { format!("/{name}") } else { format!("{dir}/{name}") } }
pub fn dirname(p: &str) -> &str { match p.rfind('/') { Some(0) | None => "/", Some(i) => &p[..i] } }
pub fn basename(p: &str) -> &str { &p[p.rfind('/').map_or(0, |i| i + 1)..] }
/// True when `path` is `dir` or inside it. Both must be normalised.
pub fn within(path: &str, dir: &str) -> bool { dir == "/" || path == dir || (path.starts_with(dir) && path.as_bytes()[dir.len()] == b'/') }
