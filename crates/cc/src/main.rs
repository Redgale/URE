use cc::shared::{Shared, take};
use cc::{LINUX, LINUX_LIBRARIES, about, asks_target, defaults, ld_says, for_wasm, library, linux_program, link_line, linux_defaults, linux_link_line, messages, steps, take_linux, take_pointers, translate};
use std::process::exit;
use ure_sys::{ExitStatus, Fd, Pid, Req, SpawnArgs, Val, close, read_to_end, sys, write_all};

const TOOLS: &str = "/usr/lib/llvm/bin";

fn start(argv: Vec<String>, stdio: [Fd; 3]) -> Pid { start_with(argv, stdio, None) }
fn start_with(argv: Vec<String>, stdio: [Fd; 3], env: Option<Vec<(String, String)>>) -> Pid {
    let tool = argv[0].clone();
    match sys(Req::Spawn(SpawnArgs { argv: [format!("{TOOLS}/{tool}")].into_iter().chain(argv.into_iter().skip(1)).collect(), stdio: Some(stdio), env, ..SpawnArgs::default() })).and_then(Val::num) {
        Ok(pid) => pid as Pid,
        Err(e) => { eprintln!("clang: cannot start {tool}: {e}"); exit(1) }
    }
}
/// The environment for a tool that writes many small pieces to this descriptor, which may arrive together.
fn gathering(fd: Fd) -> Option<Vec<(String, String)>> { Some(std::env::vars().chain([("URE_GATHER".to_string(), fd.to_string())]).collect()) }
fn wait(pid: Pid) -> ExitStatus { sys(Req::Wait { pid }).and_then(Val::status).unwrap_or(ExitStatus { code: 1, signal: None, error: None }) }

/// LLVM 22's linker crashes over the debugging information of code compiled with `-g -fPIC` that has a global variable, unless that is in
/// a library that shows the variable. Then the program does without.
fn link(line: Vec<String>) -> ExitStatus {
    let Ok(Val::Fds(r, w)) = sys(Req::Pipe) else { return wait(start(line, [0, 1, 2])) };
    let pid = start(line.clone(), [0, 1, w]);
    close(w);
    let said = read_to_end(r).unwrap_or_default();
    close(r);
    let end = wait(pid);
    if cc::crashed_over_debugging(&String::from_utf8_lossy(&said)) {
        eprintln!("clang: warning: linked without debugging information, over which the linker crashes");
        return wait(start(line.into_iter().chain(["--strip-debug".to_string()]).collect(), [0, 1, 2]));
    }
    write_all(2, &said).ok();
    end
}
/// Compiles, in two halves if there are common variables.
fn compile(line: Vec<String>) -> ExitStatus {
    let Some((first, mut rest)) = cc::common(&line) else { return object(line) };
    let Ok(Val::Fds(r, w)) = sys(Req::Pipe) else { eprintln!("clang: cannot create a pipe"); exit(1) };
    let pid = start_with(first, [0, w, 2], gathering(1));
    close(w);
    let ir = read_to_end(r).unwrap_or_default();
    close(r);
    let end = wait(pid);
    if end.code != 0 || end.error.is_some() { return end; }
    let own = sys(Req::Getpid).and_then(Val::num).unwrap_or_default();
    let file = format!("/tmp/common-{own}.ll");
    if let Err(e) = std::fs::write(&file, cc::weak(&String::from_utf8_lossy(&ir))) { eprintln!("clang: {file}: {e}"); exit(1); }
    rest.push(file.clone());
    let end = object(rest);
    std::fs::remove_file(&file).ok();
    end
}
/// Writes the object file at once when it is complete (`cc::piped`).
fn object(mut line: Vec<String>) -> ExitStatus {
    let Ok(Val::Fds(r, w)) = sys(Req::Pipe) else { return wait(start(line, [0, 1, 2])) };
    let Some(file) = cc::piped(&mut line) else { close(r); close(w); return wait(start_with(line, [0, 1, 2], gathering(1))) };
    let pid = start_with(line, [0, w, 2], gathering(1));
    close(w);
    let object = read_to_end(r);
    close(r);
    let mut end = wait(pid);
    if end.code != 0 || end.error.is_some() { return end; }
    // As Clang does: another name of the old file keeps what it had. A device is written to.
    if std::fs::metadata(&file).is_ok_and(|m| m.is_file()) { std::fs::remove_file(&file).ok(); }
    let written = object.map_err(|e| e.to_string()).and_then(|o| std::fs::write(&file, o).map_err(|e| e.to_string()));
    if let Err(e) = written { eprintln!("error: unable to write output file '{file}': '{e}'"); end.code = 1; }
    end
}
/// The linker under the name that scripts look for.
fn ld(args: Vec<String>) -> i32 {
    let line: Vec<String> = for_wasm(["wasm-ld".to_string()].into_iter().chain(args.iter().cloned()).collect());
    if !args.iter().any(|a| matches!(a.as_str(), "-v" | "-V" | "--version" | "--help")) { return wait(start(line, [0, 1, 2])).code; }
    let Ok(Val::Fds(r, w)) = sys(Req::Pipe) else { eprintln!("ld: cannot create a pipe"); return 1 };
    let pid = start(line.into_iter().map(|a| if a == "-V" { "-v".into() } else { a }).collect(), [0, w, 2]);
    close(w);
    let out = String::from_utf8_lossy(&read_to_end(r).unwrap_or_default()).into_owned();
    close(r);
    let code = wait(pid).code;
    write_all(1, ld_says(&args, &out).as_bytes()).ok();
    code
}

