/* The X server's side of URE's desktop (ADR 0044): every top-level window of X is a window of URE.
   As in Xwayland, Composite gives each of them a picture of its own, and what was drawn is shown from there. No window manager
   runs next to it, so this also does what programs expect of one: titles, closing, dialogs, the keyboard's focus. */
#include <dix-config.h>
#include <fcntl.h>
#include <poll.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <X11/X.h>
#include <X11/Xatom.h>
#include <X11/Xproto.h>
#include <X11/keysym.h>
#include "compint.h"
#include "cursorstr.h"
#include "damage.h"
#include "dixevents.h"
#include "exevents.h"
#include "exglobals.h"
#include "extinit.h"
#include "fb.h"
#include "globals.h"
#include "inpututils.h"
#include "inputstr.h"
#include "mi.h"
#include "mipointer.h"
#include "mipointrst.h"
#include "micmap.h"
#include "propertyst.h"
#include "randrstr.h"
#include "scrnintstr.h"
#include "selection.h"
#include "servermd.h"
#include "windowstr.h"
#include "xkbsrv.h"
#include "xserver-properties.h"
#include "ure.h"

/* Xlib's names (Xutil.h, whose types are at odds with the server's). */
enum { USPosition = 1, PPosition = 4, PMinSize = 16, PMaxSize = 32, InputHint = 1, NormalState = 1 };

typedef struct Frame {
    struct Frame *next;
    WindowPtr win;
    DamagePtr damage;
    int fd;
    /* What URE knows: the size and place of the picture, which includes X's border. */
    int x, y, w, h;
    int left, top;           /* its frame */
    Bool popup, asked, grabs, watched, bare, full, maximized;
    int before[4];           /* its place and size before it filled the screen */
    uint8_t *rgba;           /* the last picture shown */
    int pw, ph;
    struct Frame *owner;
    /* The pointer that the window shows: a name, or the number of a picture. */
    Bool shaped;
    const char *cursor;
    CARD32 picture;
} Frame;

static Frame *frames, *active, *entered;
static ScreenPtr screen;
static int width = 1280, height = 720, dpi = 96;
static DeviceIntPtr pointer, keyboard;
static WindowPtr check;     /* tells programs that there is a window manager */
static int from_ure;        /* a change that URE asked for, and need not hear of */
static Bool pressed_keys[256];
static RealizeWindowProcPtr realize;
static UnrealizeWindowProcPtr unrealize;
static CloseScreenProcPtr close_screen;
static CreateScreenResourcesProcPtr create_resources;

enum { UTF8_STRING, WM_PROTOCOLS, WM_DELETE_WINDOW, WM_TAKE_FOCUS, WM_STATE, NET_WM_NAME, NET_SUPPORTED, NET_SUPPORTING_WM_CHECK,
       NET_ACTIVE_WINDOW, NET_CLOSE_WINDOW, NET_WM_STATE, NET_WM_STATE_FULLSCREEN, NET_WM_STATE_FOCUSED, NET_FRAME_EXTENTS,
       NET_REQUEST_FRAME_EXTENTS, NET_WM_WINDOW_TYPE, NET_CLIENT_LIST, NET_WORKAREA, NET_NUMBER_OF_DESKTOPS, NET_CURRENT_DESKTOP,
       NET_DESKTOP_GEOMETRY, NET_WM_STATE_MAXIMIZED_VERT, NET_WM_STATE_MAXIMIZED_HORZ, NET_WM_MOVERESIZE,
       CLIPBOARD, URE_CLIPBOARD, INCR, TARGETS, TIMESTAMP, TEXT, PLAIN, PLAIN_UTF8, MOTIF_HINTS, WM_CHANGE_STATE, ATOMS };
static const char *const names[ATOMS] = { "UTF8_STRING", "WM_PROTOCOLS", "WM_DELETE_WINDOW", "WM_TAKE_FOCUS", "WM_STATE", "_NET_WM_NAME",
    "_NET_SUPPORTED", "_NET_SUPPORTING_WM_CHECK", "_NET_ACTIVE_WINDOW", "_NET_CLOSE_WINDOW", "_NET_WM_STATE", "_NET_WM_STATE_FULLSCREEN",
    "_NET_WM_STATE_FOCUSED", "_NET_FRAME_EXTENTS", "_NET_REQUEST_FRAME_EXTENTS", "_NET_WM_WINDOW_TYPE", "_NET_CLIENT_LIST",
    "_NET_WORKAREA", "_NET_NUMBER_OF_DESKTOPS", "_NET_CURRENT_DESKTOP", "_NET_DESKTOP_GEOMETRY",
    "_NET_WM_STATE_MAXIMIZED_VERT", "_NET_WM_STATE_MAXIMIZED_HORZ", "_NET_WM_MOVERESIZE",
    "CLIPBOARD", "_URE_CLIPBOARD", "INCR", "TARGETS", "TIMESTAMP", "TEXT", "text/plain", "text/plain;charset=utf-8",
    "_MOTIF_WM_HINTS", "WM_CHANGE_STATE" };
static Atom atoms[ATOMS];

static void hear(int fd, int ready, void *data);

/* ---- Properties ---- */
static PropertyPtr property(WindowPtr w, Atom a, int format)
{
    PropertyPtr p;
    return dixLookupProperty(&p, w, a, serverClient, DixReadAccess) == Success && p->format == format ? p : NULL;
}
static void set32(WindowPtr w, int name, Atom type, int n, const CARD32 *v)
{
    dixChangeWindowProperty(serverClient, w, atoms[name], type, 32, PropModeReplace, n, v, TRUE);
}
static Bool speaks(WindowPtr w, int protocol)
{
    PropertyPtr p = property(w, atoms[WM_PROTOCOLS], 32);
    for (unsigned i = 0; p && i < p->size; i++) if (((CARD32 *) p->data)[i] == atoms[protocol]) return TRUE;
    return FALSE;
}
static void tell(WindowPtr w, int protocol)
{
    xEvent e = { .u.u.type = ClientMessage, .u.u.detail = 32 };
    e.u.clientMessage.window = w->drawable.id;
    e.u.clientMessage.u.l.type = atoms[WM_PROTOCOLS];
    e.u.clientMessage.u.l.longs0 = atoms[protocol];
    e.u.clientMessage.u.l.longs1 = currentTime.milliseconds;
    e.u.u.type |= 0x80;
    WriteEventsToClient(wClient(w), 1, &e);
}

