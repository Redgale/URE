//! What a browser's address bar understands.

/// Search engines: a key to remember, a name, and the address of a search, where `%s` is what is looked for.
pub const ENGINES: [(&str, &str, &str); 5] = [
    ("duckduckgo", "DuckDuckGo", "https://duckduckgo.com/?q=%s"), ("google", "Google", "https://www.google.com/search?q=%s"), ("bing", "Bing", "https://www.bing.com/search?q=%s"),
    ("brave", "Brave Search", "https://search.brave.com/search?q=%s"), ("wikipedia", "Wikipedia", "https://en.wikipedia.org/w/index.php?search=%s"),
];

pub fn encode(text: &str) -> String { text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect() }
/// The host of an address, for a name of a page that has none.
pub fn host(url: &str) -> &str { let r = url.split_once("://").map_or(url, |u| u.1); let h = &r[..r.find(['/', '?', '#']).unwrap_or(r.len())]; let h = h.rsplit('@').next().unwrap_or(h); h.strip_prefix("www.").unwrap_or(h) }
/// An address stays one, what looks like a host becomes one, and the rest is searched for.
pub fn address(typed: &str, search: &str) -> Option<String> {
    let t = typed.trim();
    if t.is_empty() { return None; }
    let web = |s: &str| ["http://", "https://"].iter().any(|p| s.get(..p.len()).is_some_and(|h| h.eq_ignore_ascii_case(p)) && s.len() > p.len());
    if web(t) { return Some(t.replace(char::is_whitespace, "%20")); }
    let host = &t[..t.find(['/', '?', '#']).unwrap_or(t.len())];
    let (name, port) = host.split_once(':').map_or((host, None), |(n, p)| (n, Some(p)));
    if !t.contains(char::is_whitespace) && port.is_none_or(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())) {
        if name == "localhost" || name.parse::<std::net::Ipv4Addr>().is_ok() { return Some(format!("http://{t}")); }
        let l: Vec<&str> = name.trim_end_matches('.').split('.').collect();
        if l.len() > 1 && l.iter().all(|p| !p.is_empty() && !p.contains(['@', ',', '(', ')', '"'])) && l.last().is_some_and(|e| e.chars().count() > 1 && e.starts_with(char::is_alphabetic)) { return Some(format!("https://{t}")); }
    }
    Some(search.replace("%s", &encode(t)))
}

/// Why a page did not load, for people. The engine's own words stay available beside it.
pub fn why(message: &str) -> &'static str {
    const KNOWN: [(&[&str], &str); 7] = [
        (&["network is off"], "The network is off."),
        (&["certificate"], "The site’s certificate is not trusted, so it may not be the site it says it is."),
        (&["ConnectionRefused"], "The site refused the connection, or there is none at this address."),
        (&["ServerStreamUnreachable", "ServerStreamInvalidInfo"], "The site was not found. Its address may be wrong, or the wisp server cannot reach it."),
        (&["TimedOut"], "The site did not answer in time."),
        (&["BlockedAddress"], "The wisp server does not allow this address."),
        (&["failed to connect", "websocket closed", "WsImpl"], "The wisp server cannot be reached. Settings has its address, and its secret if it wants one."),
    ];
    KNOWN.iter().find(|k| k.0.iter().any(|w| message.contains(w))).map_or("Something went wrong on the way.", |k| k.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    const S: &str = "https://s.test/?q=%s";
    #[test]
    fn addresses_and_searches() {
        for (typed, url) in [
            ("https://a.test/x y", "https://a.test/x%20y"), ("HTTP://a.test", "HTTP://a.test"), ("example.org", "https://example.org"), ("example.org/a?b=c d", "https://s.test/?q=example.org%2Fa%3Fb%3Dc%20d"), ("example.org:8080/a", "https://example.org:8080/a"),
            ("localhost:3000", "http://localhost:3000"), ("127.0.0.1/a", "http://127.0.0.1/a"), ("münchen.de", "https://münchen.de"),
            ("rust", "https://s.test/?q=rust"), ("what is 1.5", "https://s.test/?q=what%20is%201.5"), ("3.14", "https://s.test/?q=3.14"), ("c++ & é", "https://s.test/?q=c%2B%2B%20%26%20%C3%A9"), (".hidden", "https://s.test/?q=.hidden"),
            // Neither runs code nor reads files.
            ("javascript:alert(1)", "https://s.test/?q=javascript%3Aalert%281%29"), ("file:///etc/passwd", "https://s.test/?q=file%3A%2F%2F%2Fetc%2Fpasswd"),
        ] { assert_eq!(address(&format!(" {typed} "), S).as_deref(), Some(url), "{typed}"); }
        assert_eq!(address("  ", S), None);
    }
    #[test]
    fn reasons() {
        for (m, why_) in [
            ("Hyper client: hyper_util::client::legacy::Error(Connect, WispCloseReason(ServerStreamConnectionRefused, Custom { kind: UnexpectedEof, error: \"tls handshake eof\" }))", "The site refused the connection, or there is none at this address."),
            ("x(ServerStreamUnreachable, …)", "The site was not found. Its address may be wrong, or the wisp server cannot reach it."), ("(ServerStreamInvalidInfo)", "The site was not found. Its address may be wrong, or the wisp server cannot reach it."),
            ("ServerStreamConnectionTimedOut", "The site did not answer in time."), ("ServerStreamBlockedAddress", "The wisp server does not allow this address."),
            ("Rustls: invalid peer certificate: UnknownIssuer", "The site’s certificate is not trusted, so it may not be the site it says it is."), ("Wisp WebSocket failed to connect: x", "The wisp server cannot be reached. Settings has its address, and its secret if it wants one."), ("odd", "Something went wrong on the way."),
        ] { assert_eq!(why(m), why_, "{m}"); }
    }
    #[test]
    fn hosts() { for (u, h) in [("https://www.a.test/b", "a.test"), ("http://u@b.test:80?x", "b.test:80"), ("c", "c")] { assert_eq!(host(u), h); } }
}
