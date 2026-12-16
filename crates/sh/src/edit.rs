use unicode_width::UnicodeWidthChar;

#[derive(Debug, PartialEq)]
pub enum Action { Redraw, Submit(String), Cancel, Eof, Complete, Clear }

/// Line editor state. Knows nothing about the terminal; `draw` returns what to print.
pub struct Editor { line: Vec<char>, at: usize, history: Vec<String>, /** Position in history, and the unfinished line to return to. */ browsing: Option<(usize, Vec<char>)>, pending: Vec<u8>, cursor_row: usize }
const SPECIAL: &str = " \t'\"\\$&|;<>()*?[]#~`!{}";

impl Editor {
    pub fn new(history: Vec<String>) -> Editor { Editor { line: vec![], at: 0, history, browsing: None, pending: vec![], cursor_row: 0 } }
    pub fn text(&self) -> String { self.line.iter().collect() }
    pub fn history(&self) -> &[String] { &self.history }
    pub fn remember(&mut self, s: &str) { if self.history.last().is_none_or(|l| l != s) { self.history.push(s.into()); } }
    /// Input that arrived after the line just submitted.
    pub fn has_pending(&self) -> bool { !self.pending.is_empty() }

    /// Handles input up to and including the first submitted line. The rest waits for the next call.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Action> {
        self.pending.extend_from_slice(bytes);
        let mut out = vec![];
        while let Some((key, n)) = next_key(&self.pending) {
            self.pending.drain(..n);
            let a = self.key(key);
            let stop = !matches!(a, Action::Redraw);
            if out.last() != Some(&a) { out.push(a); }
            if stop { break; }
        }
        out
    }
    fn key(&mut self, k: Key) -> Action {
        match k {
            Key::Char(c) => { self.line.insert(self.at, c); self.at += 1; }
            Key::Left => self.at = self.at.saturating_sub(1),
            Key::Right => self.at = (self.at + 1).min(self.line.len()),
            Key::Home => self.at = 0,
            Key::End => self.at = self.line.len(),
            Key::WordLeft => self.at = self.word_start(),
            Key::WordRight => { while self.at < self.line.len() && self.line[self.at] == ' ' { self.at += 1; } while self.at < self.line.len() && self.line[self.at] != ' ' { self.at += 1; } }
            Key::Backspace => if self.at > 0 { self.at -= 1; self.line.remove(self.at); },
            Key::Delete => if self.at < self.line.len() { self.line.remove(self.at); },
            Key::Ctrl('D') if self.line.is_empty() => return Action::Eof,
            Key::Ctrl('D') => if self.at < self.line.len() { self.line.remove(self.at); },
            Key::Ctrl('K') => self.line.truncate(self.at),
            Key::Ctrl('U') => { self.line.drain(..self.at); self.at = 0; }
            Key::Ctrl('W') => { let s = self.word_start(); self.line.drain(s..self.at); self.at = s; }
            Key::Ctrl('C') => { self.clear(); return Action::Cancel; }
            Key::Ctrl('L') => { self.cursor_row = 0; return Action::Clear; }
            Key::Up => self.browse(-1),
            Key::Down => self.browse(1),
            Key::Tab => return Action::Complete,
            Key::Enter => { let s = self.text(); self.clear(); return Action::Submit(s); }
            Key::Ctrl(_) | Key::Unknown => {}
        }
        Action::Redraw
    }
    fn clear(&mut self) { self.line.clear(); self.at = 0; self.browsing = None; }
    fn word_start(&self) -> usize { let mut i = self.at; while i > 0 && self.line[i - 1] == ' ' { i -= 1; } while i > 0 && self.line[i - 1] != ' ' { i -= 1; } i }
    fn browse(&mut self, step: isize) {
        let (i, draft) = self.browsing.take().unwrap_or_else(|| (self.history.len(), self.line.clone()));
        let j = i.saturating_add_signed(step).min(self.history.len());
        self.line = self.history.get(j).map_or_else(|| draft.clone(), |h| h.chars().collect());
        self.at = self.line.len();
        self.browsing = (j < self.history.len()).then_some((j, draft));
    }
    /// The word before the cursor without its quoting, and whether it is a command name.
    pub fn word(&self) -> (String, bool) { let (s, w) = self.raw_word(); let before: String = self.line[..s].iter().collect(); let b = before.trim_end(); (w, b.is_empty() || b.ends_with(['|', '&', ';'])) }
    fn raw_word(&self) -> (usize, String) {
        let (mut start, mut w, mut i) = (0, String::new(), 0);
        while i < self.at { match self.line[i] { '\\' if i + 1 < self.at => { i += 1; w.push(self.line[i]); } ' ' | '|' | '&' | ';' | '<' | '>' => { w.clear(); start = i + 1; } c => w.push(c) } i += 1; }
        (start, w)
    }
    /// Extends the word as far as all candidates agree; a single candidate is finished with a space (or stays open after `/`).
    pub fn complete(&mut self, candidates: &[String]) -> bool {
        let Some(first) = candidates.first() else { return false };
        let common = candidates.iter().skip(1).fold(first.chars().count(), |n, c| first.chars().zip(c.chars()).take(n).take_while(|(a, b)| a == b).count());
        let (start, word) = self.raw_word();
        if candidates.len() > 1 && common <= word.chars().count() { return false; }
        let mut new: Vec<char> = first.chars().take(common).flat_map(|c| SPECIAL.contains(c).then_some('\\').into_iter().chain([c])).collect();
        if candidates.len() == 1 && !first.ends_with('/') { new.push(' '); }
        let n = new.len();
        self.line.splice(start..self.at, new);
        self.at = start + n;
        true
    }
    /// The cursor is about to move to a fresh line.
    pub fn moved_to_new_line(&mut self) { self.cursor_row = 0; }
    /// Repaints the prompt and line. `prompt_width` excludes colour codes.
    pub fn draw(&mut self, prompt: &str, prompt_width: usize, cols: usize) -> String {
        let cols = cols.max(2);
        let width = |s: &[char]| s.iter().map(|c| c.width().unwrap_or(0)).sum::<usize>() + prompt_width;
        let up = |n: usize| if n > 0 { format!("\x1b[{n}A") } else { String::new() };
        let mut out = format!("{}\r\x1b[J{prompt}{}", up(self.cursor_row), self.text());
        let end = width(&self.line);
        // Terminals leave the cursor hanging after the last column; force the wrap so positions are predictable.
        if end > 0 && end.is_multiple_of(cols) { out.push_str("\r\n"); }
        let (pos, end_row) = (width(&self.line[..self.at]), end / cols);
        self.cursor_row = pos / cols;
        out.push_str(&up(end_row - self.cursor_row));
        out.push('\r');
        if !pos.is_multiple_of(cols) { out.push_str(&format!("\x1b[{}C", pos % cols)); }
        out
    }
}

