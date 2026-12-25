use cc::{defaults, link_line, steps};
/// What the linker is told in case that it compiles (`-flto`).
const COMPILES: &str = " -mllvm -wasm-enable-eh -mllvm -wasm-enable-sjlj -mllvm -exception-model=wasm -mllvm -wasm-use-legacy-eh=false";
fn v(s: &str) -> Vec<String> { s.split(' ').map(String::from).collect() }
const HASHES: &str = r#"clang version 22.1.6 (https://example/llvm a8982d3)
Target: wasm32-unknown-wasip1
Thread model: posix
InstalledDir: 
Build config: +assertions
 (in-process)
 "" "clang" "-cc1" "-triple" "wasm32-unknown-wasip1" "-D" "GREETING=\"it costs \$5 \\ day\"" "-o" "/tmp/a b-1.o" "-x" "c" "a b.c"
 "wasm-ld" "-m" "wasm32" "-L/usr/lib/wasm32-wasip1" "/usr/lib/wasm32-wasip1/crt1-command.o" "/tmp/a b-1.o" "-lc" "-o" "t"
"#;
#[test] fn reads_the_steps_with_their_quoting() {
    let s = steps(HASHES).unwrap(); assert_eq!(s.len(), 2); assert_eq!(s[0][..3], ["clang", "-cc1", "-triple"]); assert_eq!(s[0][5], r#"GREETING="it costs $5 \ day""#); assert_eq!(s[0].last().unwrap(), "a b.c"); assert_eq!(s[1][0], "wasm-ld");
    assert_eq!(steps("clang: warning: argument unused during compilation: '-lm'\nclang version 22\nTarget: x\n \"\" \"clang\" \"-cc1\" \"a.c\"\n").unwrap().len(), 1);
}
#[test] fn messages_that_are_not_steps_are_kept_for_the_user() { assert_eq!(cc::messages("clang: warning: odd [-Wodd]\nclang version 22.1.6 (x)\nTarget: t\nThread model: posix\nInstalledDir: \nBuild config: +assertions\n \"\" \"clang\"\n"), "clang: warning: odd [-Wodd]\n"); }
#[test] fn exceptions_and_setjmp_work_by_default_but_can_be_chosen() {
    let d = defaults(&v("a.cc -o a"), None).join(" "); for f in ["-resource-dir /usr/lib/clang/22", "-fwasm-exceptions", "-mllvm -wasm-use-legacy-eh=false", "-mllvm -wasm-enable-sjlj", "-D_WASI_EMULATED_SIGNAL"] { assert!(d.contains(f), "{d}"); } assert!(!d.contains("color"));
    // LLVM refuses an option given twice.
    let d = defaults(&v("a.o -o a"), Some(80)); assert_eq!((d[0].as_str(), d.last().unwrap().as_str()), ("--start-no-unused-arguments", "--end-no-unused-arguments"), "no warnings about options that the user did not write");
    let d = defaults(&v("-mllvm -wasm-enable-sjlj -fno-exceptions a.cc"), Some(100)).join(" "); assert!(!d.contains("sjlj") && !d.contains("wasm-exceptions") && d.contains("-fcolor-diagnostics") && d.contains("-fmessage-length=100"), "{d}");
}
#[test] fn linking_adds_what_unix_programs_expect() {
    let l = link_line(steps(HASHES).unwrap().remove(1)); let at = |s: &str| l.iter().position(|a| a == s).unwrap_or_else(|| panic!("no {s} in {l:?}"));
    assert!(at("-lsetjmp") < at("-lc") && at("-lunwind") < at("-lc") && at("-lwasi-emulated-signal") < at("-lc") && at("/usr/lib/wasm32-wasip1/ure-start.o") < at("/tmp/a b-1.o")); assert!(l.contains(&"stack-size=8388608".into())); assert_eq!(l[0], "wasm-ld");
    let own = link_line(v("wasm-ld crt1-command.o -z stack-size=65536 -lc")); assert!(own.iter().position(|a| a == "stack-size=8388608") < own.iter().position(|a| a == "stack-size=65536"), "the user's choice comes last and wins");
    let bare = v("wasm-ld --no-entry a.o -o a.wasm"); assert_eq!(link_line(bare.clone()), bare, "without the C library nothing is added");
}
/// LLVM changes an object file at thousands of places once it is written, each with several calls. In a pipe it cannot, and does that in memory.
#[test] fn objects_come_through_a_pipe() {
    let mut c = v("clang -cc1 -emit-obj -main-file-name a.c -o a.o -x c a.c"); assert_eq!(cc::piped(&mut c).as_deref(), Some("a.o")); assert_eq!(c, v("clang -cc1 -emit-obj -main-file-name a.c -o - -x c a.c"));
    let mut s = v("clang -cc1as -filetype obj -main-file-name a.s -o a.o a.s"); assert_eq!(cc::piped(&mut s).as_deref(), Some("a.o"));
    for text in ["-S -o a.o", "-E -o a.o", "-emit-llvm -o a.o"] { let mut t = v(&format!("clang -cc1 {text} -x c a.c")); assert_eq!(cc::piped(&mut t).as_deref(), Some("a.o"), "what is written word by word too: {text}"); }
    for other in ["clang -cc1 -E -o - a.c", "clang -cc1 -emit-obj -o - a.c", "clang -cc1 -emit-obj -dependency-file - -o a.o a.c", "clang -cc1 -emit-llvm-bc -o a.bc a.c", "wasm-ld -o a.o a.c", "clang -cc1as -filetype asm -o a.s b.s"] { let mut o = v(other); assert_eq!(cc::piped(&mut o), None, "{other}"); assert_eq!(o, v(other)); }
}
/// Variables that several files declare without `extern`: old C, or `__attribute__((common))`. LLVM has none for WebAssembly.
#[test] fn common_variables_become_weak() {
    let step = v("clang -cc1 -triple wasm32 -emit-obj -main-file-name a.c -sys-header-deps -MP -dependency-file a.d -MT a.o -fcommon -O2 -o a.o -x c a.c");
    let (ir, rest) = cc::common(&step).unwrap();
    assert_eq!(ir, v("clang -cc1 -triple wasm32 -emit-llvm -main-file-name a.c -sys-header-deps -MP -dependency-file a.d -MT a.o -fcommon -O2 -o - -x c a.c"));
    assert_eq!(rest, v("clang -cc1 -triple wasm32 -emit-obj -main-file-name a.c -O2 -o a.o -disable-llvm-passes -x ir"), "the second half knows nothing of headers");
    assert!(cc::common(&v("clang -cc1 -emit-llvm-bc -fcommon -o a.o -x c a.c")).is_some(), "with -flto"); assert!(cc::common(&v("clang -cc1 -emit-obj -o a.o -x c a.c")).is_none()); assert!(cc::common(&v("clang -cc1 -S -fcommon -o a.s -x c a.c")).is_none());
    assert_eq!(cc::weak("@a = common global i32 0, align 4\n@\"b c\" = common local_unnamed_addr global [4 x i32] zeroinitializer\n@s = constant [9 x i8] c\" = common \"\n  x = common\n"),
        "@a = weak global i32 0, align 4\n@\"b c\" = weak local_unnamed_addr global [4 x i32] zeroinitializer\n@s = constant [9 x i8] c\" = common \"\n  x = common\n");
}
/// With -flto the linker compiles, and needs to know what the compiler is told.
#[test] fn the_linker_can_compile() {
    for l in [cc::linux_link_line(v("wasm-ld -L/usr/lib crt1-command.o a.o -lc -o a")), cc::linux_link_line(v("wasm-ld -shared crt1-reactor.o a.o -lc -o a.so")), link_line(v("wasm-ld crt1-command.o a.o -lc -o a"))] { assert!(l.windows(2).any(|w| w == ["-mllvm", "-wasm-enable-sjlj"]), "{l:?}"); }
    let told = cc::linux_link_line(v("wasm-ld -mllvm -wasm-enable-eh crt1-command.o a.o -lc -o a")); assert_eq!(told.iter().filter(|a| *a == "-wasm-enable-eh").count(), 1, "LLVM refuses to be told twice");
}
/// As GCC and Clang on Linux: pkg-config leaves out what LIBRARY_PATH has, because the compiler looks there.
#[test] fn library_path_names_more_folders() {
    let mut l = v("wasm-ld -L/a x.o -lc"); cc::library_path(&mut l, Some("/b::/c d")); assert_eq!(l, ["wasm-ld", "-L/a", "x.o", "-lc", "-L/b", "-L.", "-L/c d"]);
    for none in [None, Some("")] { let mut l = v("wasm-ld x.o"); cc::library_path(&mut l, none); assert_eq!(l.len(), 2); }
    let mut other = v("clang -cc1 a.c"); cc::library_path(&mut other, Some("/b")); assert_eq!(other.len(), 3, "only the linker looks for libraries");
}
#[test] fn threads_have_their_own_variables() {
    assert!(defaults(&v("-fPIC -c a.c"), None).contains(&"-matomics".into()));
    // Clang would make a program for WASI threads, with shared memory.
    assert_eq!(cc::translate("-pthread".into()), "-D_REENTRANT"); assert_eq!(cc::translate("-pthreads".into()), "-pthreads");
    assert!(link_line(v("wasm-ld crt1-command.o a.o -lpthread -lc")).contains(&"--export=__stack_pointer".into()));
}
#[test] fn symbols_are_visible_as_on_linux() { assert!(defaults(&v("a.c"), None).contains(&"-fvisibility=default".into())); assert!(!defaults(&v("a.c -fvisibility=hidden"), None).contains(&"-fvisibility=default".into())); }
#[test] fn shared_libraries_leave_the_c_library_to_the_program() {
    let l = link_line(v("wasm-ld -m wasm32 -L/x crt1-reactor.o --entry _initialize -shared a.o -lfoo -ldl -lm -lc /usr/lib/builtins.a -o a.so")); assert_eq!(l.join(" ").replace(COMPILES, ""), "wasm-ld --experimental-pic --unresolved-symbols=import-dynamic --export-if-defined=__tls_base --extra-features=extended-const -L/usr/lib/wasm32-wasip1/pic -m wasm32 -L/x -shared a.o -lfoo /usr/lib/builtins.a -o a.so");
    // A C++ library has its own C++ runtime, which must be code for libraries: the one for programs cannot be linked into one.
    let l = link_line(v("wasm-ld -shared -L/usr/lib/wasm32-wasip1/eh -L/usr/lib/wasm32-wasip1 a.o -lc++ -lc++abi -lunwind -o a.so"));
    assert!(l.iter().position(|a| a == "-L/usr/lib/wasm32-wasip1/pic") < l.iter().position(|a| a == "-L/usr/lib/wasm32-wasip1/eh"), "{l:?}");
    // Its exceptions need the unwinder too, which Clang names only for programs.
    let l = link_line(v("wasm-ld -shared a.o -lc++ -lc++abi -o a.so"));
    assert!(l.join(" ").replace(COMPILES, "").ends_with(" -lc++ -lc++abi -lunwind -o a.so"), "{l:?}");
    let l = link_line(v("wasm-ld crt1-command.o --export-dynamic a.o -lc b.a -o a")).join(" "); assert!(l.contains("--export-all --export-table --growable-table --export=__stack_pointer") && l.contains("--whole-archive -lure") && l.contains("-lc-all --no-whole-archive"), "libraries can ask for any function: {l}");
}
#[test] fn finds_the_library_it_made() { assert_eq!(cc::library(&v("wasm-ld -shared a.o -o a.so")), Some("a.so")); assert_eq!(cc::library(&v("wasm-ld a.o -o a")), None); assert_eq!(cc::library(&v("clang -cc1 -shared -o a.o")), None); }
#[test] fn tools_are_named_without_their_place() {
    let s = steps(" \"/usr/bin/clang\" \"clang\" \"-cc1\" \"a.c\"\n \"/usr/bin/clang-22\" \"-cc1\" \"b.c\"\n \"/usr/bin/wasm-ld\" \"-lc\"\n").unwrap(); assert_eq!(s, [v("clang -cc1 a.c"), v("clang -cc1 b.c"), v("wasm-ld -lc")]);
}
// libffi puts the functions it makes in the program's table, which must be there to be found and have room.
#[test] fn programs_with_libffi_share_their_table() {
    let l = link_line(v("wasm-ld crt1-command.o a.o -lffi -lc -o a")).join(" "); assert!(l.contains("--export-table --growable-table"), "{l}");
    assert!(!link_line(v("wasm-ld crt1-command.o a.o -lc -o a")).join(" ").contains("--export-table"));
}
#[test] fn linux_is_a_target_of_its_own() {
    for t in ["--target=wasm32-linux-musl a.c", "-target wasm32-unknown-linux-musl a.c", "a.c --target=wasm32-unknown-linux"] { let mut a = v(t); assert!(cc::take_linux(&mut a), "{t}"); assert_eq!(a, ["a.c"]); }
    { let mut a = v("a.c"); assert!(cc::take_linux(&mut a), "programs are for Linux unless another target is named"); }
    for t in ["--target=wasm32-wasip1 a.c", "-target wasm32-wasip1 a.c", "--target=x86_64-linux-gnu a.c"] { let mut a = v(t); assert!(!cc::take_linux(&mut a)); assert_eq!(a, v(t)); }
    let d = cc::linux_defaults(&v("a.c -o a"), None).join(" ");
    for f in ["-Xclang -triple -Xclang wasm32-unknown-linux-musl", "-nostdlibinc -Xclang -c-isystem -Xclang /usr/include/wasm32-linux-musl -cxx-isystem /usr/include/wasm32-linux-musl/c++/v1 -cxx-isystem /usr/include/c++/v1 -cxx-isystem /usr/include/wasm32-linux-musl", "-matomics", "-mllvm -wasm-enable-sjlj", "-fvisibility=default"] { assert!(d.contains(f), "{f}: {d}"); }
    assert!(!d.contains("WASI") && !d.contains("/usr/include/ure"), "{d}");
}
#[test] fn linux_programs_are_linked_with_musl() {
    let l = cc::linux_link_line(steps(HASHES).unwrap().remove(1)).join(" ");
    assert_eq!(l.replace(COMPILES, ""), "wasm-ld -z stack-size=8388608 --stack-first --export=__stack_pointer --export-if-defined=__tls_base -L/usr/lib/wasm32-linux-musl -m wasm32 /usr/lib/wasm32-linux-musl/crt1.o /tmp/a b-1.o -lsetjmp -lstart -lc -o t /usr/lib/wasm32-linux-musl/crtn.o");
    let bare = v("wasm-ld --no-entry a.o -o a.wasm"); assert_eq!(cc::linux_link_line(bare.clone()), bare);
}

