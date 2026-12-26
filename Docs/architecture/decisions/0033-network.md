# ADR 0033: A network for programs, through a wisp server

**Status:** accepted 2026-12-21

## Problem

A page cannot open TCP or UDP sockets, and `fetch` reaches only servers that allow it. So `pip`, Maven, `git` or any program that opens a connection found nobody outside URE, and package managers could install only from files.

## Decision

URE's kernel carries the connections of programs through one WebSocket to a [wisp](https://github.com/MercuryWorkshop/wisp-protocol) server, which opens the real sockets. Programs notice nothing: `connect()`, `send()` and `recv()` work on addresses, as on Linux, for every language, since all of them use the kernel's sockets.

- **Protocols.** WispX (version 3, by URE's user), wisp 2 and wisp 1. URE offers WispX. A server that refuses the offer is asked again without it, as some close the connection instead of ignoring what they do not know.
- **Own client.** `crates/wisp` is written from the protocols' descriptions. It only turns bytes into events and back, so it is tested without a browser. The existing browser clients are under the AGPL, and URE is under MIT or Apache-2.0; none of their code is here.
- **Encryption stays in the programs.** The wisp server sees where a program connects and carries its bytes. With TLS, which programs do themselves, it cannot read them. Without TLS it can.
- **Names.** Programs ask a DNS server (`/etc/resolv.conf`) by UDP through the same connection, as on Linux.
- **Answers to datagrams** stay in some wisp 1 servers, `wss://anura.pro/` among them, until the next message comes (measured 2026-12-22). So for seconds after a datagram, URE sends such servers messages without effect.
- **The server** is `wss://anura.pro/` until the user chooses another in Settings or turns the network off. This default was chosen by URE's user. The connection is opened when a program first needs it, never at the start.
- **A server's secret** (2026-12-26). A server can admit only those who know the last part of its path (`prefix` of WispX-Rust's epoxy-server). Settings has a field of its own for it, and `/etc/wisp.conf` a line `secret …` below the address; URE puts the two together when it connects. Choosing a server on another host empties the field, so that no server hears the secret of another. Programs that may see all files can read it there, as they could when it was part of the address, which still works.
- **What stays inside.** `127.0.0.0/8`, `::1` and Unix sockets never leave URE. Between programs they behave as on Linux: `127.0.0.1` and `::1` can have the same port, a socket for IPv6 sees an IPv4 address as `::ffff:127.0.0.1`, and a connection closed with `SO_LINGER` 0 or with unread data ends with `ECONNRESET` (`tests/fixtures/linux/refusals.c`). Any program may listen at ports below 1024. There is no IPv6 to the outside (`ENETUNREACH`), and nobody outside can connect to a program that listens: wisp has no such thing.

## What this gives up

- Wisp 1 does not say whether a connection was opened. `connect()` then succeeds at once, and a refusal shows at the first `read`, as `ECONNREFUSED`. Wisp 2 servers with the confirmation extension are waited for.
- Wisp 1 and 2 have no half-close and no way to slow down the server: what arrives is kept until the program reads it. WispX has both.
- URE is no longer without any server once a program uses the network. Everything else still is: with the network off, or without a connection, URE works as before.
- No raw sockets, so no `ping`.

## Policy of the page

The content security policy forbade every connection. It now allows WebSockets that are encrypted, and unencrypted ones to this computer (`localhost`, `127.0.0.1`), for a server of one's own. Only the kernel's worker opens them.
