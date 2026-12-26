/* Windows and sound for C and C++ programs in URE. Everything here is a system call; there is nothing to link.
   Compile with `clang paint.c -o paint`. Functions return a negative error number (-errno) when they fail. */
#ifndef URE_H
#define URE_H
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
#define URE_IMPORT(name) __attribute__((import_module("ure_v0"), import_name(#name)))

enum { URE_CLOSE = 1, URE_RESIZE, URE_FOCUS, URE_BLUR, URE_KEY_DOWN, URE_KEY_UP, URE_TEXT, URE_POINTER_MOVE, URE_POINTER_DOWN, URE_POINTER_UP, URE_POINTER_LEAVE, URE_WHEEL, URE_MOVE, URE_OUTSIDE };
enum { URE_SHIFT = 1, URE_CTRL = 2, URE_ALT = 4, URE_META = 8 };
/* Keys are USB HID usages: places on the keyboard, whatever the layout. The same numbers as SDL scancodes. */
enum { URE_KEY_A = 4, URE_KEY_Z = 29, URE_KEY_1 = 30, URE_KEY_0 = 39, URE_KEY_ENTER = 40, URE_KEY_ESCAPE, URE_KEY_BACKSPACE, URE_KEY_TAB, URE_KEY_SPACE,
  URE_KEY_F1 = 58, URE_KEY_F12 = 69, URE_KEY_INSERT = 73, URE_KEY_HOME, URE_KEY_PAGE_UP, URE_KEY_DELETE, URE_KEY_END, URE_KEY_PAGE_DOWN, URE_KEY_RIGHT, URE_KEY_LEFT, URE_KEY_DOWN_ARROW, URE_KEY_UP_ARROW };

typedef struct ure_event {
  uint32_t type, modifiers;
  int32_t x, y;            /* pointer and wheel events: position in the window. URE_MOVE: where the inside now is on the desktop */
  int32_t width, height;   /* URE_RESIZE: the new size. URE_MOVE: the desktop's size */
  int32_t dx, dy;          /* URE_WHEEL: distance. URE_MOVE: the frame's width at the left (also right and bottom) and at the top */
  union {
    uint32_t scale;        /* URE_RESIZE: screen pixels per unit, in percent. Draw larger by this much for a sharp picture. */
    uint32_t time;         /* URE_POINTER_*: when it happened, in milliseconds since some moment. Two presses make a double click by this,
                              not by when the program gets them: it may have been busy. */
  };
  uint32_t button, buttons;/* 0 left, 1 middle, 2 right; `buttons` has bit n set while button n is down */
  uint32_t key, symbol;    /* URE_KEY_*: the key, and the character it has in the user's layout (or 0) */
  uint32_t repeat;
  char text[40];           /* URE_TEXT: typed text in UTF-8 */
} ure_event;

/* Opens a window with this much room inside and returns its descriptor, which also works with poll() and close().
   Its first event is URE_RESIZE with the size it really got. */
int ure_window_open_n(const char *title, uint32_t title_length, uint32_t width, uint32_t height) URE_IMPORT(window_open);
/* Windows that programs place (ADR 0023). Positions are those of a window's inside, from the top left of the desktop's area.
   URE_MOVE says where a window is, and comes after its first URE_RESIZE and whenever it moves. */
enum { URE_POPUP = 1,       /* no frame, no taskbar button, never the keyboard; needs an owner, stays above it and moves with it */
       URE_TRANSPARENT = 2, /* the picture's alpha counts; pixels are straight (not premultiplied) RGBA */
       URE_PLACED = 4 };    /* opens at x, y; otherwise URE chooses, over the owner if there is one */
/* Like ure_window_open. `owner` is another window of the program, or -1. A window with an owner and without URE_POPUP is an
   owned window, such as a dialog: it has a frame and no taskbar button, and stays above its owner. */
int ure_window_create_n(const char *title, uint32_t title_length, uint32_t width, uint32_t height, int owner, uint32_t flags, int32_t x, int32_t y) URE_IMPORT(window_create);
enum { URE_SET_POSITION = 1, /* a, b: x, y */
       URE_SET_SIZE,         /* a, b: width, height of the inside */
       URE_SET_RESIZABLE,    /* a: whether the user can change the size */
       URE_SET_GRAB,         /* a: 1 until the user presses a pointer button outside the window and its popups, then URE_OUTSIDE */
       URE_SET_BARE,         /* a: 1 without URE's title bar, for programs that draw their own */
       URE_SET_DRAG,         /* until the user releases the pointer, it moves the window (0, 0) or a side of it: a: -1 left, 1 right; b: -1 top, 1 bottom */
       URE_SET_MAXIMIZED,    /* a: 1 or 0 */
       URE_SET_MINIMIZED };
