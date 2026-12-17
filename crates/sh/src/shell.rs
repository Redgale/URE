//! Running commands.
use crate::{builtins, edit::{Action, Editor}, expand::{Scope, expand_all, expand_one, matches, pattern}, parse::{self, Command, Item, Join, Kind, List, Part, Pipeline, Redirect, Simple, Word, parse}};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, rc::Rc};
use unicode_width::UnicodeWidthStr;
use ure_sys::{Code, ExitStatus, Fd, Grant, OpenFlags, Pid, Req, Signal, SpawnArgs, Val, Whence, close, list, open, read, read_to_end, sys, write_all};

const SELF: &str = "/system/bin/sh";
const STATE: &str = "URE_SHELL_STATE";
/// Functions calling functions. More would exhaust the program's stack.
const MAX_CALLS: usize = 200;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Var { pub value: String, pub exported: bool, pub readonly: bool }
#[derive(Clone, Serialize, Deserialize)]
pub struct Job { pub id: usize, pub pids: Vec<Pid>, pub text: String }
/// Why the commands that follow are not run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Flow { Break(u32), Continue(u32), Return, Exit, /** Ctrl-C */ Interrupt }
enum Line { Text(String), Cancelled, End }
type Io = [Fd; 3];

pub struct Shell {
    pub vars: BTreeMap<String, Var>, pub functions: BTreeMap<String, Rc<Command>>, pub args: Vec<String>, pub status: i32, pub jobs: Vec<Job>,
    pub history: Vec<String>, pub flow: Option<Flow>, pub tty: bool, pub cwd: String, pub options: BTreeSet<char>, pub on_exit: Option<String>, pub last_background: Option<Pid>,
    /// Descriptors that commands use for input, output and errors.
    pub io: Io,
    /// What `local` has hidden, for each function being called.
    pub locals: Vec<BTreeMap<String, Option<Var>>>,
    pub loops: u32, /** Being sourced or called, so `return` means something. */ pub returns: u32,
    /// Inside a condition, where `set -e` does not apply.
    tested: u32,
    /// Programs that Ctrl-C reaches, and how often it was pressed so far.
    foreground: Vec<Pid>, interrupts: u64,
    /// `$$`, which stays the same in subshells, and the real one.
    id: Pid, pid: Pid, files: u32,
    /// Code of the latest `$(...)`, which an assignment alone takes over.
    substituted: Option<i32>,
    /// Place within `-abc` for `getopts`.
    pub option_at: (usize, usize),
}
/// What another `sh` needs to continue as this one.
#[derive(Serialize, Deserialize)]
struct State { vars: BTreeMap<String, Var>, functions: Vec<(String, Command)>, args: Vec<String>, status: i32, jobs: Vec<Job>, history: Vec<String>, options: BTreeSet<char>, last_background: Option<Pid>, id: Pid, run: List }

impl Scope for Shell {
    fn var(&self, n: &str) -> Option<String> {
        match n {
            "?" => Some(self.status.to_string()), "#" => Some(self.args.len().saturating_sub(1).to_string()), "$" => Some(self.id.to_string()), "!" => self.last_background.map(|p| p.to_string()), "-" => Some(self.options.iter().collect()),
            _ => match n.parse::<usize>() { Ok(i) => self.args.get(i).cloned(), Err(_) => self.vars.get(n).map(|v| v.value.clone()) },
        }
    }
    fn set(&mut self, name: &str, value: String) -> Result<(), String> {
        let all = self.options.contains(&'a');
        let v = self.vars.entry(name.into()).or_default();
        if v.readonly { return Err(format!("{name}: read only")); }
        v.value = value; v.exported |= all;
        Ok(())
    }
    fn args(&self) -> Vec<String> { self.args.get(1..).unwrap_or_default().to_vec() }
    fn list(&self, dir: &str) -> Vec<(String, bool)> { list(dir).unwrap_or_default().into_iter().map(|e| (e.name, e.kind == ure_sys::NodeKind::Dir)).collect() }
    fn output_of(&mut self, l: &List) -> Result<String, String> {
        let fd = self.temporary(&[])?;
        self.with_io([self.io[0], fd, self.io[2]], |s| s.subshell(|s| s.list(l)));
        self.substituted = Some(self.status);
        let out = sys(Req::Seek { fd, offset: 0, whence: Whence::Set }).and_then(|_| read_to_end(fd));
        close(fd);
        let mut out = String::from_utf8_lossy(&out.map_err(|e| e.to_string())?).into_owned();
        out.truncate(out.trim_end_matches('\n').len());
        Ok(out)
    }
    fn option(&self, flag: char) -> bool { self.options.contains(&flag) }
}
enum Stage { Running(Pid), Done(i32) }
/// A simple command after expansion.
struct Ready { argv: Vec<String>, assigns: Vec<(String, String)> }
impl Ready {
    fn as_command(&self, redirects: &[Redirect]) -> Command {
        let word = |s: &String| -> Word { vec![Part::Text { text: s.clone(), quoted: true }] };
        Command { kind: Kind::Simple(Simple { assigns: self.assigns.iter().map(|(k, v)| (k.clone(), word(v))).collect(), words: self.argv.iter().map(word).collect() }), redirects: redirects.to_vec() }
    }
}

