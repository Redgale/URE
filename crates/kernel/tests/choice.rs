//! What `/etc/wisp.conf` says.
use kernel::{Choice, SERVER};

fn choice(on: bool, server: &str, secret: &str) -> Choice { Choice { on, server: server.into(), secret: secret.into() } }

#[test]
fn the_file_names_a_server_and_its_secret() {
    for (text, c, url) in [
        ("", choice(true, SERVER, ""), Some(SERVER)),
        ("# mine\n\n ws://localhost:4000/ \n", choice(true, "ws://localhost:4000/", ""), Some("ws://localhost:4000/")),
        ("wss://a.test/\nsecret  two words \n", choice(true, "wss://a.test/", "two words"), Some("wss://a.test/two words/")),
        ("secret x\nwss://a.test/\n# secret old\n", choice(true, "wss://a.test/", "x"), Some("wss://a.test/x/")),
        ("off\n# wss://a.test/\n# secret x\n", choice(false, "wss://a.test/", "x"), None),
        ("off\n", choice(false, SERVER, ""), None),
        ("# wss://a.test/\n# secret x\n", choice(true, SERVER, ""), Some(SERVER)),
    ] {
        let read = Choice::read(text);
        assert_eq!(read, c, "{text:?}");
        assert_eq!(read.url().as_deref(), url, "{text:?}");
        assert_eq!(Choice::read(&read.text()), c, "{text:?} written again");
    }
}
#[test]
fn a_secret_is_the_last_part_of_the_path() {
    for (server, secret, url) in [("wss://a.test", "/x/", "wss://a.test/x/"), ("wss://a.test/wisp", "x", "wss://a.test/wisp/x/"), ("wss://a.test/?net", "x", "wss://a.test/x/?net"), ("wss://a.test/", "a?b#c", "wss://a.test/a%3Fb%23c/"), ("wss://a.test/", "//", "wss://a.test/")] {
        assert_eq!(choice(true, server, secret).url().unwrap(), url);
    }
}
