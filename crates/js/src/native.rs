//! What the JavaScript in src/node cannot do itself. Failures are thrown as error codes, which it turns into Node's errors.
use crate::{compile::compile, resolve::Finder};
use oxc_sourcemap::SourceMap;
use rquickjs::{Array, Ctx, Exception, Function, Object, Result, TypedArray, Value, context::EvalOptions, prelude::Opt};
use std::{cell::RefCell, collections::HashMap, fs, io::{self, Read, Seek, SeekFrom, Write}, rc::Rc, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};

#[derive(Default)]
pub struct State { pub finder: Finder, pub maps: RefCell<HashMap<String, SourceMap<'static>>>, files: RefCell<HashMap<i32, fs::File>> }
pub type Shared = Rc<State>;

pub fn code(e: &io::Error) -> &'static str {
    use io::ErrorKind::*;
    match e.kind() {
        NotFound => "ENOENT", AlreadyExists => "EEXIST", PermissionDenied => "EACCES", NotADirectory => "ENOTDIR", IsADirectory => "EISDIR", DirectoryNotEmpty => "ENOTEMPTY", ReadOnlyFilesystem => "EROFS",
        StorageFull => "ENOSPC", InvalidInput => "EINVAL", BrokenPipe => "EPIPE", FileTooLarge => "EFBIG", CrossesDevices => "EXDEV", Interrupted => "EINTR", WouldBlock => "EAGAIN", ResourceBusy => "EBUSY", Unsupported => "ENOTSUP", _ => "EIO",
    }
}
fn throw<T>(c: &Ctx, what: &str) -> Result<T> { Err(c.throw(rquickjs::String::from_str(c.clone(), what)?.into_value())) }
fn io<T>(c: &Ctx, r: io::Result<T>) -> Result<T> { r.or_else(|e| throw(c, code(&e))) }
/// Throws an Error with a code, as Node's own errors have.
pub fn error<T>(c: &Ctx, code: &str, message: &str) -> Result<T> { let e = Exception::from_message(c.clone(), message)?; e.as_object().set("code", code)?; Err(c.throw(e.into_object().into_value())) }
type Bytes<'js> = TypedArray<'js, u8>;
fn bytes<'js>(c: &Ctx<'js>, v: Vec<u8>) -> Result<Bytes<'js>> { TypedArray::new(c.clone(), v) }
/// The bytes that a program passed. They must not be kept beyond the call.
pub fn slice<'a>(b: &'a Bytes) -> &'a [u8] {
    // SAFETY: there is one thread, and no JavaScript runs before the function that borrows them returns.
    unsafe { b.as_bytes() }.unwrap_or(&[])
}
fn ms(t: io::Result<SystemTime>) -> f64 { t.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64() * 1e3) }

/// Reads and compiles a file, and remembers how its positions map to the source.
pub fn source(c: &Ctx, s: &State, path: &str) -> Result<(String, bool)> {
    if path.ends_with(".node") { return error(c, "ERR_DLOPEN_FAILED", &format!("{path} is a native addon for another system. URE runs only WebAssembly and JavaScript.")); }
    let text = match fs::read(path) { Ok(b) => String::from_utf8_lossy(&b).into_owned(), Err(e) => return error(c, code(&e), &format!("cannot read {path}: {}", code(&e))) };
    match compile(path, text, true) {
        Ok(r) => { if let Some(m) = r.map { s.maps.borrow_mut().insert(path.into(), m); } Ok((r.code, r.esm)) }
        Err(e) => Err(Exception::throw_syntax(c, &e)),
    }
}
/// Evaluates a script, not a module. Its variables are global.
pub fn script<'js>(c: &Ctx<'js>, name: &str, code: String) -> Result<Value<'js>> {
    let mut o = EvalOptions::default();
    (o.strict, o.filename) = (false, Some(name.into()));
    c.eval_with_options(code, o)
}