/* ---- Windows ---- */
static Frame *frame_of(WindowPtr w)
{
    while (w && w->parent && w->parent->parent) w = w->parent;
    for (Frame *f = frames; f; f = f->next) if (f->win == w) return f;
    return NULL;
}
static void title(Frame *f)
{
    PropertyPtr p = property(f->win, atoms[NET_WM_NAME], 8);
    char text[1024];
    unsigned n = 0;
    if (p) {
        n = min(p->size, sizeof text);
        memcpy(text, p->data, n);
    } else if ((p = property(f->win, XA_WM_NAME, 8))) {
        /* Latin-1, unless it says that it is something else. */
        for (unsigned i = 0; i < p->size && n + 2 < sizeof text; i++) {
            unsigned char c = ((unsigned char *) p->data)[i];
            if (c < 0x80 || p->type == atoms[UTF8_STRING]) text[n++] = c;
            else text[n++] = 0xc0 | c >> 6, text[n++] = 0x80 | (c & 0x3f);
        }
    }
    ure_window_title_n(f->fd, text, n);
}
static void hints(Frame *f)
{
    PropertyPtr p = property(f->win, XA_WM_NORMAL_HINTS, 32);
    CARD32 *v = p ? p->data : NULL;
    Bool fixed = p && p->size >= 9 && (v[0] & (PMinSize | PMaxSize)) == (PMinSize | PMaxSize) && v[5] == v[7] && v[6] == v[8];
    ure_window_set(f->fd, URE_SET_RESIZABLE, !fixed, 0);
}
/* Whether the program draws its own title bar. */
static void decorations(Frame *f)
{
    PropertyPtr p = property(f->win, atoms[MOTIF_HINTS], 32);
    CARD32 *v = p ? p->data : NULL;
    Bool bare = p && p->size >= 3 && v[0] & 2 && !v[2];
    if (bare != f->bare) ure_window_set(f->fd, URE_SET_BARE, f->bare = bare, 0);
}
static void state(Frame *f)
{
    CARD32 all[3], n = 0;
    if (f->full) all[n++] = atoms[NET_WM_STATE_FULLSCREEN];
    if (f->maximized) all[n++] = atoms[NET_WM_STATE_MAXIMIZED_VERT], all[n++] = atoms[NET_WM_STATE_MAXIMIZED_HORZ];
    set32(f->win, NET_WM_STATE, XA_ATOM, n, all);
}
/* The user can fill the desktop with a window too. URE tells only its size. */
static void look_at_size(Frame *f)
{
    Bool most = !f->popup && f->w >= width - 2 * f->left && f->h >= height - f->top - 2 * f->left;
    if (most == f->maximized) return;
    f->maximized = most;
    state(f);
}
static Bool placed(WindowPtr w)
{
    PropertyPtr p = property(w, XA_WM_NORMAL_HINTS, 32);
    int border = wBorderWidth(w);
    return p && p->size && ((CARD32 *) p->data)[0] & (USPosition | PPosition) && (w->drawable.x - border || w->drawable.y - border);
}
static Frame *owner_of(WindowPtr w, Bool popup)
{
    PropertyPtr p = property(w, XA_WM_TRANSIENT_FOR, 32);
    WindowPtr other;
    Frame *f = NULL;
    if (p && p->size && dixLookupWindow(&other, *(CARD32 *) p->data, serverClient, DixGetAttrAccess) == Success && other->parent) f = frame_of(other);
    if (f && f->win == w) f = NULL;
    if (!popup) return f;
    if (!f) f = entered && wClient(entered->win) == wClient(w) ? entered : active;
    if (!f) for (f = frames; f && f->popup; f = f->next) {}
    return f;
}
static void list(void)
{
    CARD32 ids[256], n = 0;
    for (Frame *f = frames; f && n < 256; f = f->next) if (!f->popup) ids[n++] = f->win->drawable.id;
    set32(screen->root, NET_CLIENT_LIST, XA_WINDOW, n, ids);
}
static void damaged(DamagePtr d, RegionPtr r, void *data) { }
static void destroyed(DamagePtr d, void *data) { ((Frame *) data)->damage = NULL; }

static void open_frame(WindowPtr w)
{
    int border = wBorderWidth(w);
    Frame *f = calloc(1, sizeof *f);
    if (!f) return;
    f->win = w;
    f->x = w->drawable.x - border, f->y = w->drawable.y - border;
    f->w = w->drawable.width + 2 * border, f->h = w->drawable.height + 2 * border;
    f->popup = w->overrideRedirect;
    f->owner = owner_of(w, f->popup);
    /* Without a window that it could belong to, it is one like any other. */
    if (!f->owner) f->popup = FALSE;
    f->damage = DamageCreate(damaged, destroyed, DamageReportNonEmpty, FALSE, screen, f);
    f->fd = ure_window_create_n("", 0, f->w, f->h, f->owner ? f->owner->fd : -1, (f->popup ? URE_POPUP : 0) | (f->popup || w->overrideRedirect || placed(w) ? URE_PLACED : 0), f->x, f->y);
    if (f->fd < 0 || !f->damage) {
        ErrorF("URE opens no window of %d by %d: %s\n", f->w, f->h, strerror(-f->fd));
        if (f->damage) DamageDestroy(f->damage);
        if (f->fd >= 0) close(f->fd);
        free(f);
        return;
    }
    DamageRegister(&w->drawable, f->damage);
    DamageSetReportAfterOp(f->damage, TRUE);
    compRedirectWindow(serverClient, w, CompositeRedirectManual);
    f->next = frames;
    frames = f;
    SetNotifyFd(f->fd, hear, X_NOTIFY_READ, f);
    if (!f->popup) {
        title(f);
        hints(f);
        decorations(f);
        set32(w, WM_STATE, atoms[WM_STATE], 2, (CARD32[]) { NormalState, None });
        list();
    }
}
static void close_frame(Frame *f)
{
    Frame **at = &frames;
    while (*at != f) at = &(*at)->next;
    *at = f->next;
    for (Frame *o = frames; o; o = o->next) if (o->owner == f) o->owner = NULL;
    if (active == f) active = NULL;
    if (entered == f) entered = NULL;
    RemoveNotifyFd(f->fd);
    close(f->fd);
    /* Its pixmap is gone already. The server is about to work out what is seen where, and must not start on that twice. */
    Bool viewable = f->win->viewable;
    f->win->viewable = FALSE;
    compUnredirectWindow(serverClient, f->win, CompositeRedirectManual);
    f->win->viewable = viewable;
    if (f->damage) DamageDestroy(f->damage);
    if (!f->popup) {
        DeleteProperty(serverClient, f->win, atoms[WM_STATE]);
        list();
    }
    free(f->rgba);
    free(f);
}
static Bool realize_window(WindowPtr w)
{
    screen->RealizeWindow = realize;
    Bool ok = screen->RealizeWindow(w);
    realize = screen->RealizeWindow;
    screen->RealizeWindow = realize_window;
    if (!w->parent) {
        /* Nothing is drawn on the root: it is the desktop. */
        RegionReset(&w->winSize, &(BoxRec) { 0, 0, width, height });
        RegionNull(&w->clipList);
        RegionNull(&w->borderClip);
    }
    else if (w == GetCompScreen(screen)->pOverlayWin) w->mapped = FALSE;
    else if (ok && w->parent == screen->root && w->drawable.class == InputOutput) open_frame(w);
    return ok;
}
static Bool unrealize_window(WindowPtr w)
{
    screen->UnrealizeWindow = unrealize;
    Bool ok = screen->UnrealizeWindow(w);
    unrealize = screen->UnrealizeWindow;
    screen->UnrealizeWindow = unrealize_window;
    for (Frame *f = frames; f; f = f->next) if (f->win == w) { close_frame(f); break; }
    return ok;
}

