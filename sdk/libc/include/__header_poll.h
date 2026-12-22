/* Linux's values, which are those of epoll as well: Java's selectors and libuv count on that. WASI's own differ. */
#ifndef __wasilibc___header_poll_h
#define __wasilibc___header_poll_h
#define POLLIN 0x001
#define POLLPRI 0x002
#define POLLOUT 0x004
#define POLLERR 0x008
#define POLLHUP 0x010
#define POLLNVAL 0x020
#define POLLRDNORM 0x040
#define POLLRDBAND 0x080
#define POLLWRNORM 0x100
#define POLLWRBAND 0x200
#define POLLRDHUP 0x2000
#endif
