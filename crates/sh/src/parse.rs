#[derive(Clone, Debug, PartialEq)]
pub enum Part { Text { text: String, quoted: bool }, Var { name: String, quoted: bool } }
pub type Word = Vec<Part>;
#[derive(Clone, Debug, PartialEq)]
pub enum Redirect { Read(u32, Word), Write(u32, Word), Append(u32, Word), Dup(u32, u32) }
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Command { pub assigns: Vec<(String, Word)>, pub words: Vec<Word>, pub redirects: Vec<Redirect> }
/// How a pipeline relates to the next one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Join { And, Or, Then, Background }
pub type Pipeline = Vec<Command>;
type Result<T> = std::result::Result<T, String>;

enum Token { Word(Word), Op(&'static str), Redirect(u32, &'static str) }

struct Lexer<'a> { rest: std::iter::Peekable<std::str::Chars<'a>> }
impl Lexer<'_> {
    fn eat(&mut self, c: char) -> bool { self.rest.next_if_eq(&c).is_some() }
    fn name(&mut self) -> Result<Option<String>> {
        if self.eat('(') { return Err("command substitution $(...) is not supported yet".into()); }
        if self.eat('{') {
            let mut n = String::new();
            loop { match self.rest.next() { Some('}') if !n.is_empty() => return Ok(Some(n)), Some(c) if c.is_alphanumeric() || c == '_' || c == '?' => n.push(c), _ => return Err("unsupported or unfinished ${...}".into()) } }
        }
        if let Some(c) = self.rest.next_if(|c| matches!(c, '?' | '$' | '#' | '@' | '!' | '0'..='9')) { return Ok(Some(c.into())); }
        let mut n = String::new();
        while let Some(c) = self.rest.next_if(|c| c.is_alphanumeric() || *c == '_') { n.push(c); }
        Ok((!n.is_empty()).then_some(n))
    }
    fn word(&mut self) -> Result<Word> {
        let mut w: Word = vec![];
        fn add(w: &mut Word, c: char, q: bool) { if let Some(Part::Text { text, quoted }) = w.last_mut() && *quoted == q { text.push(c) } else { w.push(Part::Text { text: c.into(), quoted: q }) } }
        while let Some(&c) = self.rest.peek() {
            if c.is_whitespace() || "|&;<>()".contains(c) { break; }
            self.rest.next();
            match c {
                '\\' => match self.rest.next() { Some('\n') => {} Some(c) => add(&mut w, c, true), None => return Err("nothing after \\".into()) },
                '\'' => { w.push(Part::Text { text: String::new(), quoted: true }); loop { match self.rest.next() { Some('\'') => break, Some(c) => add(&mut w, c, true), None => return Err("missing closing '".into()) } } }
                '"' => {
                    w.push(Part::Text { text: String::new(), quoted: true });
                    loop {
                        match self.rest.next() {
                            Some('"') => break,
                            Some('\\') => match self.rest.next() { Some('\n') => {} Some(c @ ('"' | '\\' | '$' | '`')) => add(&mut w, c, true), Some(c) => { add(&mut w, '\\', true); add(&mut w, c, true) } None => return Err("missing closing \"".into()) },
                            Some('$') => match self.name()? { Some(name) => w.push(Part::Var { name, quoted: true }), None => add(&mut w, '$', true) },
                            Some('`') => return Err("command substitution `...` is not supported yet".into()),
                            Some(c) => add(&mut w, c, true),
                            None => return Err("missing closing \"".into()),
                        }
                    }
                }
                '$' => match self.name()? { Some(name) => w.push(Part::Var { name, quoted: false }), None => add(&mut w, '$', false) },
                '`' => return Err("command substitution `...` is not supported yet".into()),
                c => add(&mut w, c, false),
            }
        }
        Ok(w)
    }
    fn next(&mut self) -> Result<Option<Token>> {
        loop {
            while self.rest.next_if(|c| c.is_whitespace() && *c != '\n').is_some() {}
            let mut ahead = self.rest.clone();
            if ahead.next() == Some('\\') && ahead.next() == Some('\n') { self.rest = ahead; continue; }
            break;
        }
        let Some(&c) = self.rest.peek() else { return Ok(None) };
        let two = |l: &mut Self, c, a, b| { l.rest.next(); if l.eat(c) { a } else { b } };
        Ok(Some(match c {
            '#' => { while self.rest.next_if(|c| *c != '\n').is_some() {} return self.next(); }
            '\n' => { self.rest.next(); Token::Op("\n") }
            '|' => Token::Op(two(self, '|', "||", "|")),
            '&' => Token::Op(two(self, '&', "&&", "&")),
            ';' => Token::Op(two(self, ';', ";;", ";")),
            '(' | ')' => return Err("subshells ( ) are not supported yet".into()),
            '<' => { self.rest.next(); if self.eat('<') { return Err("here-documents << are not supported yet".into()); } Token::Redirect(0, "<") }
            '>' => Token::Redirect(1, self.output()),
            c => {
                // A digit directly before < or > names the descriptor.
                let mut ahead = self.rest.clone();
                ahead.next();
                if let (Some(fd), Some('<' | '>')) = (c.to_digit(10), ahead.next()) { self.rest.next(); return Ok(Some(if self.eat('<') { Token::Redirect(fd, "<") } else { Token::Redirect(fd, self.output()) })); }
                Token::Word(self.word()?)
            }
        }))
    }
    fn output(&mut self) -> &'static str { self.rest.next(); if self.eat('>') { ">>" } else if self.eat('&') { ">&" } else { ">" } }
}

