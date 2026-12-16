//! `js`: JavaScript and TypeScript programs on QuickJS, with the parts of Node's API that make sense in URE (ADR 0011).
//! src/node holds that API in JavaScript, running inside the engine like the programs that use it.
pub mod compile;
mod native;
mod resolve;
mod spawn;

use native::{Shared, error, script, source};
use rquickjs::{Array, CatchResultExt, Context, Ctx, Function, Module, Object, Result, Runtime, Value, loader::{ImportAttributes, Loader, Resolver}, module::Declared, promise::PromiseState};
use std::{path::Path, time::Duration};

const PARTS: &[(&str, &str)] = &[("inspect", include_str!("node/inspect.js")), ("data", include_str!("node/data.js")), ("core", include_str!("node/core.js")), ("fs", include_str!("node/fs.js")), ("modules", include_str!("node/modules.js"))];
struct Hooks(Shared);
impl Resolver for Hooks {
    fn resolve<'js>(&mut self, c: &Ctx<'js>, base: &str, name: &str, _: Option<ImportAttributes<'js>>) -> Result<String> {
        if let Some(builtin) = call::<_, Option<String>>(c, "builtinName", (name,))? { return Ok(format!("node:{builtin}")); }
        let path = name.strip_prefix("file://").and_then(|_| url::Url::parse(name).ok()).and_then(|u| percent(u.path())).unwrap_or(name.into());
        let dir = Path::new(base).parent().map_or("/".into(), |d| d.to_string_lossy());
        self.0.finder.find(&path, &dir, false).or_else(|(code, m)| error(c, code, &m))
    }
}
fn percent(s: &str) -> Option<String> {
    let (mut out, mut it) = (vec![], s.bytes());
    while let Some(b) = it.next() { out.push(if b == b'%' { let d = [it.next()?, it.next()?]; u8::from_str_radix(std::str::from_utf8(&d).ok()?, 16).ok()? } else { b }); }
    String::from_utf8(out).ok()
}
impl Loader for Hooks {
    fn load<'js>(&mut self, c: &Ctx<'js>, name: &str, _: Option<ImportAttributes<'js>>) -> Result<Module<'js, Declared>> {
        if !name.starts_with("node:") && !name.ends_with(".json") {
            let (code, esm) = source(c, &self.0, name)?;
            if esm { let m = Module::declare(c.clone(), name, code)?; call::<_, ()>(c, "meta", (m.meta()?, name))?; return Ok(m); }
        }
        // Anything that is not an ES module is loaded now, because the names that it exports must be known.
        let (value, names): (Value, Vec<String>) = { let a: Array = call(c, "wrapped", (name,))?; (a.get(0)?, a.get(1)?) };
        let code = format!("const v = import.meta.value; export default v;{}", names.iter().enumerate().map(|(i, n)| format!("const v{i} = v.{n}; export {{ v{i} as {n} }};")).collect::<String>());
        let m = Module::declare(c.clone(), name, code)?;
        m.meta()?.set("value", value)?;
        Ok(m)
    }
}

/// The object that src/node and this file share.
struct Ure<'js>(Object<'js>);
// SAFETY: Changed is the same type with only the lifetime replaced.
unsafe impl<'js> rquickjs::JsLifetime<'js> for Ure<'js> { type Changed<'to> = Ure<'to>; }
fn shared<'js>(c: &Ctx<'js>) -> Result<Object<'js>> { match c.userdata::<Ure>() { Some(u) => Ok(u.0.clone()), None => error(c, "ERR_INTERNAL", "not started") } }
fn call<'js, A: rquickjs::function::IntoArgs<'js>, R: rquickjs::FromJs<'js>>(c: &Ctx<'js>, name: &str, args: A) -> Result<R> { shared(c)?.get::<_, Function>(name)?.call(args) }

