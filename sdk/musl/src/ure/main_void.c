extern int __ure_argc;
extern char **__ure_argv;
int __main_argc_argv(int, char **);
int __main_void(void) { return __main_argc_argv(__ure_argc, __ure_argv); }
