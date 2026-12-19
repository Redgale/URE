/* libffi: calls whose types are known only when the program runs, and functions made then. The output is that on Linux. */
#include <ffi.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define IS(c) do { if (!(c)) { printf("line %d: %s\n", __LINE__, #c); exit(1); } } while (0)
static int add(int a, int b) { return a + b; }
static double mixed(char c, short s, int i, long long l, float f, double d, void *p) { return c + s * 10 + i * 100 + l * 1000 + f / 2 + d / 4 + (p ? 0.125 : 0); }
static long sum12(int a, int b, int c, int d, int e, int f, int g, int h, int i, int j, int k, int l) { return a + b * 2 + c * 3 + d * 4 + e * 5 + f * 6 + g * 7 + h * 8 + i * 9 + j * 10 + k * 11 + l * 12; }
static signed char minus(void) { return -3; }
static unsigned char big(void) { return 250; }
static unsigned short wide(void) { return 65000; }
static long long shift(long long v, int by) { return v << by; }
static float halve(float f) { return f / 2; }
struct P { int a; double b; char c; };
static struct P join(struct P x, struct P y) { x.a += y.a; x.b *= y.b; x.c = y.c; y.a = 99; return x; }
struct One { float x; };
static struct One twice(struct One o) { o.x *= 2; return o; }
static void into(int *at, int v) { *at = v; }

static ffi_type *p_fields[] = {&ffi_type_sint32, &ffi_type_double, &ffi_type_sint8, NULL}, *one_fields[] = {&ffi_type_float, NULL};
static ffi_type p_type = {0, 0, FFI_TYPE_STRUCT, p_fields}, one_type = {0, 0, FFI_TYPE_STRUCT, one_fields};

static void calls(void) {
  ffi_cif cif; ffi_arg r;
  ffi_type *two_ints[] = {&ffi_type_sint32, &ffi_type_sint32};
  int a = 3, b = 4; void *v[12] = {&a, &b};
  IS(ffi_prep_cif(&cif, FFI_DEFAULT_ABI, 2, &ffi_type_sint32, two_ints) == FFI_OK); ffi_call(&cif, FFI_FN(add), &r, v); printf("%d ", (int)r);
  a = -10; ffi_call(&cif, FFI_FN(add), &r, v); printf("%d\n", (int)r);

  ffi_type *m[] = {&ffi_type_sint8, &ffi_type_sint16, &ffi_type_sint32, &ffi_type_sint64, &ffi_type_float, &ffi_type_double, &ffi_type_pointer};
  char c = 1; short s = 2; int i = 3; long long l = 4; float f = 5; double d = 6, out; void *p = &c;
  void *mv[] = {&c, &s, &i, &l, &f, &d, &p};
  IS(ffi_prep_cif(&cif, FFI_DEFAULT_ABI, 7, &ffi_type_double, m) == FFI_OK); ffi_call(&cif, FFI_FN(mixed), &out, mv); printf("%.3f ", out);

  ffi_type *twelve[12]; int n[12];
  for (int k = 0; k < 12; k++) { twelve[k] = &ffi_type_sint32; n[k] = k + 1; v[k] = &n[k]; }
  IS(ffi_prep_cif(&cif, FFI_DEFAULT_ABI, 12, &ffi_type_slong, twelve) == FFI_OK); ffi_call(&cif, FFI_FN(sum12), &r, v); printf("%ld ", (long)r);

  IS(ffi_prep_cif(&cif, FFI_DEFAULT_ABI, 0, &ffi_type_sint8, NULL) == FFI_OK); ffi_call(&cif, FFI_FN(minus), &r, NULL); printf("%ld ", (long)(ffi_sarg)r);
  IS(ffi_prep_cif(&cif, FFI_DEFAULT_ABI, 0, &ffi_type_uint8, NULL) == FFI_OK); ffi_call(&cif, FFI_FN(big), &r, NULL); printf("%lu ", (unsigned long)r);
  IS(ffi_prep_cif(&cif, FFI_DEFAULT_ABI, 0, &ffi_type_uint16, NULL) == FFI_OK); ffi_call(&cif, FFI_FN(wide), &r, NULL); printf("%lu ", (unsigned long)r);

  ffi_type *ls[] = {&ffi_type_sint64, &ffi_type_sint32}; long long big_one = 0x123456789LL, shifted; int by = 8; void *lv[] = {&big_one, &by};
  IS(ffi_prep_cif(&cif, FFI_DEFAULT_ABI, 2, &ffi_type_sint64, ls) == FFI_OK); ffi_call(&cif, FFI_FN(shift), &shifted, lv); printf("%llx ", shifted);
  ffi_type *fl[] = {&ffi_type_float}; float h = 7, halved; void *fv[] = {&h};
  IS(ffi_prep_cif(&cif, FFI_DEFAULT_ABI, 1, &ffi_type_float, fl) == FFI_OK); ffi_call(&cif, FFI_FN(halve), &halved, fv); printf("%.2f\n", halved);

  int target = 0, *at = &target, seven = 7; ffi_type *iv[] = {&ffi_type_pointer, &ffi_type_sint32}; void *ivv[] = {&at, &seven};
  IS(ffi_prep_cif(&cif, FFI_DEFAULT_ABI, 2, &ffi_type_void, iv) == FFI_OK); ffi_call(&cif, FFI_FN(into), NULL, ivv); printf("%d ", target);
}

