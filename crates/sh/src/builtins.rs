use crate::shell::Shell;
use ure_sys::{Fd, Grant, Pid, Req, Signal, Val, sys, write_all};

pub const NAMES: &[&str] = &[".", "cd", "clear", "confine", "exit", "export", "fg", "help", "history", "jobs", "kill", "ps", "pwd", "source", "sync", "type", "unset", "wait"];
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

Syntax: quotes, $VAR, ~, * ? [ ], |, < > >> 2> 2>&1, && || ; &, # comments
Not supported yet: $(...), subshells, if/for/while, functions.
";

pub fn run(sh: &mut Shell, argv: &[String], io: [Fd; 3]) -> i32 {
    let out = |s: &str| { write_all(io[1], s.as_bytes()).ok(); };
    let err = |s: String| { write_all(io[2], format!("{}: {s}\n", argv[0]).as_bytes()).ok(); 1 };
    let arg = argv.get(1).map(String::as_str);
    match argv[0].as_str() {
        "cd" => {
            let var = |n: &str| sh.vars.get(n).map(|v| v.0.clone());
            let to = match arg { None => var("HOME").unwrap_or("/".into()), Some("-") => match var("OLDPWD") { Some(p) => { out(&format!("{p}\n")); p } None => return err("no previous directory".into()) }, Some(p) => p.into() };
            if let Err(e) = sys(Req::Chdir { path: to.clone() }) { return err(format!("{to}: {}", e.code.text())); }
            let now = sys(Req::Getcwd).and_then(Val::text).unwrap_or(to);
            let old = std::mem::replace(&mut sh.cwd, now.clone());
            sh.vars.insert("OLDPWD".into(), (old, true)); sh.vars.insert("PWD".into(), (now, true));
            0
        }
        "pwd" => { out(&format!("{}\n", sh.cwd)); 0 }
        "clear" => { out("\x1b[H\x1b[2J\x1b[3J"); 0 }
        "help" => { out(HELP); 0 }
        "exit" => { let code = match arg.map(str::parse) { None => sh.status, Some(Ok(c)) => c, Some(Err(_)) => return err("expected a number".into()) }; sh.exit = Some(code); code }
        "export" => {
            if arg.is_none() { for (k, v) in sh.vars.iter().filter(|v| v.1.1) { out(&format!("{k}={}\n", v.0)); } }
            for a in &argv[1..] { let (k, v) = a.split_once('=').map_or((a.as_str(), None), |(k, v)| (k, Some(v.to_string()))); let old = sh.vars.get(k).map(|v| v.0.clone()); sh.vars.insert(k.into(), (v.or(old).unwrap_or_default(), true)); }
            0
        }
        "sync" => match ure_sys::sys(Req::Sync { fd: None }) { Ok(_) => 0, Err(e) => err(e.to_string()) },
        "unset" => { for a in &argv[1..] { sh.vars.remove(a); } 0 }
        "history" => { for (i, l) in sh.history.iter().enumerate() { out(&format!("{:5}  {l}\n", i + 1)); } 0 }
        "source" | "." => { let Some(f) = arg else { return err("expected a file".into()) }; sh.run_file(f) }
        "type" => {
            let mut code = 0;
            for n in &argv[1..] {
                if is_builtin(n) { out(&format!("{n} is built into the shell\n")); continue; }
                let path = sh.vars.get("PATH").map(|v| v.0.clone()).unwrap_or_default();
                match path.split(':').map(|d| format!("{d}/{n}")).find(|p| sys(Req::Stat { at: p.as_str().into() }).is_ok()) { Some(p) => out(&format!("{n} is {p}\n")), None => code = err(format!("{n}: not found")) }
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
        "wait" => { let pids: Vec<Pid> = std::mem::take(&mut sh.jobs).into_iter().flat_map(|j| j.pids).collect(); sh.wait(&pids) }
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
            sh.run_confined(argv[i..].to_vec(), io, grants)
        }
        _ => err("not a builtin".into()),
    }
}
