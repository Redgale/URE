//! Direct access to URE system calls (import module `ure_v0`) for programs that need more than WASI offers.
pub use usi::*;

#[cfg(target_family = "wasm")]
mod imp {
    #[link(wasm_import_module = "ure_v0")]
    unsafe extern "C" {
        /// Performs a call and returns the size of the reply, or a negative number.
        fn call(req: *const u8, len: usize) -> i32;
        /// Copies out the reply of the latest call.
        fn reply(to: *mut u8) -> i32;
    }
    pub fn raw(req: &[u8]) -> Option<Vec<u8>> {
        // SAFETY: `call` only reads `req`; `reply` writes exactly the number of bytes `call` returned.
        unsafe {
            let n = usize::try_from(call(req.as_ptr(), req.len())).ok()?;
            let mut out = vec![0u8; n];
            (reply(out.as_mut_ptr()) == 0).then_some(out)
        }
    }
}
#[cfg(not(target_family = "wasm"))]
mod imp { pub fn raw(_: &[u8]) -> Option<Vec<u8>> { None } }

pub fn sys(req: Req) -> Reply { decode::<Reply>(&imp::raw(&encode(&req)).ok_or(Error::new(Code::ENOSYS, "not running in URE"))?)? }

pub fn write_all(fd: Fd, data: &[u8]) -> Result<()> { for c in data.chunks(MAX_IO) { sys(Req::Write { fd, data: c.to_vec(), at: None })?; } Ok(()) }
pub fn read(fd: Fd) -> Result<Vec<u8>> { sys(Req::Read { fd, len: 64 << 10, at: None })?.data() }
pub fn read_to_end(fd: Fd) -> Result<Vec<u8>> { let mut out = vec![]; loop { let b = read(fd)?; if b.is_empty() { return Ok(out); } out.extend(b); } }
pub fn open(path: &str, flags: OpenFlags) -> Result<Fd> { sys(Req::Open { at: path.into(), flags })?.num().map(|n| n as Fd) }
pub fn close(fd: Fd) { sys(Req::Close { fd }).ok(); }
pub fn list(path: &str) -> Result<Vec<DirEntry>> { let fd = open(path, OpenFlags { read: true, directory: true, ..OpenFlags::default() })?; let r = sys(Req::Readdir { fd }); close(fd); r?.entries() }
