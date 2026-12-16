use crate::parse::{Part, Word};

pub trait Scope {
    fn var(&self, name: &str) -> Option<String>;
    /// Names in a directory, and whether each is a directory itself.
    fn list(&self, dir: &str) -> Vec<(String, bool)>;
}
/// Characters with a mark for quoted ones, which never split or match.
type Marked = Vec<(char, bool)>;

/// One word becomes zero or more arguments.
pub fn expand(w: &Word, s: &dyn Scope) -> Vec<String> { fields(w, s, true).into_iter().flat_map(|f| glob(&f, s)).collect() }
/// For assignments and redirection targets: no splitting, no globs.
pub fn expand_one(w: &Word, s: &dyn Scope) -> String { fields(w, s, false).into_iter().flatten().map(|(c, _)| c).collect() }

fn fields(w: &Word, s: &dyn Scope, split: bool) -> Vec<Marked> {
    let (mut out, mut cur): (Vec<Marked>, Option<Marked>) = (vec![], None);
    for (i, part) in w.iter().enumerate() {
        match part {
            Part::Text { text, quoted } => {
                let cur = cur.get_or_insert_default();
                let mut text = text.as_str();
                if i == 0 && !quoted && let Some(rest) = text.strip_prefix('~') && (rest.starts_with('/') || rest.is_empty() && w.len() == 1) { cur.extend(s.var("HOME").unwrap_or_default().chars().map(|c| (c, true))); text = rest; }
                cur.extend(text.chars().map(|c| (c, *quoted)));
            }
            Part::Var { name, quoted } => {
                let v = s.var(name).unwrap_or_default();
                if *quoted || !split { cur.get_or_insert_default().extend(v.chars().map(|c| (c, *quoted))); continue; }
                for c in v.chars() { if c.is_whitespace() { out.extend(cur.take()); } else { cur.get_or_insert_default().push((c, false)); } }
            }
        }
    }
    out.extend(cur);
    out
}

fn glob(f: &Marked, s: &dyn Scope) -> Vec<String> {
    let plain = || vec![f.iter().map(|(c, _)| *c).collect::<String>()];
    if !f.iter().any(|(c, q)| !q && "*?[".contains(*c)) { return plain(); }
    // Found so far: path prefix including its trailing slash.
    let mut found = vec![String::new()];
    let parts: Vec<&[(char, bool)]> = f.split(|(c, _)| *c == '/').collect();
    for (i, part) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        let text: String = part.iter().map(|(c, _)| *c).collect();
        if !part.iter().any(|(c, q)| !q && "*?[".contains(*c)) { for p in &mut found { p.push_str(&text); if !last { p.push('/'); } } continue; }
        found = found.iter().flat_map(|prefix| s.list(if prefix.is_empty() { "." } else { prefix }).into_iter().filter(|(n, dir)| (last || *dir) && (!n.starts_with('.') || text.starts_with('.')) && matches(part, &n.chars().collect::<Vec<_>>())).map(|(n, _)| format!("{prefix}{n}{}", if last { "" } else { "/" })).collect::<Vec<_>>()).collect();
    }
    found.sort();
    if found.is_empty() { plain() } else { found }
}
fn matches(p: &[(char, bool)], n: &[char]) -> bool {
    match p.split_first() {
        None => n.is_empty(),
        Some((('*', false), rest)) => (0..=n.len()).any(|i| matches(rest, &n[i..])),
        Some((('?', false), rest)) => !n.is_empty() && matches(rest, &n[1..]),
        Some((('[', false), rest)) if let Some(end) = rest.iter().skip(1).position(|c| c.0 == ']').map(|i| i + 1) && !n.is_empty() => {
            let set = &rest[..end];
            let (negate, set) = match set { [('!' | '^', _), s @ ..] => (true, s), s => (false, s) };
            let (mut hit, mut i) = (false, 0);
            while i < set.len() { if i + 2 < set.len() && set[i + 1].0 == '-' { hit |= (set[i].0..=set[i + 2].0).contains(&n[0]); i += 3; } else { hit |= set[i].0 == n[0]; i += 1; } }
            hit != negate && matches(&rest[end + 1..], &n[1..])
        }
        Some(((c, _), rest)) => n.first() == Some(c) && matches(rest, &n[1..]),
    }
}