/* Programs change sizes and places often, and in several steps. URE hears of the outcome. */
static void follow(Frame *f)
{
    int border = wBorderWidth(f->win), x = f->win->drawable.x - border, y = f->win->drawable.y - border;
    int w = f->win->drawable.width + 2 * border, h = f->win->drawable.height + 2 * border;
    if (w != f->w || h != f->h) ure_window_set(f->fd, URE_SET_SIZE, f->w = w, f->h = h);
    if (x != f->x || y != f->y) ure_window_set(f->fd, URE_SET_POSITION, f->x = x, f->y = y);
}
/* X has blue in the lowest byte, URE red. The highest means nothing in a window. */
static void show(Frame *f)
{
    PixmapPtr p = screen->GetWindowPixmap(f->win);
    int border = wBorderWidth(f->win);
    RegionRec r;
    if (p->drawable.bitsPerPixel != 32 || !f->w || !f->h) return;
    RegionNull(&r);
    RegionCopy(&r, DamageRegion(f->damage));
    RegionTranslate(&r, border, border);
    if (f->pw != f->w || f->ph != f->h) {
        free(f->rgba);
        f->pw = f->w, f->ph = f->h;
        f->rgba = malloc((size_t) f->w * f->h * 4);
        RegionReset(&r, &(BoxRec) { 0, 0, f->w, f->h });
    }
    RegionRec all;
    RegionInit(&all, &(BoxRec) { 0, 0, min(f->w, p->drawable.width), min(f->h, p->drawable.height) }, 1);
    RegionIntersect(&r, &r, &all);
    RegionUninit(&all);
    if (!f->rgba) { f->pw = 0; RegionUninit(&r); return; }
    BoxPtr b = RegionRects(&r);
    for (int n = RegionNumRects(&r); n--; b++)
        for (int y = b->y1; y < b->y2; y++) {
            const uint32_t *restrict from = (uint32_t *) ((char *) p->devPrivate.ptr + y * p->devKind) + b->x1;
            uint32_t *restrict to = (uint32_t *) f->rgba + y * f->w + b->x1;
            for (int i = 0, c = b->x2 - b->x1; i < c; i++) to[i] = 0xff000000 | (from[i] & 0xff00) | (from[i] >> 16 & 0xff) | (from[i] & 0xff) << 16;
        }
    RegionUninit(&r);
    DamageEmpty(f->damage);
    ure_window_present(f->fd, f->rgba, f->w, f->h);
}
static Bool idle(Frame *f)
{
    struct pollfd p = { f->fd, POLLOUT };
    return poll(&p, 1, 0) == 1 && p.revents & POLLOUT;
}
static void grabs(void)
{
    GrabPtr g = inputInfo.pointer->deviceGrab.grab;
    Bool any = FALSE;
    for (Frame *f = frames; f; f = f->next) any |= f->popup;
    for (Frame *f = frames; f; f = f->next) {
        Bool want = g && any && !inputInfo.pointer->deviceGrab.fromPassiveGrab && !f->popup && f == active;
        if (want == f->grabs) continue;
        /* It ended when the user pressed a button elsewhere, and starts again with the next menu. */
        ure_window_set(f->fd, URE_SET_GRAB, f->grabs = want, 0);
    }
}

/* ---- The clipboard ---- */
/* X's programs hand text to each other: who copies owns the selection CLIPBOARD, and gives its text to those who ask. URE has a
   file, /dev/clipboard (ADR 0045). When that has a new text, the server owns the selection; when a program owns it, the server
   asks for the text at once, so that it stays when the program ends. */
static struct { char *text; size_t size; } clip, coming;     /* what both have; what a program is giving in pieces */
static int clip_fd = -1;
static Bool in_pieces, piece, orphan;
static Atom asked_for;

static void set_text(const char *text, size_t n)
{
    char *new = malloc(n + 1);
    if (!new) return;
    memcpy(new, text, n);
    free(clip.text);
    clip.text = new, clip.size = n;
}
static void own_clipboard(void)
{
    UpdateCurrentTime();
    dixSetSelectionOwner(serverClient, atoms[CLIPBOARD], check->drawable.id, currentTime);
}
static void look_at_clipboard(void)
{
    struct pollfd p = { clip_fd, POLLIN };
    char *text = NULL;
    size_t n = 0;
    if (clip_fd < 0 || !check || poll(&p, 1, 0) != 1 || lseek(clip_fd, 0, SEEK_SET)) return;
    for (ssize_t got = 1; got > 0; n += got) {
        char *more = realloc(text, n + 65536);
        if (!more) break;
        text = more;
        if ((got = read(clip_fd, text + n, 65536)) <= 0) break;
    }
    if (n && (n != clip.size || memcmp(text, clip.text, n))) {
        set_text(text, n);
        own_clipboard();
    }
    free(text);
}
static void clipboard_changed(int fd, int ready, void *data) { look_at_clipboard(); }
static void ask_owner(Selection *s, Atom target)
{
    xEvent e = { .u.u.type = SelectionRequest };
    asked_for = target;
    in_pieces = piece = FALSE;
    e.u.selectionRequest.time = s->lastTimeChanged.milliseconds;
    e.u.selectionRequest.owner = s->window;
    e.u.selectionRequest.requestor = check->drawable.id;
    e.u.selectionRequest.selection = s->selection;
    e.u.selectionRequest.target = target;
    e.u.selectionRequest.property = atoms[URE_CLIPBOARD];
    WriteEventsToClient(s->client, 1, &e);
}
static void owner_changed(CallbackListPtr *list, void *closure, void *data)
{
    SelectionInfoRec *i = data;
    if (!check || i->selection->selection != atoms[CLIPBOARD] || i->client == serverClient) return;
    /* Nothing can be changed here while the server is about to forget the owner. */
    if (i->kind != SelectionSetOwner || !i->selection->client) orphan = TRUE;
    else ask_owner(i->selection, atoms[UTF8_STRING]);
}
/* A program gave its text. */
static void copied(const char *text, size_t n, Atom type)
{
    char *wide = NULL;
    if (type == XA_STRING && (wide = malloc(2 * n + 1))) {
        size_t m = 0;
        for (size_t i = 0; i < n; i++) {
            unsigned char c = text[i];
            if (c < 0x80) wide[m++] = c;
            else wide[m++] = 0xc0 | c >> 6, wide[m++] = 0x80 | (c & 0x3f);
        }
        text = wide, n = m;
    }
    if (n && (n != clip.size || memcmp(text, clip.text, n))) {
        int fd = open("/dev/clipboard", O_WRONLY | O_TRUNC | O_CLOEXEC);
        set_text(text, n);
        for (size_t at = 0; fd >= 0 && at < n;) {
            ssize_t put = write(fd, text + at, n - at);
            if (put <= 0) break;
            at += put;
        }
        if (fd >= 0) close(fd);
    }
    free(wide);
}
/* The owner answered: the text is in a property of the server's own window, or comes there in pieces. */
static void answered(Atom where)
{
    PropertyPtr p = where ? property(check, atoms[URE_CLIPBOARD], 8) : NULL;
    Selection *s;
    if (p) copied(p->data, p->size, p->type);
    else if (where && (p = property(check, atoms[URE_CLIPBOARD], 32)) && p->type == atoms[INCR]) in_pieces = TRUE, coming.size = 0;
    else if (asked_for == atoms[UTF8_STRING] && dixLookupSelection(&s, atoms[CLIPBOARD], serverClient, DixGetAttrAccess) == Success && s->client && s->client != serverClient) ask_owner(s, XA_STRING);
    if (p) DeleteProperty(serverClient, check, atoms[URE_CLIPBOARD]);
}
static void next_piece(void)
{
    PropertyPtr p = property(check, atoms[URE_CLIPBOARD], 8);
    piece = FALSE;
    if (!p) return;
    if (p->size) {
        char *more = realloc(coming.text, coming.size + p->size);
        if (more) {
            memcpy(more + coming.size, p->data, p->size);
            coming.text = more, coming.size += p->size;
        }
    } else {
        in_pieces = FALSE;
        copied(coming.text, coming.size, p->type);
        free(coming.text);
        coming.text = NULL, coming.size = 0;
    }
    DeleteProperty(serverClient, check, atoms[URE_CLIPBOARD]);
}
/* A program pastes what the server owns. */
static void pasted(CallbackListPtr *list, void *closure, void *data)
{
    SelectionBridgeInfoRec *r = data;
    Atom where = r->property ? r->property : r->target, t = r->target;
    WindowPtr w;
    Selection *s;
    int error = BadAtom;
    if (r->selection != atoms[CLIPBOARD]) return;
    if (dixLookupWindow(&w, r->requestor, serverClient, DixSetPropAccess) != Success) return;
    if (t == atoms[TARGETS]) {
        CARD32 all[] = { atoms[TARGETS], atoms[TIMESTAMP], atoms[UTF8_STRING], atoms[PLAIN_UTF8], atoms[TEXT], XA_STRING, atoms[PLAIN] };
        error = dixChangeWindowProperty(serverClient, w, where, XA_ATOM, 32, PropModeReplace, ARRAY_SIZE(all), all, TRUE);
    } else if (t == atoms[TIMESTAMP] && dixLookupSelection(&s, r->selection, serverClient, DixGetAttrAccess) == Success) {
        error = dixChangeWindowProperty(serverClient, w, where, XA_INTEGER, 32, PropModeReplace, 1, &(CARD32) { s->lastTimeChanged.milliseconds }, TRUE);
    } else if (t == atoms[UTF8_STRING] || t == atoms[PLAIN_UTF8] || t == atoms[PLAIN] || t == atoms[TEXT]) {
        error = dixChangeWindowProperty(serverClient, w, where, t == atoms[TEXT] ? atoms[UTF8_STRING] : t, 8, PropModeReplace, clip.size, clip.text, TRUE);
    } else if (t == XA_STRING) {
        /* Latin-1, with a question mark for each other character. */
        char *narrow = malloc(clip.size + 1);
        size_t n = 0;
        for (size_t i = 0; narrow && i < clip.size; i++) {
            unsigned char c = clip.text[i];
            if (c < 0x80) narrow[n++] = c;
            else if ((c == 0xc2 || c == 0xc3) && i + 1 < clip.size) narrow[n++] = c << 6 | (clip.text[++i] & 0x3f);
            else if (c >= 0xc0) narrow[n++] = '?';
        }
        if (narrow) error = dixChangeWindowProperty(serverClient, w, where, t, 8, PropModeReplace, n, narrow, TRUE);
        free(narrow);
    }
    xEvent e = { .u.u.type = SelectionNotify };
    e.u.selectionNotify.time = r->time.milliseconds;
    e.u.selectionNotify.requestor = r->requestor;
    e.u.selectionNotify.selection = r->selection;
    e.u.selectionNotify.target = t;
    e.u.selectionNotify.property = error == Success ? where : None;
    WriteEventsToClient(r->client, 1, &e);
}
static void start_clipboard(void)
{
    AddCallback(&SelectionCallback, owner_changed, NULL);
    AddCallback(&SelectionBridgeCallback, pasted, NULL);
    if (clip_fd < 0) clip_fd = open("/dev/clipboard", O_RDONLY | O_CLOEXEC);
    if (clip_fd >= 0) SetNotifyFd(clip_fd, clipboard_changed, X_NOTIFY_READ, NULL);
    look_at_clipboard();
}

