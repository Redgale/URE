use usi::{bytes_of, text_of};
#[test]
fn any_bytes_survive_as_text() {
    for b in [&b"plain"[..], "é日".as_bytes(), b"\xff", b"a\x80\xc3(\xe6\x97", &(0..=255).collect::<Vec<u8>>()] { assert_eq!(*bytes_of(&text_of(b)), *b, "{b:?}"); }
    assert_eq!(text_of("é日".as_bytes()), "é日"); assert_eq!(text_of(b"a\xffb").chars().count(), 3);
}
