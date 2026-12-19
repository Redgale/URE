/* libffi for WebAssembly. A call of a type known only now goes through a function made for that type (crates/runtime/src/ffi.rs),
   which takes the arguments from slots of 8 bytes. The types are passed as Clang passes them: integers of up to 32 bits as i32,
   long double as two i64, and a structure with one value inside as that value. Other structures pass as the address of a copy,
   and are returned through an address given first. A variadic function takes the address of its variable arguments, laid out
   in memory, last. */
#include "ure.h"
#include <ffi.h>
#include <stdlib.h>
#include <string.h>

ffi_type ffi_type_void = {1, 1, FFI_TYPE_VOID, NULL}, ffi_type_uint8 = {1, 1, FFI_TYPE_UINT8, NULL}, ffi_type_sint8 = {1, 1, FFI_TYPE_SINT8, NULL},
  ffi_type_uint16 = {2, 2, FFI_TYPE_UINT16, NULL}, ffi_type_sint16 = {2, 2, FFI_TYPE_SINT16, NULL}, ffi_type_uint32 = {4, 4, FFI_TYPE_UINT32, NULL},
  ffi_type_sint32 = {4, 4, FFI_TYPE_SINT32, NULL}, ffi_type_uint64 = {8, 8, FFI_TYPE_UINT64, NULL}, ffi_type_sint64 = {8, 8, FFI_TYPE_SINT64, NULL},
  ffi_type_float = {4, 4, FFI_TYPE_FLOAT, NULL}, ffi_type_double = {8, 8, FFI_TYPE_DOUBLE, NULL}, ffi_type_longdouble = {16, 16, FFI_TYPE_LONGDOUBLE, NULL},
  ffi_type_pointer = {4, 4, FFI_TYPE_POINTER, NULL};

/* Lays out a structure that has not been yet, as C does. */
static ffi_status lay_out(ffi_type *t) {
  if (t->type == FFI_TYPE_COMPLEX || t->type > FFI_TYPE_LAST) return FFI_BAD_TYPEDEF;
  if (t->type != FFI_TYPE_STRUCT || t->size) return FFI_OK;
  if (!t->elements || !t->elements[0]) return FFI_BAD_TYPEDEF;
  size_t size = 0, align = 1;
  for (ffi_type **e = t->elements; *e; e++) {
    if ((*e)->type == FFI_TYPE_VOID || lay_out(*e)) return FFI_BAD_TYPEDEF;
    size = (size + (*e)->alignment - 1) / (*e)->alignment * (*e)->alignment + (*e)->size;
    if ((*e)->alignment > align) align = (*e)->alignment;
  }
  t->size = (size + align - 1) / align * align; t->alignment = align;
  return FFI_OK;
}
ffi_status ffi_get_struct_offsets(ffi_abi abi, ffi_type *t, size_t *offsets) {
  if (abi <= FFI_FIRST_ABI || abi >= FFI_LAST_ABI) return FFI_BAD_ABI;
  if (t->type != FFI_TYPE_STRUCT) return FFI_BAD_TYPEDEF;
  ffi_status s = lay_out(t);
  if (s || !offsets) return s;
  size_t at = 0;
  for (ffi_type **e = t->elements; *e; e++) { at = (at + (*e)->alignment - 1) / (*e)->alignment * (*e)->alignment; *offsets++ = at; at += (*e)->size; }
  return FFI_OK;
}

/* The value inside a structure that passes as one, or the type itself if it is no structure. */
static ffi_type *single(ffi_type *t) {
  while (t->type == FFI_TYPE_STRUCT) { if (!t->elements[0] || t->elements[1]) return NULL; t = t->elements[0]; }
  return t;
}
static int indirect(ffi_type *t) { return !single(t); }
static int returned_through(ffi_type *t) { ffi_type *s = single(t); return !s || s->type == FFI_TYPE_LONGDOUBLE; }
static const char *letters(ffi_type *t) {
  ffi_type *s = single(t);
  if (!s) return "i";
  switch (s->type) {
  case FFI_TYPE_UINT64: case FFI_TYPE_SINT64: return "j";
  case FFI_TYPE_FLOAT: return "f";
  case FFI_TYPE_DOUBLE: return "d";
  case FFI_TYPE_LONGDOUBLE: return "jj";
  default: return "i";
  }
}
/* What the WebAssembly function looks like, as ffi.rs reads it. */
static size_t signature(const ffi_cif *cif, char *to) {
  char *s = to;
  if (returned_through(cif->rtype) && cif->rtype->type != FFI_TYPE_VOID) *s++ = 'i';
  for (unsigned i = 0; i < cif->fixed; i++) for (const char *l = letters(cif->arg_types[i]); *l;) *s++ = *l++;
  if (cif->fixed < cif->nargs) *s++ = 'i';
  *s++ = ':';
  *s++ = cif->rtype->type == FFI_TYPE_VOID || returned_through(cif->rtype) ? 'v' : *letters(cif->rtype);
  return s - to;
}

