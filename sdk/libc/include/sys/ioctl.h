/* Adds what libure.a provides to the C library's header. */
#include_next <sys/ioctl.h>
#ifndef URE_SYS_IOCTL_H
#define URE_SYS_IOCTL_H
#ifdef __cplusplus
extern "C" {
#endif
struct winsize { unsigned short ws_row, ws_col, ws_xpixel, ws_ypixel; };
#define TIOCGWINSZ 0x5413
#define TIOCSWINSZ 0x5414
#define TIOCGPGRP 0x540F
#define TIOCSPGRP 0x5410
int ioctl(int, int, ...) __asm__("ure_ioctl");
#ifdef __cplusplus
}
#endif
#endif