static void before_waiting(void *data, void *timeout)
{
    if (piece && check) next_piece();
    if (orphan && check) {
        orphan = FALSE;
        if (clip.size) own_clipboard();
    }
    for (Frame *f = frames; f; f = f->next) {
        follow(f);
        if (!RegionNotEmpty(DamageRegion(f->damage)) && f->pw == f->w && f->ph == f->h) continue;
        Bool now = f->asked && idle(f);
        if (now) show(f);
        if (now == f->watched) {
            f->watched = !now;
            SetNotifyFd(f->fd, hear, X_NOTIFY_READ | (now ? 0 : X_NOTIFY_WRITE), f);
        }
    }
    grabs();
}
static void after_waiting(void *data, int result) { }

/* ---- The desktop ---- */
static Bool resize_root(int w, int h)
{
    PixmapPtr p = screen->GetScreenPixmap(screen);
    void *bits = calloc((size_t) w * h, 4);
    if (!bits) return FALSE;
    SetRootClip(screen, ROOT_CLIP_NONE);
    screen->width = width = w, screen->height = height = h;
    screen->mmWidth = w * 254 / (dpi * 10), screen->mmHeight = h * 254 / (dpi * 10);
    void *old = p->devPrivate.ptr;
    screen->ModifyPixmapHeader(p, w, h, -1, -1, w * 4, bits);
    free(old);
    SetRootClip(screen, ROOT_CLIP_INPUT_ONLY);
    return TRUE;
}
static void root_properties(void)
{
    set32(screen->root, NET_WORKAREA, XA_CARDINAL, 4, (CARD32[]) { 0, 0, width, height });
    set32(screen->root, NET_DESKTOP_GEOMETRY, XA_CARDINAL, 2, (CARD32[]) { width, height });
}
static RRModePtr mode_of(int w, int h)
{
    char name[32];
    snprintf(name, sizeof name, "%dx%d", w, h);
    return RRModeGet(&(xRRModeInfo) { .width = w, .height = h, .hTotal = w, .vTotal = h, .dotClock = w * h * 60, .nameLength = strlen(name) }, name);
}
static Bool get_info(ScreenPtr s, Rotation *r) { *r = RR_Rotate_0; return TRUE; }
static Bool set_crtc(ScreenPtr s, RRCrtcPtr c, RRModePtr m, int x, int y, Rotation r, int n, RROutputPtr *o) { return m && m->mode.width == width && m->mode.height == height && !x && !y; }
static Bool set_size(ScreenPtr s, CARD16 w, CARD16 h, CARD32 mw, CARD32 mh) { return w == width && h == height; }
static Bool valid_mode(ScreenPtr s, RROutputPtr o, RRModePtr m) { return m->mode.width == width && m->mode.height == height; }
static RRCrtcPtr crtc;
static RROutputPtr output;
static Bool randr(void)
{
    if (!RRScreenInit(screen)) return FALSE;
    rrScrPrivPtr p = rrGetScrPriv(screen);
    p->rrGetInfo = get_info, p->rrCrtcSet = set_crtc, p->rrScreenSetSize = set_size, p->rrOutputValidateMode = valid_mode;
    RRScreenSetSizeRange(screen, 1, 1, 16384, 16384);
    RRModePtr m = mode_of(width, height);
    return (crtc = RRCrtcCreate(screen, NULL)) && RRCrtcGammaSetSize(crtc, 256) && (output = RROutputCreate(screen, "URE-1", 5, NULL))
        && RROutputSetCrtcs(output, &crtc, 1) && RROutputSetConnection(output, RR_Connected) && m && RROutputSetModes(output, &m, 1, 1)
        && RROutputSetPhysicalSize(output, screen->mmWidth, screen->mmHeight) && RRCrtcNotify(crtc, m, 0, 0, RR_Rotate_0, NULL, 1, &output);
}
static void desktop(int w, int h)
{
    if (w == width && h == height || w <= 0 || h <= 0 || !resize_root(w, h)) return;
    RRModePtr m = mode_of(w, h);
    if (m) {
        RROutputSetModes(output, &m, 1, 1);
        RROutputSetPhysicalSize(output, screen->mmWidth, screen->mmHeight);
        RRCrtcNotify(crtc, m, 0, 0, RR_Rotate_0, NULL, 1, &output);
    }
    RRScreenSizeNotify(screen);
    RRTellChanged(screen);
    update_desktop_dimensions();
    root_properties();
}

