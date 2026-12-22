# ADR 0004: Upstream tools are pinned, built reproducibly, and installed into the root

Status: accepted, 2026-12-15.

- Commands come from upstream where a WASM build exists. First: **uutils coreutils 0.9.0** (MIT), built by `cargo xtask build` from the pinned crates.io release with its own lock file; 7.9 MB, 3.0 MB gzipped. It provides 74 commands, listed in `tools/coreutils-applets.txt`.
- The system image is embedded in the HTML file. Its files are copied into `/system` of the user's root, so the folder stays portable. Their hashes are recorded in `/.ure/install.json`.
- Multi-call binaries are exposed with small `#!ure-applet` files, because the folder could not hold symlinks (URE keeps them itself since [ADR 0037](0037-symbolic-links.md)).
- Licences ship in `/system/share/licenses/THIRD_PARTY.txt`, collected from every linked crate at build time, and are summarised in `THIRD_PARTY_NOTICES.md`.
- Toolchains are too large to embed and come as packages (ADR 0006 and 0007).
