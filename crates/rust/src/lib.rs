//! rustc, compiled to WebAssembly, cannot start a linker. This decides from the command line what the compiler does
//! alone (libraries, checks, questions) and what it compiles for `wasm-ld` to finish (programs).

/// Where the package puts the compiler and Rust's libraries.
pub const HOME: &str = "/usr/lib/rust";
pub const TARGET: &str = "wasm32-wasip1";

#[derive(Debug)]
pub enum Plan { Compiler(Vec<String>), Program(Program) }
#[derive(Debug, Default)]
pub struct Program {
    pub name: String, pub output: String,
    args: Vec<String>, crates: Vec<String>, dirs: Vec<String>, native: Vec<String>, extra: Vec<String>, debug: bool,
}

/// Options whose value may be the next argument.
const WITH_VALUE: [&str; 30] = ["-o", "-L", "-l", "-C", "-Z", "-A", "-W", "-D", "-F", "--allow", "--warn", "--deny", "--forbid", "--force-warn", "--cap-lints", "--codegen", "--crate-name", "--crate-type", "--edition", "--emit", "--extern", "--out-dir", "--print", "--sysroot", "--target", "--explain", "--cfg", "--check-cfg", "--error-format", "--color"];
const WITH_VALUE_TOO: [&str; 4] = ["--json", "--remap-path-prefix", "--diagnostic-width", "--env-set"];

