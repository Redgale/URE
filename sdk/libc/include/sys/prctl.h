/* Linux's calls for a process's own settings: in URE only the name of the calling thread, as pthread_setname_np keeps it. */
#ifndef URE_SYS_PRCTL_H
#define URE_SYS_PRCTL_H
#ifdef __cplusplus
extern "C" {
#endif
#define PR_SET_NAME 15
#define PR_GET_NAME 16
/* Anything else fails with EINVAL. */
int prctl(int, ...);
#ifdef __cplusplus
}
#endif
#endif
