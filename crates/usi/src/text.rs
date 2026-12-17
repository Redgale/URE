//! Unix text is bytes, which need not be UTF-8. Messages and the browser's file names are text, so bytes that do not fit become
//! characters near the end of Unicode's private area, which browsers accept in file names, and bytes again when a program gets to see them.
use std::borrow::Cow;

const FIRST: u32 = 0x10_fe00;

pub fn text_of(b: &[u8]) -> String {
    let mut out = String::with_capacity(b.len());
    for c in b.utf8_chunks() { out.push_str(c.valid()); out.extend(c.invalid().iter().filter_map(|b| char::from_u32(FIRST + *b as u32))); }
    out
}
pub fn bytes_of(s: &str) -> Cow<'_, [u8]> {
    let is_byte = |c: char| (FIRST + 0x80..FIRST + 0x100).contains(&(c as u32));
    if !s.contains(is_byte) { return s.as_bytes().into(); }
    let mut out = Vec::with_capacity(s.len());
    for c in s.chars() { if is_byte(c) { out.push((c as u32 - FIRST) as u8); } else { out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes()); } }
    out.into()
}
