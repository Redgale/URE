//! Source text to commands. Follows the POSIX grammar, plus `function NAME`, `&>` and `local`.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Part { Text { text: String, quoted: bool }, Var { name: String, op: Op, quoted: bool }, Command { list: List, quoted: bool }, Arith { text: Word, quoted: bool } }
pub type Word = Vec<Part>;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Op {
    None,
    /// `${#x}`
    Length,
    /// `${x-w}`, `=`, `?`, `+`. With a colon, empty counts as unset.
    Default { kind: char, colon: bool, word: Word },
    /// `${x#p}`, `##`, `%`, `%%`
    Trim { end: bool, longest: bool, pattern: Word },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Redirect { Read(u32, Word), Write(u32, Word), Append(u32, Word), ReadWrite(u32, Word), Dup(u32, u32), Close(u32), Here(u32, Word) }
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Simple { pub assigns: Vec<(String, Word)>, pub words: Vec<Word> }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    Simple(Simple), Brace(List), Subshell(List),
    If { branches: Vec<(List, List)>, otherwise: Option<List> },
    /// Without words: the arguments.
    For { var: String, words: Option<Vec<Word>>, body: List },
    While { until: bool, test: List, body: List },
    Case { word: Word, arms: Vec<(Vec<Word>, List)> },
    Function { name: String, body: Box<Command> },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Command { pub kind: Kind, pub redirects: Vec<Redirect> }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pipeline { pub negate: bool, pub stages: Vec<Command> }
/// How a pipeline relates to the one before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Join { First, And, Or }
/// Pipelines joined by `&&` and `||`. `text` is the source, for `jobs`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item { pub pipelines: Vec<(Join, Pipeline)>, pub background: bool, pub text: String }
pub type List = Vec<Item>;

#[derive(Clone, Debug, PartialEq)]
pub enum Error { /** More lines could complete it. */ Incomplete(String), Syntax(String) }
impl std::fmt::Display for Error { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { match self { Error::Incomplete(s) => write!(f, "unfinished command: {s}"), Error::Syntax(s) => write!(f, "syntax error: {s}") } } }
type Result<T> = std::result::Result<T, Error>;
fn syntax<T>(s: impl Into<String>) -> Result<T> { Err(Error::Syntax(s.into())) }
fn incomplete<T>(s: impl Into<String>) -> Result<T> { Err(Error::Incomplete(s.into())) }

#[derive(Clone, Debug, PartialEq)]
enum Token { Word(Word), Op(&'static str), Redirect(u32, &'static str), Newline, End }
/// Where a word ends, and so what is special inside it.
#[derive(Clone, Copy, PartialEq)]
enum Until { /** A blank or operator. */ Blank, /** `"` */ Quote, /** The `}` of `${x-word}`. */ Brace { quoted: bool }, /** The end of the text, as in here-documents and `$((...))`. */ End }

struct Parser { src: Vec<char>, at: usize, peeked: Option<(Token, usize, usize)>, /** The line end after which here-document texts start, and where they end. */ here: Option<(usize, usize)> }

/// Deep nesting would otherwise exhaust the stack.
const MAX_DEPTH: u32 = 100;
thread_local!(static DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) });
struct Deeper;
impl Deeper { fn new() -> Result<Deeper> { let n = DEPTH.get(); if n >= MAX_DEPTH { return syntax("nested too deeply"); } DEPTH.set(n + 1); Ok(Deeper) } }
impl Drop for Deeper { fn drop(&mut self) { DEPTH.set(DEPTH.get() - 1); } }

pub fn parse(src: &str) -> Result<List> { Parser::new(src.chars().collect()).list(&[]) }