/* ---- What the user does ---- */
/* Linux's numbers of the keys (evdev), by their USB HID usage, as in the kernel's drivers/hid/usbhid/usbkbd.c. */
static const uint8_t keycodes[232] = {
    0, 0, 0, 0, 30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, 50, 49, 24, 25, 16, 19, 31, 20, 22, 47, 17, 45, 21, 44, 2, 3,
    4, 5, 6, 7, 8, 9, 10, 11, 28, 1, 14, 15, 57, 12, 13, 26, 27, 43, 43, 39, 40, 41, 51, 52, 53, 58, 59, 60, 61, 62, 63, 64,
    65, 66, 67, 68, 87, 88, 99, 70, 119, 110, 102, 104, 111, 107, 109, 106, 105, 108, 103, 69, 98, 55, 74, 78, 96, 79, 80, 81, 75, 76, 77, 71,
    72, 73, 82, 83, 86, 127, 116, 117, 183, 184, 185, 186, 187, 188, 189, 190, 191, 192, 193, 194, 134, 138, 130, 132, 128, 129, 131, 137, 133, 135, 136, 113,
    115, 114, 0, 0, 0, 121, 0, 89, 93, 124, 92, 94, 95, 0, 0, 0, 122, 123, 90, 91, 85, [224] = 29, 42, 56, 125, 97, 54, 100, 126 };

static void press(int code, Bool down)
{
    if (pressed_keys[code] == down) return;
    pressed_keys[code] = down;
    QueueKeyboardEvents(keyboard, down ? KeyPress : KeyRelease, code);
}
static KeySym sym_of(uint32_t c) { return c < 0x20 || c == 0x7f ? NoSymbol : c < 0x100 ? c : c | 0x01000000; }
/* The browser says which character a key has in the user's layout. The server's keyboard learns the layout from that. */
static void learn(int code, uint32_t symbol, uint32_t modifiers)
{
    KeySym want = sym_of(symbol);
    int level = !!(modifiers & URE_SHIFT) + 2 * pressed_keys[100 + 8];
    if (want == NoSymbol || (modifiers & (URE_CTRL | URE_ALT | URE_META) && !pressed_keys[100 + 8])) return;
    KeySymsPtr now = XkbGetCoreMap(keyboard);
    if (!now) return;
    KeySym syms[4] = { NoSymbol, NoSymbol, NoSymbol, NoSymbol }, *row = &now->map[(code - now->minKeyCode) * now->mapWidth];
    /* The core protocol's order: two groups of two levels, then the levels 3 and 4 of the first group. */
    for (int i = 0; i < 2 && i < now->mapWidth; i++) syms[i] = row[i];
    for (int i = 0; i < 2 && i + 4 < now->mapWidth; i++) syms[i + 2] = row[i + 4];
    free(now->map);
    free(now);
    if (syms[0] >= XK_KP_Space && syms[0] <= XK_KP_9) return;
    KeySym have = syms[level] ? syms[level] : syms[level & ~1], lower, upper;
    XkbConvertCase(want, &lower, &upper);
    if (have == want || ((have == lower || have == upper) && lower != upper)) return;
    if (lower != upper && level < 2) syms[0] = lower, syms[1] = upper;
    else syms[level] = want;
    KeySym core[6] = { syms[0], syms[1], syms[0], syms[1], syms[2], syms[3] };
    KeySymsRec change = { .map = core, .minKeyCode = code, .maxKeyCode = code, .mapWidth = 6 };
    XkbApplyMappingChange(keyboard, &change, code, 1, NULL, serverClient);
    XkbApplyMappingChange(inputInfo.keyboard, &change, code, 1, NULL, serverClient);
}
static void move_pointer(int x, int y)
{
    ValuatorMask m;
    valuator_mask_zero(&m);
    valuator_mask_set(&m, 0, x);
    valuator_mask_set(&m, 1, y);
    QueuePointerEvents(pointer, MotionNotify, 0, POINTER_ABSOLUTE | POINTER_SCREEN, &m);
}
static void press_button(int button, Bool down)
{
    ValuatorMask m;
    valuator_mask_zero(&m);
    QueuePointerEvents(pointer, down ? ButtonPress : ButtonRelease, button, 0, &m);
}
/* URE decides which window is in front. X finds the one under the pointer in its own order, so that must agree. */
static void raise_window(Frame *f)
{
    XID above = Above;
    if (f->win->prevSib) {
        WindowPtr w = f->win->prevSib;
        while (w && !w->mapped) w = w->prevSib;
        if (w) ConfigureWindow(f->win, CWStackMode, &above, serverClient);
    }
}
static WindowPtr top_at(int x, int y)
{
    for (WindowPtr w = screen->root->firstChild; w; w = w->nextSib)
        if (w->mapped && RegionContainsPoint(&w->borderSize, x, y, NULL)) return w;
    return NULL;
}
static void focus(WindowPtr w)
{
    CARD32 id = w ? w->drawable.id : None;
    PropertyPtr p = w ? property(w, XA_WM_HINTS, 32) : NULL;
    CARD32 *v = p && p->size >= 2 ? p->data : NULL;
    if (!v || !(v[0] & InputHint) || v[1]) SetInputFocus(serverClient, inputInfo.keyboard, id, RevertToPointerRoot, CurrentTime, FALSE);
    if (w && speaks(w, WM_TAKE_FOCUS)) tell(w, WM_TAKE_FOCUS);
    set32(screen->root, NET_ACTIVE_WINDOW, XA_WINDOW, 1, &id);
}
static void configure(Frame *f, int x, int y, int w, int h)
{
    int border = wBorderWidth(f->win);
    XID v[4];
    int n = 0;
    Mask m = 0;
    if (x != f->x) m |= CWX, v[n++] = x;
    if (y != f->y) m |= CWY, v[n++] = y;
    if (w != f->w) m |= CWWidth, v[n++] = max(1, w - 2 * border);
    if (h != f->h) m |= CWHeight, v[n++] = max(1, h - 2 * border);
    f->x = x, f->y = y, f->w = max(1, w - 2 * border) + 2 * border, f->h = max(1, h - 2 * border) + 2 * border;
    if (m) ConfigureWindow(f->win, m, v, serverClient);
}
static void event(Frame *f, const ure_event *e)
{
    switch (e->type) {
    case URE_CLOSE:
        if (speaks(f->win, WM_DELETE_WINDOW)) tell(f->win, WM_DELETE_WINDOW);
        else CloseDownClient(wClient(f->win));
        break;
    case URE_RESIZE:
        /* The first says that the window is there; its size may have changed since it was asked for. */
        if (f->asked || !f->popup) configure(f, f->x, f->y, e->width, e->height);
        f->asked = TRUE;
        look_at_size(f);
        break;
    case URE_MOVE:
        desktop(e->width, e->height);
        if (!f->popup) configure(f, e->x, e->y, f->w, f->h);
        if (f->left != e->dx || f->top != e->dy) {
            f->left = e->dx, f->top = e->dy;
            set32(f->win, NET_FRAME_EXTENTS, XA_CARDINAL, 4, (CARD32[]) { f->left, f->left, f->top, f->left });
        }
        look_at_size(f);
        break;
    case URE_FOCUS:
        active = f;
        raise_window(f);
        focus(f->win);
        break;
    case URE_BLUR:
        for (int i = 0; i < 256; i++) press(i, FALSE);
        if (active == f) {
            active = NULL;
            focus(NULL);
        }
        break;
    case URE_KEY_DOWN: case URE_KEY_UP: {
        /* The server repeats keys itself. */
        int code = e->key < sizeof keycodes && keycodes[e->key] ? keycodes[e->key] + 8 : 0;
        if (!code || e->repeat) break;
        /* It may paste what the user copied just now. */
        if (e->type == URE_KEY_DOWN) look_at_clipboard();
        if (e->type == URE_KEY_DOWN) learn(code, e->symbol, e->modifiers);
        press(code, e->type == URE_KEY_DOWN);
        break;
    }
    case URE_POINTER_MOVE: case URE_POINTER_DOWN: case URE_POINTER_UP: {
        int x = f->x + e->x, y = f->y + e->y;
        entered = f;
        if (e->x >= 0 && e->y >= 0 && e->x < f->w && e->y < f->h && top_at(x, y) != f->win) raise_window(f);
        move_pointer(x, y);
        if (e->type != URE_POINTER_MOVE) press_button(e->button + 1, e->type == URE_POINTER_DOWN);
        break;
    }
    case URE_POINTER_LEAVE:
        /* To a place where no window is, if there is one. */
        if (entered == f && !e->buttons) entered = NULL, move_pointer(width - 1, height - 1);
        break;
    case URE_WHEEL: {
        ValuatorMask m;
        valuator_mask_zero(&m);
        if (e->dx) valuator_mask_set_double(&m, 2, e->dx / 120.0);
        if (e->dy) valuator_mask_set_double(&m, 3, e->dy / 120.0);
        QueuePointerEvents(pointer, MotionNotify, 0, POINTER_RELATIVE, &m);
        break;
    }
    case URE_OUTSIDE:
        /* A menu wants to know that, and closes. */
        f->grabs = FALSE;
        move_pointer(width - 1, height - 1);
        press_button(1, TRUE);
        press_button(1, FALSE);
        break;
    }
}
static void hear(int fd, int ready, void *data)
{
    Frame *f = data;
    ure_event e;
    /* An event can end the program, and with it the window. */
    for (int n = 0; n < 64; n++) {
        Frame *known = frames;
        while (known && known != f) known = known->next;
        if (!known || !(ready & X_NOTIFY_READ) || ure_window_event(fd, &e, 0) != 1) return;
        event(f, &e);
    }
}

