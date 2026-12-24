//! WebCrypto for the Browser's pages: browsers only give it to secure contexts, which a frame with an origin of its own is not. Pages of
//! sites that were reached over TLS get it from here. Their keys stay in this map, so what may not be exported stays here as well.
use crate::js;
use js_sys::{Array, Function, Object, Promise, Reflect};
use std::{cell::RefCell, collections::HashMap};
use wasm_bindgen::{JsCast, JsValue};

const OPERATIONS: [&str; 12] = ["encrypt", "decrypt", "sign", "verify", "digest", "generateKey", "deriveKey", "deriveBits", "importKey", "exportKey", "wrapKey", "unwrapKey"];
/// Pages do not say when they are done with a key: the oldest are forgotten.
const KEPT: u32 = 20_000;
#[derive(Default)]
pub struct Keys { all: RefCell<(u32, HashMap<u32, JsValue>)> }

impl Keys {
    fn add(&self, k: JsValue) -> JsValue {
        let mut a = self.all.borrow_mut();
        let n = a.0 + 1;
        a.0 = n;
        if let Some(old) = n.checked_sub(KEPT) { a.1.remove(&old); }
        let out = js::object(&[("ureKey", n.into())]);
        for f in ["type", "extractable", "algorithm", "usages"] { Reflect::set(&out, &f.into(), &js::get(&k, f)).ok(); }
        a.1.insert(n, k);
        out
    }
    fn key(&self, v: &JsValue) -> Option<JsValue> { let n = js::get(v, "ureKey").as_f64()?; Some(self.all.borrow().1.get(&(n as u32)).cloned().unwrap_or(JsValue::NULL)) }
    /// Does one operation, and gives what to answer: `value`, or `error` with a name and a message.
    pub async fn run(&self, op: &str, args: &JsValue) -> JsValue {
        let fail = |e: &JsValue| js::object(&[("error", js::object(&[("name", js::get(e, "name")), ("message", js::get(e, "message"))]))]);
        let subtle = js::get(&js::global("crypto"), "subtle");
        let (Some(f), Some(args)) = (OPERATIONS.contains(&op).then(|| js::get(&subtle, op).dyn_into::<Function>().ok()).flatten(), args.dyn_ref::<Array>()) else { return fail(&js::object(&[("name", "NotSupportedError".into()), ("message", "no such operation".into())])) };
        let args: Array = args.iter().map(|a| {
            if !a.is_object() { return a; }
            if let Some(k) = self.key(&a) { return k; }
            if let Some(k) = self.key(&js::get(&a, "public")) { Reflect::set(&a, &"public".into(), &k).ok(); }
            a
        }).collect();
        let r = match Reflect::apply(&f, &subtle, &args) { Ok(p) => wasm_bindgen_futures::JsFuture::from(Promise::resolve(&p)).await, Err(e) => Err(e) };
        let is_key = |v: &JsValue| v.is_object() && !js::get(v, "usages").is_undefined() && !js::get(v, "extractable").is_undefined();
        match r {
            // A JSON Web Key is a plain object; it has no `usages`.
            Ok(v) if is_key(&v) => js::object(&[("value", self.add(v))]),
            Ok(v) if v.is_object() && is_key(&js::get(&v, "publicKey")) => js::object(&[("value", js::object(&[("publicKey", self.add(js::get(&v, "publicKey"))), ("privateKey", self.add(js::get(&v, "privateKey")))]))]),
            Ok(v) if v.is_instance_of::<js_sys::ArrayBuffer>() => js::object(&[("value", js::object(&[("bytes", v)]))]),
            Ok(v) => js::object(&[("value", if v.is_object() { Object::assign(&Object::new(), v.unchecked_ref()).into() } else { v })]),
            Err(e) => fail(&e),
        }
    }
}
