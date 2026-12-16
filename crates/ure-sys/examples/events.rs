//! Opens a window, fills it with a colour and prints every event. Arguments: `deaf` never reads events, `frames` counts pictures.
use std::{io::Write, time::{Duration, Instant}};
use ure_sys::{WindowEvent, window::Window};

fn fill(w: u32, h: u32, c: [u8; 4]) -> Vec<u8> { c.repeat((w * h) as usize) }
fn main() -> Result<(), ure_sys::Error> {
    let mode = std::env::args().nth(1).unwrap_or_default();
    let win = Window::open("Events", 400, 240)?;
    if mode == "deaf" { win.present(&fill(4, 4, [200, 0, 0, 255]), 4, 4)?; loop { std::thread::sleep(Duration::from_secs(1)); } }
    if mode == "frames" {
        let (big, t) = (fill(1920, 1080, [0, 0, 200, 255]), Instant::now());
        for _ in 0..60 { win.present(&big, 1920, 1080)?; }
        println!("60 frames in {} ms", t.elapsed().as_millis());
        return Ok(());
    }
    loop {
        let e = win.next()?;
        println!("{e:?}");
        std::io::stdout().flush().ok();
        match e { WindowEvent::Resize { width, height, .. } => { win.set_title(&format!("Events {width}x{height}"))?; win.present(&fill(width, height, [0, 200, 0, 255]), width, height)?; } WindowEvent::Close => return Ok(()), _ => {} }
    }
}
