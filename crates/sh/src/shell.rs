use crate::{builtins, edit::{Action, Editor}, expand::{Scope, expand, expand_one}, parse::{Command, Join, Pipeline, Redirect, parse}};
use std::collections::BTreeMap;
use unicode_width::UnicodeWidthStr;
use ure_sys::{Code, ExitStatus, Fd, Grant, OpenFlags, Pid, Req, Signal, SpawnArgs, Val, close, list, open, read, read_to_end, sys, write_all};

pub struct Job { pub id: usize, pub pids: Vec<Pid>, pub text: String }
pub struct Shell {
    pub vars: BTreeMap<String, (String, bool)>, pub args: Vec<String>, pub status: i32, pub jobs: Vec<Job>,
    pub history: Vec<String>, pub exit: Option<i32>, pub tty: bool, pub cwd: String,
}
impl Scope for Shell {
    fn var(&self, n: &str) -> Option<String> {
        match n { "?" => Some(self.status.to_string()), "#" => Some(self.args.len().saturating_sub(1).to_string()), "@" => Some(self.args.get(1..).unwrap_or_default().join(" ")), _ => match n.parse::<usize>() { Ok(i) => self.args.get(i).cloned(), Err(_) => self.vars.get(n).map(|v| v.0.clone()) } }
    }
    fn list(&self, dir: &str) -> Vec<(String, bool)> { list(dir).unwrap_or_default().into_iter().map(|e| (e.name, e.kind == ure_sys::NodeKind::Dir)).collect() }
}
enum Stage { Running(Pid), Builtin(Vec<String>, [Fd; 3]), Failed(i32) }

impl Shell {
    pub fn new(args: Vec<String>, env: impl Iterator<Item = (String, String)>) -> Shell {
        let cwd = sys(Req::Getcwd).and_then(Val::text).unwrap_or("/".into());
        let tty = [0, 1].iter().all(|fd| sys(Req::TtySize { fd: *fd }).is_ok());
        Shell { vars: env.map(|(k, v)| (k, (v, true))).collect(), args, status: 0, jobs: vec![], history: vec![], exit: None, tty, cwd }
    }
    pub fn error(&self, what: impl std::fmt::Display) { write_all(2, format!("sh: {what}\n").as_bytes()).ok(); }