pub fn parse(src: &str) -> Result<Vec<(Pipeline, Join)>> {
    let mut lex = Lexer { rest: src.chars().peekable() };
    let (mut list, mut pipeline, mut cmd): (Vec<(Pipeline, Join)>, Pipeline, Command) = Default::default();
    // After `|`, `&&` or `||` another command must follow, possibly on the next line.
    let mut expecting = None;
    while let Some(t) = lex.next()? {
        match t {
            Token::Word(w) => { expecting = None; match assignment(&w).filter(|_| cmd.words.is_empty()) { Some(a) => cmd.assigns.push(a), None => cmd.words.push(w) } }
            Token::Redirect(fd, op) => {
                expecting = None;
                let Some(Token::Word(w)) = lex.next()? else { return Err(format!("expected a file name after {op}")) };
                cmd.redirects.push(match op {
                    "<" => Redirect::Read(fd, w), ">" => Redirect::Write(fd, w), ">>" => Redirect::Append(fd, w),
                    _ => match &w[..] { [Part::Text { text, .. }] if text.len() == 1 && text.as_bytes()[0].is_ascii_digit() => Redirect::Dup(fd, (text.as_bytes()[0] - b'0') as u32), _ => return Err("expected a descriptor number after >&".into()) },
                });
            }
            Token::Op(op) => {
                let empty = cmd == Command::default();
                if empty && op == "\n" { continue; }
                if empty || op == ";;" { return Err(format!("unexpected {op}")); }
                pipeline.push(std::mem::take(&mut cmd));
                let join = match op { "|" => { expecting = Some("|"); continue; } "&&" => Join::And, "||" => Join::Or, "&" => Join::Background, _ => Join::Then };
                if matches!(join, Join::And | Join::Or) { expecting = Some(op); }
                list.push((std::mem::take(&mut pipeline), join));
            }
        }
    }
    if let Some(op) = expecting { return Err(format!("expected a command after {op}")); }
    if cmd != Command::default() { pipeline.push(cmd); }
    if !pipeline.is_empty() { list.push((pipeline, Join::Then)); }
    Ok(list)
}
fn assignment(w: &Word) -> Option<(String, Word)> {
    let Some(Part::Text { text, quoted: false }) = w.first() else { return None };
    let (name, value) = text.split_once('=')?;
    if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) || !name.chars().all(|c| c.is_alphanumeric() || c == '_') { return None; }
    let mut rest = w.clone();
    rest[0] = Part::Text { text: value.into(), quoted: false };
    Some((name.into(), rest))
}
