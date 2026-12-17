#pragma once
#define LOG_PID 1
#define LOG_DAEMON 24
#define LOG_USER 8
static inline void openlog(const char *a, int b, int c) { (void)a; (void)b; (void)c; }
static inline void syslog(int a, const char *b, ...) { (void)a; (void)b; }
static inline void closelog(void) {}
#define LOG_AUTH 32
#include <stdarg.h>
static inline void vsyslog(int a, const char *b, va_list c) { (void)a; (void)b; (void)c; }