impl Shell {
    pub fn new(args: Vec<String>, env: impl Iterator<Item = (String, String)>) -> Shell {
        let cwd = sys(Req::Getcwd).and_then(Val::text).unwrap_or("/".into());
        let tty = [0, 1].iter().all(|fd| sys(Req::TtySize { fd: *fd }).is_ok());
        let pid = sys(Req::Getpid).and_then(Val::num).unwrap_or_default() as Pid;
        let vars = env.map(|(k, value)| (k, Var { value, exported: true, readonly: false })).collect();
        Shell { vars, functions: BTreeMap::new(), args, status: 0, jobs: vec![], history: vec![], flow: None, tty, cwd, options: BTreeSet::new(), on_exit: None, last_background: None, io: [0, 1, 2], locals: vec![], loops: 0, returns: 0, tested: 0, foreground: vec![], interrupts: 0, id: pid, pid, files: 0, substituted: None, option_at: (0, 0) }
    }
    pub fn error(&self, what: impl std::fmt::Display) { self.error_to(self.io[2], what); }
    fn error_to(&self, fd: Fd, what: impl std::fmt::Display) { write_all(fd, format!("sh: {what}\n").as_bytes()).ok(); }
    /// An error that ends a script, but not an interactive shell.
    fn fail(&mut self, what: impl std::fmt::Display, code: i32) { self.error(what); self.status = code; if !self.tty { self.flow = Some(Flow::Exit); } }

