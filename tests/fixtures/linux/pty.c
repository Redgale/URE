/* Pseudo-terminals: one end for a program that thinks it has a screen, one for the program that plays the screen. Prints the same on
   Linux and in URE, prepared for true children (ADR 0047). */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <pty.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/stat.h>
#include <sys/sysmacros.h>
#include <sys/wait.h>
#include <termios.h>
#include <unistd.h>
#define SAY(...) (printf(__VA_ARGS__), fflush(stdout))
#define TRY(x) do { errno = 0; int r_ = (x); SAY("%s: %d%s%s\n", #x, r_ < 0 ? -1 : 0, r_ < 0 ? " " : "", r_ < 0 ? strerrorname_np(errno) : ""); } while (0)
#ifdef __wasm__
#define strerrorname_np name_of
static const char *name_of(int e) { return e == EIO ? "EIO" : e == ENOTTY ? "ENOTTY" : e == EAGAIN ? "EAGAIN" : e == ENOENT ? "ENOENT" : e == ENXIO ? "ENXIO" : e == EPERM ? "EPERM" : e == EINVAL ? "EINVAL" : strerror(e); }
#endif
static volatile sig_atomic_t got; static void note(int s) { got = s; }
/* What has been read, so that it can be seen. */
static void show(const char *what, const char *b, ssize_t n) { SAY("%s: ", what); if (n < 0) { SAY("%s\n", strerrorname_np(errno)); return; } for (ssize_t i = 0; i < n; i++) if (b[i] < 32 || b[i] == 127) printf("<%d>", b[i]); else putchar(b[i]); SAY(" (%zd)\n", n); }
static void get(const char *what, int f) { char b[256]; ssize_t n = read(f, b, sizeof b); show(what, b, n); }
/* Until this has come, since it may come in pieces. */
static void expect(const char *what, int f, const char *end) { char b[4096]; size_t n = 0; ssize_t r; while (n < sizeof b - 1 && (r = read(f, b + n, sizeof b - 1 - n)) > 0) { n += r; b[n] = 0; if (strstr(b, end)) break; } show(what, b, n); }
static int events(int f, int ms) { struct pollfd p = { f, POLLIN | POLLOUT, 0 }; poll(&p, 1, ms); return p.revents; }

