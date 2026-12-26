# ADR 0048: A browser in URE that loads pages over the wisp server

Status: accepted, 2026-12-23. Adds to ADR 0033.

**Problem.** URE had no way to look at a page of the web, and shortcuts with a `URL` did nothing. The user asked for a simple built-in browser over the wisp connection, that is not a port of a large one, with an AI chat in its sidebar.

**Options**
1. An `<iframe>` with the page's address. Most sites forbid it, and it would go around the wisp server.
2. A browser engine compiled to WebAssembly. Large and slow, and the browser around URE is one already.
3. Rewriting pages so that the browser around URE shows them, with all their requests sent through wisp. The user's own WispX Browser does this from a single file without a service worker, which URE cannot have either. **Chosen.**

**Two parts.**
- *The interface* is Rust in `crates/web/src/desktop/browser.rs`: tabs, address, bookmarks, history, sidebar, the page for new tabs. The rules for what is typed are in `crates/shelf/src/web.rs`.
- *The engine* is `sdk/browser`, one HTML file: how WispX Browser loads documents, scripts, styles and workers, with [Scramjet](https://github.com/MercuryWorkshop/scramjet) 2.1.0 and the epoxy client of WispX-Rust, which does TLS and HTTP itself. The wisp server therefore sees which hosts are visited, and not what is sent to them over HTTPS. Its licence is AGPL-3.0, so it is a separate program: the built-in package `browser`, with its source in `/usr/src/browser`. The two only exchange messages.

**Pages do not reach URE.** The engine runs in a frame that starts from a `data:` address, so its origin is not URE's: neither the engine nor a page in it can read URE's page, the folder or the kernel. The frame's sandbox forbids to move the page around it. It inherits URE's Content Security Policy, under which nothing can connect past the wisp server; a page that tries is refused. URE takes every message from the frame as one that a hostile page may have written: the worst it can do is to open tabs, to put files into Downloads, and to spoil the Browser's own cookies.

**Pages are not as separate from each other as in a real browser.** All of them run in the engine's origin, and Scramjet keeps them apart by rewriting their scripts. A page that finds a way around that could read what other sites keep in this Browser. It is for reading and trying things, and not for a bank.

**What is kept.** Cookies, sites' data, bookmarks and history are JSON files in `/home/user/.config/ure/browser`. Downloads go to `/home/user/Downloads`.

**Secure contexts.** Browsers do not count a frame with an origin of its own as secure, so `crypto.subtle`, `crypto.randomUUID` and `navigator.clipboard` are missing there. Pages from `https:` get them from the engine; URE does the cryptography, and keys that may not be exported stay with URE. Pages from `http:` do without, as everywhere.

**The assistants** in the sidebar are the companies' own sites, in a tab of the engine that is beside the others. URE gives them nothing of the page beside them. Some sites check whether a person is there and refuse browsers like this one. URE does not try to get around that.

**The policy of URE's page** had to allow what pages need in memory: `eval`, and scripts, styles, fonts, media, frames and requests with `blob:` and `data:` addresses. Nothing may be loaded from a server, as before.

**Changed in the parts from elsewhere**
- The epoxy client accepts answers with up to 256 KiB of headers over HTTP/2 (Gemini sends 27 KB; the limit was 16 KB).
- A connection that is given up while it opens takes its handlers off the WebSocket, which called freed memory before.
- Text nodes put into a `<style>` are rewritten; `CSSStyleSheet.replaceSync` with a picture no longer goes on without end, which froze the tab.

**Tested.** `tests/browser/browser.test.mjs`, in both builds, with sites and a wisp server of its own.

**2026-12-26.** Scramjet 2.0.67-alpha.2 became 2.1.0. It no longer exports `BareResponse`, and turns the answers for `blob:` and `data:` addresses into one itself, so the engine hands them over as they are. The three changes above are now in WispX Browser and WispX-Rust too.