#[test] fn linux_programs_load_libraries() {
    let l = cc::linux_link_line(v("wasm-ld -m wasm32 --export-dynamic -L/usr/lib/wasm32-wasip1 /usr/lib/wasm32-wasip1/crt1-command.o a.o -lc -o t")).join(" ");
    assert!(l.contains("--export-all --export-table --growable-table ") && l.contains("--whole-archive -lsetjmp -lc --no-whole-archive -lstart"), "{l}");
    let l = cc::linux_link_line(v("wasm-ld -m wasm32 -shared --entry _initialize -L/usr/lib/wasm32-wasip1 /usr/lib/wasm32-wasip1/crt1-reactor.o a.o -lc++ -lc++abi -lm -lc -o t.so")).join(" ");
    assert_eq!(l.replace(COMPILES, ""), "wasm-ld -L/usr/lib/wasm32-linux-musl --experimental-pic --unresolved-symbols=import-dynamic --export-if-defined=__tls_base --extra-features=extended-const -m wasm32 -shared a.o -lc++ -lc++abi -lunwind -o t.so");
}
#[test] fn a_crash_of_the_linker_over_debugging_information_is_recognized() {
    assert!(cc::crashed_over_debugging("wasm-ld: warning: x\nAssertion failed: gotIndex != INVALID_INDEX (lld/wasm/Symbols.h: getGOTIndex: 133)\n")); assert!(!cc::crashed_over_debugging("wasm-ld: error: undefined symbol: f\n"));
}
#[test] fn the_target_may_be_given_twice() {
    let mut a = v("--target=wasm32-linux-musl -shared --target=wasm32-linux-musl a.o -target wasm32-linux-musl"); assert!(cc::take_linux(&mut a)); assert_eq!(a, v("-shared a.o"));
}
#[test] fn assembler_files_are_a_step_too() {
    assert_eq!(steps(" \"/usr/bin/clang\" \"clang\" \"-cc1as\" \"-triple\" \"wasm32\" \"a.s\"\n").unwrap(), [v("clang -cc1as -triple wasm32 a.s")]);
}
#[test] fn the_target_is_told_as_it_is() {
    assert!(cc::asks_target(&v("-O2 -dumpmachine"))); assert!(!cc::asks_target(&v("-O2 a.c")));
    assert_eq!(cc::about("clang version 22\nTarget: wasm32-unknown-wasip1\nwarning: x\n", true), "clang version 22\nTarget: wasm32-unknown-linux-musl\n"); assert_eq!(cc::about("Target: x\n", false), "Target: x\n");
    // Clang plans to link for WASI. What is run instead is told when it is run.
    let plan = " \"/usr/lib/llvm/bin/clang\" \"clang\" \"-cc1\" \"a.c\"\n \"/usr/lib/llvm/bin/wasm-ld\" \"-L/usr/lib/wasm32-wasip1\" \"-o\" \"a\"\n";
    assert_eq!(cc::about(plan, true), " \"/usr/lib/llvm/bin/clang\" \"clang\" \"-cc1\" \"a.c\"\n"); assert_eq!(cc::about(plan, false), plan);
    assert_eq!(cc::told(&["wasm-ld", "-L/x y", "a\"b\\"].map(String::from)), " \"/usr/lib/llvm/bin/wasm-ld\" \"-L/x y\" \"a\\\"b\\\\\"\n");
}
#[test] fn libtool_learns_from_ld_what_it_can_do() {
    assert_eq!(cc::ld_says(&v("-v"), "LLD 22.1.6\n"), "LLD 22.1.6 (compatible with GNU linkers)\n");
    assert!(cc::ld_says(&v("--help"), "OVERVIEW\n").contains(": supported targets: wasm32 (with shared libraries, as for elf)"));
}
#[test] fn libraries_for_a_garbage_collector_are_asked_for_by_an_option_of_the_linker() {
    let mut l = v("wasm-ld -shared --pointers-on-stack a.o"); assert!(cc::take_pointers(&mut l)); assert_eq!(l, v("wasm-ld -shared a.o")); assert!(!cc::take_pointers(&mut l));
}
#[test] fn linux_programs_in_cxx_have_their_own_library() {
    // The unwinder follows the library that needs it.
    let l = cc::linux_link_line(v("wasm-ld -m wasm32 -L/usr/lib/wasm32-wasip1/eh -L/usr/lib/wasm32-wasip1 /usr/lib/wasm32-wasip1/crt1-command.o a.o -lc++ -lc++abi -lc -o t")).join(" ");
    assert!(l.contains(" a.o -lc++ -lc++abi -lunwind -lsetjmp -lstart -lc ") && !l.contains("wasip1"), "{l}");
    let d = cc::linux_defaults(&v("-nostdinc++ a.cc"), None).join(" ");
    assert!(d.contains("-cxx-isystem /usr/include/wasm32-linux-musl ") && !d.contains("c++/v1"), "{d}");
}
#[test] fn options_that_only_concern_elf_are_left_out() {
    let given = v("wasm-ld --as-needed a.o --start-group -la -lb --end-group -rpath-link /usr/lib -dynamic-linker /lib/ld.so --hash-style=gnu --version-script a.map --version-script=b.map --exclude-libs ALL -Bsymbolic-functions --no-undefined --gc-sections -o t");
    assert_eq!(cc::for_wasm(given), v("wasm-ld a.o -la -lb --gc-sections -o t"));
    // What has a meaning is refused by the linker, and other tools have options of their own.
    for l in ["wasm-ld --defsym=a=1 a.o", "clang -cc1 --as-needed"] { assert_eq!(cc::for_wasm(v(l)), v(l)); }
}
/// A Makefile compiles many files with the same options, and Clang's plans for them differ only in names.
#[test] fn a_plan_serves_every_file_with_the_same_options() {
    let (a, b) = (cc::Plan::of(&v("-O2 -g -MD -MF alpha.d -c alpha.c -o alpha.o")).unwrap(), cc::Plan::of(&v("-O2 -g -MD -MF beta.d -c sub/beta.c -o out/beta.o")).unwrap());
    assert_eq!(a.key, b.key); assert_eq!((a.source.as_str(), b.source.as_str()), ("alpha.c", "sub/beta.c"));
    let made = vec![v("clang -cc1 -main-file-name alpha.c -dependency-file alpha.d -MT alpha.o -O2 -o alpha.o -x c alpha.c")];
    let kept = a.keep(&made).unwrap();
    assert_eq!(b.fill(&kept).unwrap(), [v("clang -cc1 -main-file-name beta.c -dependency-file beta.d -MT out/beta.o -O2 -o out/beta.o -x c sub/beta.c")]);
    assert_eq!(a.fill(&kept).unwrap(), made);
}
#[test] fn without_a_name_the_object_is_named_after_the_source() {
    let (a, b) = (cc::Plan::of(&v("-c alpha.c")).unwrap(), cc::Plan::of(&v("-c sub/beta.gen.c")).unwrap());
    let kept = a.keep(&[v("clang -cc1 -main-file-name alpha.c -o alpha.o -x c alpha.c")]).unwrap();
    assert_eq!(b.fill(&kept).unwrap(), [v("clang -cc1 -main-file-name beta.gen.c -o beta.gen.o -x c sub/beta.gen.c")]);
    assert_ne!(a.key, cc::Plan::of(&v("-c beta.c -o beta.o")).unwrap().key, "with -MD Clang names the dependency file differently");
}
#[test] fn other_options_or_languages_need_another_plan() {
    let key = |s: &str| cc::Plan::of(&v(s)).unwrap().key;
    for other in ["-O2 -c a.c -o a.o", "-c a.cc -o a.o", "-DX -c a.c -o a.o", "-c a.c -MF a.d -o a.o"] { assert_ne!(key("-c a.c -o a.o"), key(other), "{other}"); }
}
#[test] fn what_is_not_certain_is_planned_by_clang() {
    for s in ["a.c -o a", "-c a.c b.c", "-c a.o", "-c @args", "-c a.c -v", "-c -", "-c a.c -save-temps", "-c a.c -MD", "-c a.c -o -", "-c a.S -o a.o", "-c -x c++ a.c", "-c a.c --config=x", "-S a.c", "-E a.c", "-c a.c -o", "-c a.c -###"] { assert!(cc::Plan::of(&v(s)).is_none(), "{s}"); }
    // A name that is also something else cannot be told apart in the plan.
    assert!(cc::Plan::of(&v("-D a.c -c a.c -o a.o")).is_none()); assert!(cc::Plan::of(&v("-c a.c -o a.c")).is_none());
    let p = cc::Plan::of(&v("-c a.c -o a.o")).unwrap();
    assert!(p.keep(&[v("clang -cc1 -o /tmp/a-12.s -x c a.c"), v("clang -cc1as -o a.o /tmp/a-12.s")]).is_none(), "two steps");
    assert!(p.keep(&[v("clang -cc1 -main-file-name a.c -split-dwarf-file=a.o -o a.o -x c a.c")]).is_none(), "a name inside of a word");
    assert!(p.fill("something else").is_none());
}