    /// Runs source text. Returns the last status.
    pub fn run(&mut self, src: &str) -> i32 {
        match parse(src) {
            Err(e) => { self.error(e); self.status = 2; }
            Ok(list) => {
                let mut skip: Option<Join> = None;
                for (p, join) in list {
                    let skipped = match skip { Some(Join::And) => self.status != 0, Some(Join::Or) => self.status == 0, _ => false };
                    if !skipped { self.pipeline(&p, join == Join::Background); if self.exit.is_some() { break; } }
                    skip = Some(join);
                }
            }
        }
        self.status
    }
    fn environment(&self) -> Vec<(String, String)> {
        let mut e: Vec<_> = self.vars.iter().filter(|(_, v)| v.1).map(|(k, v)| (k.clone(), v.0.clone())).collect();
        if let Ok(Val::Size { cols, rows }) = sys(Req::TtySize { fd: 1 }) { e.retain(|(k, _)| k != "COLUMNS" && k != "LINES"); e.push(("COLUMNS".into(), cols.to_string())); e.push(("LINES".into(), rows.to_string())); }
        e
    }
    fn redirect(&self, cmd: &Command, stdio: &mut [Fd; 3], opened: &mut Vec<Fd>) -> Result<(), String> {
        for r in &cmd.redirects {
            let (fd, word, flags) = match r {
                Redirect::Dup(a, b) => { match (stdio.get(*b as usize).copied(), stdio.get_mut(*a as usize)) { (Some(from), Some(to)) => *to = from, _ => return Err("only descriptors 0, 1 and 2 can be redirected".into()) } continue; }
                Redirect::Read(fd, w) => (fd, w, OpenFlags { read: true, ..OpenFlags::default() }),
                Redirect::Write(fd, w) => (fd, w, OpenFlags { write: true, create: true, truncate: true, ..OpenFlags::default() }),
                Redirect::Append(fd, w) => (fd, w, OpenFlags { write: true, create: true, append: true, ..OpenFlags::default() }),
            };
            let path = expand_one(word, self);
            let slot = stdio.get_mut(*fd as usize).ok_or("only descriptors 0, 1 and 2 can be redirected")?;
            *slot = open(&path, flags).map_err(|e| format!("{path}: {}", e.code.text()))?;
            opened.push(*slot);
        }
        Ok(())
    }
    fn pipeline(&mut self, p: &Pipeline, background: bool) {
        let (mut input, mut opened, mut stages, mut names) = (0, vec![], vec![], vec![]);
        for (i, cmd) in p.iter().enumerate() {
            let mut stdio = [input, 1, 2];
            if i + 1 < p.len() { match sys(Req::Pipe) { Ok(Val::Fds(r, w)) => { stdio[1] = w; input = r; opened.extend([r, w]); } _ => { self.error("cannot create a pipe"); self.status = 1; break; } } }
            let argv: Vec<String> = cmd.words.iter().flat_map(|w| expand(w, self)).collect();
            let assigns: Vec<_> = cmd.assigns.iter().map(|(k, w)| (k.clone(), expand_one(w, self))).collect();
            names.push(argv.join(" "));
            stages.push(match self.redirect(cmd, &mut stdio, &mut opened) {
                Err(e) => { self.error(e); Stage::Failed(1) }
                Ok(()) if argv.is_empty() => { for (k, v) in assigns { let exported = self.vars.get(&k).is_some_and(|v| v.1); self.vars.insert(k, (v, exported)); } Stage::Failed(0) }
                Ok(()) if builtins::is_builtin(&argv[0]) => Stage::Builtin(argv, stdio),
                Ok(()) => { let mut env = self.environment(); env.retain(|(k, _)| !assigns.iter().any(|a| a.0 == *k)); env.extend(assigns); self.start(argv, env, stdio, None) }
            });
        }
        // Programs already run, so a builtin filling a pipe always has a reader.
        let mut codes = vec![];
        let mut pids = vec![];
        for s in stages { codes.push(match s { Stage::Failed(c) => Err(c), Stage::Running(p) => { pids.push(p); Ok(p) } Stage::Builtin(argv, io) => { let c = builtins::run(self, &argv, io); for fd in [io[1], io[2]] { if fd > 2 && opened.contains(&fd) { close(fd); opened.retain(|o| *o != fd); } } Err(c) } }); }
        opened.sort(); opened.dedup();
        opened.into_iter().for_each(close);
        let text = names.join(" | ");
        if background && !pids.is_empty() {
            let id = self.jobs.last().map_or(1, |j| j.id + 1);
            if self.tty { write_all(2, format!("[{id}] {}\n", pids.last().unwrap_or(&0)).as_bytes()).ok(); }
            self.jobs.push(Job { id, pids, text });
            self.status = 0;
            return;
        }
        let last = self.wait(&pids);
        self.status = match codes.last() { Some(Err(c)) => *c, Some(Ok(_)) => last, None => self.status };
    }
    fn start(&self, argv: Vec<String>, env: Vec<(String, String)>, stdio: [Fd; 3], grants: Option<Vec<Grant>>) -> Stage {
        let name = argv[0].clone();
        match sys(Req::Spawn(SpawnArgs { argv, env: Some(env), stdio: Some(stdio), grants, ..SpawnArgs::default() })) {
            Ok(v) => Stage::Running(v.num().unwrap_or_default() as Pid),
            Err(e) if e.code == Code::ENOENT => { let why = if e.detail.contains("command not found") { e.detail } else { format!("{name}: {}", e.code.text()) }; self.error(why); Stage::Failed(127) }
            Err(e) => { self.error(if e.detail.is_empty() { format!("{name}: {e}") } else { e.to_string() }); Stage::Failed(126) }
        }
    }
    /// Waits with the programs in the foreground, where Ctrl-C reaches them. Returns the last one's code.
    pub fn wait(&mut self, pids: &[Pid]) -> i32 {
        if pids.is_empty() { return 0; }
        if self.tty { sys(Req::TtyForeground { fd: 0, pids: pids.to_vec() }).ok(); }
        let statuses: Vec<_> = pids.iter().map(|p| sys(Req::Wait { pid: *p }).and_then(Val::status).unwrap_or(ExitStatus { code: 127, signal: None, error: None })).collect();
        if self.tty { sys(Req::TtyForeground { fd: 0, pids: vec![] }).ok(); }
        if let Some(s) = statuses.iter().find_map(|s| s.signal).filter(|s| !matches!(s, Signal::Int | Signal::Pipe)) { self.error(format!("ended by signal {}", s.name())); }
        statuses.last().map_or(0, |s| s.code)
    }
    pub fn run_confined(&mut self, argv: Vec<String>, io: [Fd; 3], grants: Vec<Grant>) -> i32 { match self.start(argv, self.environment(), io, Some(grants)) { Stage::Running(p) => self.wait(&[p]), Stage::Failed(c) => c, Stage::Builtin(..) => 0 } }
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

