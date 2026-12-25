//! Clang's driver normally starts the compiler and the linker as programs, which WASI cannot do. This reads the steps from
//! `clang -###` and starts them itself, adding the options that make ordinary Unix sources work in URE.

pub mod shared;

const RESOURCES: &str = "/usr/lib/clang/22";
/// Headers that add what libure.a has (sdk/libc). They include the C library's own.
const HEADERS: &str = "/usr/include/ure";
const LIBRARIES: &str = "/usr/lib/wasm32-wasip1";
/// musl and the kernel's headers, and musl's libraries (sdk/musl).
const LINUX_HEADERS: &str = "/usr/include/wasm32-linux-musl";
pub const LINUX_LIBRARIES: &str = "/usr/lib/wasm32-linux-musl";
/// As on Linux. LLVM's default for WASM is 64 KB, and overflowing it silently corrupts memory.
const STACK: &str = "stack-size=8388608";

/// Parts of POSIX that wasi-libc offers only on request, because they are approximations: mmap copies files, and clock() counts elapsed time.
const EMULATED: [(&str, &str); 3] = [("-D_WASI_EMULATED_SIGNAL", "-lwasi-emulated-signal"), ("-D_WASI_EMULATED_MMAN", "-lwasi-emulated-mman"), ("-D_WASI_EMULATED_PROCESS_CLOCKS", "-lwasi-emulated-process-clocks")];

/// The lines that `-###` prints before the steps, besides warnings.
fn is_banner(l: &str) -> bool { ["Target:", "Thread model:", "InstalledDir:", "Build config:", "Configuration file:", " (in-process)"].iter().any(|p| l.starts_with(p)) || l.split_once(" version ").is_some_and(|(a, _)| a.ends_with("clang")) }
fn is_step(l: &str) -> bool { l.starts_with(" \"") }
const LINKER: &str = "/usr/lib/llvm/bin/wasm-ld";
/// How `-v` shows the step that links. CMake learns from it where libraries are.
pub fn told(step: &[String]) -> String { format!(" \"{LINKER}\"{}\n", step.iter().skip(1).map(|a| format!(" \"{}\"", a.replace('\\', "\\\\").replace('"', "\\\""))).collect::<String>()) }
/// What `-v` adds: gems and configure scripts read the target there. For Linux without the step that links, which is not the one that Clang planned.
pub fn about(out: &str, linux: bool) -> String { out.lines().filter(|l| is_banner(l) || is_step(l) && !(linux && l.starts_with(&format!(" \"{LINKER}\"")))).map(|l| if linux && l.starts_with("Target:") { format!("Target: {LINUX}\n") } else { format!("{l}\n") }).collect() }
pub const LINUX: &str = "wasm32-unknown-linux-musl";
/// Whether the only question is what programs are made for. Clang itself was told WASI (`take_linux`).
pub fn asks_target(args: &[String]) -> bool { args.iter().any(|a| matches!(a.as_str(), "-dumpmachine" | "--print-target-triple" | "-print-target-triple" | "--print-effective-triple" | "-print-effective-triple")) }
/// What LLVM 22's linker says before it crashes over debugging information (main.rs).
pub fn crashed_over_debugging(said: &str) -> bool { said.contains("Assertion failed: gotIndex != INVALID_INDEX") }
/// Libtool looks in what `ld` says of itself for whether it understands GNU's options and makes shared libraries. It does, by way of `for_wasm`.
pub fn ld_says(args: &[String], out: &str) -> String {
    let help = args.iter().any(|a| a == "--help");
    out.lines().map(|l| if l.starts_with("LLD ") && !l.contains("GNU") { format!("{l} (compatible with GNU linkers)\n") } else { format!("{l}\n") }).collect::<String>() + if help { "ld: supported targets: wasm32 (with shared libraries, as for elf)\n" } else { "" }
}
pub fn messages(out: &str) -> String { out.lines().filter(|l| !is_banner(l) && !is_step(l)).map(|l| format!("{l}\n")).collect() }
/// The commands to run, each with the tool's name first.
pub fn steps(out: &str) -> Result<Vec<Vec<String>>, String> {
    out.lines().filter(|l| is_step(l)).map(|l| {
        let words = unquote(l).ok_or_else(|| format!("cannot read this step: {l}"))?;
        // Being one program with many names, LLVM writes its path (or nothing), then the tool's name, then the arguments.
        if let Some(c) = words.iter().take(3).position(|w| matches!(w.as_str(), "-cc1" | "-cc1as")) { return Ok(["clang".to_string()].into_iter().chain(words[c..].iter().cloned()).collect()); }
        let tool = words.first().and_then(|w| w.rsplit('/').next()).filter(|t| !t.is_empty()).ok_or("the compiler named no program to run")?;
        Ok([tool.to_string()].into_iter().chain(words[1..].iter().cloned()).collect())
    }).collect()
}
fn unquote(line: &str) -> Option<Vec<String>> {
    let (mut words, mut chars) = (vec![], line.chars().peekable());
    loop {
        while chars.next_if_eq(&' ').is_some() {}
        let Some(first) = chars.next() else { return Some(words) };
        let mut w = String::new();
        if first == '"' { loop { match chars.next()? { '"' => break, '\\' => w.push(chars.next()?), c => w.push(c) } } } else { w.push(first); while let Some(c) = chars.next_if(|c| *c != ' ') { w.push(c); } }
        words.push(w);
    }
}