/* ---- What programs ask of a window manager ---- */
static void property_changed(CallbackListPtr *list, void *closure, void *data)
{
    PropertyStateRec *r = data;
    if (in_pieces && r->win == check && r->state == PropertyNewValue && r->prop->propertyName == atoms[URE_CLIPBOARD]) piece = TRUE;
    if (r->win->parent != (screen ? screen->root : NULL) || !r->win->parent) return;
    for (Frame *f = frames; f; f = f->next) {
        if (f->win != r->win || f->popup) continue;
        if (r->prop->propertyName == atoms[NET_WM_NAME] || r->prop->propertyName == XA_WM_NAME) title(f);
        if (r->prop->propertyName == XA_WM_NORMAL_HINTS) hints(f);
        if (r->prop->propertyName == atoms[MOTIF_HINTS]) decorations(f);
    }
}
static int (*send_event)(ClientPtr);
static int from_program(ClientPtr client)
{
    REQUEST(xSendEventReq);
    REQUEST_SIZE_MATCH(xSendEventReq);
    xEvent *e = &stuff->event;
    WindowPtr w;
    if (check && stuff->destination == check->drawable.id && (e->u.u.type & 0x7f) == SelectionNotify && e->u.selectionNotify.selection == atoms[CLIPBOARD]) answered(e->u.selectionNotify.property);
    if (screen && stuff->destination == screen->root->drawable.id && e->u.u.type == ClientMessage
        && dixLookupWindow(&w, e->u.clientMessage.window, client, DixGetAttrAccess) == Success) {
        Atom type = e->u.clientMessage.u.l.type;
        Frame *f = w->parent ? frame_of(w) : NULL;
        if (type == atoms[NET_CLOSE_WINDOW] && f) event(f, &(ure_event) { .type = URE_CLOSE });
        else if (type == atoms[NET_REQUEST_FRAME_EXTENTS]) set32(w, NET_FRAME_EXTENTS, XA_CARDINAL, 4, (CARD32[]) { 0, 0, 0, 0 });
        else if (type == atoms[NET_WM_STATE] && f) {
            CARD32 how = e->u.clientMessage.u.l.longs0, which[] = { e->u.clientMessage.u.l.longs1, e->u.clientMessage.u.l.longs2 };
            for (int i = 0; i < 2; i++) {
                if (which[i] == atoms[NET_WM_STATE_FULLSCREEN]) {
                    /* As large as the desktop allows; the frame stays. */
                    Bool on = how == 1 || (how == 2 && !f->full);
                    if (on == f->full) continue;
                    f->full = on;
                    if (on) memcpy(f->before, (int[]) { f->x, f->y, f->w, f->h }, sizeof f->before);
                    state(f);
                    XID full[] = { f->left, f->top, width - 2 * f->left, height - f->top - f->left }, old[] = { f->before[0], f->before[1], f->before[2], f->before[3] };
                    ConfigureWindow(w, CWX | CWY | CWWidth | CWHeight, on ? full : old, client);
                }
                /* Programs name both directions; URE has only both. */
                if (which[i] == atoms[NET_WM_STATE_MAXIMIZED_VERT]) ure_window_set(f->fd, URE_SET_MAXIMIZED, how == 1 || (how == 2 && !f->maximized), 0);
            }
        }
        else if (type == atoms[NET_WM_MOVERESIZE] && f && !f->popup) {
            /* The sides from the top left, clockwise, then all of it. */
            static const int8_t sides[9][2] = { { -1, -1 }, { 0, -1 }, { 1, -1 }, { 1, 0 }, { 1, 1 }, { 0, 1 }, { -1, 1 }, { -1, 0 }, { 0, 0 } };
            CARD32 side = e->u.clientMessage.u.l.longs2;
            if (side < 9) ure_window_set(f->fd, URE_SET_DRAG, sides[side][0], sides[side][1]);
        }
        else if (type == atoms[WM_CHANGE_STATE] && f && !f->popup && e->u.clientMessage.u.l.longs0 == 3) ure_window_set(f->fd, URE_SET_MINIMIZED, 1, 0);
    }
    return send_event(client);
}

