// Presses real keys through the X server, so that the browser's own shortcuts see them. Commands on standard input:
// "down NAME", "up NAME" and "sleep MS". Each is answered with a line once done.
#include <X11/Xlib.h>
#include <X11/extensions/XTest.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <unistd.h>
int main(void) {
  Display *d = XOpenDisplay(NULL);
  char cmd[16], arg[64];
  if (!d) return 1;
  while (scanf("%15s %63s", cmd, arg) == 2) {
    if (!strcmp(cmd, "sleep")) usleep(atoi(arg) * 1000);
    else {
      KeyCode k = XKeysymToKeycode(d, XStringToKeysym(arg));
      if (!k) return 2;
      XTestFakeKeyEvent(d, k, !strcmp(cmd, "down"), 0);
      XSync(d, False);
    }
    puts("ok"); fflush(stdout);
  }
  return 0;
}
