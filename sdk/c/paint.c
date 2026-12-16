/* A small drawing program: drag to draw, 1 to 4 change the colour, C clears. Build it with `clang -O2 paint.c -o paint`. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <ure.h>

static const uint32_t colours[] = {0xff30261d, 0xff5063e5, 0xff6fa83c, 0xffee8a3b}; /* 0xAABBGGRR */
static uint32_t *pixels, colour = 0xff30261d;
static int width, height;

static void resize(int w, int h) {
  uint32_t *new = malloc((size_t)w * h * 4);
  if (!new) { perror("paint"); exit(1); }
  for (int y = 0; y < h; y++)
    for (int x = 0; x < w; x++) new[y * w + x] = x < width && y < height ? pixels[y * width + x] : 0xffffffff;
  free(pixels);
  pixels = new; width = w; height = h;
}
static void dot(int cx, int cy) {
  for (int y = cy - 3; y <= cy + 3; y++)
    for (int x = cx - 3; x <= cx + 3; x++)
      if (x >= 0 && y >= 0 && x < width && y < height && (x - cx) * (x - cx) + (y - cy) * (y - cy) <= 10) pixels[y * width + x] = colour;
}
static void line(int x0, int y0, int x1, int y1) {
  int n = abs(x1 - x0) > abs(y1 - y0) ? abs(x1 - x0) : abs(y1 - y0);
  for (int i = 0; i <= n; i++) dot(x0 + (n ? (x1 - x0) * i / n : 0), y0 + (n ? (y1 - y0) * i / n : 0));
}

int main(void) {
  int window = ure_window_open("Paint", 480, 320), x = 0, y = 0;
  if (window < 0) { fprintf(stderr, "paint: no window: %s\n", strerror(-window)); return 1; }
  for (ure_event e; ure_window_event(window, &e, -1) == 1;) {
    int changed = 0;
    /* Handles everything that has arrived before drawing once. */
    do {
      switch (e.type) {
        case URE_CLOSE: printf("%d by %d\n", width, height); return 0;
        case URE_RESIZE: resize(e.width, e.height); changed = 1; break;
        case URE_POINTER_DOWN: dot(x = e.x, y = e.y); changed = 1; break;
        case URE_POINTER_MOVE:
          if (e.buttons & 1) { line(x, y, e.x, e.y); x = e.x; y = e.y; changed = 1; }
          break;
        case URE_TEXT:
          if (e.text[0] >= '1' && e.text[0] <= '4') colour = colours[e.text[0] - '1'];
          else if (e.text[0] == 'c') { for (int i = 0; i < width * height; i++) pixels[i] = 0xffffffff; changed = 1; }
          break;
      }
    } while (ure_window_event(window, &e, 0) == 1);
    if (changed && ure_window_present(window, pixels, width, height) < 0) return 1;
  }
  return 1;
}
