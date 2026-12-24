/* URE's system calls, as far as libure.a uses them. They return a number, or a negative error code. */
#include <errno.h>
#include <stddef.h>
#include <stdint.h>
#include <sys/types.h>
#define IMPORT(name) __attribute__((import_module("ure_v0"), import_name(name)))
#define UNCHANGED (-1)
/* The program gets the descriptors below closed_from that exec would keep, and instead of those in fds[][0] what is in fds[][1]: one of ours, or -1 for none. */
IMPORT("spawn_with") int ure_spawn_with(const char *argv, size_t argv_length, const char *env, size_t env_length, const char *cwd, size_t cwd_length, int closed_from, const int (*fds)[2], int n);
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
struct rlimit;
/* The path is relative to an open directory. Without one (n = 0) the open file itself is meant. */
IMPORT("chmod") int ure_change_mode(int dir, const char *path, size_t n, mode_t);
IMPORT("mkfifo") int ure_make_pipe(int dir, const char *path, size_t n, mode_t);
IMPORT("umask") int ure_umask(int to);
IMPORT("priority") int ure_priority(int which, int who, int set, int value);
/* How many bytes the browser lets URE store, and how many of them are free. */
IMPORT("space") int ure_space(unsigned long long sizes[2]);
/* Says where the program works now, for those who look at it. */
IMPORT("chdir") int ure_tell_folder(const char *path, size_t n);
IMPORT("cuts") int ure_cuts(int fd, int on);
/* For the next file or directory that is made, because WASI's own calls have no place for it. */
IMPORT("next_mode") int ure_next_mode(mode_t);
IMPORT("limit") int ure_limit(int what, int set, struct rlimit *l);
IMPORT("sync") int ure_sync(void);
IMPORT("fd_path") int ure_fd_path(int fd, char *to, size_t size);
/* Whose: 0 the process's, 1 the open file's, 2 flock. What: 0 shared, 1 alone, 2 none. */
IMPORT("lock") int ure_lock(int fd, int whose, int64_t start, int64_t length, int what, int wait);
struct ure_locked { int64_t start, length; int alone; };
/* Who holds a lock in the way, or 0. */
IMPORT("locked_by") int ure_locked_by(int fd, int whose, int64_t start, int64_t length, int alone, struct ure_locked *);
struct ure_tty_mode { uint8_t echo, canonical, signals, cr_to_nl, nl_to_crnl, min, time; };
IMPORT("tty_mode") int ure_tty_mode(int fd, int set, struct ure_tty_mode *);
IMPORT("tty_size") int ure_tty_size(int fd, int columns_and_rows[2]);
/* Threads (threads.c, crates/runtime/src/threads.js). Waiting ends with 0 when woken, 1 when the time is up (ms < 0: never), 2 for a signal. */
IMPORT("thread_start") int ure_thread_start(void *stack, void *thread);
IMPORT("thread_wait") int ure_thread_wait(const volatile void *at, double ms, int until_signal);
/* Whether the caller should leave its turn to others, which it can do only by `ure_thread_yield`. */
IMPORT("thread_wake") int ure_thread_wake(const volatile void *at, int n);
IMPORT("thread_yield") void ure_thread_yield(void);
/* What a thread computed, in ms: by its number, or that of the first thread for one that is not known. 0: all together. */
IMPORT("thread_ms") double ure_thread_ms(const void *thread);
IMPORT("thread_exit") _Noreturn void ure_thread_exit(void);
IMPORT("eventfd") int ure_eventfd(unsigned count, int semaphore);
/* libffi (ffi.c, ffi.js): a function in the table that calls others of a signature, and made functions. */
IMPORT("ffi_through") int ure_ffi_through(const char *signature, size_t length);
IMPORT("ffi_reserve") int ure_ffi_reserve(void);
IMPORT("ffi_make") int ure_ffi_make(const char *signature, size_t length, int place, void *data, void (*entry)(void));
IMPORT("ffi_release") void ure_ffi_release(int place);
static inline int result(int r) { if (r >= 0) return r; errno = -r; return -1; }
