/* Windows for C and C++ programs in URE. Everything here is a system call; there is nothing to link.
   Compile with `clang paint.c -o paint`. Functions return a negative WASI error number (-errno) when they fail. */
#ifndef URE_H
#define URE_H
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
#define URE_IMPORT(name) __attribute__((import_module("ure_v0"), import_name(#name)))

enum { URE_CLOSE = 1, URE_RESIZE, URE_FOCUS, URE_BLUR, URE_KEY_DOWN, URE_KEY_UP, URE_TEXT, URE_POINTER_MOVE, URE_POINTER_DOWN, URE_POINTER_UP, URE_POINTER_LEAVE, URE_WHEEL };
enum { URE_SHIFT = 1, URE_CTRL = 2, URE_ALT = 4, URE_META = 8 };
/* Keys are USB HID usages: places on the keyboard, whatever the layout. The same numbers as SDL scancodes. */
enum { URE_KEY_A = 4, URE_KEY_Z = 29, URE_KEY_1 = 30, URE_KEY_0 = 39, URE_KEY_ENTER = 40, URE_KEY_ESCAPE, URE_KEY_BACKSPACE, URE_KEY_TAB, URE_KEY_SPACE,
  URE_KEY_F1 = 58, URE_KEY_F12 = 69, URE_KEY_INSERT = 73, URE_KEY_HOME, URE_KEY_PAGE_UP, URE_KEY_DELETE, URE_KEY_END, URE_KEY_PAGE_DOWN, URE_KEY_RIGHT, URE_KEY_LEFT, URE_KEY_DOWN_ARROW, URE_KEY_UP_ARROW };

typedef struct ure_event {
  uint32_t type, modifiers;
  int32_t x, y;            /* pointer and wheel events: position in the window */
  int32_t width, height;   /* URE_RESIZE: the new size */
  int32_t dx, dy;          /* URE_WHEEL: distance */
  uint32_t scale;          /* URE_RESIZE: screen pixels per unit, in percent. Draw larger by this much for a sharp picture. */
  uint32_t button, buttons;/* 0 left, 1 middle, 2 right; `buttons` has bit n set while button n is down */
  uint32_t key, symbol;    /* URE_KEY_*: the key, and the character it has in the user's layout (or 0) */
  uint32_t repeat;
  char text[40];           /* URE_TEXT: typed text in UTF-8 */
} ure_event;

/* Opens a window with this much room inside and returns its descriptor, which also works with poll() and close().
   Its first event is URE_RESIZE with the size it really got. */
int ure_window_open_n(const char *title, uint32_t title_length, uint32_t width, uint32_t height) URE_IMPORT(window_open);
int ure_window_title_n(int window, const char *title, uint32_t title_length) URE_IMPORT(window_title);
/* Shows width * height pixels, four bytes each: red, green, blue, 255. Another size than the window's is stretched.
   Returns when the screen is ready for the next picture. */
int ure_window_present(int window, const void *pixels, uint32_t width, uint32_t height) URE_IMPORT(window_present);
/* Gets the next event. Returns 1, or 0 if none came within the time. -1 waits for ever, 0 not at all. */
int ure_window_event(int window, ure_event *event, int timeout_ms) URE_IMPORT(window_event);

static inline int ure_window_open(const char *title, uint32_t width, uint32_t height) { return ure_window_open_n(title, (uint32_t)__builtin_strlen(title), width, height); }
static inline int ure_window_title(int window, const char *title) { return ure_window_title_n(window, title, (uint32_t)__builtin_strlen(title)); }
#ifdef __cplusplus
}
#endif
#endif
