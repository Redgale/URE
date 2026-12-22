//! Names of files: checking, making free ones, and sorting.
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

pub fn check(name: &str) -> Result<(), &'static str> {
    if name.is_empty() { return Err("A name cannot be empty."); }
    if name == "." || name == ".." || name.contains(['/', '\0']) { return Err("A name cannot contain “/” or be “.” or “..”."); }
    if name.len() > 255 { return Err("This name is too long."); }
    Ok(())
}
/// Where the ending starts. `.tar.gz` and its like count as one.
pub fn stem(name: &str) -> usize {
    let Some(n) = name.rfind('.').filter(|n| *n > 0) else { return name.len() };
    if name[..n].ends_with(".tar") && n > 4 { n - 4 } else { n }
}
fn free(name: &str, taken: impl Fn(&str) -> bool, with: impl Fn(&str, u32, &str) -> String) -> String {
    if !taken(name) { return name.into(); }
    let (a, b) = name.split_at(stem(name));
    (1..).map(|n| with(a, n, b)).find(|n| !taken(n)).expect("some name is free")
}
pub fn copy_of(name: &str, taken: impl Fn(&str) -> bool) -> String { free(name, taken, |a, n, b| if n == 1 { format!("{a} (copy){b}") } else { format!("{a} (copy {n}){b}") }) }
pub fn numbered(name: &str, taken: impl Fn(&str) -> bool) -> String { free(name, taken, |a, n, b| format!("{a} {}{b}", n + 1)) }

/// Compares like people do: without case, and numbers by their value.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (la, lb) = (a.to_lowercase(), b.to_lowercase());
    let (mut x, mut y) = (la.as_str(), lb.as_str());
    let digits = |s: &str| s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    loop {
        let (Some(c), Some(d)) = (x.chars().next(), y.chars().next()) else { return x.len().cmp(&y.len()).then_with(|| a.cmp(b)) };
        let o = if c.is_ascii_digit() && d.is_ascii_digit() {
            let ((n, r), (m, s)) = (x.split_at(digits(x)), y.split_at(digits(y)));
            (x, y) = (r, s);
            let (n, m) = (n.trim_start_matches('0'), m.trim_start_matches('0'));
            n.len().cmp(&m.len()).then_with(|| n.cmp(m))
        } else { (x, y) = (&x[c.len_utf8()..], &y[d.len_utf8()..]); c.cmp(&d) };
        if o != Ordering::Equal { return o; }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Item { pub name: String, /** Also a link to one. */ pub dir: bool, /** A symbolic link. */ pub link: bool, pub size: u64, pub mtime_ms: f64 }
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum SortKey { #[default] Name, Size, Modified, Type }
/// Folders always come first.
pub fn compare(a: &Item, b: &Item, key: SortKey, descending: bool) -> Ordering {
    let ending = |i: &Item| crate::types::extension(&i.name).to_lowercase();
    let by = match key { SortKey::Name => Ordering::Equal, SortKey::Size => a.size.cmp(&b.size), SortKey::Modified => a.mtime_ms.total_cmp(&b.mtime_ms), SortKey::Type => ending(a).cmp(&ending(b)) }.then_with(|| natural(&a.name, &b.name));
    b.dir.cmp(&a.dir).then(if descending { by.reverse() } else { by })
}
pub fn sort(items: &mut [Item], key: SortKey, descending: bool) { items.sort_by(|a, b| compare(a, b, key, descending)); }
