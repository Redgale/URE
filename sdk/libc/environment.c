/* For programs whose main takes the environment as a third argument, as is common on Unix. Clang for WebAssembly does not
   know that form and gives it no special name. */
extern char **environ;
int with_environment(int, char **, char **) __asm__("main");
int __main_argc_argv(int argc, char **argv) { return with_environment(argc, argv, environ); }
