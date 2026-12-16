//! The programs in tests/js must print the same in `js` as in the Node on this machine.
use std::{fs, io::Write, path::PathBuf, process::{Command, Output, Stdio}};

fn programs() -> PathBuf { fs::canonicalize(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/js")).unwrap() }
fn run(program: &str, args: &[&str], input: &str) -> (String, String, i32) {
    let mut c = Command::new(program).args(args).current_dir(programs()).env("NODE_NO_WARNINGS", "1").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    c.stdin.take().unwrap().write_all(input.as_bytes()).ok();
    let Output { status, stdout, stderr } = c.wait_with_output().unwrap();
    (String::from_utf8(stdout).unwrap(), String::from_utf8(stderr).unwrap(), status.code().unwrap_or(-1))
}
fn js(args: &[&str], input: &str) -> (String, String, i32) { run(env!("CARGO_BIN_EXE_js"), args, input) }
fn same(args: &[&str], input: &str) {
    let (want, got) = (run("node", args, input), js(args, input));
    assert_eq!((&got.0[..], got.2), (&want.0[..], want.2), "{args:?}: {}", got.1);
}
#[test] fn es_modules_and_packages() { same(&["modules.mjs"], ""); }
#[test] fn commonjs_events_assert_and_timers() { same(&["common.cjs", "arg"], ""); }
#[test] fn console_output() { same(&["inspect.mjs"], ""); }
#[test] fn files_paths_bytes_and_urls() { same(&["files.mjs"], ""); }
#[test] fn typescript() { same(&["types.ts"], ""); }
#[test] fn input_and_child_processes() { same(&["input.mjs"], "l1\nl2"); }
#[test] fn code_on_the_command_line() {
    same(&["-p", "[1, process.argv.length, typeof require]", "x"], ""); same(&["-e", "console.log(require('path').join('a', 'b')); process.exitCode = 2"], ""); same(&["-"], "console.log('piped', __filename)"); same(&["-e", "import fs from 'fs'; console.log(typeof fs.readFileSync, await 5)"], "");
}
#[test] fn typescript_that_needs_code() { assert_eq!(js(&["-e", "enum Color { Red = 'r', Blue = 'b' } namespace N { export const k = 5 } class A { constructor(private readonly v: number) {} get() { return this.v; } } console.log(Color.Blue, N.k, new A(41).get())"], "").0, "b 5 41\n"); }
#[test] fn uncaught_errors_show_where_in_the_source() {
    let dir = std::env::temp_dir().join(format!("js-errors-{}", std::process::id())); fs::create_dir_all(&dir).unwrap(); let file = |n: &str, t: &str| { let p = dir.join(n); fs::write(&p, t).unwrap(); p.to_string_lossy().into_owned() };
    let f = file("e.ts", "interface Long {\n  a: string;\n  b: number;\n}\nfunction inner(x: Long): never {\n  throw new TypeError('wrong ' + x.a);\n}\n\ninner({ a: 'A', b: 1 });\n"); let (out, err, code) = js(&[&f], ""); assert_eq!((out.as_str(), code), ("", 1)); assert!(err.contains("TypeError: wrong A\n") && err.contains(&format!("at inner ({f}:6:")) && err.contains(&format!("{f}:9:")), "{err}");
    let f = file("s.ts", "const a: = 1;\n"); let (_, err, code) = js(&[&f], ""); assert!(code == 1 && err.contains(&format!("{f}:1:10: ")), "{err}"); let f = file("s.js", "const a = 1;\nconst = 2;\n"); let (_, err, code) = js(&[&f], ""); assert!(code == 1 && err.contains("SyntaxError") && err.contains(&format!("{f}:2:")), "{err}");
    let f = file("r.mjs", "const deep = n => deep(n + 1) + 1; try { deep(0); } catch (e) { console.log(e.name); } Promise.reject(Object.assign(new Error('later'), { code: 'X' }));"); let (out, err, code) = js(&[&f], ""); assert_eq!(code, 1); assert!(/* QuickJS words it differently */ out == "RangeError\n" || out == "InternalError\n", "{out}"); assert!(err.contains("Error: later") && err.contains("code: 'X'"), "{err}");
    let f = file("wait.mjs", "await new Promise(() => {});"); assert_eq!(js(&[&f], "").2, 13); let (_, err, code) = js(&["none.js"], ""); assert!(code == 1 && err.contains("Cannot find module 'none.js'"), "{err}"); fs::remove_dir_all(dir).unwrap();
}
#[test] fn missing_parts_of_node_say_so() {
    for (code, want) in [("require('http')", "node:http is part of Node, but not available in URE's js"), ("await import('node:worker_threads')", "node:worker_threads is part of Node, but not available"), ("require('node:nonsense')", "No such built-in module"), ("require('child_process').spawn('x')", "spawn is not available yet")] { let (_, err, c) = js(&["-e", code], ""); assert!(c == 1 && err.contains(want), "{code}: {err}"); }
    assert!(js(&["--help"], "").0.starts_with("usage: js")); assert!(js(&["--version"], "").0.starts_with("js 0."));
}