static void structs(void) {
  ffi_cif cif;
  ffi_type *pp[] = {&p_type, &p_type};
  struct P x = {1, 1.5, 'a'}, y = {2, 4, 'b'}, z; void *v[] = {&x, &y};
  IS(ffi_prep_cif(&cif, FFI_DEFAULT_ABI, 2, &p_type, pp) == FFI_OK); printf("%zu %u ", p_type.size, p_type.alignment);
  ffi_call(&cif, FFI_FN(join), &z, v); printf("%d %.1f %c %d %c ", z.a, z.b, z.c, y.a, x.c);
  ffi_type *o[] = {&one_type}; struct One one = {2.5}, two; void *ov[] = {&one};
  IS(ffi_prep_cif(&cif, FFI_DEFAULT_ABI, 1, &one_type, o) == FFI_OK); ffi_call(&cif, FFI_FN(twice), &two, ov); printf("%.1f\n", two.x);

  ffi_type *f3[] = {&ffi_type_sint8, &ffi_type_double, &ffi_type_sint16, NULL}, t3 = {0, 0, FFI_TYPE_STRUCT, f3}; size_t off[3];
  IS(ffi_get_struct_offsets(FFI_DEFAULT_ABI, &t3, off) == FFI_OK); printf("%zu %zu %zu %zu %u\n", off[0], off[1], off[2], t3.size, t3.alignment);
}

static void variadic(void) {
  ffi_cif cif; ffi_arg r; char buf[64], *to = buf, *fmt = "%d %.2f %s %lld %c", *word = "word"; size_t size = sizeof buf;
  int i = -5, ch = 'z'; double d = 2.25; long long l = 1LL << 40;
  ffi_type *t[] = {&ffi_type_pointer, &ffi_type_ulong, &ffi_type_pointer, &ffi_type_sint32, &ffi_type_double, &ffi_type_pointer, &ffi_type_sint64, &ffi_type_sint32};
  void *v[] = {&to, &size, &fmt, &i, &d, &word, &l, &ch};
  IS(ffi_prep_cif_var(&cif, FFI_DEFAULT_ABI, 3, 8, &ffi_type_sint32, t) == FFI_OK); ffi_call(&cif, FFI_FN(snprintf), &r, v); printf("%d [%s]\n", (int)r, buf);
}

/* Functions made while running. */
static void compare(ffi_cif *cif, void *ret, void **args, void *data) { (void)cif; ++*(int *)data; int a = **(int **)args[0], b = **(int **)args[1]; *(ffi_sarg *)ret = (a > b) - (a < b); }
static void weigh(ffi_cif *cif, void *ret, void **args, void *data) { (void)cif; (void)data; *(double *)ret = *(double *)args[0] * *(int *)args[1] + *(float *)args[2]; }
static void grow(ffi_cif *cif, void *ret, void **args, void *data) { (void)cif; *(long long *)ret = *(long long *)args[0] * *(long long *)data; }
static void closures(void) {
  ffi_cif cif; void *code; int count = 0;
  ffi_type *two_pointers[] = {&ffi_type_pointer, &ffi_type_pointer};
  ffi_closure *c = ffi_closure_alloc(sizeof(ffi_closure), &code); IS(c && code);
  IS(ffi_prep_cif(&cif, FFI_DEFAULT_ABI, 2, &ffi_type_sint32, two_pointers) == FFI_OK); IS(ffi_prep_closure_loc(c, &cif, compare, &count, code) == FFI_OK);
  int numbers[] = {5, 3, 9, 1, 7, 2}; qsort(numbers, 6, sizeof *numbers, (int (*)(const void *, const void *))code);
  for (int i = 0; i < 6; i++) printf("%d ", numbers[i]);
  printf("%d ", count > 0);

  ffi_cif cif2; void *code2; ffi_type *dif[] = {&ffi_type_double, &ffi_type_sint32, &ffi_type_float};
  ffi_closure *c2 = ffi_closure_alloc(sizeof(ffi_closure), &code2); IS(c2);
  IS(ffi_prep_cif(&cif2, FFI_DEFAULT_ABI, 3, &ffi_type_double, dif) == FFI_OK); IS(ffi_prep_closure_loc(c2, &cif2, weigh, NULL, code2) == FFI_OK);
  printf("%.2f ", ((double (*)(double, int, float))code2)(1.5, 4, 0.25));

  /* A made function called through ffi_call. */
  ffi_cif cif3; void *code3; long long factor = 3, value = 1LL << 33, got; ffi_type *ll[] = {&ffi_type_sint64}; void *lv[] = {&value};
  ffi_closure *c3 = ffi_closure_alloc(sizeof(ffi_closure), &code3); IS(c3);
  IS(ffi_prep_cif(&cif3, FFI_DEFAULT_ABI, 1, &ffi_type_sint64, ll) == FFI_OK); IS(ffi_prep_closure_loc(c3, &cif3, grow, &factor, code3) == FFI_OK);
  ffi_call(&cif3, FFI_FN(code3), &got, lv); printf("%lld\n", got);
  ffi_closure_free(c); ffi_closure_free(c2); ffi_closure_free(c3);
}

static void errors(void) {
  ffi_cif cif; ffi_type empty = {0, 0, FFI_TYPE_STRUCT, NULL}, *e[] = {&empty};
  printf("%d %d\n", ffi_prep_cif(&cif, FFI_LAST_ABI, 0, &ffi_type_void, NULL) == FFI_BAD_ABI, ffi_prep_cif(&cif, FFI_DEFAULT_ABI, 1, &ffi_type_void, e) == FFI_BAD_TYPEDEF);
}

int main(void) { calls(); structs(); variadic(); closures(); errors(); return 0; }
