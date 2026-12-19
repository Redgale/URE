//! Browsers refuse some names that Unix programs use: `a*b`, `aux.c`, names that end in a dot, and Chrome those that end in `~`, as editors' backups do. Such characters are stored in Unicode's
//! private area at U+F000 plus their number, the way Cygwin and WSL store them on Windows.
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
/// The name that programs see.
pub fn shown(stored: &str) -> String {
    let name: String = stored.chars().map(|c| (c as u32).checked_sub(BASE).filter(|n| (1..0x100).contains(n)).and_then(char::from_u32).unwrap_or(c)).collect();
    if on_disk(&name) == stored { name } else { stored.into() }
}
