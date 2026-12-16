//! The trash: <https://specifications.freedesktop.org/trash-spec/latest/>.
use std::fmt;

/// Holds `files/NAME` and `info/NAME.trashinfo`.
pub const DIR: &str = "/home/user/.local/share/Trash";
#[derive(Clone, Debug, PartialEq)]
pub struct Info { /** Where it was. */ pub path: String, /** Local time as `YYYY-MM-DDThh:mm:ss`. */ pub date: String }
impl Info {
    pub fn parse(text: &str) -> Option<Info> {
        let mut l = text.lines();
        if l.next()?.trim() != "[Trash Info]" { return None; }
        let (mut path, mut date) = (None, String::new());
        for l in l { match l.split_once('=') { Some(("Path", p)) => path = path.or(decode(p.trim())), Some(("DeletionDate", d)) => date = d.trim().into(), _ => {} } }
        path.filter(|p| p.starts_with('/')).map(|path| Info { path, date })
    }
}
impl fmt::Display for Info {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "[Trash Info]\nPath=")?;
        for b in self.path.bytes() { if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) { write!(f, "{}", b as char)?; } else { write!(f, "%{b:02X}")?; } }
        write!(f, "\nDeletionDate={}\n", self.date)
    }
}
fn decode(s: &str) -> Option<String> {
    let (mut out, mut b) = (vec![], s.bytes());
    while let Some(c) = b.next() { if c != b'%' { out.push(c); continue; } let h = [b.next()?, b.next()?]; out.push(u8::from_str_radix(std::str::from_utf8(&h).ok()?, 16).ok()?); }
    String::from_utf8(out).ok()
}