    pub fn run_file(&mut self, path: &str) -> i32 {
        match open(path, OpenFlags { read: true, ..OpenFlags::default() }).and_then(|fd| { let r = read_to_end(fd); close(fd); r }) {
            Ok(b) => { let s = String::from_utf8_lossy(&b); let s = if s.starts_with("#!") { s.split_once('\n').map_or("", |x| x.1) } else { &s }; self.run(s) }
            Err(e) => { self.error(format!("{path}: {}", e.code.text())); self.status = 127; 127 }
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
            let mut v: Vec<String> = builtins::NAMES.iter().map(|s| s.to_string()).collect();
            for d in self.var("PATH").unwrap_or_default().split(':') { v.extend(list(d).unwrap_or_default().into_iter().map(|e| e.name)); }
            v.retain(|n| n.starts_with(word)); v.sort(); v.dedup();
            return v;
        }
        let (dir, prefix) = word.rfind('/').map_or(("", word), |i| word.split_at(i + 1));
        let real = match dir.strip_prefix("~/") { Some(r) => format!("{}/{r}", self.var("HOME").unwrap_or_default()), None if dir.is_empty() => ".".into(), None => dir.into() };
        self.list(&real).into_iter().filter(|(n, _)| n.starts_with(prefix) && (!n.starts_with('.') || prefix.starts_with('.'))).map(|(n, d)| format!("{dir}{n}{}", if d { "/" } else { "" })).collect()
    }
    /// Reads and runs lines until `exit` or Ctrl-D.
    pub fn interactive(&mut self) -> i32 {
        let path = self.history_path();
        if let Ok(fd) = open(&path, OpenFlags { read: true, ..OpenFlags::default() }) { if let Ok(b) = read_to_end(fd) { let all: Vec<String> = String::from_utf8_lossy(&b).lines().map(String::from).collect(); self.history = all[all.len().saturating_sub(1000)..].to_vec(); } close(fd); }
        let mut ed = Editor::new(self.history.clone());
        while self.exit.is_none() {
            self.finished_jobs();
            sys(Req::TtyRaw { fd: 0, raw: true }).ok();
            let line = self.read_line(&mut ed);
            sys(Req::TtyRaw { fd: 0, raw: false }).ok();
            match line {
                None => { self.exit = Some(self.status); }
                Some(l) if l.trim().is_empty() => {}
                Some(l) => {
                    ed.remember(&l);
                    if self.history.last() != Some(&l) { self.history.push(l.clone()); if let Ok(fd) = open(&path, OpenFlags { write: true, create: true, append: true, ..OpenFlags::default() }) { write_all(fd, format!("{l}\n").as_bytes()).ok(); close(fd); } }
                    self.run(&l);
                }
            }
        }
        self.exit.unwrap_or(0)
    }
    fn read_line(&mut self, ed: &mut Editor) -> Option<String> {
        let (prompt, width) = self.prompt();
        let cols = || match sys(Req::TtySize { fd: 1 }) { Ok(Val::Size { cols, .. }) => cols as usize, _ => 80 };
        let show = |s: &str| { write_all(1, s.as_bytes()).ok(); };
        ed.moved_to_new_line();
        show(&ed.draw(&prompt, width, cols()));
        let mut input = vec![];
        loop {
            if !ed.has_pending() || input.is_empty() { input = read(0).ok().filter(|b| !b.is_empty())?; }
            let actions = ed.feed(&input);
            input.clear();
            for a in actions {
                match a {
                    Action::Redraw => show(&ed.draw(&prompt, width, cols())),
                    Action::Submit(s) => { show("\r\n"); return Some(s); }
                    Action::Cancel => { show("^C\r\n"); self.status = 130; return Some(String::new()); }
                    Action::Eof => { show("exit\r\n"); return None; }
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
