//! Windows. Sizes are in the desktop's units; see `WindowEvent::Resize` for sharp pictures on dense screens.
use crate::{Code, Error, Fd, Req, Result, WindowEvent, WindowSetting, close, imp, sys};
/// What else a new window is: owned, a popup, transparent, placed (ADR 0023).
pub use crate::WindowOptions as Options;

/// Closes when dropped.
pub struct Window(Fd);
impl Drop for Window { fn drop(&mut self) { close(self.0); } }
impl Window {
    pub fn open(title: &str, width: u32, height: u32) -> Result<Window> { Self::create(title, width, height, Options::default()) }
    pub fn create(title: &str, width: u32, height: u32, options: Options) -> Result<Window> { sys(Req::WindowOpen { title: title.into(), width, height, options })?.num().map(|fd| Window(fd as Fd)) }
    /// The descriptor, which names this window as the owner of another.
    pub fn fd(&self) -> Fd { self.0 }
    pub fn set(&self, change: WindowSetting) -> Result<()> { sys(Req::WindowSet { fd: self.0, change }).map(|_| ()) }
    /// The pointer's shape over the window: one of `CURSORS`.
    pub fn cursor(&self, name: &str) -> Result<()> { self.set(WindowSetting::Cursor(name.into())) }
    pub fn set_title(&self, title: &str) -> Result<()> { sys(Req::WindowTitle { fd: self.0, title: title.into() }).map(|_| ()) }
    /// Shows RGBA pixels and returns when the screen is ready for the next picture.
    pub fn present(&self, pixels: &[u8], width: u32, height: u32) -> Result<()> {
        if pixels.len() as u64 != width as u64 * height as u64 * 4 { return Err(Error::new(Code::EINVAL, format!("{} bytes are not {width} by {height} pixels", pixels.len()))); }
        match imp::present(self.0, pixels, width, height) { 0 => Ok(()), e => Err(Error::new(Code::EIO, format!("the window did not take the picture (error {})", -e))) }
    }
    /// Waits up to `timeout_ms` for an event; None waits for ever.
    pub fn next_within(&self, timeout_ms: Option<f64>) -> Result<Option<WindowEvent>> {
        if timeout_ms != Some(0.0) { sys(Req::Poll { subs: vec![(self.0, crate::Want::Read)], timeout_ms })?; }
        sys(Req::WindowEvent { fd: self.0 })?.window_event()
    }
    pub fn next(&self) -> Result<WindowEvent> { loop { if let Some(e) = self.next_within(None)? { return Ok(e); } } }
}
