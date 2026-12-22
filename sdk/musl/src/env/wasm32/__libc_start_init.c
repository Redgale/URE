/* The linker makes one function that runs all constructors. */
void __wasm_call_ctors(void);
void __libc_start_init(void) { __wasm_call_ctors(); }
