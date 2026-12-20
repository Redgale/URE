use usi::module::own_variables;

/// A module with an imported global, three of its own (the second is `at` with this name) and an unrelated function type.
fn module(name: &str, first: &[u8]) -> Vec<u8> { made(name, first, false) }
/// The same, as a library: first comes the section that says how it is linked (dylink.0).
fn made(name: &str, first: &[u8], library: bool) -> Vec<u8> {
    let mut m = b"\0asm\x01\0\0\0".to_vec();
    let mut section = |id: u8, body: &[u8]| { m.push(id); m.push(body.len() as u8); m.extend(body); };
    if library { section(0, &[&[8][..], b"dylink.0", &[1, 4, 0, 0, 0, 0]].concat()); }
    section(1, &[1, 0x60, 0, 0]);
    section(2, &[&[1, 1, b'e', 1, b'g', 3, 0x7f, 0][..]].concat());
    section(6, &[&[3, 0x7f, 1][..], first, &[0x7f, 0, 0x41, 0x80, 0x80, 4, 0x0b, 0x7f, 0, 0x41, 7, 0x0b]].concat());
    section(7, &[&[2, 1, b'a', 3, 3, name.len() as u8][..], name.as_bytes(), &[3, 2]].concat());
    m
}
#[test] fn threads_can_have_their_own_variables() {
    for first in [&[0x41, 0xff, 0, 0x0b][..], &[0x23, 0, 0x41, 4, 0x6a, 0x0b]] {
        let (mut m, before) = (module("__tls_base", first), module("__tls_base", first)); own_variables(&mut m);
        let changed: Vec<_> = (0..m.len()).filter(|i| m[*i] != before[*i]).collect(); assert_eq!(changed.len(), 1, "{changed:?}"); assert_eq!((before[changed[0]], m[changed[0]], before[changed[0] - 1]), (0, 1, 0x7f)); assert_eq!(m[changed[0] + 1..changed[0] + 5], [0x41, 0x80, 0x80, 4]);
        let again = m.clone(); own_variables(&mut m); assert_eq!(m, again);
    }
}
// A linker that reads a library's exports takes each global for an address in its data, so `__tls_base` there would clash with the
// `__tls_base` of what is linked against it. Libraries export theirs as `__tls_ours`, a name of the same length (crates/runtime/src/dl.js).
#[test] fn libraries_export_their_variables_under_their_own_name() {
    let (mut m, before) = (made("__tls_base", &[0x41, 0, 0x0b], true), made("__tls_base", &[0x41, 0, 0x0b], true)); own_variables(&mut m);
    assert_eq!(m.len(), before.len());
    let changed: Vec<_> = (0..m.len()).filter(|i| m[*i] != before[*i]).collect();
    let name = m.windows(10).position(|w| w == b"__tls_ours").expect("renamed");
    assert!(!m.windows(10).any(|w| w == b"__tls_base"));
    assert_eq!(changed.iter().filter(|i| !(name..name + 10).contains(*i)).count(), 1, "and only made it able to change: {changed:?}");
    let again = m.clone(); own_variables(&mut m); assert_eq!(m, again);
    let mut program = module("__tls_base", &[0x41, 0, 0x0b]); own_variables(&mut program); assert!(program.windows(10).any(|w| w == b"__tls_base"), "programs keep the name");
}
#[test] fn other_programs_are_not_touched() {
    let mut m = module("__tls_bass", &[0x41, 0, 0x0b]); let before = m.clone(); own_variables(&mut m); assert_eq!(m, before);
    let whole = module("__tls_base", &[0x41, 0, 0x0b]); for n in 0..whole.len() { let mut m = whole[..n].to_vec(); own_variables(&mut m); assert_eq!(m, whole[..n], "cut off at {n}"); }
    let mut odd = module("__tls_base", &[0xfd, 0, 0x0b]); let before = odd.clone(); own_variables(&mut odd); assert_eq!(odd, before, "an unknown instruction");
}
