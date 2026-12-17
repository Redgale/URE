/* URE's system calls, as far as libure.a uses them. They return a number, or a negative error code. */
#include <errno.h>
#include <stddef.h>
#include <stdint.h>
#include <sys/types.h>
#define IMPORT(name) __attribute__((import_module("ure_v0"), import_name(name)))
#define UNCHANGED (-1)
IMPORT("spawn") int ure_spawn(const char *argv, size_t argv_length, const char *env, size_t env_length, const char *cwd, size_t cwd_length, const int stdio[3]);
IMPORT("kill") int ure_kill(pid_t, int);
IMPORT("getpid") int ure_getpid(void);
IMPORT("getppid") int ure_getppid(void);
IMPORT("pipe") int ure_pipe(int fds[2]);
IMPORT("dup") int ure_dup(int fd, int to);
IMPORT("fork") int ure_fork(uintptr_t stack_goes_here);
IMPORT("exec") int ure_exec(const char *path, size_t path_length, const char *argv, size_t argv_length, const char *env, size_t env_length, const char *cwd, size_t cwd_length);
IMPORT("wait_for") int ure_wait_for(pid_t, int options, int *status);
IMPORT("close_on_exec") int ure_close_on_exec(int fd, int to);
IMPORT("dup_above") int ure_dup_above(int fd, int least, int close_on_exec);
IMPORT("group") int ure_group(pid_t, pid_t to);
IMPORT("signals") int ure_signals(int set, uint32_t handled, uint32_t ignored, uint32_t blocked);
IMPORT("take_signals") int ure_take_signals(void);
IMPORT("alarm") int ure_alarm(int ms);
IMPORT("pause") int ure_pause(void);
IMPORT("poll_signals") int ure_check_signals(void);
IMPORT("tty_group") int ure_tty_group(int fd, pid_t to);
IMPORT("max_fds") int ure_max_fds(int to);
IMPORT("sync") int ure_sync(void);
IMPORT("fd_path") int ure_fd_path(int fd, char *to, size_t size);
struct ure_tty_mode { uint8_t echo, canonical, signals, cr_to_nl, nl_to_crnl, min, time; };
IMPORT("tty_mode") int ure_tty_mode(int fd, int set, struct ure_tty_mode *);
IMPORT("tty_size") int ure_tty_size(int fd, int columns_and_rows[2]);
static inline int result(int r) { if (r >= 0) return r; errno = -r; return -1; }