/// Whether to make a program for Linux (ADR 0032), as everything is that names no other target. Clang's driver knows how to compile for this
/// target but not how to link for it, so the option is taken out, the driver is told WASI, and the compiler proper Linux.
pub fn take_linux(args: &mut Vec<String>) -> bool {
    let linux = |t: &str| matches!(t, "wasm32-linux-musl" | "wasm32-unknown-linux-musl" | "wasm32-linux" | "wasm32-unknown-linux");
    // Libtool says it twice.
    args.retain(|a| !a.strip_prefix("--target=").is_some_and(linux));
    while let Some(i) = args.windows(2).position(|w| w[0] == "-target" && linux(&w[1])) { args.drain(i..i + 2); }
    !args.iter().any(|a| a.starts_with("--target=") || a == "-target")
}
/// Options that go before the user's, so that the user's win. `columns` is the width of the terminal, if output goes to one.
pub fn defaults(args: &[String], columns: Option<u16>) -> Vec<String> {
    let mut own: Vec<String> = EMULATED.map(|(define, _)| define.into()).into();
    if !args.iter().any(|a| a == "-nostdinc") { own.extend(["-isystem".into(), HEADERS.into()]); }
    options(args, columns, own)
}
pub fn linux_defaults(args: &[String], columns: Option<u16>) -> Vec<String> {
    let mut own: Vec<String> = ["-Xclang", "-triple", "-Xclang", "wasm32-unknown-linux-musl"].map(String::from).into();
    if !args.iter().any(|a| a == "-nostdinc") {
        own.extend(["-nostdlibinc", "-Xclang", "-c-isystem", "-Xclang", LINUX_HEADERS].map(String::from));
        // The headers of C++ stand before those of C. They are the same for both targets, but for the choices in `__config_site`.
        let cxx = [format!("{LINUX_HEADERS}/c++/v1"), "/usr/include/c++/v1".into()].into_iter().filter(|_| !args.iter().any(|a| a == "-nostdinc++"));
        own.extend(cxx.chain([LINUX_HEADERS.into()]).flat_map(|dir| ["-cxx-isystem".into(), dir]));
        own.extend(["-idirafter", "/usr/local/include", "-idirafter", "/usr/include"].map(String::from));
    }
    options(args, columns, own)
}
fn options(args: &[String], columns: Option<u16>, own: Vec<String>) -> Vec<String> {
    let has = |f: &str| args.iter().any(|a| a == f);
    let mut d = vec!["--start-no-unused-arguments".to_string(), "-resource-dir".into(), RESOURCES.into()];
    let mut llvm = |f: &str| if !args.iter().any(|a| a.starts_with(f.split('=').next().unwrap_or(f))) { d.extend(["-mllvm".into(), f.into()]); };
    llvm("-wasm-use-legacy-eh=false");
    llvm("-wasm-enable-sjlj");
    // setjmp is built on exceptions too, so plain C gets them as well.
    d.push(if has("-fno-exceptions") { "-mexception-handling" } else { "-fwasm-exceptions" }.into());
    d.extend(own);
    // Every thread has its own thread-local variables (sdk/libc/threads.c).
    d.push("-matomics".into());
    // LLVM has no common variables for WebAssembly (`common`).
    d.push("-D__common__=__weak__".into());
    // As on Linux. Clang would hide everything from programs that load a library, and from libraries.
    if !args.iter().any(|a| a.starts_with("-fvisibility=")) { d.push("-fvisibility=default".into()); }
    if let Some(c) = columns { d.extend(["-fcolor-diagnostics".into(), format!("-fmessage-length={c}")]); }
    d.push("--end-no-unused-arguments".into());
    d
}
/// Clang does not know the first for WebAssembly: the program may load libraries, and offers them its functions. The second
/// would make a program for WASI threads, with memory that several workers share.
pub fn translate(arg: String) -> String { match arg.as_str() { "-rdynamic" => "-Wl,--export-dynamic".into(), "-pthread" => "-D_REENTRANT".into(), _ => arg } }
/// The library that a finished command has made. The linker gives it a wrong place for thread-local variables, which `dlopen` can correct
/// only if it is not a constant. All threads share those of a library.
pub fn library(l: &[String]) -> Option<&str> { if l[0] != "wasm-ld" || !l.iter().any(|a| a == "-shared") { return None; } l.get(l.iter().position(|a| a == "-o")? + 1).map(String::as_str) }
/// The program that this linker command makes, rather than a library or an object file.
pub fn linux_program(l: &[String]) -> Option<&str> { if l[0] != "wasm-ld" || l.iter().any(|a| matches!(a.as_str(), "-shared" | "-r" | "--relocatable")) { return None; } l.get(l.iter().position(|a| a == "-o")? + 1).map(String::as_str) }
/// Makes a compiler command write its object file to standard output, and says which file that was. LLVM first writes an object and then
/// goes back to every place that refers to something else, with several calls for each: most of the time that a large file took. Where it
/// cannot go back, as in a pipe, it does that in memory. Text it writes word by word, which the runtime gathers for standard output.
pub fn piped(l: &mut [String]) -> Option<String> {
    let has = |a: &str, b: &str| l.windows(2).any(|w| w[0] == a && w[1] == b);
    let object = match l.get(1)?.as_str() { "-cc1" => l.iter().any(|a| matches!(a.as_str(), "-emit-obj" | "-E" | "-S" | "-emit-llvm")), "-cc1as" => has("-filetype", "obj"), _ => false };
    // What else goes to standard output would be mixed with it.
    if l[0] == "wasm-ld" || !object || has("-dependency-file", "-") { return None; }
    let at = l.iter().position(|a| a == "-o")? + 1;
    if l.get(at)? == "-" { return None; }
    Some(std::mem::replace(&mut l[at], "-".into()))
}
/// LLVM cannot write common variables (`-fcommon`) for WebAssembly, of which the linker keeps one. Weak ones come close: only the largest does
/// not win. So such a file is compiled in two halves: to LLVM's own language, in which `weak` exchanges the word, and from that: the second command still needs the file's name.
pub fn common(l: &[String]) -> Option<(Vec<String>, Vec<String>)> {
    if l.get(1)? != "-cc1" || !l.iter().any(|a| a == "-fcommon") { return None; }
    let made = l.iter().position(|a| a == "-emit-obj" || a == "-emit-llvm-bc")?;
    let (out, input) = (l.iter().position(|a| a == "-o")? + 1, l.iter().rposition(|a| a == "-x")?);
    let mut first = l.to_vec();
    first[made] = "-emit-llvm".into();
    *first.get_mut(out)? = "-".into();
    let (mut rest, mut skip) = (vec![], false);
    for a in &l[..input] {
        if std::mem::take(&mut skip) { continue; }
        skip = matches!(a.as_str(), "-dependency-file" | "-MT");
        if !skip && !matches!(a.as_str(), "-sys-header-deps" | "-MP" | "-fcommon") { rest.push(a.clone()); }
    }
    rest.extend(["-disable-llvm-passes", "-x", "ir"].map(String::from));
    Some((first, rest))
}
pub fn weak(ir: &str) -> String {
    ir.split_inclusive('\n').map(|l| match l.split_once(" = common ") { Some((name, rest)) if (l.starts_with("@\"") && name[2..].find('"') == Some(name.len() - 3)) || (l.starts_with('@') && !name.contains([' ', '"'])) => format!("{name} = weak {rest}"), _ => l.to_string() }).collect()
}
/// With `-flto` the linker is what compiles, and needs the options of `options`. LLVM refuses to be told twice.
fn compiles(l: &mut Vec<String>) {
    let new: Vec<String> = ["-wasm-enable-eh", "-wasm-enable-sjlj", "-exception-model=wasm", "-wasm-use-legacy-eh=false"].into_iter().filter(|o| !l.iter().any(|a| a.trim_start_matches("-mllvm=").starts_with(o.split('=').next().unwrap_or(o)))).flat_map(|o| ["-mllvm".to_string(), o.to_string()]).collect();
    l.extend(new);
}
/// Leaves out what makes sense only for ELF files, and which `wasm-ld` does not know. Libraries need no groups: it goes back to earlier ones.
pub fn for_wasm(l: Vec<String>) -> Vec<String> {
    const ALONE: [&str; 21] = ["--start-group", "--end-group", "-(", "-)", "--as-needed", "--no-as-needed", "--no-undefined", "--sort-common", "-Bsymbolic-functions", "--enable-new-dtags", "--disable-new-dtags", "--warn-common",
        "--no-copy-dt-needed-entries", "--copy-dt-needed-entries", "--allow-shlib-undefined", "--no-allow-shlib-undefined", "--eh-frame-hdr", "--no-eh-frame-hdr", "--stats", "--no-ld-generated-unwind-info", "--no-relax"];
    const WITH_VALUE: [&str; 7] = ["--hash-style", "-rpath-link", "--version-script", "--exclude-libs", "--dynamic-list", "-dynamic-linker", "--icf"];
    if l[0] != "wasm-ld" { return l; }
    let mut skip = false;
    l.into_iter().filter(|a| {
        if std::mem::take(&mut skip) { return false; }
        skip = WITH_VALUE.contains(&a.as_str());
        !skip && !ALONE.contains(&a.as_str()) && !WITH_VALUE.iter().any(|o| a.strip_prefix(o).is_some_and(|r| r.starts_with('=')))
    }).collect()
}
/// A program that loads libraries has all of musl and shows it to them, as nobody knows what they will ask for.
const LINUX_LOADS: [&str; 11] = ["--export-all", "--export-table", "--growable-table", "--allow-multiple-definition", "--export-if-defined=__c_longjmp", "--export-if-defined=__cpp_exception", "--whole-archive", "-lsetjmp", "-lc", "--no-whole-archive", "-lstart"];
/// Takes out the option that asks for a library whose functions show a garbage collector what they hold (casts::spill). Ruby's extensions need it.
pub fn take_pointers(l: &mut Vec<String>) -> bool { let n = l.len(); l.retain(|a| a != "--pointers-on-stack"); l.len() != n }
/// Completes a linker command that makes a library.
fn library_line(mut l: Vec<String>) -> Vec<String> {
    // The program that loads it brings the C library, of which there must be only one.
    if let Some(e) = l.iter().position(|a| a == "--entry") { l.drain(e..e + 2); }
    l.retain(|a| !a.ends_with("crt1-reactor.o") && !["-lc", "-lm", "-ldl", "-lpthread"].contains(&a.as_str()));
    // A C++ library contains its own C++ runtime, built as code for libraries (crates/xtask/src/cxx.rs). Each kind of data gets its
    // own segment: when LLD 22 puts them in one, and thread-local variables come first, everything after them is misplaced
    // (llvm/llvm-project#127355). With extended-const each segment says where it goes; dl.js reads that.
    l.splice(1..1, ["--experimental-pic", "--unresolved-symbols=import-dynamic", "--export-if-defined=__tls_base", "--extra-features=extended-const"].map(String::from));
    // Its exceptions need the unwinder, which Clang names only for programs.
    if !l.iter().any(|a| a == "-lunwind") && let Some(at) = l.iter().position(|a| a == "-lc++abi") { l.insert(at + 1, "-lunwind".into()); }
    compiles(&mut l);
    l
}
/// Adds the folders of LIBRARY_PATH to a linker command, after those it names itself. An empty one is the current folder.
pub fn library_path(l: &mut Vec<String>, folders: Option<&str>) {
    let Some(folders) = folders.filter(|f| !f.is_empty() && l[0] == "wasm-ld") else { return };
    l.extend(folders.split(':').map(|f| format!("-L{}", if f.is_empty() { "." } else { f })));
}
/// Completes a linker command that links the C library.
pub fn link_line(mut l: Vec<String>) -> Vec<String> {
    if l[0] != "wasm-ld" { return l; }
    if l.iter().any(|a| a == "-shared") {
        let mut l = library_line(l);
        l.insert(5, format!("-L{LIBRARIES}/pic"));
        return l;
    }
    let emulated = || EMULATED.map(|(_, lib)| lib);
    if let Some(c) = l.iter().position(|a| a == "-lc") {
        // Who loads libraries cannot know which of these functions they will ask for.
        let libraries: Vec<&str> = if l.iter().any(|a| a == "--export-dynamic" || a == "-E") {
            ["--export-all", "--export-table", "--growable-table", "--export=__stack_pointer", "--allow-multiple-definition", "--whole-archive", "-lure", "-lsetjmp"].into_iter().chain(emulated()).chain(["-lc-all", "--no-whole-archive", "-lunwind", "-luremain", "-lc"]).collect()
        } else { ["--export=__stack_pointer", "--export-if-defined=__tls_base", "-lunwind", "-lsetjmp", "-luremain", "-lure"].into_iter().chain(emulated()).chain(["-lc"]).collect() };
        // libffi puts the functions it makes in the table.
        let ffi = !libraries.contains(&"--export-table") && l.iter().any(|a| a == "-lffi");
        l.splice(c..c + 1, libraries.into_iter().map(String::from));
        if ffi { l.splice(1..1, ["--export-table", "--growable-table"].map(String::from)); }
    }
    if let Some(c) = l.iter().position(|a| a.ends_with("crt1-command.o")) { l.insert(c + 1, format!("{LIBRARIES}/ure-start.o")); l.splice(1..1, ["-z", STACK, "--stack-first"].map(String::from)); compiles(&mut l); }
    l
}
/// The same for a Linux program: what Clang gives a program for WASI is exchanged for musl's.
pub fn linux_link_line(mut l: Vec<String>) -> Vec<String> {
    if l[0] != "wasm-ld" { return l; }
    let shared = l.iter().any(|a| a == "-shared");
    let start = l.iter().position(|a| a.ends_with("crt1-command.o"));
    if !shared && start.is_none() { return l; }
    l.retain(|a| !a.starts_with(&format!("-L{LIBRARIES}")));
    if shared {
        let mut l = library_line(l);
        l.insert(1, format!("-L{LINUX_LIBRARIES}"));
        return l;
    }
    if let Some(s) = l.iter().position(|a| a.ends_with("crt1-command.o")) { l[s] = format!("{LINUX_LIBRARIES}/crt1.o"); }
    if let Some(c) = l.iter().position(|a| a == "-lc") {
        // libstart.a has what stands between crt1.o and the program's own `main`, of which there is only one kind.
        let libraries: &[&str] = if l.iter().any(|a| a == "--export-dynamic" || a == "-E") { &LINUX_LOADS } else { &["-lsetjmp", "-lstart", "-lc"] };
        l.splice(c..c + 1, libraries.iter().map(|s| s.to_string()));
    }
    if let Some(c) = l.iter().position(|a| a == "-lc++abi") && !l.iter().any(|a| a == "-lunwind") { l.insert(c + 1, "-lunwind".into()); }
    l.splice(1..1, ["-z", STACK, "--stack-first", "--export=__stack_pointer", "--export-if-defined=__tls_base", &format!("-L{LINUX_LIBRARIES}")].map(String::from));
    // libffi puts the functions it makes in the table.
    if l.iter().any(|a| a == "-lffi") && !l.iter().any(|a| a == "--export-table") { l.splice(1..1, ["--export-table", "--growable-table"].map(String::from)); }
    compiles(&mut l);
    // It marks the end of the thread-local variables, so it must be the last.
    l.push(format!("{LINUX_LIBRARIES}/crtn.o"));
    l
}

