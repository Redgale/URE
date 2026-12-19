/* WebAssembly has no processor state to look at. */
#pragma once
#include <signal.h>
typedef struct ucontext { int none; } ucontext_t;
