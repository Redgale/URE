/* Calls main with its arguments, like the function of this name in wasi-libc. That one lets a program without a main that it
   knows link, and then trap when it starts. This one needs __main_argc_argv, which is Clang's name for a main with two
   arguments. The linker takes the one in environment.c if a program has none. */
#include <stdlib.h>
#include <sysexits.h>
#include <wasi/api.h>
int __main_argc_argv(int, char **);
int __main_void(void) {
  size_t count, size;
  if (__wasi_args_sizes_get(&count, &size)) _Exit(EX_OSERR);
  char **argv = calloc(count + 1, sizeof *argv), *text = malloc(size + 1);
  if (!argv || !text) _Exit(EX_SOFTWARE);
  if (__wasi_args_get((uint8_t **)argv, (uint8_t *)text)) _Exit(EX_OSERR);
  return __main_argc_argv(count, argv);
}