enum Key { Char(char), Left, Right, Up, Down, Home, End, WordLeft, WordRight, Backspace, Delete, Tab, Enter, Ctrl(char), Unknown }
/// Decodes one key and its length, or None while a sequence is still incomplete.
fn next_key(b: &[u8]) -> Option<(Key, usize)> {
    Some(match *b.first()? {
        b'\r' | b'\n' => (Key::Enter, 1), b'\t' => (Key::Tab, 1), 0x7f | 8 => (Key::Backspace, 1), 1 => (Key::Home, 1), 5 => (Key::End, 1), 2 => (Key::Left, 1), 6 => (Key::Right, 1), 16 => (Key::Up, 1), 14 => (Key::Down, 1),
        0x1b => match b.get(1)? {
            b'[' | b'O' => {
                let n = b[2..].iter().position(|c| (0x40..0x7f).contains(c))? + 3;
                let key = match (&b[2..n - 1], b[n - 1]) { (b"", b'A') => Key::Up, (b"", b'B') => Key::Down, (b"", b'C') => Key::Right, (b"", b'D') => Key::Left, (b"1;5" | b"1;3", b'C') => Key::WordRight, (b"1;5" | b"1;3", b'D') => Key::WordLeft, (_, b'H') | (b"1", b'~') => Key::Home, (_, b'F') | (b"4", b'~') => Key::End, (b"3", b'~') => Key::Delete, _ => Key::Unknown };
                (key, n)
            }
            b'b' => (Key::WordLeft, 2), b'f' => (Key::WordRight, 2), _ => (Key::Unknown, 2),
        },
        c if c < 32 => (Key::Ctrl((c + 64) as char), 1),
        _ => match std::str::from_utf8(&b[..b.len().min(4)]) { Ok(s) => first(s)?, Err(e) if e.valid_up_to() > 0 => first(std::str::from_utf8(&b[..e.valid_up_to()]).ok()?)?, Err(e) if e.error_len().is_none() => return None, Err(_) => (Key::Unknown, 1) },
    })
}
fn first(s: &str) -> Option<(Key, usize)> { s.chars().next().map(|c| (Key::Char(c), c.len_utf8())) }
