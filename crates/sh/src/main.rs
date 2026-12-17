use sh::shell::Shell;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut sh = Shell::new(vec!["sh".into()], std::env::vars());
    // `ps` and `confine` are also programs, for other shells.
    if let Some(own @ ("ps" | "confine")) = args.first().and_then(|a| a.rsplit('/').next()) {
        let line: Vec<String> = [own.to_string()].into_iter().chain(args[1..].iter().cloned()).collect();
        std::process::exit(sh::builtins::run(&mut sh, &line));
    }
    let mut rest = args.get(1..).unwrap_or_default();
    // Options of `set` can come first, as in `sh -e script`.
    while let Some(o) = rest.first().filter(|o| o.len() > 1 && o.starts_with(['-', '+']) && !o.starts_with("--") && !o.contains('c')) {
        let n = if o.ends_with('o') { 2 } else { 1 };
        let line: Vec<String> = ["set".to_string()].into_iter().chain(rest.iter().take(n).cloned()).collect();
        let code = sh::builtins::run(&mut sh, &line);
        if code != 0 { std::process::exit(code); }
        rest = rest.get(n..).unwrap_or_default();
    }
    let script = |sh: &mut Shell, src: &str| { sh.tty = false; sh.run(src); sh.finish() };
    let code = match rest.first().map(String::as_str) {
        Some("--state") => sh.resume(),
        Some(c) if c.starts_with('-') && c.ends_with('c') => match rest.get(1) {
            None => { sh.error("-c needs a command"); 2 }
            Some(src) => {
                for f in c[1..c.len() - 1].chars() { sh.options.insert(f); }
                if rest.len() > 2 { sh.args = rest[2..].to_vec(); }
                script(&mut sh, src)
            }
        },
        Some(o) if o.starts_with("--") => { sh.error(format!("unknown option {o}")); 2 }
        Some(f) => { let f = f.to_string(); sh.args = rest.to_vec(); sh.tty = false; match sh.run_file(&f) { Some(_) => sh.finish(), None => 127 } }
        None if sh.tty => sh.interactive(),
        None => { let src = ure_sys::read_to_end(0).unwrap_or_default(); script(&mut sh, &String::from_utf8_lossy(&src)) }
    };
    std::process::exit(code);
}
