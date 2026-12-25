//! Browsers refuse some names that Unix programs use: `a*b`, `aux.c`, names that end in a dot, and Chrome those that end in `~`, as editors' backups do. Such characters are stored in Unicode's
//! private area at U+F000 plus their number, the way Cygwin and WSL store them on Windows. Chrome refuses still more on some systems,
//! as names with endings that Windows counts as dangerous (`mypy.ini` there): a name that the browser refuses anyway is stored in a
//! second form without its ending (`otherwise`).
const BASE: u32 = 0xf000;
/// Windows takes these for devices, whatever their ending.
const DEVICES: &[&str] = &["con", "prn", "aux", "nul", "conin$", "conout$", "clock$"];

fn refused(c: char) -> bool { matches!(c, '\u{1}'..='\u{1f}' | '"' | '*' | ':' | '<' | '>' | '?' | '\\' | '|' | '\u{7f}'..='\u{9f}' | '\u{ad}') }
fn device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").to_ascii_lowercase();
    let port = stem.strip_prefix("com").or(stem.strip_prefix("lpt")).is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit());
    port || DEVICES.contains(&stem.as_str())
}
/// The name to give to the browser.
pub fn on_disk(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    let first = device(name) || name.starts_with([' ', '~']) || name.starts_with("..") || lower == "desktop.ini";
    let last = name.ends_with(['.', ' ', '~']) || lower.ends_with(".lnk") || lower.ends_with(".scf");
    let end = name.chars().count().saturating_sub(1);
    name.chars().enumerate().map(|(i, c)| if refused(c) || c.is_ascii() && (i == 0 && first || i == end && last) { char::from_u32(BASE + c as u32).unwrap_or(c) } else { c }).collect()
}
/// The name to give to the browser when it refuses `on_disk(name)` anyway. Chrome refuses more on some systems, such as names whose
/// ending Windows counts as dangerous (`mypy.ini` there): this form has no ending, because its last dot, or else its last
/// character, is stored as above.
pub fn otherwise(name: &str) -> String {
    let mut d: Vec<char> = on_disk(name).chars().collect();
    let at = name.char_indices().rev().find(|&(i, c)| c == '.' && i > 0).map(|(i, _)| name[..i].chars().count()).unwrap_or(d.len().saturating_sub(1));
    if let Some(c) = d.get_mut(at) && (*c as u32) < 0x100 { *c = char::from_u32(BASE + *c as u32).unwrap_or(*c); }
    d.into_iter().collect()
}
/// Chrome keeps pages from making these, because the Git, Mercurial or Jujutsu of the computer would run what a page wrote into their hooks
/// and settings. URE's own repositories are stored under `otherwise(name)`, which none of them takes for one.
pub fn repository(name: &str) -> bool { [".git", ".hg", ".jj"].iter().any(|r| name.eq_ignore_ascii_case(r)) }
/// The name that programs see.
pub fn shown(stored: &str) -> String {
    let name: String = stored.chars().map(|c| (c as u32).checked_sub(BASE).filter(|n| (1..0x100).contains(n)).and_then(char::from_u32).unwrap_or(c)).collect();
    if on_disk(&name) == stored || otherwise(&name) == stored { name } else { stored.into() }
}
