# A desktop that feels like an operating system, and Bash

**Asked for (2026-12-16):** dropping files from the computer onto the desktop and into folders; right-click menus; Files
remodelled after Dolphin instead of looking like a file picker; desktop shortcuts that open on double-click; a properties
window like Windows has (icon, file ending and so on); C/C++, JavaScript and make inside the HTML file; shortcuts on the
desktop from the programs menu; something like `.desktop` files, also for the user's own programs; all of Bash, so that
shell scripts run normally. And: use whatever is most efficient, Rust or not.

## Decisions
1. **The desktop is the folder `/home/user/Desktop`.** Its icons are the files in it, so every program can put things there.
   Positions live in `desktop.json`.
2. **Shortcuts are freedesktop.org `.desktop` files.** Programs of the menu come from `/system/share/applications`,
   `/usr/share/applications` and `~/.local/share/applications`. Built-in apps use `Exec=ure-app:NAME`.
3. **Logic without a browser in it goes into `crates/shelf`** and is tested natively: `.desktop` files, file types and what
   opens them, names for copies, sorting, the icon grid, the trash.
4. **Deleting moves to the trash** (`~/.local/share/Trash`, freedesktop.org layout). Shift+Delete deletes at once.
5. **Built-in packages are ordinary packages** that the installer puts in place, recorded in `/var/packages`, so `pkg list`
   and `pkg check` know them. The HTML file holds them xz-compressed and unpacks them only when the folder needs them.
6. **Bash is GNU Bash**, compiled to WebAssembly. `fork` is done with Binaryen's Asyncify: the program saves its stack in its
   own memory, and the kernel starts a second worker from a copy. `exec` replaces the program and keeps its number. The small
   Rust shell stays as `/bin/sh`, as dash is on Debian: it starts programs without copying itself.
7. **Rust stays for the desktop** unless measurements in step 1 say otherwise.

## Steps
- [x] 1. Measure Rust/WASM against JavaScript for building lists of elements; ADR.
- [x] 2. `crates/shelf` with native tests.
- [x] 3. Context menus; the desktop as a folder: icons, double-click, selection, arranging, keyboard.
- [x] 4. Files after Dolphin: places, breadcrumbs, icon and detail views, several selected, tabs of history, filter, status
        bar, copy/cut/paste, trash, menus.
- [x] 5. Dragging: from the computer (files and folders), between windows and the desktop, onto folders and programs.
- [x] 6. Properties window; making and editing shortcuts; choosing what opens a file type; icons.
- [x] 7. Programs menu from `.desktop` files, with search and "Add to desktop". Image viewer.
- [ ] 8. Clang, make and js in the HTML file.
- [ ] 9. Kernel: `fork`, `exec`, inherited descriptors, process groups, signals with handlers.
- [ ] 10. Bash as a program and as the terminal's shell; its own test suite as the yardstick.
- [ ] 11. Text tools that scripts need: grep, sed, awk, find, xargs, tar, gzip, diff, patch.
- [ ] 12. Whole suite, documentation, notices.
