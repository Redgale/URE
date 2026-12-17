# 0014 — The desktop is a folder, and shortcuts are files

**Status.** Accepted, 2026-12-16.

**Context.** The first desktop had six fixed buttons, and Files was closer to a file picker. People expect to drop files on a desktop, to place their own programs there, and to right-click anything.

**Decision.**
- The desktop shows `/home/user/Desktop`. Everything on it is a file or folder that programs can see too. Only the places of the icons are kept in the settings.
- Shortcuts are `.desktop` files as freedesktop.org describes them. The programs menu reads them from `/system/share/applications`, `/usr/share/applications` and `~/.local/share/applications`; a file in a later folder replaces one with the same name in an earlier one. What is built in is started by `Exec=ure-app:NAME`.
- The desktop and Files share one view of items (`view.rs`), one menu (`filemenu.rs`) and one set of operations (`ops.rs`). Logic that needs no browser is in `crates/shelf` and has native tests.
- Deleting moves to `~/.local/share/Trash`, laid out as freedesktop.org describes. Shift+Delete deletes for good, after a question.
- Programs in the trash, in archives and from the computer are only files until someone starts them. A `.desktop` file from elsewhere runs with the same grants as a command typed into the terminal: the user's folder, no system files.

**Consequences.** Shortcuts survive being copied, zipped, or carried to a Linux desktop, though a command for a native program fails here with the reason. Moving a folder to the trash moves file by file, because browsers cannot move folders.

**Files that Chrome will not move.** For file types it finds dangerous (`.py`, `.sh`, `.desktop`, `.jar` and more) Chrome's `move()` wants to ask the user and may never answer. URE moves only endings from a list that has been tried (`storage.rs`, checked by `shell.test.mjs`); others are copied, then removed. Names ending in `.lnk`, `.url`, `.scf` or `.local` are refused by Chrome in any case.

**Alternatives.** Keeping shortcuts in the settings (programs could not see or make them); a format of our own (nothing gained).