/* ---- The pointer's shape ---- */
/* The shapes of X's cursor font and the names that toolkits give theirs, as CSS calls them. */
static const struct { uint8_t glyph; const char *name, *css; } shapes[] = {
    { 68, "left_ptr", "default" }, { 152, "xterm", "text" }, { 60, "hand2", "pointer" }, { 58, "hand1", "pointer" }, { 150, "watch", "wait" }, { 52, "fleur", "move" },
    { 34, "crosshair", "crosshair" }, { 30, "cross", "crosshair" }, { 130, "tcross", "crosshair" }, { 90, "plus", "cell" }, { 92, "question_arrow", "help" },
    { 108, "sb_h_double_arrow", "ew-resize" }, { 116, "sb_v_double_arrow", "ns-resize" }, { 42, "double_arrow", "ns-resize" },
    { 70, "left_side", "w-resize" }, { 96, "right_side", "e-resize" }, { 138, "top_side", "n-resize" }, { 16, "bottom_side", "s-resize" },
    { 134, "top_left_corner", "nw-resize" }, { 136, "top_right_corner", "ne-resize" }, { 12, "bottom_left_corner", "sw-resize" }, { 14, "bottom_right_corner", "se-resize" },
    { 0, "X_cursor", "default" }, { 24, "circle", "not-allowed" }, { 88, "pirate", "not-allowed" } };
static const char *const css_shapes[] = { "default", "none", "context-menu", "help", "pointer", "progress", "wait", "cell", "crosshair", "text", "vertical-text", "alias", "copy", "move",
    "no-drop", "not-allowed", "grab", "grabbing", "all-scroll", "col-resize", "row-resize", "n-resize", "e-resize", "s-resize", "w-resize", "ne-resize", "nw-resize", "se-resize",
    "sw-resize", "ew-resize", "ns-resize", "nesw-resize", "nwse-resize", "zoom-in", "zoom-out" };
static int (*create_glyph_cursor)(ClientPtr);
static int glyph_cursor(ClientPtr client)
{
    REQUEST(xCreateGlyphCursorReq);
    int result = create_glyph_cursor(client);
    CursorPtr c;
    if (result == Success && dixLookupResourceByType((void **) &c, stuff->cid, X11_RESTYPE_CURSOR, serverClient, DixReadAccess) == Success && !c->name)
        for (unsigned i = 0; i < ARRAY_SIZE(shapes); i++)
            /* Each shape is followed by its mask, which nothing but this font has. */
            if (shapes[i].glyph == stuff->sourceChar && stuff->maskChar == stuff->sourceChar + 1) c->name = MakeAtom(shapes[i].name, strlen(shapes[i].name), TRUE);
    return result;
}
/* A CSS name, or NULL for a picture of the program's own. */
static const char *shape(CursorPtr c)
{
    if (!c) return "none";
    const char *name = c->name ? NameForAtom(c->name) : NULL;
    for (int i = 0; name && i < (int) ARRAY_SIZE(css_shapes); i++) if (!strcmp(name, css_shapes[i])) return css_shapes[i];
    for (unsigned i = 0; name && i < ARRAY_SIZE(shapes); i++) if (!strcmp(name, shapes[i].name)) return shapes[i].css;
    /* Programs hide the pointer with one that has no dots. */
    unsigned char any = 0;
    int bytes = BitmapBytePad(c->bits->width) * c->bits->height;
    for (int i = 0; i < bytes; i++) any |= c->bits->mask[i];
    if (c->bits->argb) { any = 0; for (int i = 0; i < c->bits->width * c->bits->height; i++) any |= c->bits->argb[i] >> 24; }
    return any ? NULL : "none";
}
static Bool own_pointer(Frame *f, CursorPtr c)
{
    static uint8_t to[128 * 128 * 4];
    CursorBitsPtr b = c->bits;
    int w = b->width, h = b->height, line = BitmapBytePad(w);
    if (w < 1 || h < 1 || w > 128 || h > 128) return FALSE;
    for (int y = 0; y < h; y++)
        for (int x = 0; x < w; x++) {
            uint8_t *p = to + (y * w + x) * 4;
            if (b->argb) {
                /* X's colours have their alpha in them already. */
                CARD32 v = b->argb[y * w + x], a = v >> 24;
                for (int i = 0; i < 3; i++) { CARD32 part = v >> (16 - 8 * i) & 255; p[i] = a ? min(255, (part * 255 + a / 2) / a) : 0; }
                p[3] = a;
            } else {
                int at = y * line + x / 8, bit = 1 << (x & 7);
                Bool fore = (b->source[at] & bit) != 0;
                p[0] = (fore ? c->foreRed : c->backRed) >> 8, p[1] = (fore ? c->foreGreen : c->backGreen) >> 8, p[2] = (fore ? c->foreBlue : c->backBlue) >> 8;
                p[3] = b->mask[at] & bit ? 255 : 0;
            }
        }
    return ure_window_pointer(f->fd, w, h, min(b->xhot, w - 1), min(b->yhot, h - 1), to) == 0;
}
static Bool realize_cursor(DeviceIntPtr d, ScreenPtr s, CursorPtr c) { return TRUE; }
static void set_cursor(DeviceIntPtr d, ScreenPtr s, CursorPtr c, int x, int y)
{
    Frame *f = entered;
    if (!f) return;
    const char *now = shape(c);
    CARD32 serial = now ? 0 : c->serialNumber;
    if (f->shaped && f->cursor == now && f->picture == serial) return;
    f->shaped = TRUE, f->cursor = now, f->picture = serial;
    if (now || !own_pointer(f, c)) ure_window_cursor(f->fd, now ? now : "default");
}
static void move_cursor(DeviceIntPtr d, ScreenPtr s, int x, int y) { }
static Bool init_cursor(DeviceIntPtr d, ScreenPtr s) { return TRUE; }
static void end_cursor(DeviceIntPtr d, ScreenPtr s) { }
static miPointerSpriteFuncRec sprite = { realize_cursor, realize_cursor, set_cursor, move_cursor, init_cursor, end_cursor };
static Bool off_screen(ScreenPtr *s, int *x, int *y) { return FALSE; }
static void cross_screen(ScreenPtr s, Bool entering) { }
static miPointerScreenFuncRec sprite_screen = { off_screen, cross_screen, miPointerWarpCursor };

