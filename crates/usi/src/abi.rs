//! Events as the C struct `ure_event` of sdk/c/ure.h: fourteen 32-bit fields, then text.
use crate::{PointerAction, WindowEvent};

pub const EVENT_TEXT: usize = 40;
pub const EVENT_SIZE: usize = 14 * 4 + EVENT_TEXT;

impl WindowEvent {
    pub fn to_c(&self) -> [u8; EVENT_SIZE] {
        // type, modifiers, x, y, width, height, dx, dy, scale or time, button, buttons, key, symbol, repeat
        let mut f = [0u32; 14];
        let mut typed = "";
        match self {
            WindowEvent::Close => f[0] = 1,
            WindowEvent::Resize { width, height, scale } => { f[0] = 2; f[4] = *width; f[5] = *height; f[8] = *scale; }
            WindowEvent::Focus(on) => f[0] = if *on { 3 } else { 4 },
            WindowEvent::Key { down, repeat, key, symbol, modifiers } => { f[0] = if *down { 5 } else { 6 }; f[1] = *modifiers; f[11] = *key; f[12] = *symbol; f[13] = *repeat as u32; }
            WindowEvent::Text(t) => { f[0] = 7; typed = t; }
            WindowEvent::Pointer { action, x, y, button, buttons, modifiers, time } => { f[0] = match action { PointerAction::Move => 8, PointerAction::Down => 9, PointerAction::Up => 10, PointerAction::Leave => 11 }; f[1] = *modifiers; f[2] = *x as u32; f[3] = *y as u32; f[8] = *time; f[9] = *button; f[10] = *buttons; }
            WindowEvent::Wheel { x, y, dx, dy, modifiers } => { f[0] = 12; f[1] = *modifiers; f[2] = *x as u32; f[3] = *y as u32; f[6] = *dx as u32; f[7] = *dy as u32; }
            WindowEvent::Move { x, y, desktop_width, desktop_height, left, top } => { f[0] = 13; f[2] = *x as u32; f[3] = *y as u32; f[4] = *desktop_width; f[5] = *desktop_height; f[6] = *left; f[7] = *top; }
            WindowEvent::Outside => f[0] = 14,
        }
        let mut out = [0; EVENT_SIZE];
        for (i, v) in f.iter().enumerate() { out[i * 4..][..4].copy_from_slice(&v.to_le_bytes()); }
        // Always ends with a zero byte, and never inside a character.
        let n = typed.floor_char_boundary(EVENT_TEXT - 1);
        out[14 * 4..][..n].copy_from_slice(&typed.as_bytes()[..n]);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn field(b: &[u8], i: usize) -> i32 { i32::from_le_bytes(b[i * 4..][..4].try_into().unwrap()) }
    #[test]
    fn events_have_the_layout_of_the_c_header() {
        // Offsets as a C compiler computes them for the struct in sdk/c/ure.h.
        let header = include_str!("../../../sdk/c/ure.h"); assert!(header.contains("char text[40];"));
        let b = WindowEvent::Wheel { x: -1, y: 2, dx: 3, dy: -4, modifiers: 5 }.to_c(); assert_eq!([0, 1, 2, 3, 6, 7].map(|i| field(&b, i)), [12, 5, -1, 2, 3, -4]);
        let b = WindowEvent::Key { down: false, repeat: true, key: 4, symbol: 97, modifiers: 2 }.to_c(); assert_eq!([0, 1, 11, 12, 13].map(|i| field(&b, i)), [6, 2, 4, 97, 1]);
        let b = WindowEvent::Pointer { action: PointerAction::Down, x: 3, y: 4, button: 2, buttons: 5, modifiers: 1, time: 71 }.to_c(); assert_eq!([0, 1, 2, 3, 8, 9, 10].map(|i| field(&b, i)), [9, 1, 3, 4, 71, 2, 5]);
        let b = WindowEvent::Move { x: -7, y: 30, desktop_width: 1400, desktop_height: 860, left: 1, top: 35 }.to_c(); assert_eq!([0, 2, 3, 4, 5, 6, 7].map(|i| field(&b, i)), [13, -7, 30, 1400, 860, 1, 35]);
        assert_eq!(field(&WindowEvent::Outside.to_c(), 0), 14); assert!(header.contains("URE_WHEEL, URE_MOVE, URE_OUTSIDE };"));
        let b = WindowEvent::Text("é".repeat(30)).to_c(); assert_eq!(&b[56..], [&"é".repeat(19).into_bytes()[..], &[0, 0]].concat());
    }
}
