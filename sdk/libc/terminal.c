/* Terminals: modes, size and the group in the foreground. */
#include "ure.h"
#include <stdarg.h>
#include <string.h>
#include <sys/ioctl.h>
#include <termios.h>
#include <unistd.h>

static const cc_t KEYS[] = {[VINTR] = 3, [VQUIT] = 28, [VERASE] = 127, [VKILL] = 21, [VEOF] = 4, [VSTART] = 17, [VSTOP] = 19, [VSUSP] = 26, [VREPRINT] = 18, [VDISCARD] = 15, [VWERASE] = 23, [VLNEXT] = 22};
int tcgetattr(int fd, struct termios *t) {
  struct ure_tty_mode m;
  int r = result(ure_tty_mode(fd, 0, &m));
  if (r < 0) return r;
  *t = (struct termios){.c_iflag = IXON | IUTF8 | (m.cr_to_nl ? ICRNL : 0), .c_oflag = m.nl_to_crnl ? OPOST | ONLCR : 0, .c_cflag = CS8 | CREAD | B38400,
    .c_lflag = IEXTEN | ECHOE | ECHOK | ECHOCTL | ECHOKE | (m.signals ? ISIG : 0) | (m.canonical ? ICANON : 0) | (m.echo ? ECHO : 0), .c_ispeed = B38400, .c_ospeed = B38400};
  memcpy(t->c_cc, KEYS, sizeof KEYS);
  t->c_cc[VMIN] = m.min; t->c_cc[VTIME] = m.time;
  return 0;
}
int tcsetattr(int fd, int when, const struct termios *t) {
  if (when < TCSANOW || when > TCSAFLUSH) { errno = EINVAL; return -1; }
  struct ure_tty_mode m = {.echo = !!(t->c_lflag & ECHO), .canonical = !!(t->c_lflag & ICANON), .signals = !!(t->c_lflag & ISIG), .cr_to_nl = !!(t->c_iflag & ICRNL),
    .nl_to_crnl = (t->c_oflag & (OPOST | ONLCR)) == (OPOST | ONLCR), .min = t->c_cc[VMIN], .time = t->c_cc[VTIME]};
  return result(ure_tty_mode(fd, 1, &m));
}
static int is_terminal(int fd) { struct ure_tty_mode m; return result(ure_tty_mode(fd, 0, &m)); }
int tcsendbreak(int fd, int n) { (void)n; return is_terminal(fd); }
int tcdrain(int fd) { return is_terminal(fd); }
int tcflush(int fd, int n) { (void)n; return is_terminal(fd); }
int tcflow(int fd, int n) { (void)n; return is_terminal(fd); }
void cfmakeraw(struct termios *t) {
  t->c_iflag &= ~(IGNBRK | BRKINT | PARMRK | ISTRIP | INLCR | IGNCR | ICRNL | IXON);
  t->c_oflag &= ~OPOST;
  t->c_lflag &= ~(ECHO | ECHONL | ICANON | ISIG | IEXTEN);
  t->c_cc[VMIN] = 1; t->c_cc[VTIME] = 0;
}
speed_t cfgetispeed(const struct termios *t) { return t->c_ispeed; }
speed_t cfgetospeed(const struct termios *t) { return t->c_ospeed; }
int cfsetispeed(struct termios *t, speed_t s) { t->c_ispeed = s; return 0; }
int cfsetospeed(struct termios *t, speed_t s) { t->c_ospeed = s; return 0; }
int cfsetspeed(struct termios *t, speed_t s) { t->c_ispeed = t->c_ospeed = s; return 0; }

pid_t tcgetpgrp(int fd) { return result(ure_tty_group(fd, UNCHANGED)); }
int tcsetpgrp(int fd, pid_t group) { return result(ure_tty_group(fd, group)) < 0 ? -1 : 0; }
int ttyname_r(int fd, char *to, size_t size) { char name[32]; if (is_terminal(fd) < 0) return errno; int n = ure_fd_path(fd, name, sizeof name); if (n < 0) return -n; if (size <= (size_t)n) return ERANGE; memcpy(to, name, n); to[n] = 0; return 0; }
char *ttyname(int fd) { static char name[32]; int e = ttyname_r(fd, name, sizeof name); if (e) { errno = e; return NULL; } return name; }
char *ctermid(char *to) { static char own[16]; return strcpy(to ? to : own, "/dev/tty"); }

int libc_ioctl(int, int, ...) __asm__("ioctl");
int ioctl(int fd, int what, ...) {
  va_list list;
  va_start(list, what);
  void *p = va_arg(list, void *);
  va_end(list);
  int size[2];
  switch (what) {
    case TIOCGWINSZ: if (result(ure_tty_size(fd, size)) < 0) return -1; *(struct winsize *)p = (struct winsize){.ws_col = size[0], .ws_row = size[1]}; return 0;
    /* The window decides about its size. */
    case TIOCSWINSZ: errno = ENOTSUP; return -1;
    case TIOCGPGRP: return (*(pid_t *)p = tcgetpgrp(fd)) < 0 ? -1 : 0;
    case TIOCSPGRP: return tcsetpgrp(fd, *(pid_t *)p);
    default: return libc_ioctl(fd, what, p);
  }
}
