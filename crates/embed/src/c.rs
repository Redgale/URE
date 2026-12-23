//! The same for C. What it returns is from `malloc`.
use alloc::string::String;
use core::{alloc::{GlobalAlloc, Layout}, ptr, slice};

unsafe extern "C" { fn malloc(n: usize) -> *mut u8; fn aligned_alloc(align: usize, n: usize) -> *mut u8; fn realloc(p: *mut u8, n: usize) -> *mut u8; fn free(p: *mut u8); fn abort() -> !; }
struct C;
/// What `malloc` aligns everything to.
const USUAL: usize = 16;
unsafe impl GlobalAlloc for C {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 { unsafe { if l.align() <= USUAL { malloc(l.size()) } else { aligned_alloc(l.align(), l.size().next_multiple_of(l.align())) } } }
    unsafe fn dealloc(&self, p: *mut u8, _: Layout) { unsafe { free(p) } }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if l.align() <= USUAL { return unsafe { realloc(p, n) }; }
        unsafe { let q = self.alloc(Layout::from_size_align_unchecked(n, l.align())); if !q.is_null() { ptr::copy_nonoverlapping(p, q, n.min(l.size())); free(p); } q }
    }
}
#[global_allocator]
static MEMORY: C = C;
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { unsafe { abort() } }

unsafe fn give(b: &[u8], to: *mut *mut u8, n: *mut usize) { unsafe { let p = malloc(b.len().max(1)); if p.is_null() { abort() } ptr::copy_nonoverlapping(b.as_ptr(), p, b.len()); *to = p; *n = b.len(); } }
/// The rewritten module and what it says of itself; false: `info` says why there is none.
#[unsafe(no_mangle)]
unsafe extern "C" fn ure_embed(module: *const u8, n: usize, out: *mut *mut u8, length: *mut usize, info: *mut *mut u8, info_length: *mut usize) -> bool {
    let r = crate::embed(unsafe { slice::from_raw_parts(module, n) });
    let said: &String = match &r { Ok((code, said)) => { unsafe { give(code, out, length) }; said } Err(e) => e };
    unsafe { give(said.as_bytes(), info, info_length) };
    r.is_ok()
}
#[unsafe(no_mangle)]
unsafe extern "C" fn ure_embed_check(module: *const u8, n: usize) -> bool { crate::check(unsafe { slice::from_raw_parts(module, n) }).is_ok() }
/// The `which`th custom section of that name, inside `module`, or null.
#[unsafe(no_mangle)]
unsafe extern "C" fn ure_embed_custom(module: *const u8, n: usize, name: *const u8, name_length: usize, which: usize, length: *mut usize) -> *const u8 {
    let (module, name) = unsafe { (slice::from_raw_parts(module, n), slice::from_raw_parts(name, name_length)) };
    match core::str::from_utf8(name).ok().and_then(|name| crate::custom(module, name).get(which).copied()) { Some(s) => { unsafe { *length = s.len() }; s.as_ptr() } None => ptr::null() }
}
