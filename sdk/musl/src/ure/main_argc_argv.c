extern char **__environ;
/* The name of a main with three parameters. Declared so, because Clang would rename a function called main. */
int main_with_environment(int, char **, char **) __asm__("main");
int __main_argc_argv(int argc, char **argv) { return main_with_environment(argc, argv, __environ); }
