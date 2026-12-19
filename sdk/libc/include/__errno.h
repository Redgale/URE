/* Instead of the C library's header, which declares errno as a thread-local variable. In the library it is an ordinary one. */
#ifndef URE_ERRNO_H
#define URE_ERRNO_H
#ifdef __cplusplus
extern "C" {
#endif
int *__errno_location(void) __attribute__((const));
#define errno (*__errno_location())
#ifdef __cplusplus
}
#endif
#endif