pub fn install<'js>(c: &Ctx<'js>, s: &Shared) -> Result<Object<'js>> {
    let o = Object::new(c.clone())?;
    macro_rules! f { ($name:literal, $f:expr) => { o.set($name, Function::new(c.clone(), $f)?)?; } }

    // Modules
    let st = s.clone(); f!("resolve", move |c: Ctx<'js>, spec: String, dir: String| -> Result<String> { st.finder.find(&spec, &dir, true).or_else(|(code, m)| error(&c, code, &m)) });
    let st = s.clone(); f!("commonjs", move |c: Ctx<'js>, path: String| -> Result<Value<'js>> {
        let (code, esm) = source(&c, &st, &path)?;
        if esm { return error(&c, "ERR_REQUIRE_ESM", &format!("{path} is an ES module. Load it with import instead of require.")); }
        script(&c, &path, format!("(function (exports, require, module, __filename, __dirname) {{{code}\n}})"))
    });
    let st = s.clone(); f!("position", move |path: String, line: u32, column: u32| -> Vec<u32> {
        let maps = st.maps.borrow();
        let Some(m) = maps.get(&path) else { return vec![line, column] };
        let table = m.generate_lookup_table();
        m.lookup_token(&table, line.saturating_sub(1), column.saturating_sub(1)).map_or(vec![line, column], |t| vec![t.get_src_line() + 1, t.get_src_col() + 1])
    });

    // Files
    f!("read", |c: Ctx<'js>, p: String| -> Result<Bytes<'js>> { let b = io(&c, fs::read(p))?; bytes(&c, b) });
    f!("list", |c: Ctx<'js>, p: String| -> Result<Vec<Vec<String>>> { io(&c, fs::read_dir(p).and_then(|d| d.map(|e| { let e = e?; let t = e.file_type()?; Ok(vec![e.file_name().to_string_lossy().into_owned(), if t.is_dir() { "d" } else if t.is_symlink() { "l" } else { "f" }.into()]) }).collect())) });
    f!("stat", |c: Ctx<'js>, p: String| -> Result<Vec<f64>> { let m = io(&c, fs::metadata(p))?; Ok(vec![m.is_dir() as u8 as f64, m.len() as f64, ms(m.modified()), ms(m.accessed()), m.is_file() as u8 as f64]) });
    f!("mkdir", |c: Ctx<'js>, p: String| io(&c, fs::create_dir(p)));
    f!("rmdir", |c: Ctx<'js>, p: String| io(&c, fs::remove_dir(p)));
    f!("unlink", |c: Ctx<'js>, p: String| io(&c, fs::remove_file(p)));
    f!("rename", |c: Ctx<'js>, a: String, b: String| io(&c, fs::rename(a, b)));
    f!("realpath", |c: Ctx<'js>, p: String| io(&c, fs::metadata(&p).and_then(|_| if cfg!(target_family = "wasm") { Ok(p.clone()) } else { fs::canonicalize(&p).map(|p| p.to_string_lossy().into_owned()) })));
    f!("touch", |c: Ctx<'js>, p: String, t: f64| io(&c, fs::OpenOptions::new().write(true).open(p).and_then(|f| f.set_modified(UNIX_EPOCH + Duration::from_secs_f64(t.max(0.0) / 1e3)))));
    let st = s.clone(); f!("open", move |c: Ctx<'js>, p: String, flags: String| -> Result<i32> {
        let (mut o, plus, new) = (fs::OpenOptions::new(), flags.contains('+'), flags.contains('x'));
        match flags.as_bytes().first() { Some(b'w') => o.write(true).read(plus).create(true).truncate(!new), Some(b'a') => o.append(true).read(plus).create(true), _ => o.read(true).write(plus) };
        if new { o.create_new(true); }
        let f = io(&c, o.open(p))?;
        let mut files = st.files.borrow_mut();
        let fd = (3..).find(|n| !files.contains_key(n)).unwrap_or(3);
        files.insert(fd, f);
        Ok(fd)
    });
    let st = s.clone(); f!("close", move |c: Ctx<'js>, fd: i32| if st.files.borrow_mut().remove(&fd).is_some() || (0..3).contains(&fd) { Ok(()) } else { throw(&c, "EBADF") });
    let st = s.clone(); f!("pread", move |c: Ctx<'js>, fd: i32, len: usize, at: Opt<Option<u64>>| -> Result<Bytes<'js>> {
        let mut b = vec![0; len];
        let at = at.0.flatten();
        let n = if fd == 0 { io::stdin().lock().read(&mut b) } else { let files = st.files.borrow(); let Some(mut f) = files.get(&fd) else { return throw(&c, "EBADF") }; (|| { let old = f.stream_position(); if let Some(at) = at { f.seek(SeekFrom::Start(at))?; } let n = f.read(&mut b); if at.is_some() && let Ok(old) = old { f.seek(SeekFrom::Start(old))?; } n })() };
        b.truncate(io(&c, n)?);
        bytes(&c, b)
    });
    let st = s.clone(); f!("pwrite", move |c: Ctx<'js>, fd: i32, data: Bytes<'js>, at: Opt<Option<u64>>| -> Result<()> {
        let (d, at) = (slice(&data), at.0.flatten());
        let r = match fd { 1 => { let mut o = io::stdout().lock(); o.write_all(d).and_then(|_| o.flush()) } 2 => io::stderr().lock().write_all(d), _ => { let files = st.files.borrow(); let Some(mut f) = files.get(&fd) else { return throw(&c, "EBADF") }; at.map_or(Ok(0), |at| f.seek(SeekFrom::Start(at))).and_then(|_| f.write_all(d)) } };
        io(&c, r)
    });
    let st = s.clone(); f!("truncate", move |c: Ctx<'js>, fd: i32, len: u64| match st.files.borrow().get(&fd) { Some(f) => io(&c, f.set_len(len)), None => throw(&c, "EBADF") });
    f!("print", |c: Ctx<'js>, fd: i32, text: String| io(&c, if fd == 2 { io::stderr().lock().write_all(text.as_bytes()) } else { let mut o = io::stdout().lock(); o.write_all(text.as_bytes()).and_then(|_| o.flush()) }));
    f!("isatty", |fd: i32| { use io::IsTerminal; match fd { 0 => io::stdin().is_terminal(), 1 => io::stdout().is_terminal(), _ => io::stderr().is_terminal() } });

    // Process
    f!("cwd", || std::env::current_dir().map_or("/".into(), |d| d.to_string_lossy().into_owned()));
    f!("chdir", |c: Ctx<'js>, p: String| io(&c, std::env::set_current_dir(p)));
    f!("env", || std::env::vars().map(|(k, v)| vec![k, v]).collect::<Vec<_>>());
    f!("exit", |code: i32| -> () { std::process::exit(code) });
    let start = Instant::now(); f!("now", move || start.elapsed().as_secs_f64() * 1e3);
    f!("pid", || ure_sys::sys(ure_sys::Req::Getpid).and_then(ure_sys::Val::num).map_or_else(|_| std::process::id() as f64, |p| p as f64));
    f!("random", |c: Ctx<'js>, n: usize| -> Result<Bytes<'js>> { let mut b = vec![0; n]; if getrandom::fill(&mut b).is_err() { return throw(&c, "EIO"); } bytes(&c, b) });
    f!("spawn", crate::spawn::spawn);

    // Text
    f!("encode", |c: Ctx<'js>, t: String| bytes(&c, t.into_bytes()));
    f!("decode", |c: Ctx<'js>, b: Bytes<'js>, fatal: Opt<Option<bool>>| -> Result<String> { let b = slice(&b); match std::str::from_utf8(b) { Ok(s) => Ok(s.into()), Err(_) if fatal.0.flatten() == Some(true) => throw(&c, "invalid"), Err(_) => Ok(String::from_utf8_lossy(b).into_owned()) } });
    f!("base64", |b: Bytes<'js>, url: bool| { use base64::prelude::*; if url { BASE64_URL_SAFE_NO_PAD.encode(slice(&b)) } else { BASE64_STANDARD.encode(slice(&b)) } });
    f!("unbase64", |c: Ctx<'js>, t: String| -> Result<Bytes<'js>> {
        // As lenient as Node: both alphabets, padding optional, anything else skipped.
        use base64::{Engine, alphabet, engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig}};
        let clean: String = t.chars().take_while(|c| *c != '=').filter_map(|c| match c { '-' => Some('+'), '_' => Some('/'), c if c.is_ascii_alphanumeric() || c == '+' || c == '/' => Some(c), _ => None }).collect();
        let e = GeneralPurpose::new(&alphabet::STANDARD, GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent).with_decode_allow_trailing_bits(true));
        bytes(&c, e.decode(&clean[..clean.len() - (clean.len() % 4 == 1) as usize]).unwrap_or_default())
    });
    // URLs, with the names that the standard's URL class has
    f!("url", |t: String, base: Opt<Option<String>>| -> Option<String> { let base = match base.0.flatten() { Some(b) => Some(url::Url::parse(&b).ok()?), None => None }; url::Url::options().base_url(base.as_ref()).parse(&t).ok().map(String::from) });
    f!("urlGet", |href: String, part: String| -> Option<String> {
        use url::quirks as q;
        let u = url::Url::parse(&href).ok()?;
        Some(match part.as_str() { "protocol" => q::protocol(&u), "username" => q::username(&u), "password" => q::password(&u), "host" => q::host(&u), "hostname" => q::hostname(&u), "port" => q::port(&u), "pathname" => q::pathname(&u), "search" => q::search(&u), "hash" => q::hash(&u), "origin" => return Some(q::origin(&u)), _ => return None }.into())
    });
    f!("urlSet", |href: String, part: String, v: String| -> String {
        use url::quirks as q;
        let Ok(mut u) = url::Url::parse(&href) else { return href };
        match part.as_str() { "protocol" => { q::set_protocol(&mut u, &v).ok(); } "username" => { q::set_username(&mut u, &v).ok(); } "password" => { q::set_password(&mut u, &v).ok(); } "host" => { q::set_host(&mut u, &v).ok(); } "hostname" => { q::set_hostname(&mut u, &v).ok(); } "port" => { q::set_port(&mut u, &v).ok(); } "pathname" => q::set_pathname(&mut u, &v), "search" => q::set_search(&mut u, &v), "hash" => q::set_hash(&mut u, &v), _ => {} }
        u.into()
    });
    f!("formEncode", |pairs: Vec<Vec<String>>| url::form_urlencoded::Serializer::new(String::new()).extend_pairs(pairs.iter().filter(|p| p.len() == 2).map(|p| (&p[0], &p[1]))).finish());
    f!("formDecode", |t: String| url::form_urlencoded::parse(t.as_bytes()).map(|(k, v)| vec![k.into_owned(), v.into_owned()]).collect::<Vec<_>>());

    // For util.inspect
    f!("promise", |c: Ctx<'js>, v: Value<'js>| -> Result<Array<'js>> {
        let a = Array::new(c.clone())?;
        let Some(p) = v.as_promise() else { return Ok(a) };
        match p.state() { rquickjs::promise::PromiseState::Pending => a.set(0, "pending")?, rquickjs::promise::PromiseState::Resolved => { a.set(0, "resolved")?; if let Some(Ok(v)) = p.result::<Value>() { a.set(1, v)?; } } rquickjs::promise::PromiseState::Rejected => { a.set(0, "rejected")?; let _ = p.result::<Value>(); a.set(1, c.catch())?; } }
        Ok(a)
    });
    Ok(o)
}
