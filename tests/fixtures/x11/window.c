/* An ordinary program for Xlib: it draws, says what the user does, opens a menu and a dialog, and closes when it is asked to. */
#include <X11/Xatom.h>
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <X11/cursorfont.h>
#include <X11/keysym.h>
#include <locale.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int error(Display *d, XErrorEvent *e) { char t[200]; XGetErrorText(d, e->error_code, t, sizeof t); printf("error %s in request %d\n", t, e->request_code); return 0; }
int main(void)
{
    setvbuf(stdout, NULL, _IOLBF, 0);
    setlocale(LC_ALL, "");
    Display *d = XOpenDisplay(NULL);
    if (!d) return puts("no display"), 1;
    XSetErrorHandler(error);
    int s = DefaultScreen(d);
    Window root = RootWindow(d, s), w = XCreateSimpleWindow(d, root, 0, 0, 300, 200, 0, 0, 0xff8000), menu = 0, dialog = 0;
    printf("screen %d depth %d vendor %s\n", DisplayWidth(d, s) > 0, DefaultDepth(d, s), ServerVendor(d));
    XStoreName(d, w, "X window");
    Atom gone = XInternAtom(d, "WM_DELETE_WINDOW", False);
    XSetWMProtocols(d, w, &gone, 1);
    XDefineCursor(d, w, XCreateFontCursor(d, XC_xterm));
    XSelectInput(d, w, ExposureMask | KeyPressMask | KeyReleaseMask | ButtonPressMask | ButtonReleaseMask | StructureNotifyMask | FocusChangeMask);
    XMapWindow(d, w);
    GC gc = XCreateGC(d, w, 0, NULL);
    int width = 300, height = 200;
    for (XEvent e;;) {
        XNextEvent(d, &e);
        switch (e.type) {
        case Expose:
            if (e.xexpose.count || e.xexpose.window != w) break;
            XSetForeground(d, gc, 0x0000ff);
            XFillRectangle(d, w, gc, 10, 10, 50, 40);
            XSetForeground(d, gc, 0x000000);
            XDrawString(d, w, gc, 80, 100, "Hello from Xlib", 15);
            printf("drawn %dx%d\n", width, height);
            break;
        case ConfigureNotify:
            if (e.xconfigure.window == w && (e.xconfigure.width != width || e.xconfigure.height != height)) printf("size %dx%d\n", width = e.xconfigure.width, height = e.xconfigure.height);
            break;
        case FocusIn: puts("focus"); break;
        case FocusOut: puts("blur"); break;
        case ButtonPress: case ButtonRelease:
            printf("button %d %s at %d,%d%s\n", e.xbutton.button, e.type == ButtonPress ? "down" : "up", e.xbutton.x, e.xbutton.y, e.xbutton.window == w ? "" : e.xbutton.window == menu ? " in the menu" : " in the dialog");
            if (e.type == ButtonPress && menu) {
                /* As toolkits do: a press anywhere ends the menu. */
                XUngrabPointer(d, CurrentTime);
                XDestroyWindow(d, menu);
                menu = 0;
                puts("menu closed");
            } else if (e.type == ButtonPress && e.xbutton.button == 3) {
                XSetWindowAttributes a = { .override_redirect = True, .background_pixel = 0x00c000, .event_mask = ButtonPressMask };
                menu = XCreateWindow(d, root, e.xbutton.x_root, e.xbutton.y_root, 120, 80, 0, CopyFromParent, InputOutput, CopyFromParent, CWOverrideRedirect | CWBackPixel | CWEventMask, &a);
                XMapRaised(d, menu);
                printf("menu %d\n", XGrabPointer(d, menu, False, ButtonPressMask, GrabModeAsync, GrabModeAsync, None, None, CurrentTime));
            }
            break;
        case KeyPress: {
            char t[32];
            KeySym k;
            int n = XLookupString(&e.xkey, t, sizeof t - 1, &k, NULL);
            t[n] = 0;
            printf("key %s \"%s\"\n", XKeysymToString(k), n && (unsigned char) *t >= ' ' ? t : "");
            if (k == XK_d) {
                dialog = XCreateSimpleWindow(d, root, 0, 0, 160, 90, 0, 0, 0xffffff);
                XSetTransientForHint(d, dialog, w);
                XStoreName(d, dialog, "Caf\351");
                XSetWMProtocols(d, dialog, &gone, 1);
                XSizeHints h = { .flags = PMinSize | PMaxSize, .min_width = 160, .max_width = 160, .min_height = 90, .max_height = 90 };
                XSetWMNormalHints(d, dialog, &h);
                XMapWindow(d, dialog);
            }
            if (k == XK_r) XResizeWindow(d, w, 340, 220);
            if (k == XK_t) XStoreName(d, w, "Another title");
            break;
        }
        case ClientMessage:
            if ((Atom) e.xclient.data.l[0] != gone) break;
            printf("close %s\n", e.xclient.window == w ? "window" : "dialog");
            if (e.xclient.window == w) return XCloseDisplay(d), 0;
            XDestroyWindow(d, dialog);
        }
    }
}
