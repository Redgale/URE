# ADR 0024: Programs ask the desktop to choose files

Status: accepted, 2026-12-20.

**Problem.** Programs ask the user for a file to open, a name to save under, or a folder:
- JavaFX's `FileChooser` and `DirectoryChooser`;
- AWT's `FileDialog`;
- the dialogs of GTK and Qt programs.

On Linux, the toolkit draws its own dialog, or asks the desktop through xdg-desktop-portal's `FileChooser`. URE had neither: JavaFX and AWT refused, and a C program had no way to ask. BlueJ opens and saves projects with JavaFX's choosers.

**Decision.**

- The kernel call `Choose` asks the desktop and waits for the user's answer:
  - the kind: a file to open (`URE_CHOOSE_OPEN`, with `URE_CHOOSE_MANY` for several), a name to save under (`URE_CHOOSE_SAVE`), or a folder (`URE_CHOOSE_FOLDER`);
  - a title;
  - the folder to start in;
  - a suggested name;
  - filters, each a name and patterns such as `*.java`;
  - the window it belongs to, if any.

  It returns the chosen paths, or none when the user cancels.
- The desktop shows its own file manager for this (ADR 0014's Files), as an owned window of the program's window, so it stays above it. At the bottom it has:
  - the name, which is editable when saving;
  - the filters, if there are any, which limit the files shown;
  - Cancel, and Open, Save or Choose.

  Double-clicking a file chooses it. Saving over an existing file asks first, as GTK's and Windows' choosers do. This is the portal's way: one chooser for every program, which looks like the rest of URE.
- Choosing does not grant anything. Programs already reach the files that their process may reach; a path outside them fails as before. A chooser opened for a program shows the whole system, as the file manager does.
- C has `ure_choose` in `ure.h`. The paths come back as one text, each path followed by a zero byte. Rust has `ure_sys::choose`.
- Glass for URE implements `FileChooser` and `DirectoryChooser` with it. The call waits on a thread of its own while the JavaFX thread runs a nested event loop, as on other platforms, so the program goes on drawing and animating. The filter JavaFX chose at the start comes first, and the result names it. `UreToolkit` implements AWT's `FileDialog` the way macOS's toolkit does: the call waits on a thread of its own, and `show()` returns when it has the answer.
- A thread that waits for the user gives its turn to the program's other threads (ADR 0018).

**Limits.**
- A chooser closes with the window it belongs to, and answers nothing then. A program that ends while its chooser without an owner is open leaves the chooser open: choosing in it does nothing.
- URE does not say which filter the user ended with: JavaFX's result names the one chosen at the start. AWT's `FilenameFilter` is a Java test, which the chooser cannot apply: it shows every file.
- The chooser cannot show previews, and programs cannot add their own controls to it, as Swing's `JFileChooser` accessories do (`JFileChooser` is drawn by Swing and is unaffected).

**Alternatives.**
- Each toolkit draws its own chooser, as GTK does without a portal. JavaFX has none of its own, and AWT's `FileDialog` has none on Linux without GTK. C programs would still have nothing.
- A chooser in the page's own `<input type=file>`. It shows the computer's files, not URE's.
