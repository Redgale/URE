// A program with pointers of its own: first one of two colours, after a key one with transparency, then none, then a usual one.
#include <X11/Xcursor/Xcursor.h>
#include <X11/Xlib.h>
#include <X11/cursorfont.h>
#include <stdio.h>
int main(void)
{
    setvbuf(stdout, NULL, _IOLBF, 0);
    Display *d = XOpenDisplay(NULL);
    if (!d) return puts("no display"), 1;
    Window w = XCreateSimpleWindow(d, DefaultRootWindow(d), 0, 0, 200, 100, 0, 0, 0xffffff);
    XStoreName(d, w, "Pointers");
    // 16 by 2: the left half is red, the rest blue; the last 4 dots are not there.
    static char dots[] = { (char) 0xff, 0, (char) 0xff, 0 }, there[] = { (char) 0xff, 0x0f, (char) 0xff, 0x0f }, none[4];
    XColor red = { .red = 0xffff }, blue = { .blue = 0xffff };
    Pixmap a = XCreateBitmapFromData(d, w, dots, 16, 2), b = XCreateBitmapFromData(d, w, there, 16, 2), empty = XCreateBitmapFromData(d, w, none, 16, 2);
    XcursorImage *i = XcursorImageCreate(3, 3);
    i->xhot = 2, i->yhot = 1;
    for (int n = 0; n < 9; n++) i->pixels[n] = n < 3 ? 0xff00ff00 : n < 6 ? 0x80800000 : 0;
    Cursor all[] = { XCreatePixmapCursor(d, a, b, &red, &blue, 5, 1), XcursorImageLoadCursor(d, i), XCreatePixmapCursor(d, empty, empty, &red, &blue, 0, 0), XCreateFontCursor(d, XC_hand2) };
    XDefineCursor(d, w, all[0]);
    XSelectInput(d, w, ExposureMask | KeyPressMask | EnterWindowMask);
    XMapWindow(d, w);
    for (XEvent e;;) {
        XNextEvent(d, &e);
        if (e.type == Expose) puts("drawn");
        static int now;
        if (e.type == KeyPress) { XDefineCursor(d, w, all[++now & 3]); XFlush(d); printf("pointer %d\n", now & 3); }
    }
}
