/* Adds what libure.a provides to the C library's header. */
#include_next <setjmp.h>
#ifndef URE_SETJMP_H
#define URE_SETJMP_H
#ifdef __cplusplus
extern "C" {
#endif
#include <signal.h>
/* A jump out of a signal handler ends it, and siglongjmp also restores which signals are held back. */
void ure_handler_left(void);
struct ure_sigjmp { jmp_buf to; int saved; sigset_t mask; };
typedef struct ure_sigjmp ure_sigjmp_buf[1];
#define sigjmp_buf ure_sigjmp_buf
#define sigsetjmp(env, save) ((env)->saved = (save), (env)->saved ? (void)sigprocmask(SIG_SETMASK, NULL, &(env)->mask) : (void)0, setjmp((env)->to))
#define siglongjmp(env, value) (ure_handler_left(), (env)->saved ? (void)sigprocmask(SIG_SETMASK, &(env)->mask, NULL) : (void)0, longjmp((env)->to, (value)))
#define longjmp(env, value) (ure_handler_left(), longjmp((env), (value)))
#ifdef __cplusplus
}
#endif
#endif