const USAGE: &str = "usage: js [FILE [ARGUMENT...]]\n       js -e CODE | -p CODE [ARGUMENT...]\n\nRuns JavaScript (.js .mjs .cjs) and TypeScript (.ts .mts .cts .tsx). Types are removed, not checked.\nWithout a file it reads commands, or a program from a pipe. -p prints the result.\n\nThis is QuickJS with a part of Node's API: assert buffer child_process events fs module os path process readline\ntimers url util. There are no network and no native addons.\n";

/// Runs the program that the arguments ask for. Returns its exit code.
pub fn run(args: &[String]) -> i32 {
    let first = args.get(1).map(String::as_str);
    match first { Some("-h" | "--help") => { print!("{USAGE}"); return 0; } Some("-v" | "--version") => { println!("js {} (QuickJS)", env!("CARGO_PKG_VERSION")); return 0; } Some("-e" | "-p") if args.len() < 3 => { eprint!("{USAGE}"); return 2; } _ => {} }
    let start = || -> Result<(Runtime, Context)> { let r = Runtime::new()?; let c = Context::full(&r)?; Ok((r, c)) };
    let Ok((runtime, context)) = start() else { eprintln!("js: not enough memory"); return 1 };
    runtime.set_max_stack_size(STACK);
    let state = Shared::default();
    runtime.set_loader(Hooks(state.clone()), Hooks(state.clone()));
    runtime.set_host_promise_rejection_tracker(Some(Box::new(|c, promise, reason, handled| { call::<_, ()>(&c, "rejected", (promise, reason, handled)).ok(); })));
    context.with(|c| {
        // Errors of the program are handled in JavaScript. One that arrives here is a mistake in this crate.
        match go(&c, &state, args).catch(&c) { Ok(code) => code, Err(e) => { eprintln!("js: {e}"); 70 } }
    })
}
/// Endless recursion must be an error that programs can catch, before the browser's own stack (about 1 MB, with JSPI) is full.
/// Measured in Chrome 158: calls of every kind survive 400000. Deeply nested JSON needs far more of the browser's stack and does not.
const STACK: usize = 350_000;