int ure_window_set(int window, uint32_t what, int32_t a, int32_t b) URE_IMPORT(window_set);
/* The pointer's shape over the window, as a CSS keyword: "default", "text", "pointer", "crosshair", "wait", "ew-resize", "none"... */
int ure_window_cursor_n(int window, const char *name, uint32_t name_length) URE_IMPORT(window_cursor);
/* A pointer of the program's own: width * height pixels as for ure_window_present, but whose fourth byte says how much they cover. At most
   128 wide and high. The one at x, y is what points. */
int ure_window_pointer(int window, uint32_t width, uint32_t height, uint32_t x, uint32_t y, const void *pixels) URE_IMPORT(window_pointer);
int ure_window_title_n(int window, const char *title, uint32_t title_length) URE_IMPORT(window_title);
/* Shows width * height pixels, four bytes each: red, green, blue, 255. Another size than the window's is stretched.
   Returns when the screen is ready for the next picture. */
int ure_window_present(int window, const void *pixels, uint32_t width, uint32_t height) URE_IMPORT(window_present);
/* Gets the next event. Returns 1, or 0 if none came within the time. -1 waits for ever, 0 not at all. */
int ure_window_event(int window, ure_event *event, int timeout_ms) URE_IMPORT(window_event);

static inline int ure_window_open(const char *title, uint32_t width, uint32_t height) { return ure_window_open_n(title, (uint32_t)__builtin_strlen(title), width, height); }
/* Asks the user, through the desktop, for files or a folder (ADR 0024), and waits for the answer. `window` is the window the
   chooser belongs to, or -1. `filters` has a line for each: its name, a tab, then patterns such as *.c with spaces between them.
   Writes the chosen paths to `out`, each followed by a zero byte, and returns their length: 0 when the user cancelled, -ERANGE
   when they do not fit. */
enum { URE_CHOOSE_OPEN, URE_CHOOSE_MANY, URE_CHOOSE_SAVE, URE_CHOOSE_FOLDER };
int ure_choose_n(int window, uint32_t kind, const char *title, uint32_t title_length, const char *folder, uint32_t folder_length,
                 const char *name, uint32_t name_length, const char *filters, uint32_t filters_length, char *out, uint32_t room) URE_IMPORT(choose);
static inline int ure_choose(int window, uint32_t kind, const char *title, const char *folder, const char *name, const char *filters, char *out, uint32_t room) {
  return ure_choose_n(window, kind, title, (uint32_t)__builtin_strlen(title), folder, (uint32_t)__builtin_strlen(folder), name, (uint32_t)__builtin_strlen(name), filters, (uint32_t)__builtin_strlen(filters), out, room);
}
static inline int ure_window_create(const char *title, uint32_t width, uint32_t height, int owner, uint32_t flags, int32_t x, int32_t y) { return ure_window_create_n(title, (uint32_t)__builtin_strlen(title), width, height, owner, flags, x, y); }
static inline int ure_window_cursor(int window, const char *name) { return ure_window_cursor_n(window, name, (uint32_t)__builtin_strlen(name)); }
static inline int ure_window_title(int window, const char *title) { return ure_window_title_n(window, title, (uint32_t)__builtin_strlen(title)); }

/* Sound (ADR 0026). Opens a sound that plays the PCM written to it with write(): interleaved, little-endian, 8000 to 192000
   frames a second, 1 to 8 channels. A write waits while a quarter of a second is waiting to be heard, so a program keeps the
   pace of what is heard; it may take only part of what it is given, and says how much. poll() and O_NONBLOCK work as for pipes.
   Closing lets what was written finish playing. */
enum { URE_SOUND_S16 = 1, URE_SOUND_F32 = 2 };
int ure_sound_open(uint32_t rate, uint32_t channels, uint32_t format) URE_IMPORT(sound_open);
/* URE_SOUND_QUEUED returns the frames written but not yet heard. URE_SOUND_DRAIN waits until all is heard. URE_SOUND_DROP
   stops at once and forgets what waits. URE_SOUND_PAUSE pauses when `value` is 1 and goes on when it is 0. */
enum { URE_SOUND_QUEUED = 0, URE_SOUND_DRAIN, URE_SOUND_DROP, URE_SOUND_PAUSE };
int ure_sound_control(int sound, uint32_t what, uint32_t value) URE_IMPORT(sound_control);
#ifdef __cplusplus
}
#endif
#endif
