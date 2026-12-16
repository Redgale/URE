use crate::{expand::Scope, parse::is_name, shell::{Flow, Shell, Var}};
use ure_sys::{Grant, Pid, Req, Signal, Val, sys, write_all};

pub const NAMES: &[&str] = &[".", ":", "[", "break", "cd", "clear", "command", "confine", "continue", "echo", "eval", "exec", "exit", "export", "false", "fg", "getopts", "help", "history", "jobs", "kill", "local", "ps", "pwd", "read", "readonly", "return", "set", "shift", "source", "sync", "test", "trap", "true", "type", "unset", "wait"];
pub fn is_builtin(n: &str) -> bool { NAMES.contains(&n) }

const HELP: &str = "\
Programs in /system/bin and /usr/bin run as separate processes; `ls /system/bin` lists them.

Built into the shell:
  cd [DIR|-]  pwd  export [NAME=VALUE]  unset NAME  history  source FILE  type NAME  clear  exit [CODE]
  sync                       wait until every change is in your folder
  ps                         list processes
  kill [-INT|-TERM|-KILL] PID|%JOB
  COMMAND &, jobs, fg [JOB], wait
  confine [--ro DIR] [--rw DIR] COMMAND
                             run a program that can reach only those directories

For scripts:
  echo  read  test or [  set [-efuxa] [-o pipefail]  shift  return  break  continue  local  readonly
  eval  exec  command  getopts  trap CODE EXIT  true  false

The language is that of the POSIX shell: if, for, while, until, case, functions, ( ), { }, $(...), $((...)), ${X:-Y}, <<END.
Not supported: [[ ]], arrays, aliases, <( ), {a,b}, descriptors above 2, traps other than EXIT.
";

fn number(s: &str) -> Option<u32> { s.parse().ok().filter(|n| *n > 0) }
fn quoted(v: &str) -> String { format!("'{}'", v.replace('\'', "'\\''")) }

pub fn run(sh: &mut Shell, argv: &[String]) -> i32 {
    let io = sh.io;
    let out = |s: &str| { write_all(io[1], s.as_bytes()).map_or(1, |_| 0) };
    let err = |s: String| { write_all(io[2], format!("{}: {s}\n", argv[0]).as_bytes()).ok(); 1 };
    let arg = argv.get(1).map(String::as_str);
    match argv[0].as_str() {
        ":" | "true" => 0,
        "false" => 1,
        "echo" => {
            let (mut line, mut escapes, mut i) = (true, false, 1);
            while let Some(f) = argv.get(i).and_then(|a| a.strip_prefix('-')).filter(|f| !f.is_empty() && f.chars().all(|c| "neE".contains(c))) { for c in f.chars() { match c { 'n' => line = false, c => escapes = c == 'e' } } i += 1; }
            let mut t = argv[i..].join(" ");
            if escapes { let (text, more) = unescape(&t); t = text; line &= more; }
            if line { t.push('\n'); }
            out(&t)
        }
        "test" | "[" => {
            let args = &argv[1..];
            let args = if argv[0] == "[" { match args.split_last() { Some((l, rest)) if l == "]" => rest, _ => { err("missing ]".into()); return 2; } } } else { args };
            match crate::test::test(args) { Ok(v) => !v as i32, Err(e) => { err(e); 2 } }
        }
        "read" => read(sh, argv),
        "break" | "continue" => {
            let Some(n) = arg.map_or(Some(1), number) else { return err("expected a number".into()) };
            if sh.loops == 0 { return err("not in a loop".into()); }
            let n = n.min(sh.loops);
            sh.flow = Some(if argv[0] == "break" { Flow::Break(n) } else { Flow::Continue(n) });
            0
        }
        "return" => {
            let Some(code) = arg.map_or(Some(sh.status), |a| a.parse().ok()) else { return err("expected a number".into()) };
            if sh.returns == 0 { return err("not in a function".into()); }
            sh.flow = Some(Flow::Return);
            code & 255
        }
        "shift" => {
            let Ok(n) = arg.unwrap_or("1").parse::<usize>() else { return err("expected a number".into()) };
            if n >= sh.args.len().max(1) { return err("not that many arguments".into()); }
            sh.args.drain(1..=n);
            0
        }
        "eval" => { sh.status = 0; sh.run(&argv[1..].join(" ")) }
        "set" => set(sh, argv),
        "readonly" | "local" => {
            let local = argv[0] == "local";
            if local && sh.locals.is_empty() { return err("not in a function".into()); }
            for a in &argv[1..] {
                let (k, v) = a.split_once('=').map_or((a.as_str(), None), |(k, v)| (k, Some(v)));
                if !is_name(k) { return err(format!("{k} is not a variable name")); }
                if local { let old = sh.vars.get(k).cloned(); if old.as_ref().is_some_and(|o| o.readonly) { return err(format!("{k}: read only")); }
                if let Some(l) = sh.locals.last_mut() { l.entry(k.into()).or_insert(old); }
                    if v.is_none() { sh.vars.remove(k); } }
                if let Some(v) = v && let Err(e) = sh.set(k, v.into()) { return err(e); }
                if !local { sh.vars.entry(k.into()).or_default().readonly = true; }
            }
            0
        }
        "trap" => {
            let (action, signals) = match &argv[1..] { [] => { if let Some(t) = &sh.on_exit { out(&format!("trap -- {} EXIT\n", quoted(t))); } return 0; } [one] => ("-", std::slice::from_ref(one)), [a, rest @ ..] => (a.as_str(), rest) };
            let mut code = 0;
            for s in signals { if s == "EXIT" || s == "0" { sh.on_exit = (action != "-").then(|| action.to_string()); } else if action != "-" { code = err(format!("{s} cannot be caught in URE, only EXIT")); } }
            code
        }
        "getopts" => getopts(sh, argv),
        "command" => {
            let (Some("-v" | "-V"), Some(n)) = (arg, argv.get(2)) else { return if argv.len() == 1 { 0 } else { err("usage: command [-v] NAME".into()) } };
            if sh.functions.contains_key(n) || is_builtin(n) { return out(&format!("{n}\n")); }
            match find(sh, n) { Some(p) => out(&format!("{p}\n")), None => 1 }
        }
        "cd" => {
            let var = |n: &str| sh.var(n).filter(|v| !v.is_empty());
            let to = match arg { None => var("HOME").unwrap_or("/".into()), Some("-") => match var("OLDPWD") { Some(p) => { out(&format!("{p}\n")); p } None => return err("no previous directory".into()) }, Some(p) => p.into() };
            if let Err(e) = sys(Req::Chdir { path: to.clone() }) { return err(format!("{to}: {}", e.code.text())); }
            let now = sys(Req::Getcwd).and_then(Val::text).unwrap_or(to);
            let old = std::mem::replace(&mut sh.cwd, now.clone());
            for (k, value) in [("OLDPWD", old), ("PWD", now)] { sh.vars.insert(k.into(), Var { value, exported: true, readonly: false }); }
            0
        }
        "pwd" => out(&format!("{}\n", sh.cwd)),
        "clear" => out("\x1b[H\x1b[2J\x1b[3J"),
        "help" => out(HELP),
        "exit" => { let code = match arg.map(str::parse::<i32>) { None => sh.status, Some(Ok(c)) => c & 255, Some(Err(_)) => { err("expected a number".into()); 2 } }; sh.flow = Some(Flow::Exit); code }
        "export" => {
            if matches!(arg, None | Some("-p")) { for (k, v) in sh.vars.iter().filter(|v| v.1.exported) { out(&format!("export {k}={}\n", quoted(&v.value))); } return 0; }
            for a in &argv[1..] {
                let (k, v) = a.split_once('=').map_or((a.as_str(), None), |(k, v)| (k, Some(v)));
                if !is_name(k) { return err(format!("{k} is not a variable name")); }
                if let Some(v) = v && let Err(e) = sh.set(k, v.into()) { return err(e); }
                sh.vars.entry(k.into()).or_default().exported = true;
            }
            0
        }
        "sync" => match ure_sys::sys(Req::Sync { fd: None }) { Ok(_) => 0, Err(e) => err(e.to_string()) },
        "unset" => {
            let mut functions = false;
            for a in &argv[1..] { match a.as_str() { "-f" => functions = true, "-v" => functions = false, n if functions => { sh.functions.remove(n); } n if sh.vars.get(n).is_some_and(|v| v.readonly) => return err(format!("{n}: read only")), n => { if sh.vars.remove(n).is_none() { sh.functions.remove(n); } } } }
            0
        }
        "history" => { for (i, l) in sh.history.iter().enumerate() { out(&format!("{:5}  {l}\n", i + 1)); } 0 }
        "source" | "." => {
            let Some(f) = arg else { return err("expected a file".into()) };
            let args = (argv.len() > 2).then(|| { let new = sh.args.first().cloned().into_iter().chain(argv[2..].iter().cloned()).collect(); std::mem::replace(&mut sh.args, new) });
            sh.returns += 1;
            sh.status = 0;
            let code = sh.run_file(f);
            sh.returns -= 1;
            if let Some(a) = args { sh.args = a; }
            if sh.flow == Some(Flow::Return) { sh.flow = None; }
            code.unwrap_or(1)
        }
        "type" => {
            let mut code = 0;
            for n in &argv[1..] {
                if sh.functions.contains_key(n) { out(&format!("{n} is a function\n")); } else if is_builtin(n) { out(&format!("{n} is built into the shell\n")); } else if let Some(p) = find(sh, n) { out(&format!("{n} is {p}\n")); } else { code = err(format!("{n}: not found")); }
            }
            code
        }
        "ps" => {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
            out("  PID  PPID     TIME   MEMORY  COMMAND\n");
            for p in sys(Req::Ps).and_then(Val::procs).unwrap_or_default().into_iter().filter(|p| p.status.is_none()) {
                let s = ((now - p.started_ms) / 1000.0).max(0.0) as u64;
                out(&format!("{:5} {:5} {:5}:{:02} {:>8}  {}\n", p.pid, p.ppid, s / 60, s % 60, if p.memory_bytes > 0 { format!("{:.1}M", p.memory_bytes as f64 / 1048576.0) } else { "-".into() }, p.argv.join(" ")));
            }
            0
        }
        "jobs" => { sh.finished_jobs(); for j in &sh.jobs { out(&format!("[{}] running  {}\n", j.id, j.text)); } 0 }
        "wait" => {
            if arg.is_none() { let pids: Vec<Pid> = std::mem::take(&mut sh.jobs).into_iter().flat_map(|j| j.pids).collect(); sh.wait(&pids); return 0; }
            let mut code = 0;
            for a in &argv[1..] {
                let job = match a.strip_prefix('%') { Some(id) => sh.jobs.iter().position(|j| j.id.to_string() == id), None => a.parse().ok().and_then(|p: Pid| sh.jobs.iter().position(|j| j.pids.contains(&p))) };
                code = match (job, a.parse()) { (Some(i), _) => { let j = sh.jobs.remove(i); sh.wait(&j.pids) } (None, Ok(p)) => sh.wait(&[p]), _ => { err(format!("{a}: no such job")); 127 } };
            }
            code
        }
        "fg" => {
            let i = match arg { None => sh.jobs.len().checked_sub(1), Some(a) => a.trim_start_matches('%').parse().ok().and_then(|id: usize| sh.jobs.iter().position(|j| j.id == id)) };
            let Some(i) = i else { return err("no such job".into()) };
            let j = sh.jobs.remove(i);
            out(&format!("{}\n", j.text));
            sh.wait(&j.pids)
        }
        "kill" => {
            let (mut signal, mut code, mut any) = (Signal::Term, 0, false);
            for a in &argv[1..] {
                if let Some(s) = a.strip_prefix('-') { signal = match s.trim_start_matches("SIG") { "INT" | "2" => Signal::Int, "TERM" | "15" => Signal::Term, "KILL" | "9" => Signal::Kill, "HUP" | "1" => Signal::Hup, _ => return err(format!("unknown signal {s}")) }; continue; }
                any = true;
                let pids = match a.strip_prefix('%') { Some(j) => sh.jobs.iter().find(|x| x.id.to_string() == j).map(|j| j.pids.clone()), None => a.parse().ok().map(|p| vec![p]) };
                let Some(pids) = pids else { code = err(format!("{a}: no such process or job")); continue };
                for pid in pids { if let Err(e) = sys(Req::Kill { pid, signal }) { code = err(e.to_string()); } }
            }
            if any { code } else { err("expected a process ID or %JOB".into()) }
        }
        "confine" => {
            // Programs still need to be found and loaded.
            let (mut grants, mut i) = (vec![Grant::ro("/system"), Grant::ro("/usr")], 1);
            while let Some(flag @ ("--ro" | "--rw")) = argv.get(i).map(String::as_str) {
                let Some(dir) = argv.get(i + 1) else { return err(format!("expected a directory after {flag}")) };
                let path = if dir.starts_with('/') { dir.clone() } else { format!("{}/{dir}", sh.cwd) };
                grants.push(if flag == "--ro" { Grant::ro(&path) } else { Grant::rw(&path) });
                i += 2;
            }
            if i >= argv.len() || is_builtin(&argv[i]) { return err("expected a program to run".into()); }
            sh.run_confined(argv[i..].to_vec(), grants)
        }
        _ => err("not a builtin".into()),
    }
}

fn find(sh: &Shell, name: &str) -> Option<String> {
    let is_file = |p: &String| sys(Req::Stat { at: p.as_str().into() }).and_then(Val::stat).is_ok_and(|s| s.kind == ure_sys::NodeKind::File);
    if name.contains('/') { return Some(name.to_string()).filter(is_file); }
    sh.var("PATH").unwrap_or_default().split(':').map(|d| format!("{d}/{name}")).find(is_file)
}
/// `echo -e`. Also says whether the text goes on, which `\\c` ends.
fn unescape(s: &str) -> (String, bool) {
    let (mut out, mut it) = (String::new(), s.chars().peekable());
    while let Some(c) = it.next() {
        if c != '\\' { out.push(c); continue; }
        match it.next() {
            Some('n') => out.push('\n'), Some('t') => out.push('\t'), Some('r') => out.push('\r'), Some('a') => out.push('\x07'), Some('b') => out.push('\x08'), Some('e') => out.push('\x1b'), Some('f') => out.push('\x0c'), Some('v') => out.push('\x0b'), Some('\\') => out.push('\\'), Some('c') => return (out, false),
            Some(k @ ('0' | 'x')) => { let (base, most) = if k == '0' { (8, 3) } else { (16, 2) }; let (mut v, mut n) = (0, 0); while n < most && let Some(d) = it.peek().and_then(|c| c.to_digit(base)) { v = v * base + d; n += 1; it.next(); } out.push(char::from_u32(v).unwrap_or('?')); }
            Some(c) => { out.push('\\'); out.push(c); }
            None => out.push('\\'),
        }
    }
    (out, true)
}
fn set(sh: &mut Shell, argv: &[String]) -> i32 {
    if argv.len() == 1 { for (k, v) in &sh.vars { write_all(sh.io[1], format!("{k}={}\n", quoted(&v.value)).as_bytes()).ok(); } return 0; }
    let mut i = 1;
    while let Some(a) = argv.get(i) {
        let on = match a.chars().next() { Some('-') => true, Some('+') => false, _ => break };
        i += 1;
        if a == "--" { sh.args.truncate(1); break; }
        let mut flags: Vec<char> = a[1..].chars().collect();
        if flags == ['o'] {
            let name = argv.get(i).map(String::as_str);
            i += 1;
            flags = vec![match name { Some("errexit") => 'e', Some("nounset") => 'u', Some("xtrace") => 'x', Some("noglob") => 'f', Some("allexport") => 'a', Some("pipefail") => 'P', Some("posix") => continue, n => { sh.error(format!("set: unknown option {}", n.unwrap_or(""))); return 2; } }];
        }
        for f in flags { if !"euxfaP".contains(f) { sh.error(format!("set: unknown option {f}")); return 2; }
            if on { sh.options.insert(f); } else { sh.options.remove(&f); } }
    }
    if i < argv.len() { sh.args.truncate(1); sh.args.extend(argv[i..].iter().cloned()); }
    0
}
/// Reads one line into variables. The last one takes the rest.
fn read(sh: &mut Shell, argv: &[String]) -> i32 {
    let (mut raw, mut names, mut i) = (false, vec![], 1);
    while let Some(a) = argv.get(i) { i += 1; match a.as_str() { "-r" => raw = true, "-p" => { if let Some(p) = argv.get(i) { write_all(sh.io[2], p.as_bytes()).ok(); } i += 1; } n if is_name(n) => names.push(n.to_string()), n => { sh.error(format!("read: {n} is not a variable name")); return 2; } } }
    if names.is_empty() { names.push("REPLY".into()); }
    // Characters, and whether a backslash protected them.
    let (mut line, mut complete): (Vec<(char, bool)>, bool) = (vec![], false);
    'lines: while let Ok(b) = sys(Req::ReadLine { fd: sh.io[0], len: 1 << 16 }).and_then(Val::data) {
        if b.is_empty() { break; }
        let text = String::from_utf8_lossy(&b);
        let mut it = text.chars();
        while let Some(c) = it.next() {
            match c { '\n' => { complete = true; break 'lines; } '\\' if !raw => match it.next() { Some('\n') => continue 'lines, Some(c) => line.push((c, true)), None => {} }, c => line.push((c, false)) }
        }
    }
    let ifs = sh.var("IFS").unwrap_or(" \t\n".into());
    let blank = |c: &(char, bool)| !c.1 && c.0.is_whitespace() && ifs.contains(c.0);
    let between = |c: &(char, bool)| !c.1 && ifs.contains(c.0);
    let mut rest = &line[line.iter().take_while(|c| blank(c)).count()..];
    for (k, n) in names.iter().enumerate() {
        let len = if k + 1 == names.len() { rest.len() - rest.iter().rev().take_while(|c| blank(c)).count() } else { rest.iter().position(between).unwrap_or(rest.len()) };
        let value = rest[..len].iter().map(|c| c.0).collect();
        rest = &rest[len..];
        rest = &rest[rest.iter().take_while(|c| blank(c)).count()..];
        if rest.first().is_some_and(between) { rest = &rest[1..]; rest = &rest[rest.iter().take_while(|c| blank(c)).count()..]; }
        if let Err(e) = sh.set(n, value) { sh.error(e); return 2; }
    }
    !complete as i32
}
fn getopts(sh: &mut Shell, argv: &[String]) -> i32 {
    let [_, known, name, rest @ ..] = argv else { sh.error("usage: getopts OPTIONS NAME [ARGUMENT...]"); return 2 };
    let args = if rest.is_empty() { sh.args() } else { rest.to_vec() };
    let mut index = sh.var("OPTIND").and_then(|v| v.parse().ok()).filter(|n| *n > 0).unwrap_or(1usize);
    let at = if sh.option_at.0 == index { sh.option_at.1.max(1) } else { 1 };
    let (quiet, known) = known.strip_prefix(':').map_or((false, known.as_str()), |k| (true, k));
    let word: Vec<char> = args.get(index - 1).map(|a| a.chars().collect()).unwrap_or_default();
    let (mut found, mut value, mut code, mut next) = ('?', None, 0, 0);
    if word.len() < 2 || word[0] != '-' || word == ['-', '-'] { if word == ['-', '-'] { index += 1; } code = 1; } else {
        let c = word[at];
        let takes = known.find(c).filter(|_| c != ':').map(|i| known[i + c.len_utf8()..].starts_with(':'));
        if at + 1 < word.len() { next = at + 1; } else { index += 1; }
        match takes {
            None => { if quiet { value = Some(c.to_string()); } else { sh.error(format!("unknown option -{c}")); } }
            Some(false) => found = c,
            Some(true) if next > 0 => { found = c; value = Some(word[next..].iter().collect()); next = 0; index += 1; }
            Some(true) => match args.get(index - 1) { Some(v) => { found = c; value = Some(v.clone()); index += 1; } None if quiet => { found = ':'; value = Some(c.to_string()); } None => sh.error(format!("option -{c} needs a value")) },
        }
    }
    sh.option_at = (index, next);
    for (k, v) in [(name.as_str(), Some(found.to_string())), ("OPTARG", value), ("OPTIND", Some(index.to_string()))] { match v { Some(v) => if let Err(e) = sh.set(k, v) { sh.error(e); return 2; }, None => { sh.vars.remove(k); } } }
    code
}
