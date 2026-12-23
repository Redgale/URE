//! `/dev/clipboard`: the text that programs and the desktop copy and paste (ADR 0045).
mod common;
use common::*;
use usi::*;

impl T {
    async fn put(&self, pid: Pid, parts: &[&str], f: OpenFlags) {
        let fd = self.fd(pid, "/dev/clipboard", f).await.unwrap();
        for p in parts { self.k.call(pid, Req::Write { fd, data: p.as_bytes().to_vec(), at: None }).await.unwrap(); }
        self.k.call(pid, Req::Close { fd }).await.unwrap();
    }
    async fn copied(&self) -> String { let fd = self.fd(self.d, "/dev/clipboard", R).await.unwrap(); let b = self.read(fd, 1 << 20, None).await.unwrap(); self.c(Req::Close { fd }).await.unwrap(); String::from_utf8(b).unwrap() }
}
const PUT: OpenFlags = OpenFlags { truncate: true, ..W };

t!(what_a_program_copies_others_paste_and_the_page_hears_of_it, |t| {
    let p = t.spawn(&["/bin/cat"], |_| ()).await.unwrap();
    assert_eq!(t.copied().await, "");
    t.put(p, &["one ", "text"], PUT).await;
    assert_eq!(t.copied().await, "one text");
    assert_eq!(*t.h.copied.borrow(), ["one text"], "once, when all of it is there");
    t.put(p, &["!"], OpenFlags { append: true, truncate: false, ..W }).await;
    assert_eq!(t.copied().await, "one text!");
    t.put(p, &[], PUT).await;
    assert_eq!(t.copied().await, "", "opening it as `> /dev/clipboard` does empties it");
    t.put(p, &[], OpenFlags { write: true, ..R }).await;
    assert_eq!(t.h.copied.borrow().len(), 3, "nothing was written, so nothing changed");
});
t!(what_the_page_gives_is_not_told_to_it_again, |t| { t.put(t.d, &["outside"], PUT).await; assert_eq!(t.copied().await, "outside"); t.k.copied_outside("by the user".into()); assert_eq!(t.copied().await, "by the user"); assert!(t.h.copied.borrow().is_empty()); });
t!(a_reader_keeps_the_text_it_began_with, |t| {
    t.put(t.d, &["first"], PUT).await;
    let fd = t.fd(t.d, "/dev/clipboard", R).await.unwrap();
    assert_eq!(t.read(fd, 2, None).await.unwrap(), b"fi");
    t.put(t.d, &["second"], PUT).await;
    assert_eq!(t.read(fd, 9, None).await.unwrap(), b"rst");
    t.c(Req::Seek { fd, offset: 0, whence: Whence::Set }).await.unwrap();
    assert_eq!(t.read(fd, 9, None).await.unwrap(), b"second", "from the start again, it is what is there now");
});
t!(poll_tells_of_another_text, |t| {
    let fd = t.fd(t.d, "/dev/clipboard", R).await.unwrap();
    let poll = |ms| t.c(Req::Poll { subs: vec![(fd, Want::Read)], timeout_ms: ms });
    assert_eq!(poll(Some(0.0)).await, Ok(Val::Ready(vec![0])), "it was not read yet");
    t.read(fd, 9, None).await.unwrap();
    assert_eq!(poll(Some(0.0)).await, Ok(Val::Ready(vec![])));
    let mut waiting = Box::pin(poll(None));
    assert!(blocked(&mut waiting).await);
    t.put(t.d, &["new"], PUT).await;
    assert_eq!(waiting.await, Ok(Val::Ready(vec![0])));
});
t!(it_is_a_device_in_dev, |t| {
    assert_eq!(t.c(Req::Stat { at: "/dev/clipboard".into() }).await.unwrap().stat().unwrap().kind, NodeKind::Device);
    let dev = t.fd(t.d, "/dev", R).await.unwrap();
    match t.c(Req::Readdir { fd: dev }).await.unwrap() { Val::Entries(e) => assert!(e.iter().any(|e| e.name == "clipboard")), v => panic!("{v:?}") }
    err!(t.c(Req::Unlink { at: "/dev/clipboard".into() }), EACCES);
    let fd = t.fd(t.d, "/dev/clipboard", W).await.unwrap();
    err!(t.c(Req::Write { fd, data: vec![b'a'; (16 << 20) + 1], at: None }), ENOSPC);
});
