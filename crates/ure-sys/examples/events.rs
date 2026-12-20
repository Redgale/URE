//! Opens a window, fills it with a colour and prints every event. Arguments: `deaf` never reads events, `frames` counts pictures,
//! `placed` also opens a popup over it and acts on keys: g grabs, c sets the pointer's shape, m moves and resizes, o moves it far off the desktop, r fixes the size,
//! d opens a dialog. Events are printed as `main`, `popup` or `dialog` and the event.
use std::{io::Write, time::{Duration, Instant}};
use ure_sys::{Req, Want, WindowEvent, WindowSetting, sys, window::{Options, Window}};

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
    if mode == "placed" { return placed(win); }
    loop {
        let e = win.next()?;
        println!("{e:?}");
        std::io::stdout().flush().ok();
        match e { WindowEvent::Resize { width, height, .. } => { win.set_title(&format!("Events {width}x{height}"))?; win.present(&fill(width, height, [0, 200, 0, 255]), width, height)?; } WindowEvent::Close => return Ok(()), _ => {} }
    }
}

fn placed(main: Window) -> Result<(), ure_sys::Error> {
    let mut wins: Vec<(&str, Window)> = vec![("main", main)];
    loop {
        sys(Req::Poll { subs: wins.iter().map(|w| (w.1.fd(), Want::Read)).collect(), timeout_ms: None })?;
        let mut opened = vec![];
        for (name, w) in &wins {
            while let Some(e) = w.next_within(Some(0.0))? {
                println!("{name} {e:?}");
                std::io::stdout().flush().ok();
                match (*name, e) {
                    (_, WindowEvent::Resize { width, height, .. }) => w.present(&fill(width, height, if *name == "popup" { [0, 0, 255, 128] } else { [0, 200, 0, 255] }), width, height)?,
                    ("main", WindowEvent::Move { x, y, .. }) if wins.len() == 1 && opened.is_empty() => {
                        opened.push(("popup", Window::create("Menu", 120, 80, Options { owner: Some(w.fd()), popup: true, transparent: true, at: Some((x + 20, y + 30)) })?));
                    }
                    ("main", WindowEvent::Key { down: true, key, .. }) => match key {
                        10 => w.set(WindowSetting::Grab(true))?,
                        6 => w.cursor("crosshair")?,
                        16 => { w.set(WindowSetting::Position { x: 300, y: 200 })?; w.set(WindowSetting::Size { width: 500, height: 300 })?; }
                        21 => w.set(WindowSetting::Resizable(false))?,
                        18 => w.set(WindowSetting::Position { x: 100_000, y: 100_000 })?,
                        7 => opened.push(("dialog", Window::create("Ask", 200, 100, Options { owner: Some(w.fd()), ..Options::default() })?)),
                        _ => {}
                    },
                    ("main", WindowEvent::Close) => return Ok(()),
                    _ => {}
                }
            }
        }
        wins.extend(opened);
    }
}