/// Clang's plan for one source file, which serves others that are compiled with the same options: only names differ. Asking Clang starts the
/// whole compiler once more for each file. Whatever is not certain gives `None`, and Clang is asked.
pub struct Plan { /// The options, without names.
    pub key: String, pub source: String, names: Vec<(char, String)> }
/// Stands before the letter of a name, and is in no command.
const NAME: char = '\u{1}';
impl Plan {
    pub fn of(args: &[String]) -> Option<Plan> {
        let (mut key, mut names, mut source, mut compiles): (Vec<String>, Vec<(char, String)>, Option<String>, bool) = (vec![], vec![], None, false);
        let mut all = args.iter();
        while let Some(a) = all.next() {
            // These ask for more steps or files, bring options from elsewhere, or say what the source is.
            if a == "-" || a.contains([NAME, '\n']) || ["@", "-save-temps", "--save-temps", "--config", "-x", "-###", "-S", "-E", "-M", "-gsplit-dwarf", "-ftime", "-foffload", "--driver", "-ccc", "-fmodule", "-serialize", "--serialize"].iter().any(|p| a.starts_with(p)) && !matches!(a.as_str(), "-MD" | "-MMD" | "-MP" | "-MF") || matches!(a.as_str(), "-v" | "-fsyntax-only") { return None; }
            match a.as_str() {
                "-c" => { compiles = true; key.push(a.clone()); }
                "-o" | "-MF" => { let (l, n) = (if a == "-o" { 'o' } else { 'd' }, all.next()?); if n == "-" || names.iter().any(|(m, _)| *m == l) { return None; } names.push((l, n.clone())); key.extend([a.clone(), format!("{NAME}{l}")]); }
                _ if !a.starts_with('-') && [".c", ".cc", ".cpp", ".cxx", ".C"].iter().any(|e| a.ends_with(e)) => { if source.replace(a.clone()).is_some() { return None; } key.push(format!("{NAME}s{}", &a[a.rfind('.')?..])); }
                _ => key.push(a.clone()),
            }
        }
        let source = source.filter(|_| compiles)?;
        let has = |l| names.iter().any(|(m, _)| *m == l);
        // Clang makes up the name of that file.
        if !has('d') && args.iter().any(|a| a == "-MD" || a == "-MMD") { return None; }
        let base = source.rsplit('/').next()?.to_string();
        if !has('o') { names.push(('o', format!("{}.o", &base[..base.rfind('.')?]))); }
        names.push(('s', source.clone()));
        if names.iter().enumerate().any(|(i, (_, n))| n.is_empty() || key.contains(n) || names[..i].iter().any(|(_, m)| m == n)) { return None; }
        // It may be the source's own name.
        if base != source && (names.iter().any(|(_, n)| *n == base) || key.contains(&base)) { return None; }
        names.push(('b', base));
        Some(Plan { key: key.join("\n"), source, names })
    }
    /// The plan in a form for `fill`, if it is one step in which every name is a word of its own.
    pub fn keep(&self, steps: &[Vec<String>]) -> Option<String> {
        let [step] = steps else { return None };
        if step.get(1)? != "-cc1" { return None; }
        let mut out = vec![];
        for (i, w) in step.iter().enumerate() {
            if w.contains([NAME, '\n']) { return None; }
            let own = i.checked_sub(1).and_then(|i| step.get(i)).is_some_and(|b| b == "-main-file-name");
            match self.names.iter().find(|(l, n)| n == w && own == (*l == 'b')) {
                Some((l, _)) => out.push(format!("{NAME}{l}")),
                None if self.names.iter().any(|(_, n)| w.contains(n.as_str())) => return None,
                None => out.push(w.clone()),
            }
        }
        Some(out.join("\n"))
    }
    pub fn fill(&self, kept: &str) -> Option<Vec<Vec<String>>> {
        let step: Vec<String> = kept.split('\n').map(|w| match w.strip_prefix(NAME) { Some(l) => self.names.iter().find(|(m, _)| l.starts_with(*m)).map(|(_, n)| n.clone()), None => Some(w.into()) }).collect::<Option<_>>()?;
        (step.get(1)? == "-cc1").then_some(vec![step])
    }
}
