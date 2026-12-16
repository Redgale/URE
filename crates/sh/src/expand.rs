use crate::{arith, parse::{List, Op, Part, Word}};

pub trait Scope {
    fn var(&self, name: &str) -> Option<String>;
    fn set(&mut self, name: &str, value: String) -> Result<(), String>;
    /// `$1` onwards.
    fn args(&self) -> Vec<String>;
    /// Names in a directory, and whether each is a directory itself.
    fn list(&self, dir: &str) -> Vec<(String, bool)>;
    /// Runs commands and returns what they print.
    fn output_of(&mut self, list: &List) -> Result<String, String>;
    /// `set -f`, `set -u` and so on.
    fn option(&self, flag: char) -> bool;
}
/// Characters with a mark for quoted ones, which never split or match.
pub type Marked = Vec<(char, bool)>;
type Result<T, E = String> = std::result::Result<T, E>;

/// One word becomes zero or more arguments.
pub fn expand(w: &Word, s: &mut dyn Scope) -> Result<Vec<String>> { let f = fields(w, s, true)?; Ok(f.iter().flat_map(|f| if s.option('f') { vec![text(f)] } else { glob(f, s) }).collect()) }
pub fn expand_all(words: &[Word], s: &mut dyn Scope) -> Result<Vec<String>> { let mut out = vec![]; for w in words { out.extend(expand(w, s)?); } Ok(out) }
/// For assignments, redirection targets and here-documents: no splitting, no globs.
pub fn expand_one(w: &Word, s: &mut dyn Scope) -> Result<String> { Ok(text(&pattern(w, s)?)) }
/// For `case` and `${x#...}`: keeps track of what was quoted.
pub fn pattern(w: &Word, s: &mut dyn Scope) -> Result<Marked> { Ok(fields(w, s, false)?.into_iter().flatten().collect()) }
fn text(f: &Marked) -> String { f.iter().map(|(c, _)| *c).collect() }

#[derive(Default)]
struct Fields { out: Vec<Marked>, cur: Option<Marked>, split: bool, /** The last field was ended by a blank, so a following separator belongs to the same gap. */ after_blank: bool }
fn fields(w: &Word, s: &mut dyn Scope, split: bool) -> Result<Vec<Marked>> {
    let mut f = Fields { split, ..Fields::default() };
    f.word(w, s, false)?;
    f.out.extend(f.cur);
    Ok(f.out)
}
impl Fields {
    fn add(&mut self, t: &str, quoted: bool) { self.cur.get_or_insert_default().extend(t.chars().map(|c| (c, quoted))); }
    fn end(&mut self) { self.out.extend(self.cur.take()); }
    /// The result of an expansion, which splits unless it is quoted.
    fn value(&mut self, v: &str, quoted: bool, s: &dyn Scope) {
        if quoted || !self.split { return self.add(v, quoted); }
        let ifs = s.var("IFS").unwrap_or(" \t\n".into());
        for c in v.chars() {
            if !ifs.contains(c) { self.cur.get_or_insert_default().push((c, false)); self.after_blank = false; }
            else if c.is_whitespace() { if self.cur.is_some() { self.end(); self.after_blank = true; } }
            else if self.cur.is_none() && self.after_blank { self.after_blank = false; }
            else { self.out.push(self.cur.take().unwrap_or_default()); }
        }
    }
    /// `nested`: the word stands inside `${x-...}`, where its blanks separate arguments as well.
    fn word(&mut self, w: &Word, s: &mut dyn Scope, nested: bool) -> Result<()> {
        for (i, part) in w.iter().enumerate() {
            match part {
                Part::Text { text, quoted } => {
                    let mut text = text.as_str();
                    if i == 0 && !quoted && self.cur.is_none() && let Some(rest) = text.strip_prefix('~') && (rest.starts_with('/') || rest.is_empty() && w.len() == 1) { self.add(&s.var("HOME").unwrap_or_default(), true); text = rest; }
                    if nested && !quoted { self.value(text, false, s); } else { self.add(text, *quoted); }
                }
                Part::Command { list, quoted } => { let v = s.output_of(list)?; self.value(&v, *quoted, s); }
                Part::Arith { text, quoted } => { let t = expand_one(text, s)?; let v = arith::eval(&t, s)?.to_string(); self.value(&v, *quoted, s); }
                Part::Var { name, op, quoted } => self.var(name, op, *quoted, s)?,
            }
        }
        Ok(())
    }
    fn var(&mut self, name: &str, op: &Op, quoted: bool, s: &mut dyn Scope) -> Result<()> {
        let many = matches!(name, "@" | "*");
        let v = if many { let a = s.args(); let sep = match s.var("IFS") { Some(i) if name == "*" => i.chars().next().map(String::from).unwrap_or_default(), _ => " ".into() }; (!a.is_empty()).then(|| a.join(&sep)) } else { s.var(name) };
        match op {
            Op::Default { kind, colon, word } => {
                let missing = v.as_ref().is_none_or(|v| *colon && v.is_empty());
                match (kind, missing) {
                    ('+', true) => { if quoted { self.add("", true); } return Ok(()); }
                    ('+', false) | ('-', true) => { if quoted { self.add("", true); } return self.word(word, s, true); }
                    ('=', true) => { let v = expand_one(word, s)?; s.set(name, v.clone())?; self.value(&v, quoted, s); return Ok(()); }
                    ('?', true) => { let m = expand_one(word, s)?; return Err(format!("{name}: {}", if m.is_empty() { "not set" } else { &m })); }
                    _ => {}
                }
            }
            _ if v.is_none() && !many && s.option('u') => return Err(format!("{name}: not set")),
            Op::Length => { let n = if many { s.args().len() } else { v.unwrap_or_default().chars().count() }; self.value(&n.to_string(), quoted, s); return Ok(()); }
            Op::Trim { end, longest, pattern: p } => { let p = pattern(p, s)?; self.value(&trim(&v.unwrap_or_default(), &p, *end, *longest), quoted, s); return Ok(()); }
            Op::None => {}
        }
        // Every argument stays a field of its own, even an empty one inside quotes.
        if many && self.split && !(quoted && name == "*") {
            for (i, a) in s.args().iter().enumerate() { if i > 0 { self.end(); } self.value(a, quoted, s); }
            return Ok(());
        }
        self.value(&v.unwrap_or_default(), quoted, s);
        Ok(())
    }
}
fn trim(v: &str, p: &Marked, end: bool, longest: bool) -> String {
    let c: Vec<char> = v.chars().collect();
    let n = c.len();
    let fits = |k: &usize| if end { matches(p, &c[n - k..]) } else { matches(p, &c[..*k]) };
    let k = if longest { (0..=n).rev().find(fits) } else { (0..=n).find(fits) }.unwrap_or(0);
    if end { &c[..n - k] } else { &c[k..] }.iter().collect()
}

