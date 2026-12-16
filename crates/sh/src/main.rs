use sh::shell::Shell;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut sh = Shell::new(args.get(1..).unwrap_or_default().to_vec(), std::env::vars());
    let code = match args.get(1).map(String::as_str) {
        Some("-c") => { let src = args.get(2).cloned().unwrap_or_default(); sh.args = args.get(3..).filter(|a| !a.is_empty()).map_or(vec!["sh".into()], |a| a.to_vec()); sh.run(&src) }
        Some(f) if !f.starts_with('-') => { let f = f.to_string(); sh.run_file(&f) }
        Some(f) => { sh.error(format!("unknown option {f}")); 2 }
        None => { sh.args = vec!["sh".into()]; if sh.tty { sh.interactive() } else { let src = ure_sys::read_to_end(0).unwrap_or_default(); sh.run(&String::from_utf8_lossy(&src)) } }
    };
    std::process::exit(sh.exit.unwrap_or(code));
}
