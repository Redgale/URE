/* Copies and pastes as X's programs do (ICCCM 2). Arguments: copy TEXT; large N (N bytes, given in pieces); latin (only as STRING); paste. Each has a window:
   copying stays until another program copies, and pasting says what is there at the start and at each Ctrl+V. */
#include <X11/Xatom.h>
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <X11/keysym.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(int argc, char **argv)
{
    setvbuf(stdout, NULL, _IOLBF, 0);
    Display *d = XOpenDisplay(NULL);
    if (!d || argc < 2) return 1;
    Atom clipboard = XInternAtom(d, "CLIPBOARD", False), utf8 = XInternAtom(d, "UTF8_STRING", False), incr = XInternAtom(d, "INCR", False), targets = XInternAtom(d, "TARGETS", False), mine = XInternAtom(d, "MINE", False), gone = XInternAtom(d, "WM_DELETE_WINDOW", False);
    Window w = XCreateSimpleWindow(d, DefaultRootWindow(d), 0, 0, 200, 80, 0, 0, 0xffffff);
    int paste = !strcmp(argv[1], "paste"), large = !strcmp(argv[1], "large"), latin = !strcmp(argv[1], "latin");
    size_t size = large ? atoi(argv[2]) : 0, at = 0;
    char *text = large ? malloc(size) : latin ? "Caf\351" : argc > 2 ? argv[2] : "";
    for (size_t i = 0; large && i < size; i++) text[i] = "abcdefg\n"[i % 8];
    if (!large) size = strlen(text);
    XStoreName(d, w, argv[1]);
    XSetWMProtocols(d, w, &gone, 1);
    XSelectInput(d, w, KeyPressMask | FocusChangeMask);
    XMapWindow(d, w);
    if (paste) XConvertSelection(d, clipboard, targets, mine, w, CurrentTime);
    else XSetSelectionOwner(d, clipboard, w, CurrentTime), printf("owner %d\n", XGetSelectionOwner(d, clipboard) == w);
    Window to = 0;
    Atom where = 0;
    for (XEvent e;;) {
        XNextEvent(d, &e);
        if (e.type == ClientMessage && (Atom) e.xclient.data.l[0] == gone) return puts("closed"), 0;
        if (e.type == FocusIn) puts("focus");
        if (e.type == KeyPress && paste && XLookupKeysym(&e.xkey, 0) == XK_v && e.xkey.state & ControlMask) XConvertSelection(d, clipboard, utf8, mine, w, e.xkey.time);
        if (e.type == SelectionClear) puts("lost");
        if (e.type == SelectionNotify) {
            Atom type; int format; unsigned long n, rest; unsigned char *p = NULL;
            if (!e.xselection.property) { puts("nothing"); continue; }
            XGetWindowProperty(d, w, mine, 0, 1 << 20, True, AnyPropertyType, &type, &format, &n, &rest, &p);
            if (type == XA_ATOM) { int has = 0; for (unsigned long i = 0; i < n; i++) has += ((Atom *) p)[i] == utf8 || ((Atom *) p)[i] == XA_STRING; printf("targets %d\n", has); XConvertSelection(d, clipboard, utf8, mine, w, CurrentTime); }
            else printf("pasted %lu \"%.40s\"\n", n, p);
            XFree(p);
        }
        if (e.type == SelectionRequest) {
            XSelectionRequestEvent *r = &e.xselectionrequest;
            XSelectionEvent a = { .type = SelectionNotify, .requestor = r->requestor, .selection = r->selection, .target = r->target, .time = r->time };
            if (large && r->target == utf8) {
                long n = size;
                to = r->requestor, where = a.property = r->property, at = 0;
                XSelectInput(d, to, PropertyChangeMask);
                XChangeProperty(d, to, where, incr, 32, PropModeReplace, (unsigned char *) &n, 1);
            } else if (r->target == (latin ? XA_STRING : utf8)) XChangeProperty(d, r->requestor, a.property = r->property, r->target, 8, PropModeReplace, (unsigned char *) text, size);
            XSendEvent(d, r->requestor, False, 0, (XEvent *) &a);
        }
        if (e.type == PropertyNotify && e.xproperty.window == to && e.xproperty.atom == where && e.xproperty.state == PropertyDelete) {
            size_t n = size - at < 65536 ? size - at : 65536;
            XChangeProperty(d, to, where, utf8, 8, PropModeReplace, (unsigned char *) text + at, n);
            if (!n) XSelectInput(d, to, 0), to = 0, puts("given");
            at += n;
        }
    }
}