const PLANS_MAX: usize = 200;
/// Where a plan of Clang's is kept (`cc::Plan`), with all that it depends on.
struct Kept { plan: cc::Plan, dir: String, file: String, about: String }
impl Kept {
    fn of(args: &[String], name: &str, defaults: &[String]) -> Option<Kept> {
        let plan = cc::Plan::of(args)?;
        // Clang says it if the source is missing.
        if !std::fs::metadata(&plan.source).is_ok_and(|m| m.is_file()) { return None; }
        let clang = std::fs::metadata(format!("{TOOLS}/clang")).ok()?;
        let made = clang.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis();
        let mut env: Vec<String> = std::env::vars().filter(|(k, _)| k.contains("PATH") && k != "PATH" || ["CCC_", "CLANG_", "LLVM_", "SOURCE_DATE_EPOCH", "TMP", "TEMP", "CC_", "NO_COLOR", "TERM"].iter().any(|p| k.starts_with(p))).map(|(k, v)| format!("{k}={v}")).collect();
        env.sort();
        let about = format!("{name}\n{}\n{made} {}\n{env:?}\n{defaults:?}\n{}", std::env::current_dir().ok()?.display(), clang.len(), plan.key);
        let var = |n| std::env::var(n).ok().filter(|d: &String| d.starts_with('/'));
        let dir = format!("{}/cc-plans", var("XDG_CACHE_HOME").or_else(|| var("HOME").map(|h| format!("{}/.cache", h.trim_end_matches('/'))))?);
        let mut h = std::hash::DefaultHasher::new();
        std::hash::Hash::hash(&about, &mut h);
        Some(Kept { file: format!("{dir}/{:016x}", std::hash::Hasher::finish(&h)), dir, about, plan })
    }
    fn read(&self) -> Option<Vec<Vec<String>>> { self.plan.fill(std::fs::read_to_string(&self.file).ok()?.strip_prefix(&self.about)?.strip_prefix("\n\n")?) }
    /// Another `cc` may read or write the same one meanwhile, so it appears as a whole.
    fn write(&self, steps: &[Vec<String>]) {
        let Some(kept) = self.plan.keep(steps) else { return };
        let part = format!("{}.{}", self.file, sys(Req::Getpid).and_then(Val::num).unwrap_or_default());
        std::fs::create_dir_all(&self.dir).ok();
        // They are quickly made again.
        if let Ok(l) = std::fs::read_dir(&self.dir).map(|l| l.flatten().collect::<Vec<_>>()) && l.len() >= PLANS_MAX { for f in l { std::fs::remove_file(f.path()).ok(); } }
        if std::fs::write(&part, format!("{}\n\n{kept}", self.about)).and_then(|()| std::fs::rename(&part, &self.file)).is_err() { std::fs::remove_file(&part).ok(); }
    }
}