    /// Runs source text.
    pub fn run(&mut self, src: &str) -> i32 { match parse(src) { Err(e) => self.fail(e, 2), Ok(l) => self.list(&l) } self.status }
    /// Ends the shell: runs the EXIT trap and returns the code.
    pub fn finish(&mut self) -> i32 {
        self.flow = None;
        if let Some(t) = self.on_exit.take() { let code = self.status; self.run(&t); if self.flow.take() != Some(Flow::Exit) { self.status = code; } }
        self.status
    }
    fn list(&mut self, l: &List) {
        for i in l { if i.background { self.background(i) } else { self.item(i) }
            if self.flow.is_some() { return; } }
    }
    fn item(&mut self, item: &Item) {
        let n = item.pipelines.len();
        for (i, (join, p)) in item.pipelines.iter().enumerate() {
            if match join { Join::First => false, Join::And => self.status != 0, Join::Or => self.status == 0 } { continue; }
            let last = i + 1 == n;
            self.tested += !last as u32;
            self.pipeline(p);
            self.tested -= !last as u32;
            if self.flow.is_some() { return; }
        }
    }
    fn pipeline(&mut self, p: &Pipeline) {
        self.tested += p.negate as u32;
        if let [one] = &p.stages[..] { self.command(one) } else { let (codes, _) = self.connect(&p.stages, false); self.status = if self.options.contains(&'P') { codes.iter().rev().find(|c| **c != 0).copied().unwrap_or(0) } else { codes.last().copied().unwrap_or(0) }; }
        self.tested -= p.negate as u32;
        // The program may have ended by itself just when Ctrl-C was pressed.
        if self.flow == Some(Flow::Interrupt) { self.status = 130; }
        if p.negate { if self.flow.is_none() { self.status = (self.status == 0) as i32; } return; }
        let checked = p.stages.len() > 1 || matches!(p.stages[0].kind, Kind::Simple(_) | Kind::Subshell(_));
        if self.status != 0 && checked && self.tested == 0 && self.flow.is_none() && self.options.contains(&'e') { self.flow = Some(Flow::Exit); }
    }
    /// Runs the stages at the same time. Returns their codes, or for a background pipeline their processes.
    fn connect(&mut self, stages: &[Command], background: bool) -> (Vec<i32>, Vec<Pid>) {
        let (mut started, mut input) = (vec![], self.io[0]);
        let before = self.foreground.len();
        for (i, c) in stages.iter().enumerate() {
            let (last, mine) = (i + 1 == stages.len(), input);
            let mut io = [input, self.io[1], self.io[2]];
            if !last { match sys(Req::Pipe) { Ok(Val::Fds(r, w)) => { io[1] = w; input = r; } _ => { self.error("cannot create a pipe"); started.push(Stage::Done(1)); if i > 0 { close(mine); } break; } } }
            let stage = self.with_io(io, |s| s.stage(c, last && !background));
            if let Stage::Running(p) = stage && !background { self.foreground.push(p); }
            started.push(stage);
            // The next stage sees the end of its input only when nobody else holds the writing end.
            if i > 0 { close(mine); }
            if !last { close(io[1]); }
        }
        if background { return (vec![], started.iter().filter_map(|s| match s { Stage::Running(p) => Some(*p), Stage::Done(_) => None }).collect()); }
        self.foreground.truncate(before);
        let pids: Vec<Pid> = started.iter().filter_map(|s| match s { Stage::Running(p) => Some(*p), _ => None }).collect();
        let mut codes = self.wait_all(&pids).into_iter();
        (started.iter().map(|s| match s { Stage::Running(_) => codes.next().unwrap_or(127), Stage::Done(c) => *c }).collect(), pids)
    }
    /// One part of a pipeline. Programs start at once. Shell code runs `here` after everything else has started, or else in another shell.
    fn stage(&mut self, c: &Command, here: bool) -> Stage {
        let inner = match &c.kind {
            Kind::Simple(s) => match self.expand(s) {
                Err(e) => { self.error(e); return Stage::Done(1); }
                Ok(r) if r.argv.first().is_some_and(|n| !self.is_ours(n)) => return match self.redirect(&c.redirects) { Err(e) => { self.error(e); Stage::Done(1) } Ok((io, opened)) => { let st = self.start(&r, io, None); opened.into_iter().for_each(close); st } },
                Ok(r) => r.as_command(&c.redirects),
            },
            _ => c.clone(),
        };
        if here { self.show_foreground(); self.subshell(|s| s.command(&inner)); return Stage::Done(self.status); }
        let text = match &inner.kind { Kind::Simple(_) => "command", _ => "commands" };
        self.start_shell(vec![Item { pipelines: vec![(Join::First, Pipeline { negate: false, stages: vec![inner] })], background: false, text: String::new() }], text)
    }
    /// Another shell that continues with this one's state.
    fn start_shell(&self, run: List, text: &str) -> Stage {
        let state = State { vars: self.vars.clone(), functions: self.functions.iter().map(|(k, v)| (k.clone(), (**v).clone())).collect(), args: self.args.clone(), status: self.status, jobs: self.jobs.clone(), history: self.history.clone(), options: self.options.clone(), last_background: self.last_background, id: self.id, run };
        let hex: String = ure_sys::encode(&state).iter().map(|b| format!("{b:02x}")).collect();
        self.start(&Ready { argv: vec![SELF.into(), "--state".into(), text.into()], assigns: vec![(STATE.into(), hex)] }, self.io, None)
    }
    /// The other end of `start_shell`.
    pub fn resume(&mut self) -> i32 {
        let hex = self.vars.remove(STATE).map(|v| v.value).unwrap_or_default();
        let bytes: Vec<u8> = hex.as_bytes().chunks(2).filter_map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()).collect();
        let Ok(s) = ure_sys::decode::<State>(&bytes) else { self.error("--state is only for the shell itself"); return 2 };
        (self.vars, self.functions, self.args, self.status, self.jobs, self.history, self.options, self.last_background, self.id) = (s.vars, s.functions.into_iter().map(|(k, v)| (k, Rc::new(v))).collect(), s.args, s.status, s.jobs, s.history, s.options, s.last_background, s.id);
        self.tty = false;
        self.list(&s.run);
        self.finish()
    }
    fn background(&mut self, item: &Item) {
        // Without a terminal nobody could give a background program its input back.
        let null = if self.tty { None } else { open("/dev/null", OpenFlags { read: true, ..OpenFlags::default() }).ok() };
        let io = [null.unwrap_or(self.io[0]), self.io[1], self.io[2]];
        let pids = self.with_io(io, |s| match &item.pipelines[..] {
            [(_, p)] if !p.negate => s.connect(&p.stages, true).1,
            _ => match s.start_shell(vec![Item { background: false, ..item.clone() }], &item.text) { Stage::Running(p) => vec![p], Stage::Done(_) => vec![] },
        });
        if let Some(n) = null { close(n); }
        self.status = 0;
        let Some(last) = pids.last() else { return };
        self.last_background = Some(*last);
        let id = self.jobs.last().map_or(1, |j| j.id + 1);
        if self.tty { write_all(2, format!("[{id}] {last}\n").as_bytes()).ok(); }
        self.jobs.push(Job { id, pids, text: item.text.clone() });
    }

    // ---- Single commands ----

    pub fn with_io<T>(&mut self, io: Io, f: impl FnOnce(&mut Self) -> T) -> T { let old = std::mem::replace(&mut self.io, io); let r = f(self); self.io = old; r }
    /// Runs something whose changes to the shell do not last.
    fn subshell(&mut self, f: impl FnOnce(&mut Self)) {
        let saved = (self.vars.clone(), self.functions.clone(), self.args.clone(), self.options.clone(), self.cwd.clone(), self.on_exit.take(), std::mem::take(&mut self.locals), std::mem::take(&mut self.loops), std::mem::take(&mut self.returns));
        f(self);
        let interrupted = self.flow == Some(Flow::Interrupt);
        if interrupted { self.on_exit = None; } else { self.finish(); }
        self.flow = interrupted.then_some(Flow::Interrupt);
        let cwd = std::mem::take(&mut self.cwd);
        (self.vars, self.functions, self.args, self.options, self.cwd, self.on_exit, self.locals, self.loops, self.returns) = saved;
        if cwd != self.cwd && let Err(e) = sys(Req::Chdir { path: self.cwd.clone() }) { self.error(format!("cannot return to {}: {e}", self.cwd)); }
    }
    /// An empty file that has no name. Holds output of any length, unlike a pipe that only this shell would read.
    fn temporary(&mut self, content: &[u8]) -> Result<Fd, String> {
        self.files += 1;
        let path = format!("/tmp/.sh-{}-{}", self.pid, self.files);
        let make = || { let fd = open(&path, OpenFlags { read: true, write: true, create: true, truncate: true, ..OpenFlags::default() })?; sys(Req::Unlink { at: path.as_str().into() })?; if !content.is_empty() { write_all(fd, content)?; sys(Req::Seek { fd, offset: 0, whence: Whence::Set })?; } Ok(fd) };
        make().map_err(|e: ure_sys::Error| format!("cannot use /tmp: {e}"))
    }
    /// Descriptors after redirection, and those to close afterwards.
    fn redirect(&mut self, redirects: &[Redirect]) -> Result<(Io, Vec<Fd>), String> {
        let (mut io, mut opened) = (self.io, vec![]);
        let r = redirects.iter().try_for_each(|r| {
            const ONLY: &str = "only descriptors 0, 1 and 2 can be redirected";
            let (to, word, flags) = match r {
                Redirect::Dup(to, from) => { let from = *io.get(*from as usize).ok_or(ONLY)?; *io.get_mut(*to as usize).ok_or(ONLY)? = from; return Ok(()); }
                Redirect::Here(to, w) => { let text = expand_one(w, self)?; let fd = self.temporary(text.as_bytes())?; opened.push(fd); *io.get_mut(*to as usize).ok_or(ONLY)? = fd; return Ok(()); }
                Redirect::Close(to) => (to, &vec![Part::Text { text: "/dev/null".into(), quoted: true }], OpenFlags { read: true, write: true, ..OpenFlags::default() }),
                Redirect::Read(to, w) => (to, w, OpenFlags { read: true, ..OpenFlags::default() }),
                Redirect::ReadWrite(to, w) => (to, w, OpenFlags { read: true, write: true, create: true, ..OpenFlags::default() }),
                Redirect::Write(to, w) => (to, w, OpenFlags { write: true, create: true, truncate: true, ..OpenFlags::default() }),
                Redirect::Append(to, w) => (to, w, OpenFlags { write: true, create: true, append: true, ..OpenFlags::default() }),
            };
            let path = expand_one(word, self)?;
            let fd = open(&path, flags).map_err(|e| format!("{path}: {}", e.code.text()))?;
            opened.push(fd);
            *io.get_mut(*to as usize).ok_or(ONLY)? = fd;
            Ok(())
        });
        match r { Ok(()) => Ok((io, opened)), Err(e) => { opened.into_iter().for_each(close); Err(e) } }
    }
    fn command(&mut self, c: &Command) {
        match &c.kind {
            Kind::Simple(s) => return self.simple(s, &c.redirects),
            Kind::Function { name, body } => { self.functions.insert(name.clone(), Rc::new((**body).clone())); self.status = 0; return; }
            _ => {}
        }
        match self.redirect(&c.redirects) {
            Err(e) => { self.error(e); self.status = 1; }
            Ok((io, opened)) => { self.with_io(io, |s| s.compound(&c.kind)); opened.into_iter().for_each(close); }
        }
    }
    /// Runs a condition. None when the commands after it must not run either.
    fn test(&mut self, l: &List) -> Option<bool> { self.tested += 1; self.list(l); self.tested -= 1; self.flow.is_none().then_some(self.status == 0) }
    fn compound(&mut self, k: &Kind) {
        match k {
            Kind::Brace(l) => self.list(l),
            Kind::Subshell(l) => self.subshell(|s| s.list(l)),
            Kind::If { branches, otherwise } => {
                for (test, then) in branches { match self.test(test) { None => return, Some(true) => return self.list(then), Some(false) => {} } }
                self.status = 0;
                if let Some(l) = otherwise { self.list(l); }
            }
            Kind::For { var, words, body } => {
                let values = match words { None => self.args(), Some(w) => match expand_all(w, self) { Ok(v) => v, Err(e) => return self.fail(e, 1) } };
                self.status = 0;
                self.loops += 1;
                for v in values { if let Err(e) = self.set(var, v) { self.fail(e, 1); break; } self.list(body); if self.leaves_loop() { break; } }
                self.loops -= 1;
            }
            Kind::While { until, test, body } => {
                let mut last = 0;
                self.loops += 1;
                loop {
                    let t = self.test(test);
                    if t.is_none() { if self.leaves_loop() { last = self.status; break; } continue; }
                    if t == Some(*until) { break; }
                    self.list(body);
                    last = self.status;
                    if self.leaves_loop() { break; }
                }
                self.loops -= 1;
                // Leaving through `return`, `exit` or Ctrl-C has set its own status.
                if self.flow.is_none() { self.status = last; }
            }
            Kind::Case { word, arms } => {
                let mut choose = || -> Result<Option<&List>, String> { let w: Vec<char> = expand_one(word, self)?.chars().collect(); for (patterns, body) in arms { for p in patterns { if matches(&pattern(p, self)?, &w) { return Ok(Some(body)); } } } Ok(None) };
                let chosen = choose();
                match chosen { Err(e) => self.fail(e, 1), Ok(body) => { self.status = 0; if let Some(b) = body { self.list(b); } } }
            }
            Kind::Simple(_) | Kind::Function { .. } => {}
        }
    }
    /// After one round of a loop: whether it ends here.
    fn leaves_loop(&mut self) -> bool {
        if self.flow.is_none() { self.show_foreground(); }
        match self.flow {
            None => false,
            Some(Flow::Continue(n)) if n <= 1 => { self.flow = None; false }
            Some(Flow::Continue(n)) => { self.flow = Some(Flow::Continue(n - 1)); true }
            Some(Flow::Break(n)) => { self.flow = (n > 1).then(|| Flow::Break(n - 1)); true }
            Some(_) => true,
        }
    }
    fn is_ours(&self, name: &str) -> bool { self.functions.contains_key(name) || builtins::is_builtin(name) }
    fn expand(&mut self, s: &Simple) -> Result<Ready, String> {
        self.substituted = None;
        let argv = expand_all(&s.words, self)?;
        let mut assigns = vec![];
        for (k, w) in &s.assigns {
            let v = expand_one(w, self)?;
            // `A=1 B=$A` sees the new value.
            if argv.is_empty() { self.set(k, v)?; } else { assigns.push((k.clone(), v)); }
        }
        if self.options.contains(&'x') { let t: Vec<String> = assigns.iter().map(|(k, v)| format!("{k}={v}")).chain(argv.iter().cloned()).collect(); if !t.is_empty() { write_all(self.io[2], format!("+ {}\n", t.join(" ")).as_bytes()).ok(); } }
        Ok(Ready { argv, assigns })
    }
    fn simple(&mut self, s: &Simple, redirects: &[Redirect]) {
        let mut r = match self.expand(s) { Ok(r) => r, Err(e) => return self.fail(e, 1) };
        let substituted = self.substituted;
        let (io, opened) = match self.redirect(redirects) { Ok(r) => r, Err(e) => { self.error(e); self.status = 1; return; } };
        // `exec` alone keeps its redirections; with a program it is the last thing this shell does.
        if r.argv.first().is_some_and(|n| n == "exec") {
            r.argv.remove(0);
            if r.argv.is_empty() { self.io = io; self.status = 0; return; }
            self.status = match self.start(&r, io, None) { Stage::Running(p) => self.wait(&[p]), Stage::Done(c) => c };
            self.on_exit = None; self.flow = self.flow.or(Some(Flow::Exit));
        } else {
            // `command` skips functions.
            let direct = r.argv.len() > 1 && r.argv[0] == "command" && !r.argv[1].starts_with('-');
            if direct { r.argv.remove(0); }
            match r.argv.first() {
                None => self.status = substituted.unwrap_or(0),
                Some(n) if (self.functions.contains_key(n) && !direct) || builtins::is_builtin(n) => self.with_io(io, |s| s.ours(&r, direct)),
                Some(_) => self.status = match self.start(&r, io, None) { Stage::Running(p) => self.wait(&[p]), Stage::Done(c) => c },
            }
        }
        opened.into_iter().for_each(close);
    }
    /// A function or builtin. Assignments before it last only as long as it runs.
    fn ours(&mut self, r: &Ready, direct: bool) {
        let old: Vec<(String, Option<Var>)> = r.assigns.iter().map(|(k, _)| (k.clone(), self.vars.get(k).cloned())).collect();
        for (k, v) in &r.assigns { if let Err(e) = self.set(k, v.clone()) { self.error(e); self.status = 1; return; }
            if let Some(v) = self.vars.get_mut(k) { v.exported = true; } }
        match self.functions.get(&r.argv[0]).cloned().filter(|_| !direct) { Some(f) => self.call(&f, &r.argv), None => self.status = builtins::run(self, &r.argv) }
        self.restore(old);
    }
    fn restore(&mut self, old: impl IntoIterator<Item = (String, Option<Var>)>) { for (k, v) in old { match v { Some(v) => { self.vars.insert(k, v); } None => { self.vars.remove(&k); } } } }
    fn call(&mut self, f: &Command, argv: &[String]) {
        if self.locals.len() >= MAX_CALLS { return self.fail(format!("{}: functions call each other too deeply", argv[0]), 1); }
        self.show_foreground();
        if self.flow.is_some() { return; }
        let args: Vec<String> = self.args.first().cloned().into_iter().chain(argv[1..].iter().cloned()).collect();
        let (args, loops) = (std::mem::replace(&mut self.args, args), std::mem::take(&mut self.loops));
        self.locals.push(BTreeMap::new());
        self.returns += 1;
        self.status = 0;
        self.command(f);
        self.returns -= 1;
        if self.flow == Some(Flow::Return) { self.flow = None; }
        let hidden = self.locals.pop().unwrap_or_default();
        self.restore(hidden);
        (self.args, self.loops) = (args, loops);
    }

    // ---- Programs ----

    fn environment(&self) -> Vec<(String, String)> {
        let mut e: Vec<_> = self.vars.iter().filter(|(_, v)| v.exported).map(|(k, v)| (k.clone(), v.value.clone())).collect();
        if let Ok(Val::Size { cols, rows }) = sys(Req::TtySize { fd: 1 }) { e.retain(|(k, _)| k != "COLUMNS" && k != "LINES"); e.push(("COLUMNS".into(), cols.to_string())); e.push(("LINES".into(), rows.to_string())); }
        e
    }
    fn start(&self, r: &Ready, io: Io, grants: Option<Vec<Grant>>) -> Stage {
        let mut env = self.environment();
        env.retain(|(k, _)| !r.assigns.iter().any(|a| a.0 == *k));
        env.extend(r.assigns.iter().cloned());
        let name = &r.argv[0];
        match sys(Req::Spawn(SpawnArgs { argv: r.argv.clone(), env: Some(env), stdio: Some(io), grants, ..SpawnArgs::default() })) {
            Ok(v) => Stage::Running(v.num().unwrap_or_default() as Pid),
            Err(e) if e.code == Code::ENOENT => { self.error_to(io[2], if e.detail.contains("command not found") || e.detail.contains(" needs ") { e.detail } else { format!("{name}: {}", e.code.text()) }); Stage::Done(127) }
            Err(e) => { self.error_to(io[2], if e.detail.is_empty() { format!("{name}: {e}") } else { e.to_string() }); Stage::Done(126) }
        }
    }
    /// Tells the terminal whom Ctrl-C should reach, and notices when it was pressed.
    fn show_foreground(&mut self) {
        if !self.tty { return; }
        let Ok(Val::Num(n)) = sys(Req::TtyForeground { fd: 0, pids: self.foreground.clone() }) else { return };
        if std::mem::replace(&mut self.interrupts, n) != n { self.flow = Some(Flow::Interrupt); self.status = 130; }
    }
    /// Waits with the programs in the foreground, where Ctrl-C reaches them. Returns the last one's code.
    pub fn wait(&mut self, pids: &[Pid]) -> i32 { self.wait_all(pids).last().copied().unwrap_or(0) }
    fn wait_all(&mut self, pids: &[Pid]) -> Vec<i32> {
        if pids.is_empty() { return vec![]; }
        let before = self.foreground.len();
        self.foreground.extend(pids);
        self.show_foreground();
        let statuses: Vec<_> = pids.iter().map(|p| sys(Req::Wait { pid: *p }).and_then(Val::status).unwrap_or(ExitStatus { code: 127, signal: None, error: None })).collect();
        self.foreground.truncate(before);
        self.show_foreground();
        if let Some(s) = statuses.iter().find_map(|s| s.signal).filter(|s| !matches!(s, Signal::Int | Signal::Pipe)) { self.error(format!("ended by signal {}", s.name())); }
        statuses.iter().map(|s| s.code).collect()
    }
    pub fn run_confined(&mut self, argv: Vec<String>, grants: Vec<Grant>) -> i32 { match self.start(&Ready { argv, assigns: vec![] }, self.io, Some(grants)) { Stage::Running(p) => self.wait(&[p]), Stage::Done(c) => c } }
    pub fn finished_jobs(&mut self) {
        if self.jobs.is_empty() { return; }
        let procs = sys(Req::Ps).and_then(Val::procs).unwrap_or_default();
        let alive: Vec<Pid> = procs.iter().filter(|p| p.status.is_none()).map(|p| p.pid).collect();
        let (running, done): (Vec<_>, Vec<_>) = std::mem::take(&mut self.jobs).into_iter().partition(|j| j.pids.iter().any(|p| alive.contains(p)));
        self.jobs = running;
        for j in done {
            let code = procs.iter().find(|p| Some(&p.pid) == j.pids.last()).and_then(|p| p.status.as_ref()).map_or(0, |s| s.code);
            let how = if code == 0 { "done".into() } else { format!("failed ({code})") };
            write_all(2, format!("[{}] {how}  {}\n", j.id, j.text).as_bytes()).ok();
        }
    }

    /// Runs a script. None when it cannot be read.
    pub fn run_file(&mut self, path: &str) -> Option<i32> {
        match open(path, OpenFlags { read: true, ..OpenFlags::default() }).and_then(|fd| { let r = read_to_end(fd); close(fd); r }) {
            Ok(b) => Some(self.run(&String::from_utf8_lossy(&b))),
            Err(e) => { self.error(format!("{path}: {}", e.code.text())); None }
        }
    }
    fn history_path(&self) -> String { format!("{}/.config/ure/history", self.var("HOME").unwrap_or_default()) }
    fn prompt(&self) -> (String, usize) {
        let home = self.var("HOME").unwrap_or_default();
        let dir = match self.cwd.strip_prefix(&home) { Some(r) if !home.is_empty() && (r.is_empty() || r.starts_with('/')) => format!("~{r}"), _ => self.cwd.clone() };
        let mark = if self.status == 0 { "\x1b[32m" } else { "\x1b[31m" };
        (format!("\x1b[1;36m{dir}\x1b[0m {mark}$\x1b[0m "), dir.width() + 3)
    }
    fn candidates(&self, word: &str, command: bool) -> Vec<String> {
        if command && !word.contains('/') {
            let mut v: Vec<String> = builtins::NAMES.iter().map(|s| s.to_string()).chain(self.functions.keys().cloned()).collect();
            for d in self.var("PATH").unwrap_or_default().split(':') { v.extend(list(d).unwrap_or_default().into_iter().map(|e| e.name)); }
            v.retain(|n| n.starts_with(word)); v.sort(); v.dedup();
            return v;
        }
        let (dir, prefix) = word.rfind('/').map_or(("", word), |i| word.split_at(i + 1));
        let real = match dir.strip_prefix("~/") { Some(r) => format!("{}/{r}", self.var("HOME").unwrap_or_default()), None if dir.is_empty() => ".".into(), None => dir.into() };
        Scope::list(self, &real).into_iter().filter(|(n, _)| n.starts_with(prefix) && (!n.starts_with('.') || prefix.starts_with('.'))).map(|(n, d)| format!("{dir}{n}{}", if d { "/" } else { "" })).collect()
    }
    /// Reads and runs lines until `exit` or Ctrl-D.
    pub fn interactive(&mut self) -> i32 {
        // Ctrl-C is for the programs in the foreground, which do not inherit this. The shell counts it, see `show_foreground`.
        let ignored = [Signal::Int, Signal::Quit, Signal::Tstp].iter().fold(0, |m, s| m | s.bit());
        sys(Req::Signals { set: Some((0, ignored, 0)) }).ok();
        let path = self.history_path();
        if let Ok(fd) = open(&path, OpenFlags { read: true, ..OpenFlags::default() }) { if let Ok(b) = read_to_end(fd) { let all: Vec<String> = String::from_utf8_lossy(&b).lines().map(String::from).collect(); self.history = all[all.len().saturating_sub(1000)..].to_vec(); } close(fd); }
        let mut ed = Editor::new(self.history.clone());
        // Lines of a command that is not complete yet.
        let mut begun = String::new();
        while self.flow != Some(Flow::Exit) {
            if begun.is_empty() { self.finished_jobs(); }
            let prompt = if begun.is_empty() { self.prompt() } else { ("\x1b[2m>\x1b[0m ".into(), 2) };
            sys(Req::TtyRaw { fd: 0, raw: true }).ok();
            let line = self.read_line(&mut ed, prompt);
            sys(Req::TtyRaw { fd: 0, raw: false }).ok();
            match line {
                Line::End if begun.is_empty() => break,
                Line::End => { if let Err(e) = parse(&begun) { self.error(e); } self.status = 2; begun.clear(); }
                Line::Cancelled => begun.clear(),
                Line::Text(l) => {
                    if !l.trim().is_empty() {
                        ed.remember(&l);
                        if self.history.last() != Some(&l) { self.history.push(l.clone()); if let Ok(fd) = open(&path, OpenFlags { write: true, create: true, append: true, ..OpenFlags::default() }) { write_all(fd, format!("{l}\n").as_bytes()).ok(); close(fd); } }
                    }
                    if !begun.is_empty() { begun.push('\n'); }
                    begun += &l;
                    let parsed = parse(&begun);
                    if let Err(parse::Error::Incomplete(_)) = parsed { continue; }
                    begun.clear();
                    // Only what is pressed from now on interrupts this command.
                    self.show_foreground();
                    self.flow = None;
                    match parsed { Ok(l) if l.is_empty() => {} Ok(l) => self.list(&l), Err(e) => { self.error(e); self.status = 2; } }
                    if self.flow != Some(Flow::Exit) { self.flow = None; }
                }
            }
        }
        self.finish()
    }
    fn read_line(&mut self, ed: &mut Editor, (prompt, width): (String, usize)) -> Line {
        let cols = || match sys(Req::TtySize { fd: 1 }) { Ok(Val::Size { cols, .. }) => cols as usize, _ => 80 };
        let show = |s: &str| { write_all(1, s.as_bytes()).ok(); };
        ed.moved_to_new_line();
        show(&ed.draw(&prompt, width, cols()));
        let mut input = vec![];
        loop {
            if !ed.has_pending() || input.is_empty() { input = match read(0) { Ok(b) if !b.is_empty() => b, _ => return Line::End }; }
            let actions = ed.feed(&input);
            input.clear();
            for a in actions {
                match a {
                    Action::Redraw => show(&ed.draw(&prompt, width, cols())),
                    Action::Submit(s) => { show("\r\n"); return Line::Text(s); }
                    Action::Cancel => { show("^C\r\n"); self.status = 130; return Line::Cancelled; }
                    Action::Eof => { show("exit\r\n"); return Line::End; }
                    Action::Clear => { show("\x1b[H\x1b[2J"); show(&ed.draw(&prompt, width, cols())); }
                    Action::Complete => {
                        let (w, command) = ed.word();
                        let c = self.candidates(&w, command);
                        if !ed.complete(&c) && c.len() > 1 {
                            let names: Vec<&str> = c.iter().map(|s| s.trim_end_matches('/').rsplit('/').next().unwrap_or(s)).take(200).collect();
                            show("\r\n"); show(&columns(&names, cols())); ed.moved_to_new_line();
                        }
                        show(&ed.draw(&prompt, width, cols()));
                    }
                }
            }
        }
    }
}
fn columns(names: &[&str], cols: usize) -> String {
    let w = names.iter().map(|n| n.width()).max().unwrap_or(0) + 2;
    names.chunks((cols / w).max(1)).map(|row| row.iter().map(|n| format!("{n}{}", " ".repeat(w - n.width()))).collect::<String>().trim_end().to_string() + "\r\n").collect()
}
