#include_next <sys/wait.h>
#ifndef URE_JDK_WAIT
#define URE_JDK_WAIT
#include <signal.h>
#ifdef __cplusplus
extern "C" {
#endif
typedef enum { P_ALL, P_PID, P_PGID } idtype_t;
#define WEXITED 4
int waitid(idtype_t, id_t, siginfo_t *, int);
#ifdef __cplusplus
}
#endif
#endif