fn main() {
    let mut args: Vec<String> = std::env::args().collect();
    let name = args.first().map_or("clang", |a| a.rsplit('/').next().unwrap_or(a));
    if name == "ld" { let args = args[1..].to_vec(); exit(ld(args)); }
    let name = if name.ends_with("++") { "clang++" } else { "clang" }.to_string();
    if !args.is_empty() { args.remove(0); }
    let linux = take_linux(&mut args);
    let args: Vec<String> = args.into_iter().map(translate).collect();
    let columns = match sys(Req::TtySize { fd: 2 }) { Ok(Val::Size { cols, .. }) => Some(cols), _ => None };
    let command = |extra: &[&str]| -> Vec<String> { [name.clone()].into_iter().chain(extra.iter().map(|s| s.to_string())).chain(if linux { linux_defaults(&args, columns) } else { defaults(&args, columns) }).chain(args.iter().cloned()).collect() };

    // The compiler proper, and requests that only print something.
    if args.first().is_some_and(|a| matches!(a.as_str(), "-cc1" | "-cc1as")) { exit(wait(start([name].into_iter().chain(args).collect(), [0, 1, 2])).code); }
    if linux && asks_target(&args) { println!("{LINUX}"); return; }
    if args.iter().any(|a| matches!(a.as_str(), "-###" | "--version" | "-help" | "--help" | "--help-hidden") || a.starts_with("-print-") || a.starts_with("--print-") || a.starts_with("-dump")) { exit(wait(start(command(&[]), [0, 1, 2])).code); }

    let kept = Kept::of(&args, &name, &if linux { linux_defaults(&args, columns) } else { defaults(&args, columns) });
    let mut todo = kept.as_ref().and_then(Kept::read).unwrap_or_else(|| {
        let Ok(Val::Fds(r, w)) = sys(Req::Pipe) else { eprintln!("clang: cannot create a pipe"); exit(1) };
        // Clang writes its plan byte by byte.
        let pid = start_with(command(&["-###"]), [0, w, w], gathering(2));
        close(w);
        let out = String::from_utf8_lossy(&read_to_end(r).unwrap_or_default()).into_owned();
        close(r);
        let planned = wait(pid);
        let said = messages(&out);
        write_all(2, said.as_bytes()).ok();
        if args.iter().any(|a| a == "-v") { write_all(2, about(&out, linux).as_bytes()).ok(); }
        if planned.code != 0 { exit(planned.code); }
        let todo = steps(&out).unwrap_or_else(|e| { eprintln!("clang: {e}"); exit(1) });
        // What it warned about it must say each time.
        if let Some(k) = &kept && said.is_empty() { k.write(&todo); }
        todo
    });
    let folders = std::env::var("LIBRARY_PATH").ok();
    for s in &mut todo { cc::library_path(s, folders.as_deref()); }

    // Clang would delete these itself.
    let mut temporary: Vec<String> = todo.iter().filter_map(|s| Some(s[s.iter().position(|a| a == "-o")? + 1..].first()?.clone())).filter(|f| f.starts_with("/tmp/") && !args.contains(f)).collect();
    let mut code = 0;
    for s in todo {
        let mut s = for_wasm(s);
        let pointers = take_pointers(&mut s);
        let mut named = Shared::default();
        if linux && s[0] == "wasm-ld" {
            s.extend(["-L/usr/local/lib", "-L/usr/lib"].map(String::from));
            if linux_program(&s).is_some() && !args.iter().any(|a| a == "-static") {
                s.insert(1, format!("-L{LINUX_LIBRARIES}"));
                let at;
                (named, at) = take(&mut s, &|f| std::fs::read(f).ok(), &|f| std::path::Path::new(f).exists());
                if !named.is_empty() {
                    // Beside the program, which nobody else makes at the same time.
                    let made = linux_program(&s).unwrap_or("a.out").to_string();
                    let own = [(format!("{made}.variables.a"), named.variables()), (format!("{made}.functions.so"), named.functions().into_bytes())];
                    for (f, b) in &own { if let Err(e) = std::fs::write(f, b) { eprintln!("clang: {f}: {e}"); exit(1); } }
                    temporary.extend(own.iter().map(|(f, _)| f.clone()));
                    s.splice(at..at, own.map(|(f, _)| f));
                    // The libraries need the program's C library.
                    if !s.iter().any(|a| a == "--export-dynamic" || a == "-E") { s.push("--export-dynamic".into()); }
                }
            }
        }
        let s = if linux { linux_link_line(s) } else { link_line(s) };
        let (made, program) = (library(&s).map(String::from), linux_program(&s).filter(|_| linux).map(String::from));
        if linux && s[0] == "wasm-ld" && args.iter().any(|a| a == "-v") { write_all(2, cc::told(&s).as_bytes()).ok(); }
        let end = if s[0] == "wasm-ld" { link(s) } else { compile(s) };
        if let Some(e) = end.error { eprintln!("clang: {e}"); }
        if end.code != 0 { code = end.code; break; }
        if let Some(f) = made && let Ok(mut b) = std::fs::read(&f) {
            let before = b.clone();
            ure_sys::module::own_variables(&mut b);
            if pointers { match casts::spill(&b) { Ok(new) => b = new, Err(e) => { eprintln!("clang: {f}: {e}"); code = 1; break; } } }
            // As for programs below. Who will load it, and with what, nobody knows yet.
            if linux { match casts::library(&b) { Ok(new) => b = new, Err(e) => { eprintln!("clang: {f}: {e}"); code = 1; break; } } }
            if b != before && let Err(e) = std::fs::write(&f, b) { eprintln!("clang: {f}: {e}"); code = 1; break; }
        }
        // Calls through function pointers of another type work on Linux (ADR 0044).
        if let Some(f) = program && let Err(e) = std::fs::read(&f).map_err(casts::Error::from).and_then(|old| { let mut own = casts::forkable(&old).unwrap_or_else(|e| { eprintln!("clang: warning: {f}: `fork` lets a child borrow the memory: {e}"); old.clone() }); usi::module::own_variables(&mut own); let new = if named.is_empty() { casts::program(&own)? } else { named.finish(&casts::library(&own)?)? }; if new != old { std::fs::write(&f, new)?; } Ok(()) }) { eprintln!("clang: {f}: {e}"); code = 1; break; }
    }
    for f in temporary { std::fs::remove_file(f).ok(); }
    exit(code);
}
