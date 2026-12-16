//! Starting programs and waiting for them.
use rquickjs::{Ctx, Object, Result, TypedArray};
use std::{fs, io::{Read, Seek, Write}};
use ure_sys::{Fd, OpenFlags, Req, SpawnArgs, Val, Whence, close, open, read_to_end, sys, write_all};

/// A nameless file. Unlike a pipe it never fills up while this program waits.
fn temporary(content: &[u8]) -> ure_sys::Result<Fd> {
    let mut n = [0; 8];
    getrandom::fill(&mut n).ok();
    let path = format!("/tmp/.js-{:x}", u64::from_le_bytes(n));
    let fd = open(&path, OpenFlags { read: true, write: true, create: true, truncate: true, ..OpenFlags::default() })?;
    sys(Req::Unlink { at: path.as_str().into() })?;
    if !content.is_empty() { write_all(fd, content)?; rewind(fd)?; }
    Ok(fd)
}
fn rewind(fd: Fd) -> ure_sys::Result<()> { sys(Req::Seek { fd, offset: 0, whence: Whence::Set }).map(|_| ()) }
struct Ended { code: i32, signal: Option<String>, out: Vec<u8>, err: Vec<u8> }

/// `pipes` says for standard input, output and errors whether this program provides or collects them.
pub fn spawn<'js>(c: Ctx<'js>, argv: Vec<String>, env: Vec<Vec<String>>, cwd: String, input: Option<TypedArray<'js, u8>>, pipes: Vec<bool>) -> Result<Object<'js>> {
    let o = Object::new(c.clone())?;
    let input = input.as_ref().map_or(&[][..], crate::native::slice);
    let env = env.into_iter().filter_map(|e| Some((e.first()?.clone(), e.get(1)?.clone()))).collect();
    let pipes = [0, 1, 2].map(|i| pipes.get(i).copied().unwrap_or(false));
    match if cfg!(target_family = "wasm") { in_ure(argv, env, cwd, input, pipes) } else { on_host(argv, env, cwd, input, pipes) } {
        Ok(e) => { o.set("status", e.signal.is_none().then_some(e.code))?; o.set("signal", e.signal)?; o.set("stdout", TypedArray::<u8>::new(c.clone(), e.out)?)?; o.set("stderr", TypedArray::<u8>::new(c, e.err)?)?; }
        Err(code) => o.set("error", code)?,
    }
    Ok(o)
}
fn in_ure(argv: Vec<String>, env: Vec<(String, String)>, cwd: String, input: &[u8], pipes: [bool; 3]) -> std::result::Result<Ended, String> {
    let mut io: [Fd; 3] = [0, 1, 2];
    let run = |io: &mut [Fd; 3]| -> ure_sys::Result<Ended> {
        for i in 0..3 { if pipes[i] { io[i] = temporary(if i == 0 { input } else { &[] })?; } }
        let pid = sys(Req::Spawn(SpawnArgs { argv, env: Some(env), cwd: Some(cwd), stdio: Some(*io), ..SpawnArgs::default() }))?.num()? as ure_sys::Pid;
        let s = sys(Req::Wait { pid }).and_then(Val::status)?;
        let collect = |i: usize| if pipes[i] { rewind(io[i]).and_then(|_| read_to_end(io[i])) } else { Ok(vec![]) };
        Ok(Ended { code: s.code, signal: s.signal.map(|s| format!("SIG{}", s.name())), out: collect(1)?, err: collect(2)? })
    };
    let r = run(&mut io);
    for (i, &fd) in io.iter().enumerate() { if fd != i as Fd { close(fd); } }
    r.map_err(|e| format!("{:?}", e.code))
}
/// For tests on the machine that builds URE.
fn on_host(argv: Vec<String>, env: Vec<(String, String)>, cwd: String, input: &[u8], pipes: [bool; 3]) -> std::result::Result<Ended, String> {
    use std::process::{Command, Stdio};
    let run = || -> std::io::Result<Ended> {
        let file = |name: &str| { let p = std::env::temp_dir().join(format!("js-host-{}-{name}", std::process::id())); fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).open(p) };
        let (mut i, mut o, mut e) = (file("in")?, file("out")?, file("err")?);
        i.write_all(input)?;
        i.rewind()?;
        let pick = |f: &fs::File, p: bool| -> std::io::Result<Stdio> { Ok(if p { f.try_clone()?.into() } else { Stdio::inherit() }) };
        let s = Command::new(&argv[0]).args(&argv[1..]).env_clear().envs(env).current_dir(cwd).stdin(pick(&i, pipes[0])?).stdout(pick(&o, pipes[1])?).stderr(pick(&e, pipes[2])?).status()?;
        let (mut out, mut err) = (vec![], vec![]);
        o.rewind()?; o.read_to_end(&mut out)?; e.rewind()?; e.read_to_end(&mut err)?;
        Ok(Ended { code: s.code().unwrap_or(1), signal: s.code().is_none().then(|| "SIGTERM".into()), out, err })
    };
    run().map_err(|e| crate::native::code(&e).into())
}
