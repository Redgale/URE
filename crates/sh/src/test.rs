//! `test` and `[`.
use ure_sys::{FdKind, NodeKind, Req, Stat, Val, sys};

struct Args<'a> { a: &'a [String], at: usize }
/// Errors are for wrong usage; scripts see them as code 2.
pub fn test(args: &[String]) -> Result<bool, String> {
    // Few arguments have a fixed meaning, so that `[ "$x" = y ]` works for every $x.
    let s: Vec<&str> = args.iter().map(String::as_str).collect();
    match s[..] {
        [] => return Ok(false),
        [a] => return Ok(!a.is_empty()),
        ["!", a] => return Ok(a.is_empty()),
        [a, op, b] if is_binary(op) => return binary(a, op, b),
        ["!", a, op, b] if is_binary(op) => return binary(a, op, b).map(|v| !v),
        _ => {}
    }
    let mut p = Args { a: args, at: 0 };
    let v = p.or()?;
    if p.at < args.len() { return Err(format!("unexpected {}", args[p.at])); }
    Ok(v)
}
fn is_binary(op: &str) -> bool { ["=", "==", "!=", "-eq", "-ne", "-lt", "-le", "-gt", "-ge", "-nt", "-ot", "-a", "-o"].contains(&op) }
fn stat(p: &str) -> Option<Stat> { sys(Req::Stat { at: p.into() }).and_then(Val::stat).ok() }
fn binary(a: &str, op: &str, b: &str) -> Result<bool, String> {
    let n = |s: &str| s.trim().parse::<i64>().map_err(|_| format!("{s}: expected a number"));
    let time = |p: &str| stat(p).map_or(f64::NEG_INFINITY, |s| s.mtime_ms);
    Ok(match op {
        "=" | "==" => a == b, "!=" => a != b, "-a" => !a.is_empty() && !b.is_empty(), "-o" => !a.is_empty() || !b.is_empty(), "-nt" => time(a) > time(b), "-ot" => time(a) < time(b),
        _ => { let (a, b) = (n(a)?, n(b)?); match op { "-eq" => a == b, "-ne" => a != b, "-lt" => a < b, "-le" => a <= b, "-gt" => a > b, _ => a >= b } }
    })
}
impl Args<'_> {
    fn peek(&self, ahead: usize) -> Option<&str> { self.a.get(self.at + ahead).map(String::as_str) }
    fn next(&mut self) -> Result<String, String> { let s = self.a.get(self.at).cloned().ok_or("expected another argument")?; self.at += 1; Ok(s) }
    fn or(&mut self) -> Result<bool, String> { let mut v = self.and()?; while self.peek(0) == Some("-o") { self.at += 1; v |= self.and()?; } Ok(v) }
    fn and(&mut self) -> Result<bool, String> { let mut v = self.one()?; while self.peek(0) == Some("-a") { self.at += 1; v &= self.one()?; } Ok(v) }
    fn one(&mut self) -> Result<bool, String> {
        let mut not = false;
        while self.peek(0) == Some("!") && self.peek(1).is_some() { self.at += 1; not = !not; }
        Ok(self.primary()? != not)
    }
    fn primary(&mut self) -> Result<bool, String> {
        let a = self.next()?;
        if let Some(op) = self.peek(0).filter(|op| is_binary(op) && !matches!(*op, "-a" | "-o")).map(String::from) && self.peek(1).is_some() { self.at += 1; let b = self.next()?; return binary(&a, &op, &b); }
        if a == "(" && self.peek(0).is_some() { let v = self.or()?; return if self.next()? == ")" { Ok(v) } else { Err("expected )".into()) }; }
        let Some(b) = self.peek(0).filter(|_| a.len() == 2 && a.starts_with('-')).map(String::from) else { return Ok(!a.is_empty()) };
        let kind = |k| stat(&b).is_some_and(|s| s.kind == k);
        let v = match a.as_bytes()[1] {
            b'n' => !b.is_empty(), b'z' => b.is_empty(), b'e' => b == "/dev/null" || stat(&b).is_some(), b'f' => kind(NodeKind::File), b'd' => kind(NodeKind::Dir), b's' => stat(&b).is_some_and(|s| s.size > 0),
            // There are no permission bits, so whatever can be reached can be read, and files can be started.
            b'r' | b'x' => stat(&b).is_some(), b'w' => stat(&b).is_some() && !["/system", "/.ure"].iter().any(|p| b.starts_with(p)),
            b'c' => b == "/dev/null", b'h' | b'L' | b'p' | b'S' | b'b' | b'g' | b'u' | b'k' => false,
            b't' => b.parse().is_ok_and(|fd| sys(Req::FdInfo { fd }).and_then(Val::fd_info).is_ok_and(|i| i.kind == FdKind::Tty)),
            _ => return Err(format!("unknown test {a}")),
        };
        self.at += 1;
        Ok(v)
    }
}
