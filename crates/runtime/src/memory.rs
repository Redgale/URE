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
    /// How many bytes there are, one fewer where it is all of the 4 GiB, whose number has no place in 32 bits.
    fn length(v: &Uint8Array) -> u32 { match v.length() { 0 => u32::MAX, n => n } }
    pub fn size(&self) -> u32 { self.0.borrow().as_ref().map_or(0, |m| js_sys::Reflect::get(&m.buffer(), &"byteLength".into()).ok().and_then(|v| v.as_f64()).unwrap_or(0.0) as u32) }
    fn range(&self, ptr: u32, len: u32) -> Result<Uint8Array> {
        let v = self.view().ok_or(Code::EFAULT)?;
        let end = ptr.checked_add(len).filter(|e| *e <= Self::length(&v)).ok_or(Code::EFAULT)?;
        Ok(v.subarray(ptr, end))
    }
    pub fn get(&self, ptr: u32, len: u32) -> Result<Vec<u8>> { Ok(self.range(ptr, len)?.to_vec()) }
    /// A copy outside the program's memory, which can be handed to another thread.
    pub fn copy(&self, ptr: u32, len: u32) -> Result<Uint8Array> { Ok(self.range(ptr, len)?.slice(0, len)) }
    pub fn from(&self, ptr: u32) -> Result<Uint8Array> { self.copy(ptr, self.size().checked_sub(ptr).ok_or(Code::EFAULT)?) }
    /// Makes the memory what it was when `from` copied it. It may have grown since; what is new holds nothing that was known then.
    pub fn restore(&self, ptr: u32, was: &Uint8Array) -> Result<()> { let v = self.view().ok_or(Code::EFAULT)?; v.set(was, ptr); v.fill(0, ptr + was.length(), v.length()); Ok(()) }
    pub fn put(&self, ptr: u32, data: &[u8]) -> Result<()> { let r = self.range(ptr, data.len() as u32)?; r.unchecked_ref::<Uint8Array>().copy_from(data); Ok(()) }
    pub fn u32(&self, ptr: u32) -> Result<u32> { let mut b = [0; 4]; self.range(ptr, 4)?.copy_to(&mut b); Ok(u32::from_le_bytes(b)) }
    pub fn u64(&self, ptr: u32) -> Result<u64> { Ok(self.u32(ptr)? as u64 | (self.u32(ptr.checked_add(4).ok_or(Code::EFAULT)?)? as u64) << 32) }
    /// Text that ends with a zero byte, as long as a path may be, or an argument.
    pub fn c_text(&self, ptr: u32) -> Result<String> {
        let v = self.view().ok_or(Code::EFAULT)?;
        if ptr == 0 || ptr >= Self::length(&v) { return Err(Code::EFAULT.into()); }
        // Looked for from its start on: places above 2 GiB are not what `index_of` takes.
        let mut from = ptr;
        loop {
            let end = from.saturating_add(4096).min(Self::length(&v));
            if from == end { return Err(Code::EFAULT.into()); }
            if let Ok(n) = u32::try_from(v.subarray(from, end).index_of(0, 0)) { return self.text(ptr, from + n - ptr); }
            from = end;
        }
    }
    pub fn put_u32(&self, ptr: u32, v: u32) -> Result<()> { self.put(ptr, &v.to_le_bytes()) }
    pub fn put_u64(&self, ptr: u32, v: u64) -> Result<()> { self.put(ptr, &v.to_le_bytes()) }
    pub fn text(&self, ptr: u32, len: u32) -> Result<String> { Ok(usi::text_of(&self.get(ptr, len)?)) }
}
