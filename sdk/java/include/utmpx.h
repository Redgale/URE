#pragma once
#include <sys/time.h>
#include <sys/types.h>
/* Nobody logs in to URE, so the record of logins is empty. */
struct utmpx { short ut_type; pid_t ut_pid; char ut_line[32], ut_id[4], ut_user[32], ut_host[256]; struct timeval ut_tv; };
static inline void setutxent(void) {}
static inline void endutxent(void) {}
static inline struct utmpx *getutxent(void) { return 0; }
