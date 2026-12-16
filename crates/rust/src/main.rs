use rust::{HOME, Plan, is_input, link_line, plan};
use std::{env, fs, process::exit};
use ure_sys::{Pid, Req, SpawnArgs, Val, sys};

const LINKER: &str = "/usr/lib/llvm/bin/wasm-ld";

/// Runs a program to its end.
fn run(program: &str, args: Vec<String>) -> i32 {
    // Otherwise the compiler leaves a file in the current folder when it crashes.
    let env = env::vars().chain([("RUSTC_ICE".to_string(), "0".to_string())]).collect();
    let end = sys(Req::Spawn(SpawnArgs { argv: [program.to_string()].into_iter().chain(args).collect(), env: Some(env), ..SpawnArgs::default() })).and_then(Val::num).and_then(|pid| sys(Req::Wait { pid: pid as Pid })).and_then(Val::status);
    match end {
        Ok(s) => { if let Some(e) = s.error { eprintln!("rustc: {e}"); } s.code }
        Err(e) => { eprintln!("rustc: cannot start {program}: {e}"); 1 }
    }
}
fn names(dir: &str) -> Vec<String> { fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect() }

fn main() {
    let mut args: Vec<String> = env::args().skip(1).collect();
    if let (Ok(Val::Size { cols, .. }), false) = (sys(Req::TtySize { fd: 2 }), args.iter().any(|a| a.starts_with("--diagnostic-width"))) { args.push(format!("--diagnostic-width={cols}")); }
    let cwd = env::current_dir().map_or("/".into(), |d| d.to_string_lossy().into_owned());
    let compiler = format!("{HOME}/rustc.wasm");
    let program = match plan(&args, &cwd, &|f| fs::read_to_string(f).ok()) { Err(e) => { eprintln!("rustc: {e}"); exit(1) } Ok(Plan::Compiler(a)) => exit(run(&compiler, a)), Ok(Plan::Program(p)) => p };
    if !fs::exists(LINKER).unwrap_or(false) { eprintln!("rustc: building a program needs the linker from the package clang. Install that package as well."); exit(1); }

    let pid = sys(Req::Getpid).and_then(Val::num).unwrap_or_default();
    let temporary = format!("/tmp/rustc-{pid}");
    if let Err(e) = fs::create_dir_all(&temporary) { eprintln!("rustc: {temporary}: {e}"); exit(1); }
    let mut code = run(&compiler, program.compile(&temporary));
    if code == 0 {
        let objects: Vec<String> = names(&temporary).into_iter().filter(|f| is_input(f)).map(|f| format!("{temporary}/{f}")).collect();
        code = run(LINKER, link_line(&program, &objects, &names).split_off(1));
    }
    fs::remove_dir_all(&temporary).ok();
    exit(code);
}
