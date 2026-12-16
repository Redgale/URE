use js_sys::{Uint8Array, WebAssembly};
use std::cell::RefCell;
use usi::{Code, Result};
use wasm_bindgen::JsCast;

/// The program's linear memory. Every access is bounds-checked and re-reads the buffer, which moves when memory grows.
#[derive(Default)]
pub struct Memory(RefCell<Option<WebAssembly::Memory>>);
impl Memory {
    pub fn set(&self, m: WebAssembly::Memory) { *self.0.borrow_mut() = Some(m); }
    fn view(&self) -> Option<Uint8Array> { self.0.borrow().as_ref().map(|m| Uint8Array::new(&m.buffer())) }
    pub fn size(&self) -> u32 { self.0.borrow().as_ref().map_or(0, |m| js_sys::Reflect::get(&m.buffer(), &"byteLength".into()).ok().and_then(|v| v.as_f64()).unwrap_or(0.0) as u32) }
    fn range(&self, ptr: u32, len: u32) -> Result<Uint8Array> {
        let v = self.view().ok_or(Code::EFAULT)?;
        let end = ptr.checked_add(len).filter(|e| *e <= v.length()).ok_or(Code::EFAULT)?;
        Ok(v.subarray(ptr, end))
    }
    pub fn get(&self, ptr: u32, len: u32) -> Result<Vec<u8>> { Ok(self.range(ptr, len)?.to_vec()) }
    /// A copy outside the program's memory, which can be handed to another thread.
    pub fn copy(&self, ptr: u32, len: u32) -> Result<Uint8Array> { Ok(self.range(ptr, len)?.slice(0, len)) }
    pub fn put(&self, ptr: u32, data: &[u8]) -> Result<()> { let r = self.range(ptr, data.len() as u32)?; r.unchecked_ref::<Uint8Array>().copy_from(data); Ok(()) }
    pub fn u32(&self, ptr: u32) -> Result<u32> { let mut b = [0; 4]; self.range(ptr, 4)?.copy_to(&mut b); Ok(u32::from_le_bytes(b)) }
    pub fn put_u32(&self, ptr: u32, v: u32) -> Result<()> { self.put(ptr, &v.to_le_bytes()) }
    pub fn put_u64(&self, ptr: u32, v: u64) -> Result<()> { self.put(ptr, &v.to_le_bytes()) }
    pub fn text(&self, ptr: u32, len: u32) -> Result<String> { String::from_utf8(self.get(ptr, len)?).map_err(|_| usi::Error::new(Code::EINVAL, "path is not UTF-8")) }
}
