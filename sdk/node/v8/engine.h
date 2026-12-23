/* What the V8 interface needs of QuickJS-ng beyond quickjs.h. Implemented in engine.c, which contains the engine itself. */
#ifndef URE_ENGINE_H
#define URE_ENGINE_H
#include "quickjs.h"
#ifdef __cplusplus
extern "C" {
#endif

/* Kinds of objects, by their class in the engine and not by what they say of themselves. */
enum UreKind {
  URE_ARGUMENTS, URE_ARRAY_BUFFER, URE_SHARED_ARRAY_BUFFER, URE_TYPED_ARRAY, URE_DATA_VIEW, URE_ASYNC_FUNCTION, URE_GENERATOR_FUNCTION, URE_GENERATOR,
  URE_NUMBER_OBJECT, URE_STRING_OBJECT, URE_BOOLEAN_OBJECT, URE_SYMBOL_OBJECT, URE_BIGINT_OBJECT, URE_MAP_ITERATOR, URE_SET_ITERATOR, URE_MODULE_NAMESPACE, URE_ERROR
};
bool ure_is(JSValueConst v, enum UreKind kind);

/* The characters of a string, as the engine has them. They are valid as long as the string; a rope is replaced in *v by a flat string. */
typedef struct { const void *data; uint32_t len; bool wide; } UreString;
UreString ure_string(JSContext *ctx, JSValue *v);
JSValue ure_new_latin1(JSContext *ctx, const uint8_t *s, size_t len);
uint32_t ure_hash(JSRuntime *rt, JSValueConst v);

/* Buffers. The memory of every ArrayBuffer comes from malloc. */
typedef struct { uint8_t *data; size_t len, max; bool shared, detached, immutable, resizable, key; void *opaque; JSReallocArrayBufferDataFunc *realloc; } UreBuffer;
bool ure_buffer(JSValueConst v, UreBuffer *out);
void ure_buffer_own(JSValueConst v, JSReallocArrayBufferDataFunc *realloc, void *opaque);
typedef struct { uint8_t *data; size_t offset, len; uint32_t count; JSValue buffer; } UreView; /* buffer: borrowed */
bool ure_view(JSValueConst v, UreView *out);

/* Tells once that an object is gone. */
typedef struct UreWeak UreWeak;
UreWeak *ure_weak(JSContext *ctx, JSValueConst v, void (*dead)(void *), void *data);
void ure_linger(JSRuntime *rt, void (*f)(JSRuntime *, JSValue last));   // who gets the last reference to an object that is watched
JSValue ure_class_name(JSContext *ctx, JSValueConst obj);                // of an object that has lost its prototype, else undefined
// Waiting on memory, for JavaScript and WebAssembly alike. 0: woken, 1: another value is there, 2: it took longer than ns (< 0: no limit), -1: exception.
int ure_wait(JSContext *ctx, void *at, int size, int64_t value, int64_t ns);
int ure_notify(void *at, int count);
void ure_poke(JSRuntime *rt);                                            // whoever stands still looks at what interrupts it
// Who settles the promises of Atomics.waitAsync: gets what to call when it is over, and tells what is to be called when it is woken, by any thread.
void ure_may_eval(JSRuntime *rt, bool (*may)(JSContext *, JSValueConst text));   // is asked where ure_allow_eval does not allow it
void ure_native(JSRuntime *rt, int (*value)(JSContext *, JSValueConst getter, JSValueConst obj, JSValue *));   // tells which getters stand for a value (1, and the value; -1: exception)
void ure_waits(JSRuntime *rt, void *(*start)(JSContext *, JSValueConst done, void *waiter, double ms, void (**wake)(void *)));
bool ure_wait_cancel(void *waiter);                                      // whether it still waited; it is gone afterwards
bool ure_last(JSRuntime *rt, JSValue v);
void ure_let_go(JSRuntime *rt); /* the job is over: of what WeakRefs held on to during it */
void ure_weak_drop(JSRuntime *rt, JSValueConst v, UreWeak *w);

/* The frames of the stack, from the innermost. */
typedef struct { JSValue function; JSAtom file, name; int line, column; bool constructor, native, async; } UreFrame;
int ure_frames(JSContext *ctx, UreFrame *out, int most);
int ure_trace(JSContext *ctx, JSValueConst error, UreFrame *out, int most);   /* those that an error remembers */
int ure_give_stack(JSContext *ctx, JSValueConst error, JSValueConst text);
int ure_thrown(JSContext *ctx, UreFrame *out, int most);   /* of the last throw of something that is no error; they are forgotten */
/* Who makes what `stack` of an error is, from the error and an array of call sites. */
void ure_prepare_stack(JSRuntime *rt, JSValue (*prepare)(JSContext *ctx, JSValueConst error, JSValueConst sites));
void ure_frames_free(JSContext *ctx, UreFrame *f, int n);

/* Contents for util.inspect: of maps, sets, their weak kinds and their iterators. */
JSValue ure_entries(JSContext *ctx, JSValueConst v, bool *pairs);

/* Modules, step by step. A module is a value with JS_TAG_MODULE. */
int ure_module_requests(JSModuleDef *m);
JSAtom ure_module_request(JSModuleDef *m, int i, JSValueConst *attributes);
JSModuleDef *ure_module_requested(JSModuleDef *m, int i);
void ure_module_provide(JSModuleDef *m, int i, JSModuleDef *with);
void ure_module_ready(JSModuleDef *m);
int ure_module_link(JSContext *ctx, JSModuleDef *m);
enum UreModuleStatus { URE_UNLINKED, URE_LINKING, URE_LINKED, URE_EVALUATING, URE_EVALUATED, URE_ERRORED };
enum UreModuleStatus ure_module_status(JSModuleDef *m);
JSValueConst ure_module_error(JSModuleDef *m);
bool ure_module_waits(JSModuleDef *m, bool graph);
/* The modules of the graph that wait at an await of their own, and where. */
int ure_module_stalled(JSModuleDef *m, JSModuleDef **found, int most);
void ure_module_waits_at(JSContext *ctx, JSModuleDef *m, const char **file, int *line, int *column);
JSValue ure_module_value(JSContext *ctx, JSModuleDef *m);

/* The value that promise reactions keep and restore (AsyncLocalStorage). */
JSValueConst ure_preserved(JSRuntime *rt);
void ure_preserve(JSContext *ctx, JSValue v);

/* Properties: with a receiver, without throwing what a sloppy assignment does not throw, and by private symbols, which no proxy or frozen object stops. */
JSValue ure_get(JSContext *ctx, JSValueConst obj, JSAtom prop, JSValueConst receiver);
int ure_set(JSContext *ctx, JSValueConst obj, JSAtom prop, JSValue v);
JSValue ure_private_get(JSContext *ctx, JSValueConst obj, JSAtom prop); /* JS_UNINITIALIZED if there is none */
int ure_private_set(JSContext *ctx, JSValueConst obj, JSAtom prop, JSValueConst v);
int ure_private_delete(JSContext *ctx, JSValueConst obj, JSAtom prop);

enum { URE_ATOM_STRING, URE_ATOM_INDEX, URE_ATOM_SYMBOL, URE_ATOM_PRIVATE };
int ure_atom_kind(JSContext *ctx, JSAtom a, uint32_t *index);
bool ure_is_private(JSContext *ctx, JSValueConst symbol);

JSValue ure_primitive(JSContext *ctx, JSValueConst box); /* what new Number(1) and the like hold */

void ure_buffer_key(JSValueConst buffer, bool has); /* a buffer with a key is not detached without it */
/* A string from UTF-8 as the Encoding Standard decodes it: one U+FFFD for each longest part of a sequence that is cut off. */
JSValue ure_new_utf8(JSContext *ctx, const char *s, size_t len);

/* Where the last syntax error was, if `error` is that one. */
bool ure_syntax(JSContext *ctx, JSValueConst error, const char **file, int *line, int *column, int *length);

/* Promises that are their own resolver, as in V8. */
JSValue ure_new_promise(JSContext *ctx);
int ure_settle(JSContext *ctx, JSValueConst promise, JSValueConst value, bool reject);

/* What the host says of the code compiled from here on: it stays with the code. Undefined: the same as of the code that runs. Returns what it was. */
JSValue ure_compiling(JSContext *ctx, JSValue host);
JSValueConst ure_importer(JSRuntime *rt); /* in the callback for import(): what the host said of the code that has it */

/* What the embedder does itself: resolving modules, filling import.meta. */
void ure_host(JSRuntime *rt, int (*meta)(JSContext *ctx, JSModuleDef *m, JSValueConst meta));

/* The compiled code of a function, as a value that JS_WriteObject takes. */
JSValue ure_code(JSContext *ctx, JSValueConst function);
JSValue ure_closure(JSContext *ctx, JSValue code); /* the function of such code */
/* The context a function belongs to, NULL if `function` is none. */
JSContext *ure_realm(JSContext *ctx, JSValueConst function);
void ure_set_global(JSContext *ctx, JSValue global);
void ure_allow_eval(JSContext *ctx, bool allow);                            // whether eval and Function make code of text
size_t ure_source_len(JSValueConst function);
JSValue ure_file_of(JSContext *ctx, JSValueConst function);
/* A property whose value is made when somebody first asks for it. There is one such property, whatever the context. */
void ure_lazy(JSContext *ctx, JSValueConst obj, const char *name, JSValue (*make)(JSContext *ctx));
int ure_bigint_words(JSContext *ctx, JSValueConst v, int *negative, uint64_t *words, int most);
JSValue ure_bigint(JSContext *ctx, int negative, const uint64_t *words, int n);
#ifdef __cplusplus
}
#endif
#endif