/// One option with its value, and how it was written.
struct Arg { option: String, value: String, separator: Option<&'static str> }
impl Arg {
    fn write(&self, out: &mut Vec<String>) {
if let Some(s) = self.separator { out.push(format!("{}{s}{}", self.option, self.value)); return; }
        if !self.option.is_empty() { out.push(self.option.clone()); }
        if !self.value.is_empty() || self.option.is_empty() { out.push(self.value.clone()); }
    }
}
fn split(args: &[String]) -> Vec<Arg> {
    let takes = |o: &str| WITH_VALUE.contains(&o) || WITH_VALUE_TOO.contains(&o);
    let (mut out, mut it) = (vec![], args.iter());
    while let Some(a) = it.next() {
        let arg = |option: &str, value: &str, separator| Arg { option: option.into(), value: value.into(), separator };
        out.push(if !a.starts_with('-') || a == "-" { arg("", a, None) }
            else if takes(a) { arg(a, it.next().map_or("", |v| v), None) }
            else if let Some((o, v)) = a.split_once('=').filter(|(o, _)| o.starts_with("--")) { arg(o, v, Some("=")) }
            else if a.is_char_boundary(2) && a.len() > 2 && takes(&a[..2]) { arg(&a[..2], &a[2..], Some("")) }
            else { arg(a, "", None) });
    }
    out
}
/// The C library inside the compiler is too old to follow `..` out of the current folder, so such paths become absolute.
fn reachable(path: &str, cwd: &str) -> String {
    if path.starts_with('/') || !path.split('/').any(|p| p == "..") { return path.into(); }
    let mut parts: Vec<&str> = vec![];
    for p in cwd.split('/').chain(path.split('/')) { match p { "" | "." => {} ".." => { parts.pop(); } p => parts.push(p) } }
    format!("/{}", parts.join("/"))
}
/// The kinds that the source asks for: `#![crate_type = "lib"]`.
fn types_in(source: &str) -> Vec<String> {
    source.lines().filter_map(|l| l.trim_start().strip_prefix("#![crate_type")?.split('"').nth(1).map(String::from)).collect()
}

/// `read` gives the text of a source file.
pub fn plan(args: &[String], cwd: &str, read: &dyn Fn(&str) -> Option<String>) -> Result<Plan, String> {
    let mut all = split(args);
    for a in &mut all {
        if !matches!(a.option.as_str(), "" | "-o" | "-L" | "--extern" | "--out-dir") { continue; }
        // -L kind=path, --extern name=path
        let path = if matches!(a.option.as_str(), "-L" | "--extern") { a.value.find('=').map_or(0, |i| i + 1) } else { 0 };
        a.value = format!("{}{}", &a.value[..path], reachable(&a.value[path..], cwd));
    }
    let values = |o: &str| all.iter().filter(|a| a.option == o).map(|a| a.value.clone()).collect::<Vec<_>>();
    let has = |o: &str| all.iter().any(|a| a.option == o);
    let mut base: Vec<String> = vec![];
    if !has("--sysroot") { base.extend(["--sysroot".into(), HOME.into()]); }
    if !has("--target") { base.extend(["--target".into(), TARGET.into()]); }
    let write = |keep: &dyn Fn(&Arg) -> bool| { let mut v = base.clone(); all.iter().filter(|a| keep(a)).for_each(|a| a.write(&mut v)); v };

    let only_asks = ["--print", "--explain", "--version", "-V", "-vV", "-Vv", "--help", "-h"].iter().any(|o| has(o));
    let (Some(input), false) = (values("").first().cloned(), only_asks) else { return Ok(Plan::Compiler(write(&|_| true))) };
    let list = |o: &str| values(o).iter().flat_map(|v| v.split(',').map(String::from).collect::<Vec<_>>()).collect::<Vec<_>>();
    let mut types = list("--crate-type");
    if types.is_empty() { types = read(&input).map_or(vec![], |s| types_in(&s)); }
    if types.is_empty() || has("--test") { types = vec!["bin".into()]; }
    let emit = list("--emit");
    if !emit.is_empty() && !emit.iter().any(|e| e == "link" || e.starts_with("link=")) { return Ok(Plan::Compiler(write(&|_| true))); }
    if types.iter().all(|t| matches!(t.as_str(), "lib" | "rlib" | "staticlib")) { return Ok(Plan::Compiler(write(&|_| true))); }
    if let Some(t) = types.iter().find(|t| *t != "bin") { return Err(format!("crate type {t} is not available in URE{}", if types.len() > 1 { " together with others" } else { "" })); }
    if emit.len() > 1 || emit.iter().any(|e| e != "link") { return Err("--emit with link and something else is not available in URE: run rustc once for each".into()); }

    let file = input.rsplit('/').next().unwrap_or(&input);
    let stem = values("--crate-name").pop().unwrap_or_else(|| if input == "-" { "rust_out".into() } else { file.strip_suffix(".rs").unwrap_or(file).into() });
    let output = values("-o").pop().unwrap_or_else(|| values("--out-dir").pop().map_or(stem.clone(), |d| format!("{}/{stem}", d.trim_end_matches('/'))));
    let codegen: Vec<String> = values("-C").into_iter().chain(values("--codegen")).collect();
    Ok(Plan::Program(Program {
        crates: values("--extern").iter().filter_map(|e| e.split_once('=')).map(|(_, p)| p.strip_suffix(".rmeta").map_or(p.into(), |p| format!("{p}.rlib"))).collect(),
        dirs: values("-L").iter().map(|d| d.split_once('=').map_or(d.clone(), |(_, d)| d.into())).collect(),
        native: values("-l").iter().map(|l| format!("-l{}", l.split_once('=').map_or(l.as_str(), |(_, l)| l))).collect(),
        extra: codegen.iter().flat_map(|c| match c.split_once('=') { Some(("link-arg", v)) => vec![v.into()], Some(("link-args", v)) => v.split_whitespace().map(String::from).collect(), _ => vec![] }).collect(),
        debug: has("-g") || codegen.iter().any(|c| c.starts_with("debuginfo=") && c != "debuginfo=0"),
        args: write(&|a| !matches!(a.option.as_str(), "-o" | "--out-dir" | "--emit")),
        name: stem.replace('-', "_"), output,
    }))
}
impl Program {
    /// Into an object file. With save-temps the compiler also keeps the glue for the memory allocator, as LLVM bitcode.
    pub fn compile(&self, temporary: &str) -> Vec<String> {
        self.args.iter().cloned().chain(["-C".into(), "save-temps".into(), "--emit=obj".into(), "-o".into(), format!("{temporary}/out.o")]).collect()
    }
}
/// What the compiler left for the linker.
pub fn is_input(file: &str) -> bool { file.ends_with(".rcgu.o") || (file.ends_with(".rcgu.bc") && !file.contains("-cgu.")) }
/// `list` gives the names of the files in a directory. Libraries are only used as far as something needs them, so all can be named.
pub fn link_line(p: &Program, objects: &[String], list: &dyn Fn(&str) -> Vec<String>) -> Vec<String> {
    let std = format!("{HOME}/lib/rustlib/{TARGET}/lib");
    let mut l: Vec<String> = ["wasm-ld", "-m", "wasm32", "-z", "stack-size=8388608", "--stack-first"].map(String::from).into();
    if !p.debug { l.push("--strip-debug".into()); }
    l.extend([format!("{std}/self-contained/crt1-command.o"), format!("{std}/self-contained/ure-start.o")]);
    l.extend(objects.iter().chain(&p.crates).cloned());
    let rlibs = |d: &str| { let mut f: Vec<String> = list(d).into_iter().filter(|f| f.ends_with(".rlib") && !f.starts_with("libpanic_unwind-")).map(|f| format!("{d}/{f}")).collect(); f.sort(); f };
    for d in &p.dirs { l.extend(rlibs(d).into_iter().filter(|f| !p.crates.contains(f))); }
    for d in &p.dirs { l.extend(["-L".into(), d.clone()]); }
    l.extend(p.native.iter().cloned());
    l.extend(rlibs(&std));
    l.push(format!("{std}/self-contained/libc.a"));
    l.extend(p.extra.iter().cloned());
    l.extend(["-o".into(), p.output.clone()]);
    l
}
