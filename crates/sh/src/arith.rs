//! `$((...))`: 64-bit integers with C's operators, variables and assignment.
use crate::expand::Scope;

struct Eval<'a> { src: &'a [u8], at: usize, scope: &'a mut dyn Scope, /** Inside the part of `&&`, `||` or `?:` that does not count. */ skip: bool, depth: u32 }
type Result<T> = std::result::Result<T, String>;

pub fn eval(text: &str, scope: &mut dyn Scope) -> Result<i64> {
    let mut e = Eval { src: text.as_bytes(), at: 0, scope, skip: false, depth: 0 };
    if e.peek().is_none() { return Ok(0); }
    let v = e.comma()?;
    if e.peek().is_some() { return Err(format!("cannot calculate \"{}\"", text.trim())); }
    Ok(v)
}
fn number(s: &str) -> Option<i64> {
    let (neg, d) = match s.strip_prefix('-') { Some(r) => (true, r), None => (false, s) };
    let v = if let Some(h) = d.strip_prefix("0x").or(d.strip_prefix("0X")) { i64::from_str_radix(h, 16) } else if d.len() > 1 && d.starts_with('0') { i64::from_str_radix(d, 8) } else { d.parse() }.ok()?;
    Some(if neg { -v } else { v })
}
/// Binary operators by increasing strength. Longer ones come first within a level.
const LEVELS: [&[&str]; 10] = [&["||"], &["&&"], &["|"], &["^"], &["&"], &["==", "!="], &["<=", ">=", "<", ">"], &["<<", ">>"], &["+", "-"], &["*", "/", "%"]];

impl Eval<'_> {
    fn peek(&mut self) -> Option<u8> { while self.src.get(self.at).is_some_and(u8::is_ascii_whitespace) { self.at += 1; } self.src.get(self.at).copied() }
    /// Takes an operator, unless it is the start of a longer one.
    fn take(&mut self, op: &str) -> bool {
        self.peek();
        let rest = &self.src[self.at..];
        if !rest.starts_with(op.as_bytes()) { return false; }
        let after = rest.get(op.len()).copied();
        let longer = match op { "|" => after == Some(b'|'), "&" => after == Some(b'&'), "<" | ">" => after == Some(op.as_bytes()[0]), _ => false } || (after == Some(b'=') && !matches!(op, "==" | "!=" | "<=" | ">=" | "&&" | "||" | "?" | ":" | "(" | ")" | "," | "!" | "~"));
        if !longer { self.at += op.len(); }
        !longer
    }
    fn comma(&mut self) -> Result<i64> { let mut v = self.assign()?; while self.take(",") { v = self.assign()?; } Ok(v) }
    fn assign(&mut self) -> Result<i64> {
        self.depth += 1;
        if self.depth > 100 { return Err("calculation nested too deeply".into()); }
        let r = self.assign_inner();
        self.depth -= 1;
        r
    }
    fn assign_inner(&mut self) -> Result<i64> {
        let start = self.at;
        if let Some(name) = self.name() {
            self.peek();
            let rest = &self.src[self.at..];
            for op in ["<<=", ">>=", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "="] {
                if !rest.starts_with(op.as_bytes()) || (op == "=" && rest.get(1) == Some(&b'=')) { continue; }
                self.at += op.len();
                let right = self.assign()?;
                let v = if op == "=" { right } else { let left = self.value(&name)?; self.apply(&op[..op.len() - 1], left, right)? };
                if !self.skip { self.scope.set(&name, v.to_string())?; }
                return Ok(v);
            }
            self.at = start;
        }
        let test = self.binary(0)?;
        if !self.take("?") { return Ok(test); }
        let was = self.skip;
        self.skip = was || test == 0;
        let a = self.assign()?;
        if !self.take(":") { return Err("expected : in calculation".into()); }
        self.skip = was || test != 0;
        let b = self.assign()?;
        self.skip = was;
        Ok(if test != 0 { a } else { b })
    }
    fn binary(&mut self, level: usize) -> Result<i64> {
        let Some(ops) = LEVELS.get(level) else { return self.unary() };
        let mut left = self.binary(level + 1)?;
        while let Some(op) = ops.iter().find(|op| self.take(op)) {
            let was = self.skip;
            self.skip = was || (*op == "&&" && left == 0) || (*op == "||" && left != 0);
            let right = self.binary(level + 1)?;
            self.skip = was;
            left = self.apply(op, left, right)?;
        }
        Ok(left)
    }
    fn apply(&self, op: &str, a: i64, b: i64) -> Result<i64> {
        Ok(match op {
            "||" => (a != 0 || b != 0) as i64, "&&" => (a != 0 && b != 0) as i64, "|" => a | b, "^" => a ^ b, "&" => a & b, "==" => (a == b) as i64, "!=" => (a != b) as i64,
            "<=" => (a <= b) as i64, ">=" => (a >= b) as i64, "<" => (a < b) as i64, ">" => (a > b) as i64, "<<" => a.wrapping_shl(b as u32), ">>" => a.wrapping_shr(b as u32), "+" => a.wrapping_add(b), "-" => a.wrapping_sub(b), "*" => a.wrapping_mul(b),
            _ if b == 0 => if self.skip { 0 } else { return Err("division by zero".into()) },
            "/" => a.wrapping_div(b), _ => a.wrapping_rem(b),
        })
    }
    fn unary(&mut self) -> Result<i64> {
        for op in ["!", "~", "-", "+"] { if self.take(op) { self.depth += 1; if self.depth > 100 { return Err("calculation nested too deeply".into()); } let v = self.unary()?; self.depth -= 1; return Ok(match op { "!" => (v == 0) as i64, "~" => !v, "-" => v.wrapping_neg(), _ => v }); } }
        if self.take("(") { let v = self.comma()?; return if self.take(")") { Ok(v) } else { Err("expected ) in calculation".into()) }; }
        if let Some(n) = self.name() { return self.value(&n); }
        let from = self.at;
        while self.src.get(self.at).is_some_and(u8::is_ascii_alphanumeric) { self.at += 1; }
        let s = std::str::from_utf8(&self.src[from..self.at]).unwrap_or_default();
        if s.is_empty() { return Err("expected a number in calculation".into()); }
        number(s).ok_or(format!("{s} is not a number"))
    }
    fn name(&mut self) -> Option<String> {
        self.peek().filter(|c| c.is_ascii_alphabetic() || *c == b'_')?;
        let from = self.at;
        while self.src.get(self.at).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_') { self.at += 1; }
        Some(String::from_utf8_lossy(&self.src[from..self.at]).into())
    }
    fn value(&mut self, name: &str) -> Result<i64> {
        match self.scope.var(name) { None if self.scope.option('u') && !self.skip => Err(format!("{name}: not set")), None => Ok(0), Some(v) if v.trim().is_empty() => Ok(0), Some(v) => number(v.trim()).ok_or(format!("{name}: {v} is not a number")) }
    }
}
