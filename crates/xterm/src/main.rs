use std::process::exit;
use ure_sys::{Req, SpawnArgs, Terminal, sys};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let own = args.first().map_or("xterm", |a| a.rsplit('/').next().unwrap_or(a)).to_string();
    let a = xterm::asked(args.get(1..).unwrap_or_default()).unwrap_or_else(|e| { eprintln!("{own}: {e}"); exit(1) });
    if a.version { println!("URE's terminal {}, under the name {own}", env!("CARGO_PKG_VERSION")); return; }
    // No command: the desktop starts the shell.
    let argv = if a.argv.is_empty() { vec!["bash".into()] } else { a.argv };
    if let Err(e) = sys(Req::Terminal(Terminal { args: SpawnArgs { argv, ..SpawnArgs::default() }, title: a.title, hold: a.hold })) { eprintln!("{own}: cannot open a terminal: {e}"); exit(1); }
}