/* ---- Starting ---- */
static Bool create_screen_resources(ScreenPtr s)
{
    s->CreateScreenResources = create_resources;
    if (!s->CreateScreenResources(s)) return FALSE;
    void *bits = calloc((size_t) width * height, 4);
    return bits && s->ModifyPixmapHeader(s->GetScreenPixmap(s), width, height, -1, -1, width * 4, bits);
}
static Bool end_screen(ScreenPtr s)
{
    while (frames) close_frame(frames);
    s->CloseScreen = close_screen;
    check = NULL;
    screen = NULL;
    return s->CloseScreen(s);
}
static Bool init_screen(ScreenPtr s, int argc, char **argv)
{
    screen = s;
    miSetVisualTypesAndMasks(24, TrueColorMask, 8, TrueColor, 0xff0000, 0xff00, 0xff);
    /* Windows with an alpha channel. */
    miSetVisualTypesAndMasks(32, TrueColorMask, 8, TrueColor, 0xff0000, 0xff00, 0xff);
    miSetPixmapDepths();
    if (!fbScreenInit(s, NULL, width, height, dpi, dpi, width, 32) || !fbPictureInit(s, 0, 0)) return FALSE;
    s->blackPixel = 0, s->whitePixel = 0xffffff;
    if (!randr() || !miPointerInitialize(s, &sprite, &sprite_screen, TRUE) || !fbCreateDefColormap(s)) return FALSE;
    create_resources = s->CreateScreenResources, s->CreateScreenResources = create_screen_resources;
    close_screen = s->CloseScreen, s->CloseScreen = end_screen;
    realize = s->RealizeWindow, s->RealizeWindow = realize_window;
    unrealize = s->UnrealizeWindow, s->UnrealizeWindow = unrealize_window;
    return TRUE;
}
static int pixels(int depth) { return depth == 1 ? 1 : depth <= 8 ? 8 : depth <= 16 ? 16 : 32; }
void InitOutput(ScreenInfo *info, int argc, char **argv)
{
    static const int depths[] = { 1, 4, 8, 15, 16, 24, 32 };
    if (monitorResolution) dpi = monitorResolution;
    monitorResolution = dpi;
    info->imageByteOrder = IMAGE_BYTE_ORDER;
    info->bitmapScanlineUnit = BITMAP_SCANLINE_UNIT;
    info->bitmapScanlinePad = BITMAP_SCANLINE_PAD;
    info->bitmapBitOrder = BITMAP_BIT_ORDER;
    info->numPixmapFormats = ARRAY_SIZE(depths);
    for (unsigned i = 0; i < ARRAY_SIZE(depths); i++) info->formats[i] = (PixmapFormatRec) { depths[i], pixels(depths[i]), BITMAP_SCANLINE_PAD };
    if (serverGeneration == 1) {
        send_event = ProcVector[X_SendEvent], ProcVector[X_SendEvent] = from_program;
        create_glyph_cursor = ProcVector[X_CreateGlyphCursor], ProcVector[X_CreateGlyphCursor] = glyph_cursor;
    }
    if (AddScreen(init_screen, argc, argv) < 0) FatalError("URE's screen cannot be added\n");
}
static void pointer_control(DeviceIntPtr d, PtrCtrl *c) { }
static int pointer_proc(DeviceIntPtr d, int what)
{
    static const char *const buttons[] = { BTN_LABEL_PROP_BTN_LEFT, BTN_LABEL_PROP_BTN_MIDDLE, BTN_LABEL_PROP_BTN_RIGHT, BTN_LABEL_PROP_BTN_WHEEL_UP,
        BTN_LABEL_PROP_BTN_WHEEL_DOWN, BTN_LABEL_PROP_BTN_HWHEEL_LEFT, BTN_LABEL_PROP_BTN_HWHEEL_RIGHT };
    enum { N = ARRAY_SIZE(buttons) };
    BYTE map[N + 1];
    Atom button[N], axis[4];
    if (what == DEVICE_INIT) {
        for (int i = 0; i < N; i++) button[i] = XIGetKnownProperty(buttons[i]);
        for (int i = 0; i <= N; i++) map[i] = i;
        axis[0] = XIGetKnownProperty(AXIS_LABEL_PROP_ABS_X), axis[1] = XIGetKnownProperty(AXIS_LABEL_PROP_ABS_Y);
        axis[2] = XIGetKnownProperty(AXIS_LABEL_PROP_REL_HWHEEL), axis[3] = XIGetKnownProperty(AXIS_LABEL_PROP_REL_WHEEL);
        if (!InitButtonClassDeviceStruct(d, N, button, map) || !InitValuatorClassDeviceStruct(d, 4, axis, GetMotionHistorySize(), Absolute)
            || !InitPtrFeedbackClassDeviceStruct(d, pointer_control)) return BadValue;
        for (int i = 0; i < 2; i++) InitValuatorAxisStruct(d, i, axis[i], 0, 0xffff, 10000, 0, 10000, Absolute);
        for (int i = 2; i < 4; i++) InitValuatorAxisStruct(d, i, axis[i], NO_AXIS_LIMITS, NO_AXIS_LIMITS, 0, 0, 0, Relative);
        SetScrollValuator(d, 2, SCROLL_TYPE_HORIZONTAL, 1, SCROLL_FLAG_NONE);
        SetScrollValuator(d, 3, SCROLL_TYPE_VERTICAL, 1, SCROLL_FLAG_PREFERRED);
    }
    d->public.on = what == DEVICE_ON;
    return Success;
}
static int keyboard_proc(DeviceIntPtr d, int what)
{
    if (what == DEVICE_INIT && !InitKeyboardDeviceStruct(d, NULL, NULL, NULL)) return BadValue;
    d->public.on = what == DEVICE_ON;
    return Success;
}
static void manage(void)
{
    int error;
    CARD32 supported[ATOMS];
    XID on = xTrue;
    SetRootClip(screen, ROOT_CLIP_INPUT_ONLY);
    check = CreateWindow(FakeClientID(0), screen->root, -10, -10, 1, 1, 0, InputOnly, CWOverrideRedirect, &on, 0, serverClient, CopyFromParent, &error);
    if (!check || !AddResource(check->drawable.id, X11_RESTYPE_WINDOW, check)) FatalError("URE's window manager cannot start\n");
    CARD32 id = check->drawable.id;
    for (int i = 0; i < ATOMS; i++) supported[i] = atoms[i];
    set32(check, NET_SUPPORTING_WM_CHECK, XA_WINDOW, 1, &id);
    dixChangeWindowProperty(serverClient, check, atoms[NET_WM_NAME], atoms[UTF8_STRING], 8, PropModeReplace, 3, "URE", TRUE);
    set32(screen->root, NET_SUPPORTING_WM_CHECK, XA_WINDOW, 1, &id);
    set32(screen->root, NET_SUPPORTED, XA_ATOM, CLIPBOARD - NET_WM_NAME, supported + NET_WM_NAME);
    set32(screen->root, NET_NUMBER_OF_DESKTOPS, XA_CARDINAL, 1, (CARD32[]) { 1 });
    set32(screen->root, NET_CURRENT_DESKTOP, XA_CARDINAL, 1, (CARD32[]) { 0 });
    root_properties();
    start_clipboard();
}
void InitInput(int argc, char **argv)
{
    pointer = AddInputDevice(serverClient, pointer_proc, TRUE);
    keyboard = AddInputDevice(serverClient, keyboard_proc, TRUE);
    AssignTypeAndName(pointer, MakeAtom(XI_MOUSE, strlen(XI_MOUSE), TRUE), "URE pointer");
    AssignTypeAndName(keyboard, MakeAtom(XI_KEYBOARD, strlen(XI_KEYBOARD), TRUE), "URE keyboard");
    memset(pressed_keys, 0, sizeof pressed_keys);
    mieqInit();
    /* Now the root is there. */
    for (int i = 0; i < ATOMS; i++) atoms[i] = MakeAtom(names[i], strlen(names[i]), TRUE);
    AddCallback(&PropertyStateCallback, property_changed, NULL);
    RegisterBlockAndWakeupHandlers(before_waiting, after_waiting, NULL);
    manage();
}
void CloseInput(void) { mieqFini(); }
void ProcessInputEvents(void) { mieqProcessInputEvents(); }
void DDXRingBell(int volume, int pitch, int duration) { }
void ddxGiveUp(enum ExitCode error) { }
void ddxInputThreadInit(void) { }
void ddxBeforeReset(void) { }
void OsVendorInit(void) { }
void OsVendorFatalError(const char *f, va_list args) { }
void ddxUseMsg(void) { ErrorF("-screen WxH            the desktop's size until the first window says it\n"); }
int ddxProcessArgument(int argc, char **argv, int i)
{
    if (strcmp(argv[i], "-screen") || i + 1 >= argc) return 0;
    if (sscanf(argv[i + 1], "%dx%d", &width, &height) != 2 || width < 1 || height < 1 || width > 16384 || height > 16384) UseMsg(), FatalError("-screen wants a size such as 1280x720\n");
    return 2;
}
