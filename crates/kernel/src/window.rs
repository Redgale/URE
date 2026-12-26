use crate::{Host, WindowChange, wait::Waiters};
use std::{any::Any, cell::{Cell, RefCell}, collections::VecDeque, rc::Rc};
use usi::{Code, Error, Pid, PointerAction, Result, WindowEvent, WindowOptions, WindowSetting};

/// Events a program may leave unread. Beyond this it has stopped listening, and only a request to close is still kept.
const MAX_EVENTS: usize = 1024;

/// A program's window. The host draws it; it closes when its last descriptor goes away.
pub struct Window { pub id: u32, pub pid: Pid, events: RefCell<VecDeque<WindowEvent>>, /** The screen has not shown the latest frame yet. */ drawing: Cell<bool>, pub changed: Waiters, host: Rc<dyn Host> }
impl Window {
    pub fn open(id: u32, pid: Pid, title: String, size: (u32, u32), owner: Option<u32>, o: &WindowOptions, host: Rc<dyn Host>) -> Result<Rc<Window>> {
        check(size)?;
        host.window(id, WindowChange::Open { pid, title, width: size.0, height: size.1, owner, popup: o.popup, transparent: o.transparent, at: o.at });
        Ok(Rc::new(Window { id, pid, events: RefCell::default(), drawing: Cell::default(), changed: Waiters::default(), host }))
    }
    pub fn set_title(&self, t: String) { self.host.window(self.id, WindowChange::Title(t)); }
    pub fn set(&self, change: WindowSetting) -> Result<()> {
        match &change {
            WindowSetting::Size { width, height } => check((*width, *height))?,
            WindowSetting::Drag { x, y } if !(-1..=1).contains(x) || !(-1..=1).contains(y) => return Err(Error::new(Code::EINVAL, format!("a window has no side {x},{y}"))),
            WindowSetting::Cursor(c) if !usi::CURSORS.contains(&c.as_str()) => return Err(Error::new(Code::EINVAL, format!("{c} is not a pointer shape"))),
            WindowSetting::Pointer { width: w, height: h, x, y, pixels } if !(1..=usi::POINTER_MOST).contains(w) || !(1..=usi::POINTER_MOST).contains(h) || x >= w || y >= h || pixels.len() != (w * h * 4) as usize => return Err(Error::new(Code::EINVAL, "not a picture for a pointer")),
            _ => {}
        }
        self.host.window(self.id, WindowChange::Set(change));
        Ok(())
    }
    pub fn readable(&self) -> bool { !self.events.borrow().is_empty() }
    /// Whether the screen is ready for the next picture.
    pub fn writable(&self) -> bool { !self.drawing.get() }
    pub fn next(&self) -> Option<WindowEvent> { self.events.borrow_mut().pop_front() }
    pub fn push(&self, e: WindowEvent) {
        let mut q = self.events.borrow_mut();
        // A slow program gets the latest position and size instead of every step on the way.
        let room = q.len() < MAX_EVENTS || e == WindowEvent::Close;
        match (q.back_mut(), &e) {
            (Some(last @ WindowEvent::Pointer { action: PointerAction::Move, .. }), WindowEvent::Pointer { action: PointerAction::Move, .. }) | (Some(last @ WindowEvent::Resize { .. }), WindowEvent::Resize { .. }) | (Some(last @ WindowEvent::Move { .. }), WindowEvent::Move { .. }) => *last = e,
            (Some(WindowEvent::Close), WindowEvent::Close) => {}
            _ if room => q.push_back(e),
            _ => {}
        }
        drop(q);
        self.changed.wake();
    }
    pub fn shown(&self) { self.drawing.set(false); self.changed.wake(); }
    /// Waits until the previous frame is on the screen, which keeps programs at the screen's pace.
    pub async fn present(&self, size: (u32, u32), pixels: Box<dyn Any>) -> Result<()> {
        check(size)?;
        self.changed.until(|| (!self.drawing.get()).then_some(())).await;
        self.drawing.set(true);
        self.host.window(self.id, WindowChange::Frame { width: size.0, height: size.1, pixels });
        Ok(())
    }
}
impl Drop for Window { fn drop(&mut self) { self.host.window(self.id, WindowChange::Close); } }
fn check((w, h): (u32, u32)) -> Result<()> { if (1..=usi::MAX_WINDOW).contains(&w) && (1..=usi::MAX_WINDOW).contains(&h) { Ok(()) } else { Err(Error::new(Code::EINVAL, format!("a window cannot be {w} by {h}"))) } }
