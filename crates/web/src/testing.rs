//! Entry points for automated tests (feature `testing`; not in released files).
use crate::{client::Client, js};
use std::rc::Rc;
use usi::{Code, Fd, Req, Result, SpawnArgs, Val};
use wasm_bindgen::{JsValue, prelude::*};

fn fail(e: usi::Error) -> JsError { JsError::new(&e.to_string()) }
#[wasm_bindgen]
pub struct TestKit(Rc<Client>);
#[wasm_bindgen]
impl TestKit {
    /// Opens a root: in the given directory, or in memory.
    pub async fn start(worker: web_sys::Worker, image: JsValue, handle: JsValue) -> std::result::Result<TestKit, JsError> {
        let c = Client::new(worker);
        c.inspect(&handle).await.map_err(fail)?;
        c.open_root(&image).await.map_err(fail)?;
        Ok(TestKit(c))
    }
    pub async fn write(&self, path: String, data: Vec<u8>) -> std::result::Result<(), JsError> {
        let dir = vfs::path::dirname(&path);
        let mut p = String::new();
        for part in dir.split('/').filter(|s| !s.is_empty()) { p = format!("{p}/{part}"); match self.0.call(Req::Mkdir { at: p.as_str().into() }).await { Err(e) if e.code != Code::EEXIST => return Err(fail(e)), _ => {} } }
        self.0.write_file(&path, &data).await.map_err(fail)
    }
    pub async fn read(&self, path: String) -> std::result::Result<Vec<u8>, JsError> { self.0.read_file(&path).await.map_err(fail) }
    /// `spec` is JSON: {argv, env: [[k, v]], cwd, preopens: [[name, path]]}. Returns {code, signal, error, stdout, stderr}.
    pub async fn run(&self, spec: String) -> std::result::Result<JsValue, JsError> { self.run_inner(&spec).await.map_err(fail) }
}
impl TestKit {
    async fn run_inner(&self, spec: &str) -> Result<JsValue> {
        let v: serde_json::Value = serde_json::from_str(spec).map_err(|e| usi::Error::new(Code::EINVAL, e.to_string()))?;
        let pairs = |k: &str| v[k].as_array().map(|a| a.iter().map(|p| (p[0].as_str().unwrap_or_default().to_string(), p[1].as_str().unwrap_or_default().to_string())).collect::<Vec<_>>());
        let c = &self.0;
        let pipe = || async { match c.call(Req::Pipe).await? { Val::Fds(r, w) => Ok((r, w)), _ => Err(usi::Error::from(Code::EIO)) } };
        let ((in_r, in_w), (out_r, out_w), (err_r, err_w)) = (pipe().await?, pipe().await?, pipe().await?);
        let args = SpawnArgs { argv: v["argv"].as_array().into_iter().flatten().map(|a| a.as_str().unwrap_or_default().into()).collect(), env: pairs("env"), cwd: v["cwd"].as_str().map(Into::into), stdio: Some([in_r, out_w, err_w]), grants: None, preopens: pairs("preopens") };
        let pid = c.call(Req::Spawn(args)).await;
        for fd in [in_r, in_w, out_w, err_w] { c.call(Req::Close { fd }).await?; }
        let read = |fd: Fd| async move { let mut out = vec![]; while let Ok(b) = c.call(Req::Read { fd, len: usi::MAX_IO as u32, at: None }).await.and_then(Val::data) { if b.is_empty() { break; } out.extend(b); } c.call(Req::Close { fd }).await.ok(); out };
        let pid = match pid { Ok(p) => p.num()? as u32, Err(e) => { read(out_r).await; read(err_r).await; return Err(e) } };
        let (out, err, status) = futures::join!(read(out_r), read(err_r), c.call(Req::Wait { pid }));
        let s = status?.status()?;
        let text = |b: Vec<u8>| JsValue::from(String::from_utf8_lossy(&b).into_owned());
        Ok(js::object(&[("code", s.code.into()), ("signal", s.signal.map(|s| s.name()).into()), ("error", s.error.into()), ("stdout", text(out)), ("stderr", text(err))]))
    }
}
