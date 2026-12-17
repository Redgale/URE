/* The one function of toybox's lib/net.c that has nothing to do with networks. */
#include "toys.h"
int xpoll(struct pollfd *fds, int nfds, int timeout) {
  long long now, then = timeout > 0 ? millitime() : 0;
  for (;;) {
    int i = poll(fds, nfds, timeout);
    if (i >= 0 || toys.signal) return i;
    if (errno != EINTR && errno != ENOMEM) perror_exit("xpoll");
    if (timeout > 0) { now = millitime(); timeout -= now - then; if (timeout < 0) timeout = 0; then = now; }
  }
}