static ffi_status prepare(ffi_cif *cif, ffi_abi abi, unsigned fixed, unsigned n, ffi_type *rtype, ffi_type **types) {
  if (abi <= FFI_FIRST_ABI || abi >= FFI_LAST_ABI) return FFI_BAD_ABI;
  if (!rtype || lay_out(rtype) || (n && !types) || n > 400) return FFI_BAD_TYPEDEF;
  for (unsigned i = 0; i < n; i++) {
    if (!types[i] || lay_out(types[i])) return FFI_BAD_TYPEDEF;
    if (types[i]->type == FFI_TYPE_VOID) return FFI_BAD_ARGTYPE;
    /* The caller promotes these, as C does. */
    if (i >= fixed && (types[i]->type == FFI_TYPE_FLOAT || (types[i]->type >= FFI_TYPE_UINT8 && types[i]->type <= FFI_TYPE_SINT16))) return FFI_BAD_ARGTYPE;
  }
  *cif = (ffi_cif){abi, n, types, rtype, 0, 0, fixed, 0};
  char s[2 * 400 + 8];
  size_t len = signature(cif, s);
  for (unsigned i = 0; i < n; i++) cif->bytes += strlen(letters(types[i])) * 8;
  return (cif->through = ure_ffi_through(s, len)) < 0 ? FFI_BAD_ABI : FFI_OK;
}
ffi_status ffi_prep_cif(ffi_cif *cif, ffi_abi abi, unsigned n, ffi_type *rtype, ffi_type **types) { return prepare(cif, abi, n, n, rtype, types); }
ffi_status ffi_prep_cif_var(ffi_cif *cif, ffi_abi abi, unsigned fixed, unsigned n, ffi_type *rtype, ffi_type **types) { return fixed > n ? FFI_BAD_ARGTYPE : prepare(cif, abi, fixed, n, rtype, types); }

