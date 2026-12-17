# ADR 0006: Optional software comes as `.urepkg` files

Status: accepted, 2026-12-16.

**Problem.** A C++ toolchain is 110 MB, 29 MB compressed. Embedding it would make everybody load it each time URE opens, and Python, Java and others follow. URE itself has to stay one HTML file, and the page may not use the network.

**Update, 2026-12-16.** Clang, make and JavaScript have moved into the HTML file (ADR 0015). The format and `pkg` are unchanged.

**Decision.** Toolchains are separate, optional files. `cargo xtask packages` makes them in `dist/`. The user drops one into Files and double-clicks it, or runs `pkg install FILE`. It ends up in the URE folder and is needed only once.

- A `.urepkg` is a ZIP file: `manifest.json` (format, name, version, licence, SHA-256 of each file) and the files below `files/`. The format lives in `crates/pkg`, which the build tool, the desktop and the `pkg` command share.
- Packages may only add files below `/usr`, `/opt` and `/apps`. Nothing in them runs during installation.
- `pkg` checks the whole package before it writes anything, refuses to overwrite files of the user or of other packages, and records what it did in `/var/packages/NAME.json`. An interrupted installation is marked as such and can be repeated or removed.
- Files the user changed survive removal, and are kept as `FILE.yours` on an upgrade.

**Not solved.** Packages are not signed: the hashes detect damage, not a malicious author, and the dialog says so. There are no dependencies between packages, no repository and no updates over the network. Programs from packages get the permissions of whoever starts them.

**Alternatives.** Embedding (too large for what most sessions use); a second HTML file that contains toolchains (two systems to keep apart); downloading on demand (forbidden by the page's security policy for now, and registries need a decision about cross-origin access first).