fn go<'js>(c: &Ctx<'js>, state: &Shared, args: &[String]) -> Result<i32> {
    let ure = Object::new(c.clone())?;
    ure.set("sys", native::install(c, state)?)?;
    ure.set("version", env!("CARGO_PKG_VERSION"))?;
    c.store_userdata(Ure(ure.clone())).ok();
    for (name, code) in PARTS { script(c, &format!("ure:{name}"), (*code).into())?.into_function().ok_or(rquickjs::Error::Unknown)?.call::<_, ()>((ure.clone(),))?; }

    let first = args.get(1).map(String::as_str);
    let own = match first { Some("-e" | "-p") => 3, _ => 2 }.min(args.len());
    let cwd = std::env::current_dir().map_or("/".into(), |d| d.to_string_lossy().into_owned());
    let interactive = first.is_none() && { use std::io::IsTerminal; std::io::stdin().is_terminal() };
    let main: Result<Value> = match first {
        None if interactive => { call::<_, ()>(c, "start", ("", args[own..].to_vec()))?; repl(c)?; Ok(Value::new_undefined(c.clone())) }
        None | Some("-" | "-e" | "-p") => {
            let code = match first { Some("-e" | "-p") => args[2].clone(), _ => std::io::read_to_string(std::io::stdin()).unwrap_or_default() };
            let name = format!("{}/[{}]", cwd.trim_end_matches('/'), if own == 3 { "eval" } else { "stdin" });
            call::<_, ()>(c, "start", ("", args[own..].to_vec()))?;
            // As TypeScript, which plain JavaScript is as well.
            compile::compile(&format!("{name}.ts"), code, false).map_err(|e| rquickjs::Exception::throw_syntax(c, &e)).and_then(|r| if r.esm { let m = Module::declare(c.clone(), name.as_str(), r.code)?; call::<_, ()>(c, "meta", (m.meta()?, name.as_str()))?; m.eval().map(|(_, p)| p.into_value()) } else { call::<_, ()>(c, "globalRequire", (name.as_str(),))?; let v = script(c, &name, r.code)?; if first == Some("-p") { call::<_, ()>(c, "show", (v,))?; } Ok(Value::new_undefined(c.clone())) })
        }
        Some(file) => {
            let path = if file.starts_with('/') { file.into() } else { format!("./{file}") };
            state.finder.find(&path, &cwd, false).or_else(|_| error(c, "MODULE_NOT_FOUND", &format!("Cannot find module '{file}'"))).and_then(|path| {
                call::<_, ()>(c, "start", (path.as_str(), args[own..].to_vec()))?;
                let esm = !path.ends_with(".json") && source(c, state, &path)?.1;
                if esm { Module::import(c, path).map(|p| p.into_value()) } else { call(c, "main", (path,)) }
            })
        }
    };
    let main = match main { Ok(v) => v, Err(rquickjs::Error::Exception) => { call::<_, ()>(c, "fatal", (c.catch(),))?; Value::new_undefined(c.clone()) } Err(e) => return Err(e) };
    if !interactive { events(c)?; }
    if main.as_promise().is_some_and(|p| p.state() == PromiseState::Pending) { eprintln!("js: the program waits for something that cannot happen any more"); return call(c, "finish", (13,)); }
    call(c, "finish", ())
}
/// Runs callbacks until there is nothing left to wait for.
fn events(c: &Ctx) -> Result<()> {
    loop {
        settle(c)?;
        let wait: f64 = call(c, "turn", ())?;
        if wait < 0.0 { return Ok(()); }
        if wait > 0.0 { std::thread::sleep(Duration::from_secs_f64(wait / 1e3)); }
    }
}
/// Everything that runs before the next callback: process.nextTick, then promises.
fn settle(c: &Ctx) -> Result<()> {
    while call::<_, bool>(c, "ticks", ())? || { c.drain_jobs().ok(); call(c, "ticksLeft", ())? } {}
    call(c, "checkRejections", ())
}
fn repl(c: &Ctx) -> Result<()> {
    println!("js {} with QuickJS. Ctrl-D ends it.", env!("CARGO_PKG_VERSION"));
    call::<_, ()>(c, "globalRequire", (format!("{}/[input]", std::env::current_dir().map_or("".into(), |d| d.to_string_lossy().into_owned())),))?;
    shared(c)?.set("interactive", true)?;
    let mut line = String::new();
    loop {
        eprint!("> ");
        line.clear();
        if std::io::stdin().read_line(&mut line).unwrap_or(0) == 0 { println!(); return Ok(()); }
        if line.trim().is_empty() { continue; }
        // `{a: 1}` is meant as an object.
        let object = line.trim_start().starts_with('{') && !line.trim_end().ends_with(';');
        let mut o = rquickjs::context::EvalOptions::default();
        (o.strict, o.promise, o.filename) = (false, true, Some("[input]".into()));
        let code = if object { format!("({})", line.trim()) } else { line.clone() };
        let r = c.eval_with_options::<Object, _>(code, o);
        // A mistake is shown below, not treated as a promise that nobody looks after.
        if let Ok(p) = &r { call::<_, ()>(c, "observed", (p.clone(),))?; }
        events(c)?;
        // Top-level await makes this a promise of an object with the value.
        let r = r.and_then(|p| match p.clone().into_value().into_promise() { Some(p) => p.result::<Object>().unwrap_or(Err(rquickjs::Error::Unknown))?.get::<_, Value>("value"), None => p.get("value") });
        match r { Ok(v) => call::<_, ()>(c, "show", (v,))?, Err(rquickjs::Error::Exception) => call::<_, ()>(c, "report", (c.catch(),))?, Err(_) => println!("(still waiting)") }
    }
}