/* A value in its slot or slots, widened as the function expects it. */
static uint64_t *put(uint64_t *slot, ffi_type *s, void *v) {
  int32_t i;
  switch (s->type) {
  case FFI_TYPE_SINT8: i = *(int8_t *)v; break;
  case FFI_TYPE_UINT8: i = *(uint8_t *)v; break;
  case FFI_TYPE_SINT16: i = *(int16_t *)v; break;
  case FFI_TYPE_UINT16: i = *(uint16_t *)v; break;
  case FFI_TYPE_UINT64: case FFI_TYPE_SINT64: case FFI_TYPE_DOUBLE: memcpy(slot, v, 8); return slot + 1;
  case FFI_TYPE_FLOAT: memcpy(slot, v, 4); return slot + 1;
  case FFI_TYPE_LONGDOUBLE: memcpy(slot, v, 16); return slot + 2;
  default: memcpy(&i, v, 4);
  }
  memcpy(slot, &i, 4);
  return slot + 1;
}
static size_t align(size_t at, ffi_type *t) { return (at + t->alignment - 1) / t->alignment * t->alignment; }
/* Structures passed by value are copied on this stack, as the function may change its copy. */
void ffi_call(ffi_cif *cif, void (*fn)(void), void *rvalue, void **avalue) {
  uint64_t slots[cif->bytes / 8 + 2], *s = slots, result[2] = {0};
  int through = returned_through(cif->rtype) && cif->rtype->type != FFI_TYPE_VOID;
  if (through) *s++ = (uintptr_t)(rvalue ? rvalue : cif->rtype->size > sizeof result ? __builtin_alloca(cif->rtype->size) : result);
  for (unsigned i = 0; i < cif->fixed; i++) {
    ffi_type *t = cif->arg_types[i], *one = single(t);
    if (one) { s = put(s, one, avalue[i]); continue; }
    void *copy = __builtin_alloca(t->size); memcpy(copy, avalue[i], t->size); *s++ = (uintptr_t)copy;
  }
  /* Variable arguments: each at the next place of its alignment, structures that are not one value as their address. */
  if (cif->fixed < cif->nargs) {
    size_t size = 0;
    for (unsigned i = cif->fixed; i < cif->nargs; i++) { ffi_type *t = single(cif->arg_types[i]) ? single(cif->arg_types[i]) : &ffi_type_pointer; size = align(size, t) + t->size; }
    char *rest = __builtin_alloca((size + 15) & ~(size_t)15);
    size = 0;
    for (unsigned i = cif->fixed; i < cif->nargs; i++) {
      ffi_type *t = cif->arg_types[i], *one = single(t), *as = one ? one : &ffi_type_pointer;
      void *v = avalue[i], *copy;
      if (!one) { copy = __builtin_alloca(t->size); memcpy(copy, v, t->size); v = &copy; }
      size = align(size, as); memcpy(rest + size, v, as->size); size += as->size;
    }
    *s++ = (uintptr_t)rest;
  }
  ((void (*)(void (*)(void), uint64_t *, uint64_t *))(uintptr_t)cif->through)(fn, slots, result);
  if (through || !rvalue || cif->rtype->type == FFI_TYPE_VOID) return;
  /* Integers smaller than a register fill one, as libffi's callers expect. */
  switch (single(cif->rtype)->type) {
  case FFI_TYPE_SINT8: *(ffi_sarg *)rvalue = (int8_t)result[0]; break;
  case FFI_TYPE_UINT8: *(ffi_arg *)rvalue = (uint8_t)result[0]; break;
  case FFI_TYPE_SINT16: *(ffi_sarg *)rvalue = (int16_t)result[0]; break;
  case FFI_TYPE_UINT16: *(ffi_arg *)rvalue = (uint16_t)result[0]; break;
  default: memcpy(rvalue, result, cif->rtype->size);
  }
}

/* Made functions put their arguments in slots and call this, which calls the closure's function as libffi does. */
static void enter(ffi_closure *c, uint64_t *slots, uint64_t *result) {
  ffi_cif *cif = c->cif;
  void *args[cif->nargs + 1], *out = result;
  if (returned_through(cif->rtype) && cif->rtype->type != FFI_TYPE_VOID) out = (void *)(uintptr_t)*(uint32_t *)slots++;
  for (unsigned i = 0; i < cif->nargs; i++) { args[i] = indirect(cif->arg_types[i]) ? (void *)(uintptr_t)*(uint32_t *)slots : slots; slots += strlen(letters(cif->arg_types[i])); }
  c->fun(cif, out, args, c->user_data);
}
void *ffi_closure_alloc(size_t size, void **code) {
  ffi_closure *c = calloc(1, size > sizeof *c ? size : sizeof *c);
  if (!c || (c->place = ure_ffi_reserve()) <= 0) { free(c); return NULL; }
  *code = c->code = (void *)(uintptr_t)c->place;
  return c;
}
void ffi_closure_free(void *c) { if (c) { ure_ffi_release(((ffi_closure *)c)->place); free(c); } }
ffi_status ffi_prep_closure_loc(ffi_closure *c, ffi_cif *cif, void (*fun)(ffi_cif *, void *, void **, void *), void *user_data, void *code) {
  if (cif->fixed != cif->nargs || (uintptr_t)code != (uintptr_t)c->place) return FFI_BAD_ABI;
  c->cif = cif; c->fun = fun; c->user_data = user_data;
  char s[2 * 400 + 8];
  size_t len = signature(cif, s);
  return ure_ffi_make(s, len, c->place, c, (void (*)(void))enter) < 0 ? FFI_BAD_ABI : FFI_OK;
}
ffi_status ffi_prep_closure(ffi_closure *c, ffi_cif *cif, void (*fun)(ffi_cif *, void *, void **, void *), void *user_data) { return ffi_prep_closure_loc(c, cif, fun, user_data, c->code); }