pub fn is_name(s: &str) -> bool { !s.is_empty() && !s.starts_with(|c: char| c.is_ascii_digit()) && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') }
fn add(w: &mut Word, c: char, q: bool) { if let Some(Part::Text { text, quoted }) = w.last_mut() && *quoted == q { text.push(c) } else { w.push(Part::Text { text: c.into(), quoted: q }) } }
fn keyword(t: &Token) -> Option<&str> {
    let Token::Word(w) = t else { return None };
    match &w[..] { [Part::Text { text, quoted: false }] => Some(text.as_str()).filter(|t| ["if", "then", "elif", "else", "fi", "for", "in", "do", "done", "while", "until", "case", "esac", "function", "{", "}", "!", "[["].contains(t)), _ => None }
}

impl Parser {
    fn new(src: Vec<char>) -> Parser { Parser { src, at: 0, peeked: None, here: None } }

    // ---- Characters and words ----

    fn look(&self, ahead: usize) -> Option<char> { self.src.get(self.at + ahead).copied() }
    fn eat(&mut self, c: char) -> bool { let yes = self.look(0) == Some(c); if yes { self.at += 1; } yes }
    fn word(&mut self, until: Until) -> Result<Word> {
        let _deeper = Deeper::new()?;
        let mut w: Word = vec![];
        let literal = matches!(until, Until::Quote | Until::End | Until::Brace { quoted: true });
        loop {
            let Some(c) = self.look(0) else { return match until { Until::Blank | Until::End => Ok(w), Until::Quote => incomplete("missing closing \""), Until::Brace { .. } => incomplete("missing }") } };
            match until { Until::Blank if c.is_whitespace() || "|&;<>()".contains(c) => return Ok(w), Until::Quote if c == '"' => { self.at += 1; return Ok(w); } Until::Brace { .. } if c == '}' => { self.at += 1; return Ok(w); } _ => {} }
            self.at += 1;
            match c {
                '\\' => match self.look(0) {
                    None if until == Until::Blank => return incomplete("nothing after \\"),
                    None => add(&mut w, '\\', true),
                    Some(n) => { self.at += 1; if n == '\n' { continue; }
                    if literal && !("$`\\".contains(n) || n == '"' && until != Until::End || n == '}' && until != Until::Quote) { add(&mut w, '\\', true); } add(&mut w, n, true); }
                },
                '$' => match self.dollar(literal)? { Some(p) => w.push(p), None => add(&mut w, '$', literal) },
                '`' => w.push(Part::Command { list: self.backquoted()?, quoted: literal }),
                '\'' if !literal => { let from = self.at; while !self.eat('\'') { if self.look(0).is_none() { return incomplete("missing closing '"); } self.at += 1; } w.push(Part::Text { text: self.src[from..self.at - 1].iter().collect(), quoted: true }); }
                // Empty quotes are an empty argument; otherwise the parts inside speak for themselves.
                '"' if until != Until::End => { let mut q = self.word(Until::Quote)?; if q.is_empty() { q.push(Part::Text { text: String::new(), quoted: true }); } w.append(&mut q); }
                c => add(&mut w, c, literal),
            }
        }
    }
    /// What follows a `$`, or None when it is just a dollar sign.
    fn dollar(&mut self, quoted: bool) -> Result<Option<Part>> {
        let rest = |s: &Self| s.look(0);
        match rest(self) {
            Some('(') => {
                if self.look(1) == Some('(') && let Some(end) = self.arithmetic_end() {
                    let text = Parser::new(self.src[self.at + 2..end].to_vec()).word(Until::End)?;
                    self.at = end + 2;
                    return Ok(Some(Part::Arith { text, quoted }));
                }
                self.at += 1;
                let list = self.list(&[")"])?;
                self.expect(")")?;
                Ok(Some(Part::Command { list, quoted }))
            }
            Some('{') => { self.at += 1; self.parameter(quoted).map(Some) }
            Some(c) if "?$#@*!-".contains(c) || c.is_ascii_digit() => { self.at += 1; Ok(Some(Part::Var { name: c.into(), op: Op::None, quoted })) }
            _ => { let name = self.name(); Ok((!name.is_empty()).then_some(Part::Var { name, op: Op::None, quoted })) }
        }
    }
    fn name(&mut self) -> String { let from = self.at; while self.look(0).is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c.is_ascii_digit() && self.at > from) { self.at += 1; } self.src[from..self.at].iter().collect() }
    /// The position of the `))` that matches a `((` here, if this is arithmetic and not a subshell in a substitution.
    fn arithmetic_end(&self) -> Option<usize> {
        let (mut depth, mut i) = (0, self.at + 2);
        loop { match self.src.get(i)? { '(' => depth += 1, ')' if depth > 0 => depth -= 1, ')' => return (self.src.get(i + 1) == Some(&')')).then_some(i), _ => {} } i += 1; }
    }
    fn parameter(&mut self, quoted: bool) -> Result<Part> {
        if self.look(0) == Some('#') && self.look(1).is_some_and(|c| c != '}') { self.at += 1; let name = self.parameter_name()?; return if self.eat('}') { Ok(Part::Var { name, op: Op::Length, quoted }) } else { syntax("unsupported ${#...}") }; }
        let name = self.parameter_name()?;
        if self.eat('}') { return Ok(Part::Var { name, op: Op::None, quoted }); }
        let colon = self.eat(':');
        let Some(c) = self.look(0) else { return incomplete("missing }") };
        self.at += 1;
        let op = match c {
            '-' | '=' | '?' | '+' => Op::Default { kind: c, colon, word: self.word(Until::Brace { quoted })? },
            '#' | '%' if !colon => { let longest = self.eat(c); Op::Trim { end: c == '%', longest, pattern: self.word(Until::Brace { quoted: false })? } }
            _ => return syntax(format!("${{{name}{}{c}...}} is not supported", if colon { ":" } else { "" })),
        };
        Ok(Part::Var { name, op, quoted })
    }
    fn parameter_name(&mut self) -> Result<String> {
        if let Some(c) = self.look(0).filter(|c| "?$#@*!-".contains(*c)) { self.at += 1; return Ok(c.into()); }
        let from = self.at;
        while self.look(0).is_some_and(|c| c.is_ascii_digit()) { self.at += 1; }
        let n = if self.at > from { self.src[from..self.at].iter().collect() } else { self.name() };
        match n.is_empty() { false => Ok(n), true if self.look(0).is_none() => incomplete("missing }"), true => syntax("bad ${...}") }
    }
    fn backquoted(&mut self) -> Result<List> {
        let mut inner = vec![];
        loop {
            match self.look(0) { None => return incomplete("missing closing `"), Some('`') => { self.at += 1; break; } Some('\\') if self.look(1).is_some_and(|c| "`\\$".contains(c)) => { inner.extend(self.look(1)); self.at += 2; } Some(c) => { inner.push(c); self.at += 1; } }
        }
        // The text is complete, so something missing inside is an error.
        Parser::new(inner).list(&[]).map_err(|e| match e { Error::Incomplete(s) => Error::Syntax(s), e => e })
    }

    // ---- Tokens ----

    fn token(&mut self) -> Result<Token> {
        loop {
            match self.look(0) {
                Some('\n') => {
                    let at = self.at; self.at += 1;
                    if let Some((line, end)) = self.here && line == at { self.at = end; self.here = None; }
                    return Ok(Token::Newline);
                }
                Some(c) if c.is_whitespace() => self.at += 1,
                Some('\\') if self.look(1) == Some('\n') => self.at += 2,
                Some('#') => while self.look(0).is_some_and(|c| c != '\n') { self.at += 1; },
                _ => break,
            }
        }
        const OPS: [&str; 8] = ["&&", "||", ";;", "|", "&", ";", "(", ")"];
        let starts = |s: &Self, op: &str| op.chars().enumerate().all(|(i, c)| s.look(i) == Some(c));
        let Some(c) = self.look(0) else { return Ok(Token::End) };
        // A digit directly before < or > names the descriptor.
        let fd = c.to_digit(10).filter(|_| matches!(self.look(1), Some('<' | '>')));
        if fd.is_some() { self.at += 1; }
        if starts(self, "&>") { self.at += 2; return Ok(Token::Redirect(1, "&>")); }
        for op in ["<<-", "<<", "<&", "<>", "<", ">>", ">&", ">|", ">"] { if starts(self, op) { self.at += op.len(); return Ok(Token::Redirect(fd.unwrap_or(op.starts_with('>') as u32), op)); } }
        for op in OPS { if starts(self, op) { self.at += op.len(); return Ok(Token::Op(op)); } }
        self.word(Until::Blank).map(Token::Word)
    }
    fn peek(&mut self) -> Result<&Token> {
        if self.peeked.is_none() { let before = self.at; let t = self.token()?; self.peeked = Some((t, before, self.at)); }
        match &self.peeked { Some(p) => Ok(&p.0), None => syntax("nothing to read") }
    }
    fn next(&mut self) -> Result<Token> { self.peek()?; match self.peeked.take() { Some((t, ..)) => Ok(t), None => Ok(Token::End) } }
    fn is(&mut self, what: &str) -> Result<bool> { let t = self.peek()?; Ok(matches!(t, Token::Op(o) if *o == what) || keyword(t) == Some(what)) }
    fn accept(&mut self, what: &str) -> Result<bool> { let yes = self.is(what)?; if yes { self.next()?; } Ok(yes) }
    fn expect(&mut self, what: &str) -> Result<()> { if self.accept(what)? { return Ok(()); }
        if *self.peek()? == Token::End { return incomplete(format!("expected {what}")); } let t = self.describe()?; syntax(format!("expected {what} but found {t}")) }
    fn describe(&mut self) -> Result<String> { let t = self.peek()?.clone(); Ok(match t { Token::Op(o) | Token::Redirect(_, o) => o.into(), Token::Newline => "the end of the line".into(), Token::End => "the end".into(), Token::Word(_) => { let (from, to) = self.peeked.as_ref().map_or((0, 0), |p| (p.1, p.2)); self.src[from..to].iter().collect::<String>().trim().into() } }) }
    fn newlines(&mut self) -> Result<()> { while *self.peek()? == Token::Newline { self.next()?; } Ok(()) }

    // ---- Grammar ----

    /// Commands up to one of `ends`, which stays unread. Without ends: up to the end of the text.
    fn list(&mut self, ends: &[&str]) -> Result<List> {
        let _deeper = Deeper::new()?;
        let mut out = vec![];
        loop {
            self.newlines()?;
            for e in ends { if self.is(e)? { return Ok(out); } }
            if *self.peek()? == Token::End { return if ends.is_empty() { Ok(out) } else { incomplete(format!("expected {}", ends[0])) }; }
            let from = self.peeked.as_ref().map_or(self.at, |p| p.1);
            let mut pipelines = vec![(Join::First, self.pipeline()?)];
            loop {
                let join = if self.accept("&&")? { Join::And } else if self.accept("||")? { Join::Or } else { break };
                self.newlines()?;
                pipelines.push((join, self.pipeline()?));
            }
            self.peek()?;
            let to = self.peeked.as_ref().map_or(self.at, |p| p.1);
            let text: String = self.src[from..to.max(from)].iter().collect();
            let background = self.accept("&")?;
            out.push(Item { pipelines, background, text: text.trim().into() });
            if background || self.accept(";")? || *self.peek()? == Token::Newline { continue; }
            let mut ended = *self.peek()? == Token::End;
            for e in ends { ended |= self.is(e)?; }
            if !ended { let t = self.describe()?; return syntax(format!("unexpected {t}")); }
        }
    }
    fn pipeline(&mut self) -> Result<Pipeline> {
        let mut negate = false;
        while self.accept("!")? { negate = !negate; }
        let mut stages = vec![self.command()?];
        while self.accept("|")? { self.newlines()?; stages.push(self.command()?); }
        Ok(Pipeline { negate, stages })
    }
    fn block(&mut self, start: &str, end: &'static str) -> Result<List> { self.expect(start)?; let l = self.body(&[end])?; self.expect(end)?; Ok(l) }
    fn body(&mut self, ends: &[&'static str]) -> Result<List> { let l = self.list(ends)?; if l.is_empty() { let t = self.describe()?; return syntax(format!("unexpected {t}")); } Ok(l) }
    fn command(&mut self) -> Result<Command> {
        let word = keyword(self.peek()?).map(String::from);
        let kind = match word.as_deref() {
            Some("{") => Kind::Brace(self.block("{", "}")?),
            Some("if") => {
                let (mut branches, mut otherwise) = (vec![], None);
                self.next()?;
                loop {
                    let test = self.body(&["then"])?;
                    self.expect("then")?;
                    branches.push((test, self.body(&["fi", "elif", "else"])?));
                    if self.accept("elif")? { continue; }
                    if self.accept("else")? { otherwise = Some(self.body(&["fi"])?); }
                    self.expect("fi")?;
                    break;
                }
                Kind::If { branches, otherwise }
            }
            Some(w @ ("while" | "until")) => { self.next()?; let test = self.body(&["do"])?; Kind::While { until: w == "until", test, body: self.block("do", "done")? } }
            Some("for") => {
                self.next()?;
                let var = self.plain_word("a variable name")?;
                if !is_name(&var) { return syntax(format!("{var} is not a variable name")); }
                self.newlines()?;
                let words = if self.accept("in")? { let mut w = vec![]; while let Token::Word(_) = self.peek()? { if let Token::Word(x) = self.next()? { w.push(x); } } if !self.accept(";")? && *self.peek()? != Token::Newline { self.expect("do")?; } Some(w) } else { self.accept(";")?; None };
                self.newlines()?;
                Kind::For { var, words, body: self.block("do", "done")? }
            }
            Some("case") => {
                self.next()?;
                let word = match self.next()? { Token::Word(w) => w, Token::End => return incomplete("expected a word after case"), _ => return syntax("expected a word after case") };
                self.newlines()?;
                self.expect("in")?;
                let mut arms = vec![];
                loop {
                    self.newlines()?;
                    if self.accept("esac")? { break; }
                    self.accept("(")?;
                    let mut patterns = vec![];
                    loop { match self.next()? { Token::Word(w) => patterns.push(w), Token::End => return incomplete("expected esac"), _ => return syntax("expected a pattern") } if !self.accept("|")? { break; } }
                    self.expect(")")?;
                    arms.push((patterns, self.list(&["esac", ";;"])?));
                    if !self.accept(";;")? { self.newlines()?; self.expect("esac")?; break; }
                }
                Kind::Case { word, arms }
            }
            Some("function") => { self.next()?; let name = self.plain_word("a function name")?; if self.accept("(")? { self.expect(")")?; } self.function(name)? }
            Some("[[") => return syntax("[[ ]] is not supported; use [ ]"),
            Some(w) => return syntax(format!("unexpected {w}")),
            None if self.is("(")? => Kind::Subshell(self.block("(", ")")?),
            None => return self.simple(),
        };
        let mut redirects = vec![];
        while let Token::Redirect(..) = self.peek()? { self.redirect(&mut redirects)?; }
        Ok(Command { kind, redirects })
    }
    fn function(&mut self, name: String) -> Result<Kind> {
        self.newlines()?;
        let body = self.command()?;
        if matches!(body.kind, Kind::Simple(_)) { return syntax(format!("the body of {name} needs {{ }}")); }
        Ok(Kind::Function { name, body: Box::new(body) })
    }
    fn plain_word(&mut self, what: &str) -> Result<String> {
        match &self.next()? { Token::Word(w) if let [Part::Text { text, quoted: false }] = &w[..] => Ok(text.clone()), Token::End => incomplete(format!("expected {what}")), _ => syntax(format!("expected {what}")) }
    }
    fn simple(&mut self) -> Result<Command> {
        let (mut s, mut redirects) = (Simple::default(), vec![]);
        loop {
            match self.peek()? {
                Token::Redirect(..) => self.redirect(&mut redirects)?,
                Token::Word(_) => { let Token::Word(w) = self.next()? else { continue }; match assignment(&w).filter(|_| s.words.is_empty()) { Some(a) => s.assigns.push(a), None => s.words.push(w) } }
                Token::Op("(") if s.words.len() == 1 && s.assigns.is_empty() && redirects.is_empty() && let [Part::Text { text, quoted: false }] = &s.words[0][..] => { let name = text.clone(); self.next()?; self.expect(")")?; return Ok(Command { kind: self.function(name)?, redirects }); }
                _ => break,
            }
        }
        if s == Simple::default() && redirects.is_empty() { return if *self.peek()? == Token::End { incomplete("expected a command") } else { let t = self.describe()?; syntax(format!("unexpected {t}")) }; }
        Ok(Command { kind: Kind::Simple(s), redirects })
    }
    fn redirect(&mut self, out: &mut Vec<Redirect>) -> Result<()> {
        let Token::Redirect(fd, op) = self.next()? else { return Ok(()) };
        // The delimiter of a here-document is not expanded, and any quoting in it counts.
        if op.starts_with("<<") { out.push(Redirect::Here(fd, self.here_document(op == "<<-")?)); return Ok(()); }
        let w = match self.next()? { Token::Word(w) => w, Token::End => return incomplete(format!("expected a file name after {op}")), _ => return syntax(format!("expected a file name after {op}")) };
        let r = match op {
            "<" => Redirect::Read(fd, w), ">" | ">|" => Redirect::Write(fd, w), ">>" => Redirect::Append(fd, w), "<>" => Redirect::ReadWrite(fd, w),
            "&>" => { out.push(Redirect::Write(1, w)); Redirect::Dup(2, 1) }
            _ => match &w[..] { [Part::Text { text, .. }] if text == "-" => Redirect::Close(fd), [Part::Text { text, .. }] if text.len() == 1 && text.as_bytes()[0].is_ascii_digit() => Redirect::Dup(fd, (text.as_bytes()[0] - b'0') as u32), _ => return syntax(format!("expected a descriptor number after {op}")) },
        };
        out.push(r);
        Ok(())
    }
    fn here_document(&mut self, strip_tabs: bool) -> Result<Word> {
        while self.look(0).is_some_and(|c| c == ' ' || c == '\t') { self.at += 1; }
        let from = self.at;
        self.word(Until::Blank)?;
        let raw: String = self.src[from..self.at].iter().collect();
        if raw.is_empty() { return syntax("expected a word after <<"); }
        let end: String = raw.chars().filter(|c| !"'\"\\".contains(*c)).collect();
        // The text starts on the next line, or after the previous here-document of this line.
        let (line, mut at) = match self.here { Some(h) => h, None => { let Some(n) = self.src[self.at..].iter().position(|c| *c == '\n') else { return incomplete(format!("expected {end}")) }; (self.at + n, self.at + n + 1) } };
        let mut text = vec![];
        loop {
            if at >= self.src.len() { return incomplete(format!("expected {end}")); }
            let stop = self.src[at..].iter().position(|c| *c == '\n').map_or(self.src.len(), |n| at + n);
            let l: Vec<char> = self.src[at..stop].iter().copied().skip_while(|c| strip_tabs && *c == '\t').collect();
            at = (stop + 1).min(self.src.len());
            if l.iter().copied().eq(end.chars()) { break; }
            text.extend(l); text.push('\n');
        }
        self.here = Some((line, at));
        if raw != end { return Ok(vec![Part::Text { text: text.into_iter().collect(), quoted: true }]); }
        Parser::new(text).word(Until::End)
    }
}
fn assignment(w: &Word) -> Option<(String, Word)> {
    let Some(Part::Text { text, quoted: false }) = w.first() else { return None };
    let (name, value) = text.split_once('=')?;
    if !is_name(name) { return None; }
    let mut rest = w.clone();
    rest[0] = Part::Text { text: value.into(), quoted: false };
    Some((name.into(), rest))
}
