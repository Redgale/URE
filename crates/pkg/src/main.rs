use pkg::{Installed, Store, read_manifest};
use std::{fs::File, io::{BufReader, IsTerminal, Write, stdout}, process::exit};

const USAGE: &str = "usage: pkg list
       pkg install FILE.urepkg...
       pkg info NAME | FILE.urepkg
       pkg files NAME
       pkg check [NAME]
       pkg remove NAME...";

fn open(path: &str) -> Result<BufReader<File>, String> { File::open(path).map(BufReader::new).map_err(|e| format!("{path}: {e}")) }
fn describe(m: &pkg::Manifest) { println!("{} {}\n{}\n{}\n\nLicence: {}\nFiles:   {}", m.name, m.version, m.title, m.description, m.license, m.files.len()); if !m.homepage.is_empty() { println!("Website: {}", m.homepage); } }
fn install(store: &Store, path: &str) -> Result<(), String> {
    let m = read_manifest(open(path)?).map_err(|e| format!("{path}: {e}"))?;
    let show = stdout().is_terminal();
    println!("Checking {} {}...", m.name, m.version);
    let mut shown = usize::MAX;
    store.install(open(path)?, &mut |done, total| if show && done * 100 / total != shown { shown = done * 100 / total; print!("\rInstalling: {shown}%"); stdout().flush().ok(); }).map_err(|e| format!("{path}: {e}"))?;
    println!("{}Installed {} {} ({} files).", if show { "\r\x1b[K" } else { "" }, m.name, m.version, m.files.len());
    Ok(())
}
fn state(i: &Installed) -> &str { if i.complete { "" } else { "  (installation was interrupted; install it again or remove it)" } }
fn run(args: &[&str]) -> Result<i32, String> {
    let store = Store::new("/");
    match args {
        ["list"] => { let all = store.list()?; if all.is_empty() { println!("No packages are installed."); } for i in &all { println!("{:<16} {:<12} {}{}", i.manifest.name, i.manifest.version, i.manifest.title, state(i)); } }
        ["install", files @ ..] if !files.is_empty() => for f in files { install(&store, f)?; },
        ["info", what] if what.ends_with(".urepkg") => describe(&read_manifest(open(what)?).map_err(|e| format!("{what}: {e}"))?),
        ["info", name] => { let i = store.find(name)?; describe(&i.manifest); if !i.complete { println!("{}", state(&i).trim()); } }
        ["files", name] => for f in store.find(name)?.manifest.files.keys() { println!("{f}"); },
        ["check", names @ ..] => {
            let names: Vec<String> = if names.is_empty() { store.list()?.into_iter().map(|i| i.manifest.name).collect() } else { names.iter().map(|s| s.to_string()).collect() };
            let mut bad = 0;
            for n in names { let problems = store.check(&n)?; for p in &problems { println!("{n}: {p}"); } if problems.is_empty() { println!("{n}: ok"); } bad += problems.len(); }
            return Ok((bad > 0) as i32);
        }
        ["remove", names @ ..] if !names.is_empty() => for n in names { for kept in store.remove(n)? { println!("Kept {kept}, because it was changed."); } println!("Removed {n}."); },
        _ => { eprintln!("{USAGE}"); return Ok(2); }
    }
    Ok(0)
}
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    exit(run(&args.iter().map(String::as_str).collect::<Vec<_>>()).unwrap_or_else(|e| { eprintln!("pkg: {e}"); 1 }));
}