fn glob(f: &Marked, s: &dyn Scope) -> Vec<String> {
    let special = |p: &[(char, bool)]| p.iter().any(|(c, q)| !q && "*?[".contains(*c));
    if !special(f) { return vec![text(f)]; }
    // Found so far: path prefix including its trailing slash.
    let mut found = vec![String::new()];
    let parts: Vec<&[(char, bool)]> = f.split(|(c, _)| *c == '/').collect();
    for (i, part) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        let text: String = part.iter().map(|(c, _)| *c).collect();
        if !special(part) { for p in &mut found { p.push_str(&text); if !last { p.push('/'); } } continue; }
        found = found.iter().flat_map(|prefix| s.list(if prefix.is_empty() { "." } else { prefix }).into_iter().filter(|(n, dir)| (last || *dir) && (!n.starts_with('.') || text.starts_with('.')) && matches(part, &n.chars().collect::<Vec<_>>())).map(|(n, _)| format!("{prefix}{n}{}", if last { "" } else { "/" })).collect::<Vec<_>>()).collect();
    }
    found.sort();
    if found.is_empty() { vec![text(f)] } else { found }
}
/// Whether all of `n` fits the pattern. Only the latest `*` ever needs another try, so this is never slow.
pub fn matches(p: &[(char, bool)], n: &[char]) -> bool {
    let (mut i, mut j, mut star) = (0, 0, None);
    loop {
        if let Some(('*', false)) = p.get(i) { star = Some((i, j)); i += 1; continue; }
        if i == p.len() && j == n.len() { return true; }
        if j < n.len() && let Some(next) = one(p, i, n[j]) { i = next; j += 1; continue; }
        match star { Some((a, b)) if b < n.len() => { star = Some((a, b + 1)); i = a + 1; j = b + 1; } _ => return false }
    }
}
/// Matches one character and returns where the pattern goes on.
fn one(p: &[(char, bool)], i: usize, c: char) -> Option<usize> {
    let (pc, quoted) = *p.get(i)?;
    if !quoted && pc == '?' { return Some(i + 1); }
    if !quoted && pc == '[' && let Some(len) = p.get(i + 2..).and_then(|r| r.iter().position(|c| c.0 == ']')) {
        let set = &p[i + 1..i + 2 + len];
        let (negate, set) = match set { [('!' | '^', false), s @ ..] if !s.is_empty() => (true, s), s => (false, s) };
        let (mut hit, mut k) = (false, 0);
        while k < set.len() { if k + 2 < set.len() && set[k + 1].0 == '-' { hit |= (set[k].0..=set[k + 2].0).contains(&c); k += 3; } else { hit |= set[k].0 == c; k += 1; } }
        return (hit != negate).then_some(i + 3 + len);
    }
    (pc == c).then_some(i + 1)
}
