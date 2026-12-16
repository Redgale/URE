//! Desktop entries: <https://specifications.freedesktop.org/desktop-entry-spec/latest/>.
use std::fmt;

const GROUP: &str = "Desktop Entry";
/// A `.desktop` file. Lines that are not understood are kept as they are.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry { lines: Vec<String> }

fn header(l: &str) -> Option<&str> { l.trim_end().strip_prefix('[')?.strip_suffix(']') }
fn pair(l: &str) -> Option<(&str, &str)> { if l.trim_start().starts_with('#') { return None; } let (k, v) = l.split_once('=')?; Some((k.trim(), v.trim())) }
fn unescape(v: &str) -> String {
    let (mut out, mut it) = (String::new(), v.chars());
    while let Some(c) = it.next() { if c != '\\' { out.push(c); continue; } match it.next() { Some('s') => out.push(' '), Some('n') => out.push('\n'), Some('t') => out.push('\t'), Some('r') => out.push('\r'), Some('\\') => out.push('\\'), Some(o) => { out.push('\\'); out.push(o); } None => out.push('\\') } }
    out
}
fn escape(v: &str) -> String { let v = v.replace('\\', "\\\\").replace('\n', "\\n").replace('\t', "\\t").replace('\r', "\\r"); match v.strip_prefix(' ') { Some(r) => format!("\\s{r}"), None => v } }

impl Entry {
    pub fn new(name: &str, exec: &str) -> Entry { let mut e = Entry { lines: vec![format!("[{GROUP}]"), "Type=Application".into()] }; e.set("Name", Some(name)); e.set("Exec", Some(exec)); e }
    pub fn parse(text: &str) -> Result<Entry, String> {
        let e = Entry { lines: text.lines().map(String::from).collect() };
        let Some((from, to)) = e.group() else { return Err(format!("it has no [{GROUP}] section")) };
        if let Some(n) = (from..to).find(|n| { let l = e.lines[*n].trim(); !l.is_empty() && !l.starts_with('#') && pair(l).is_none() }) { return Err(format!("line {} is not a setting", n + 1)); }
        match e.get("Type").as_deref() { None | Some("Application" | "Link") => {} Some(t) => return Err(format!("shortcuts of type {t} are not supported")) }
        if e.get("Name").is_none() { return Err("it has no Name".into()); }
        Ok(e)
    }
    /// Line numbers of the main section, without its header.
    fn group(&self) -> Option<(usize, usize)> { let from = self.lines.iter().position(|l| header(l) == Some(GROUP))? + 1; Some((from, self.lines[from..].iter().position(|l| header(l).is_some()).map_or(self.lines.len(), |n| from + n))) }
    fn line(&self, key: &str) -> Option<usize> { let (from, to) = self.group()?; (from..to).find(|n| pair(&self.lines[*n]).is_some_and(|p| p.0 == key)) }
    pub fn get(&self, key: &str) -> Option<String> { pair(&self.lines[self.line(key)?]).map(|p| unescape(p.1)).filter(|v| !v.is_empty()) }
    pub fn flag(&self, key: &str) -> bool { self.get(key).as_deref() == Some("true") }
    pub fn list(&self, key: &str) -> Vec<String> { self.get(key).unwrap_or_default().split(';').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect() }
    /// The name in a language such as `de` or `de-AT`.
    pub fn name(&self, language: &str) -> String {
        let l = language.replace('-', "_");
        [format!("Name[{l}]"), format!("Name[{}]", l.split('_').next().unwrap_or_default()), "Name".into()].iter().find_map(|k| self.get(k)).unwrap_or_default()
    }
    /// Changes one setting, or removes it.
    pub fn set(&mut self, key: &str, value: Option<&str>) {
        match (self.line(key), value) {
            (Some(n), Some(v)) => self.lines[n] = format!("{key}={}", escape(v)),
            (Some(n), None) => { self.lines.remove(n); }
            (None, Some(v)) => { let (from, mut to) = self.group().unwrap_or((0, 0)); while to > from && self.lines[to - 1].trim().is_empty() { to -= 1; } self.lines.insert(to, format!("{key}={}", escape(v))); }
            (None, None) => {}
        }
    }
    /// The program and arguments for opening `files`. `location` is where this shortcut is.
    pub fn command(&self, files: &[&str], location: &str) -> Result<Vec<String>, String> {
        let words = split(&self.get("Exec").ok_or("it has no Exec line, which says what to run")?)?;
        let (mut out, mut used) = (vec![], false);
        for (n, w) in words.iter().enumerate() {
            match w.as_str() {
                "%F" | "%U" => { out.extend(files.iter().map(|f| f.to_string())); used = true; continue; }
                "%i" => { if let Some(i) = self.get("Icon") { out.extend(["--icon".into(), i]); } continue; }
                "%f" | "%u" if files.is_empty() => { used = true; continue; }
                _ => {}
            }
            let (mut s, mut it, mut dropped) = (String::new(), w.chars(), false);
            while let Some(c) = it.next() {
                if c != '%' { s.push(c); continue; }
                match it.next() { Some('%') => s.push('%'), Some('f' | 'u' | 'F' | 'U') => { used = true; s += files.first().unwrap_or(&""); } Some('c') => s += &self.name(""), Some('k') => s += location, Some('d' | 'D' | 'n' | 'N' | 'v' | 'm' | 'i') => dropped = true, _ => return Err(format!("{w} has an unknown % code")) }
            }
            if n == 0 || !s.is_empty() || !dropped { out.push(s); }
        }
        if !used { out.extend(files.iter().map(|f| f.to_string())); }
        if out.first().is_none_or(String::is_empty) { return Err("its Exec line is empty".into()); }
        Ok(out)
    }
}
impl fmt::Display for Entry { fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result { for l in &self.lines { writeln!(f, "{l}")?; } Ok(()) } }

/// Splits an Exec line into words. Only double quotes group, and only inside them does a backslash protect `"`, `` ` ``, `$` and itself.
pub fn split(exec: &str) -> Result<Vec<String>, String> {
    let (mut out, mut word, mut quoted, mut it) = (vec![], None::<String>, false, exec.chars().peekable());
    while let Some(c) = it.next() {
        match c {
            '"' => { quoted = !quoted; word.get_or_insert_default(); }
            '\\' if quoted && it.peek().is_some_and(|c| "\"`$\\".contains(*c)) => word.get_or_insert_default().extend(it.next()),
            c if c.is_whitespace() && !quoted => out.extend(word.take()),
            c => word.get_or_insert_default().push(c),
        }
    }
    if quoted { return Err("its Exec line has a quote that never ends".into()); }
    out.extend(word);
    Ok(out)
}
/// One word for an Exec line.
pub fn quote(word: &str) -> String {
    let w = word.replace('%', "%%");
    if !w.is_empty() && w.chars().all(|c| c.is_alphanumeric() || "/._-+=:,@%".contains(c)) { return w; }
    let mut out = String::from("\"");
    for c in w.chars() { if "\"`$\\".contains(c) { out.push('\\'); } out.push(c); }
    out + "\""
}
