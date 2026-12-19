/* libffi's interface, as programs use it: calls whose types are known only when the program runs, and functions made then.
   URE's own implementation is sdk/libc/ffi.c, in libffi.a. Link with -lffi. Raw and Go closures and complex numbers are not here. */
#ifndef URE_FFI_H
#define URE_FFI_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
#define FFI_TYPE_VOID 0
#define FFI_TYPE_INT 1
#define FFI_TYPE_FLOAT 2
#define FFI_TYPE_DOUBLE 3
#define FFI_TYPE_LONGDOUBLE 4
#define FFI_TYPE_UINT8 5
#define FFI_TYPE_SINT8 6
#define FFI_TYPE_UINT16 7
#define FFI_TYPE_SINT16 8
#define FFI_TYPE_UINT32 9
#define FFI_TYPE_SINT32 10
#define FFI_TYPE_UINT64 11
#define FFI_TYPE_SINT64 12
#define FFI_TYPE_STRUCT 13
#define FFI_TYPE_POINTER 14
#define FFI_TYPE_COMPLEX 15
#define FFI_TYPE_LAST FFI_TYPE_COMPLEX
#define FFI_CLOSURES 1
#define FFI_GO_CLOSURES 0
#define FFI_NATIVE_RAW_API 0
#define FFI_SIZEOF_ARG 4
#define FFI_FN(f) ((void (*)(void))(f))

typedef unsigned long ffi_arg;
typedef signed long ffi_sarg;
typedef struct _ffi_type { size_t size; unsigned short alignment, type; struct _ffi_type **elements; } ffi_type;
extern ffi_type ffi_type_void, ffi_type_uint8, ffi_type_sint8, ffi_type_uint16, ffi_type_sint16, ffi_type_uint32, ffi_type_sint32, ffi_type_uint64, ffi_type_sint64, ffi_type_float, ffi_type_double, ffi_type_longdouble, ffi_type_pointer;
#define ffi_type_uchar ffi_type_uint8
#define ffi_type_schar ffi_type_sint8
#define ffi_type_ushort ffi_type_uint16
#define ffi_type_sshort ffi_type_sint16
#define ffi_type_uint ffi_type_uint32
#define ffi_type_sint ffi_type_sint32
#define ffi_type_ulong ffi_type_uint32
#define ffi_type_slong ffi_type_sint32

typedef enum { FFI_OK = 0, FFI_BAD_TYPEDEF, FFI_BAD_ABI, FFI_BAD_ARGTYPE } ffi_status;
typedef enum ffi_abi { FFI_FIRST_ABI = 0, FFI_WASM32, FFI_LAST_ABI, FFI_DEFAULT_ABI = FFI_WASM32 } ffi_abi;
/* `through` is the function that makes calls of this type, and `fixed` the number of arguments before those of a variadic function. */
typedef struct { ffi_abi abi; unsigned nargs; ffi_type **arg_types, *rtype; unsigned bytes, flags, fixed; int through; } ffi_cif;
ffi_status ffi_prep_cif(ffi_cif *, ffi_abi, unsigned nargs, ffi_type *rtype, ffi_type **atypes);
ffi_status ffi_prep_cif_var(ffi_cif *, ffi_abi, unsigned nfixedargs, unsigned ntotalargs, ffi_type *rtype, ffi_type **atypes);
void ffi_call(ffi_cif *, void (*fn)(void), void *rvalue, void **avalue);
ffi_status ffi_get_struct_offsets(ffi_abi, ffi_type *struct_type, size_t *offsets);

/* A made function is a place in the program's table, which `code` names; variadic ones cannot be made. */
typedef struct { int place; ffi_cif *cif; void (*fun)(ffi_cif *, void *, void **, void *); void *user_data; void *code; } ffi_closure;
void *ffi_closure_alloc(size_t, void **code);
void ffi_closure_free(void *);
ffi_status ffi_prep_closure_loc(ffi_closure *, ffi_cif *, void (*fun)(ffi_cif *, void *, void **, void *), void *user_data, void *code);
ffi_status ffi_prep_closure(ffi_closure *, ffi_cif *, void (*fun)(ffi_cif *, void *, void **, void *), void *user_data);
#ifdef __cplusplus
}
#endif
#endif
