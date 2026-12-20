# ADR 0023: Windows that programs place: popups, owned windows, positions, transparency, pointer shapes

Status: accepted, 2026-12-20.

**Problem.** Toolkits open more than main windows. Menus, drop-down lists, tooltips and the lists of combo boxes are windows without a frame that the program puts next to something it drew, often reaching past the edge of its window. Dialogs belong to a window and stay above it. Programs move and resize their windows, change the pointer's shape, draw shadows that need see-through pixels, and close a menu when the user clicks somewhere else. URE windows (ADR 0008) could do none of this: URE chose every place and size, and every window had a frame and a taskbar button.

**Decision.**

- `window_create` opens a window like `window_open`, with three more things:
  - an owner: another window of the same process;
  - flags:
    - `URE_POPUP`: no frame, no taskbar button, and never the keyboard, which stays with the window that had it. It must have an owner, stays above it, and moves with it.
    - `URE_TRANSPARENT`: the picture's alpha counts. Its pixels are then straight (not premultiplied) RGBA, as in PNG.
    - `URE_PLACED`: the window opens at a given position.

  A window with an owner and without `URE_POPUP` is an owned window, such as a dialog. It has a frame, but no taskbar button. It stays above its owner, and without `URE_PLACED` it opens centred over it. Closing a window closes the windows it owns on the screen. Their descriptors stay valid until the program closes them.
- Positions are the desktop's units. They are measured from the top left of the desktop's area, to the top left of a window's inside, for all windows. A popup's position stays the same relative to its owner's inside when the owner moves.
- `window_set(fd, what, a, b)` changes a window after it opened:
  - `URE_SET_POSITION` x, y;
  - `URE_SET_SIZE` width, height;
  - `URE_SET_RESIZABLE` on: whether the user can resize it;
  - `URE_SET_GRAB` on (below).

  A position or size that does not fit is clamped as for the user's own moves. The `URE_MOVE` and `URE_RESIZE` events then say what it became. URE does not clamp popups: the program knows the desktop's size and keeps them on it.
- `window_cursor(fd, name)` sets the pointer's shape over the window to a CSS cursor keyword, such as `text`, `pointer`, `crosshair`, `wait`, `ew-resize` or `none`. Other names are `EINVAL`.
- New events:
  - `URE_MOVE`:
    - `x`, `y`: where the inside now is;
    - `width`, `height`: the desktop's size;
    - `dx`, `dy`: the frame's width at the left and at the top. It is `dx` wide on the right and at the bottom.

    It comes after the first `URE_RESIZE`, and whenever the window moves or the desktop changes size.
  - `URE_OUTSIDE`: the grab ended. A grabbed window gets it once when the user presses a pointer button somewhere other than its inside and its popups' insides, including its own frame and other programs. The grab then ends. This is what toolkits do with a pointer grab on X11, and what Wayland's popup grab does, without taking the pointer from other programs.
- Modality stays with the program. Java and JavaFX block their own windows while a modal dialog is open, as they do on Linux. An owned window only adds that the dialog stays above the window it belongs to.
- Rust has the same in `ure_sys::window::Options`, `Window::set` and `Window::cursor`. The kernel only checks the requests and passes them on to the desktop, which places the windows.

**Limits.**
- Pointer shapes are CSS's keywords; a program's own images for the pointer are not yet possible.
- A main window always has URE's frame; there are no windows without a frame other than popups.
- The program cannot minimize or maximize its windows. It also cannot set the order of its main windows, or take the keyboard from another program.
- Popups get no keys. A toolkit that wants keys in a menu reads them from the window that has the keyboard, as JavaFX, Swing and GTK do.
- URE gives framed windows a smallest size; a program that asks for less gets more and hears it as a resize. A window that a program places is kept whole on the desktop where it fits, so it may not be exactly where the program asked: the program hears where it is.
- A transparent window with a frame shows the frame's background where its pixels are clear.

**Alternatives.**
- Positions relative to the owner, as in Wayland, where programs never learn where they are. Java and JavaFX compute in screen positions and would have to guess the screen. Relative positions can be computed from these.
- A grab that sends all pointer events to the grabbing program, as X11's does. It would take the desktop from the user while a program is stuck with a menu open.
- Popups drawn by the desktop from a description (as menus in some web toolkits are). Every toolkit draws its own, and that is what makes them look like the rest of the program.