static void ends(void)
{
	SAY("== the two ends\n");
	int m = posix_openpt(O_RDWR | O_NOCTTY), s; struct stat st, by; char name[64], link[64], at[64]; struct winsize w; TRY(m);
	fstat(m, &st); SAY("the screen's end: %d,%d a terminal %d\n", major(st.st_rdev), minor(st.st_rdev), isatty(m));
	ptsname_r(m, name, sizeof name); SAY("%.9s number %d\n", name, atoi(name + 9) >= 0);
	errno = 0; s = open(name, O_RDWR | O_NOCTTY); SAY("locked: %d %s\n", s, strerrorname_np(errno)); TRY(grantpt(m)); TRY(unlockpt(m)); s = open(name, O_RDWR | O_NOCTTY); TRY(s);
	fstat(s, &st); stat(name, &by); SAY("%d,%d %o; the same by name %d; ttyname %d\n", major(st.st_rdev), minor(st.st_rdev) == atoi(name + 9), st.st_mode, st.st_ino == by.st_ino && st.st_rdev == by.st_rdev, !strcmp(ttyname(s), name));
	/* grep and others look so whether they write to /dev/null. Terminals have a file system of their own. */
	struct stat null, dot; stat("/dev/null", &null); stat(".", &dot); SAY("file systems of their own: %d %d %d\n", st.st_dev != null.st_dev, st.st_dev != dot.st_dev, null.st_dev != dot.st_dev);
	snprintf(link, sizeof link, "/proc/self/fd/%d", s); ssize_t n = readlink(link, at, sizeof at - 1); at[n] = 0; SAY("link %d; ", !strcmp(at, name)); snprintf(link, sizeof link, "/proc/self/fd/%d", m); n = readlink(link, at, sizeof at - 1); at[n] = 0; SAY("%s\n", strrchr(at, '/'));
	ioctl(s, TIOCGWINSZ, &w); SAY("size %d %d\n", w.ws_row, w.ws_col); w.ws_row = 12; w.ws_col = 34; TRY(ioctl(m, TIOCSWINSZ, &w)); memset(&w, 0, sizeof w); ioctl(s, TIOCGWINSZ, &w); SAY("size %d %d\n", w.ws_row, w.ws_col);

	SAY("== lines\n");
	write(m, "ab\x7f" "c\nnext", 9); get("typed", s); get("seen", m); int left; ioctl(s, FIONREAD, &left); SAY("a line that has not ended: %d\n", left);
	write(m, "\x17word\x15" "end\x04", 10); get("edited", s); get("seen", m); write(m, "\x04", 1); get("the end", s);
	write(s, "one\ntwo\n", 8); get("printed", m);
	SAY("nothing to read %x %x\n", events(m, 0), events(s, 0)); write(m, "x\n", 2); SAY("a line %x\n", events(s, 100)); ioctl(s, FIONREAD, &left); SAY("%d bytes wait\n", left); tcflush(s, TCIFLUSH); SAY("thrown away %x\n", events(s, 0)); get("echo", m);
	fcntl(m, F_SETFL, O_NONBLOCK); get("nothing", m); fcntl(m, F_SETFL, 0);

	SAY("== modes\n");
	struct termios t, u; TRY(tcgetattr(s, &t)); SAY("keys %d %d %d %d %d %d\n", t.c_cc[VINTR], t.c_cc[VERASE], t.c_cc[VKILL], t.c_cc[VEOF], t.c_cc[VSUSP], t.c_cc[VWERASE]); SAY("speed %d\n", cfgetospeed(&t) == B38400);
	t.c_cc[VERASE] = '#'; t.c_cc[VEOF] = 0; t.c_lflag &= ~ECHO; t.c_iflag |= IXOFF; TRY(tcsetattr(s, TCSANOW, &t)); tcgetattr(m, &u); SAY("the other end says so too: %d\n", !memcmp(t.c_cc, u.c_cc, 17) && t.c_lflag == u.c_lflag && t.c_iflag == u.c_iflag && t.c_oflag == u.c_oflag);
	write(m, "abc#\x7f\x04\n", 7); get("other keys", s); cfmakeraw(&t); tcsetattr(s, TCSANOW, &t); write(m, "\x03\r", 2); get("raw", s); write(s, "a\nb", 3); get("raw", m); t.c_cc[VMIN] = 0; t.c_cc[VTIME] = 1; tcsetattr(s, TCSANOW, &t); get("after a time", s);

	SAY("== the end\n");
	write(s, "last", 4); close(s); SAY("%x\n", events(m, 100)); get("what was left", m); get("then", m); s = open(name, O_RDWR | O_NOCTTY); write(s, "again", 5); get("opened again", m);
	close(m); SAY("%x\n", events(s, 100)); get("without a screen", s); errno = 0; write(s, "x", 1); SAY("%s\n", strerrorname_np(errno)); close(s); struct stat gone; SAY("%d\n", stat(name, &gone));
}
static void sessions(void)
{
	SAY("== sessions\n");
	int m, st; char b[64]; pid_t p = forkpty(&m, 0, 0, &(struct winsize){ .ws_row = 5, .ws_col = 50 });
	if (!p) {
		signal(SIGWINCH, note); int own = open("/dev/tty", O_RDWR); struct winsize w;
		SAY("leader %d, terminal %d, in front %d, session %d\n", getsid(0) == getpid(), own >= 0, tcgetpgrp(0) == getpgrp(), tcgetsid(0) == getpid());
		while (got != SIGWINCH) usleep(5000);
		ioctl(0, TIOCGWINSZ, &w); SAY("now %d %d\n", w.ws_row, w.ws_col);
		pid_t c = fork(); if (!c) { setpgid(0, 0); signal(SIGTTOU, SIG_IGN); tcsetpgrp(0, getpid()); SAY("a child waits\n"); pause(); _exit(1); }
		waitpid(c, &st, 0); signal(SIGTTOU, SIG_IGN); tcsetpgrp(0, getpgrp()); SAY("ended by %d\n", WTERMSIG(st));
		c = fork(); if (!c) { errno = 0; ioctl(0, TIOCSCTTY, 0); SAY("no leader: %s\n", strerrorname_np(errno)); setsid(); errno = 0; int f = open("/dev/tty", O_RDWR); SAY("without a terminal: %d %s\n", f, strerrorname_np(errno)); errno = 0; ioctl(0, TIOCSCTTY, 0); SAY("another's: %s\n", strerrorname_np(errno)); _exit(0); }
		waitpid(c, &st, 0); signal(SIGHUP, note); SAY("the last line\n"); while (got != SIGHUP) usleep(5000);
		/* Nobody sees what this prints. */
		_exit(got == SIGHUP ? 9 : 8);
	}
	expect("child", m, "session 1\r\n"); ioctl(m, TIOCSWINSZ, &(struct winsize){ .ws_row = 6, .ws_col = 60 }); expect("child", m, "waits\r\n"); write(m, "\x03", 1); expect("child", m, "last line\r\n");
	SAY("still there %d\n", waitpid(p, &st, WNOHANG)); close(m); waitpid(p, &st, 0); SAY("heard of the end: %d\n", WIFEXITED(st) ? WEXITSTATUS(st) : -WTERMSIG(st));
	/* When the leader ends, those in front hear of it, and the screen's end finds nobody. */
	int tells[2]; pipe(tells);
	if (!(p = forkpty(&m, 0, 0, 0))) { close(tells[0]); if (!fork()) { signal(SIGHUP, note); write(tells[1], "r", 1); for (int i = 0; i < 400 && !got; i++) usleep(5000); int f = open("/dev/tty", O_RDWR); snprintf(b, sizeof b, "signal %d, terminal %d", got, f); write(tells[1], b, strlen(b)); _exit(0); } char c; (void) c; usleep(100000); _exit(3); }
	close(tells[1]); read(tells[0], b, 1); waitpid(p, &st, 0); SAY("leader %d\n", WEXITSTATUS(st)); usleep(100000); ssize_t n = read(tells[0], b, sizeof b); show("the one in front", b, n); get("nobody", m); close(m);
	/* Who may open it can be changed, by its name and by a descriptor. */
	{ int m = posix_openpt(O_RDWR | O_NOCTTY), f; struct stat q; char name[32]; grantpt(m); unlockpt(m); ptsname_r(m, name, sizeof name); f = open(name, O_RDWR | O_NOCTTY); SAY("chmod %d", chmod(name, 0600)); fstat(f, &q); SAY(" %o", q.st_mode & 0777); SAY(", %d", fchmod(f, 0640)); stat(name, &q); SAY(" %o\n", q.st_mode & 0777); close(f); close(m); }
	/* Without lines, a read takes all that was typed. */
	{ int m, f; struct termios t; char b[32]; openpty(&m, &f, 0, 0, 0); tcgetattr(f, &t); cfmakeraw(&t); tcsetattr(f, TCSANOW, &t); write(m, "a\nb", 3); write(m, "\rc", 2); usleep(20000); SAY("raw: %d, ", (int) read(f, b, 2)); SAY("%d\n", (int) read(f, b, sizeof b)); close(f); close(m); }
	/* A shell in there. */
	if (!(p = forkpty(&m, 0, 0, 0))) { setenv("PS1", "> ", 1); execl("/bin/sh", "sh", "-c", "stty size; tty | cut -c1-9; test -t 1 && echo a terminal; read x; echo \"got $x\"", (char *) 0); _exit(127); }
	expect("shell", m, "a terminal\r\n"); write(m, "words\n", 6); expect("shell", m, "got words\r\n"); waitpid(p, &st, 0); SAY("%d\n", WEXITSTATUS(st)); close(m);
}
int main(void) { signal(SIGHUP, SIG_DFL); ends(); sessions(); return 0; }
