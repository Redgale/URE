/* QuickJS-ng with what the V8 interface needs of its insides. See engine.h. */
#include "quickjs.c"
#include "engine.h"

bool ure_is(JSValueConst v, enum UreKind kind) {
  if (JS_VALUE_GET_TAG(v) != JS_TAG_OBJECT) return false;
  int c = JS_VALUE_GET_OBJ(v)->class_id;
  switch (kind) {
  case URE_ARGUMENTS: return c == JS_CLASS_ARGUMENTS || c == JS_CLASS_MAPPED_ARGUMENTS;
  case URE_ARRAY_BUFFER: return c == JS_CLASS_ARRAY_BUFFER;
  case URE_SHARED_ARRAY_BUFFER: return c == JS_CLASS_SHARED_ARRAY_BUFFER;
  case URE_TYPED_ARRAY: return is_typed_array(c);
  case URE_DATA_VIEW: return c == JS_CLASS_DATAVIEW;
  case URE_ASYNC_FUNCTION: return c == JS_CLASS_ASYNC_FUNCTION || c == JS_CLASS_ASYNC_GENERATOR_FUNCTION;
  case URE_GENERATOR_FUNCTION: return c == JS_CLASS_GENERATOR_FUNCTION || c == JS_CLASS_ASYNC_GENERATOR_FUNCTION;
  case URE_GENERATOR: return c == JS_CLASS_GENERATOR || c == JS_CLASS_ASYNC_GENERATOR;
  case URE_NUMBER_OBJECT: return c == JS_CLASS_NUMBER;
  case URE_STRING_OBJECT: return c == JS_CLASS_STRING;
  case URE_BOOLEAN_OBJECT: return c == JS_CLASS_BOOLEAN;
  case URE_SYMBOL_OBJECT: return c == JS_CLASS_SYMBOL;
  case URE_BIGINT_OBJECT: return c == JS_CLASS_BIG_INT;
  case URE_MAP_ITERATOR: return c == JS_CLASS_MAP_ITERATOR;
  case URE_SET_ITERATOR: return c == JS_CLASS_SET_ITERATOR;
  case URE_MODULE_NAMESPACE: return c == JS_CLASS_MODULE_NS;
  case URE_ERROR: return c == JS_CLASS_ERROR || c == JS_CLASS_DOM_EXCEPTION;
  }
  return false;
}

UreString ure_string(JSContext *ctx, JSValue *v) {
  if (JS_VALUE_GET_TAG(*v) == JS_TAG_STRING_ROPE) {
    JSValue flat = js_linearize_string_rope(ctx, *v);
    if (JS_IsException(flat)) return (UreString){"", 0, false};
    JS_FreeValue(ctx, *v);
    *v = flat;
  }
  if (JS_VALUE_GET_TAG(*v) != JS_TAG_STRING) return (UreString){"", 0, false};
  JSString *p = JS_VALUE_GET_STRING(*v);
  return (UreString){p->is_wide_char ? (const void *)str16(p) : (const void *)str8(p), p->len, p->is_wide_char};
}
JSValue ure_new_latin1(JSContext *ctx, const uint8_t *s, size_t len) { return js_new_string8_len(ctx, (const char *)s, len); }
uint32_t ure_hash(JSRuntime *rt, JSValueConst v) {
  switch (JS_VALUE_GET_TAG(v)) {
  case JS_TAG_STRING: return js_string_hash(rt, JS_VALUE_GET_STRING(v)) & 0x3fffffff;
  case JS_TAG_SYMBOL: case JS_TAG_OBJECT: case JS_TAG_MODULE: return (uint32_t)(((uintptr_t)JS_VALUE_GET_PTR(v) >> 3) * 2654435761u) & 0x3fffffff;
  default: return 1;
  }
}

static JSArrayBuffer *buffer_of(JSValueConst v) { return ure_is(v, URE_ARRAY_BUFFER) || ure_is(v, URE_SHARED_ARRAY_BUFFER) ? JS_VALUE_GET_OBJ(v)->u.array_buffer : NULL; }
bool ure_buffer(JSValueConst v, UreBuffer *out) {
  JSArrayBuffer *b = buffer_of(v);
  if (!b) return false;
  *out = (UreBuffer){b->data, b->byte_length, b->max_byte_length < 0 ? b->byte_length : b->max_byte_length, b->shared, b->detached, b->immutable, b->max_byte_length >= 0, b->ure_key, b->opaque, b->realloc_func};
  return true;
}
void ure_buffer_own(JSValueConst v, JSReallocArrayBufferDataFunc *realloc, void *opaque) { JSArrayBuffer *b = buffer_of(v); b->realloc_func = realloc; b->opaque = opaque; }
void ure_buffer_key(JSValueConst v, bool has) { JSArrayBuffer *b = buffer_of(v); if (b) b->ure_key = has; }
/* The length of the sequence at p (bad: of what is replaced by one U+FFFD). */
static size_t sequence(const uint8_t *p, const uint8_t *end, bool *bad) {
  uint8_t c = *p, lo = 0x80, hi = 0xbf; size_t want = c < 0x80 ? 0 : c >= 0xc2 && c <= 0xdf ? 1 : (c & 0xf0) == 0xe0 ? 2 : c >= 0xf0 && c <= 0xf4 ? 3 : 9, n = 1;
  *bad = true;
  if (want == 9) return 1;
  if (c == 0xe0) lo = 0xa0; else if (c == 0xed) hi = 0x9f; else if (c == 0xf0) lo = 0x90; else if (c == 0xf4) hi = 0x8f;
  for (; n <= want; n++, lo = 0x80, hi = 0xbf) if (p + n >= end || p[n] < lo || p[n] > hi) return n;
  *bad = false; return n;
}
JSValue ure_new_utf8(JSContext *ctx, const char *s, size_t len) {
  const uint8_t *p = (const uint8_t *)s, *end = p + len; bool bad = false;
  while (p < end && !bad) { if (*p < 0x80) p++; else p += sequence(p, end, &bad); }
  if (!bad) return JS_NewStringLen(ctx, s, len);
  uint16_t *to = (malloc)(len * 2), *t = to; if (!to) return JS_ThrowOutOfMemory(ctx);
  for (p = (const uint8_t *)s; p < end; ) {
    if (*p < 0x80) { *t++ = *p++; continue; }
    size_t n = sequence(p, end, &bad);
    if (bad) *t++ = 0xfffd;
    else {
      uint32_t c = n == 2 ? (p[0] & 31u) << 6 | (p[1] & 63) : n == 3 ? (p[0] & 15u) << 12 | (p[1] & 63u) << 6 | (p[2] & 63) : (p[0] & 7u) << 18 | (p[1] & 63u) << 12 | (p[2] & 63u) << 6 | (p[3] & 63);
      if (c > 0xffff) { *t++ = 0xd7c0 + (c >> 10); *t++ = 0xdc00 | (c & 0x3ff); } else *t++ = c;
    }
    p += n;
  }
  JSValue v = JS_NewStringUTF16(ctx, to, t - to); (free)(to); return v;
}
bool ure_view(JSValueConst v, UreView *out) {
  if (JS_VALUE_GET_TAG(v) != JS_TAG_OBJECT) return false;
  JSObject *p = JS_VALUE_GET_OBJ(v);
  bool view = p->class_id == JS_CLASS_DATAVIEW;
  if (!view && !is_typed_array(p->class_id)) return false;
  JSTypedArray *t = view ? p->u.typed_array : p->u.array.u1.typed_array;
  JSArrayBuffer *b = t->buffer->u.array_buffer;
  size_t len = view ? t->track_rab ? (b->byte_length > (int)t->offset ? b->byte_length - t->offset : 0) : t->length : (size_t)p->u.array.count << typed_array_size_log2(p->class_id);
  if (b->detached || t->offset + len > (size_t)b->byte_length) len = 0;
  *out = (UreView){b->data ? b->data + t->offset : NULL, b->detached ? 0 : t->offset, len, view ? len : p->u.array.count, JS_MKPTR(JS_TAG_OBJECT, t->buffer)};
  return true;
}

void ure_lazy(JSContext *ctx, JSValueConst obj, const char *name, JSValue (*make)(JSContext *ctx)) {
  static JSCFunctionListEntry e;
  e.def_type = JS_DEF_URE_LAZY; e.u.func.cfunc.generic = (JSCFunction *)(void *)make;
  JSAtom a = JS_NewAtom(ctx, name);
  JS_DefineAutoInitProperty(ctx, obj, a, JS_AUTOINIT_ID_PROP, &e, JS_PROP_WRITABLE | JS_PROP_CONFIGURABLE);
  JS_FreeAtom(ctx, a);
}

struct UreWeak { JSWeakRefRecord r; };
/* What is watched lingers: when its last reference goes, the embedder gets that one. */
void ure_linger(JSRuntime *rt, void (*f)(JSRuntime *, JSValue)) { rt->ure_linger = f; }
void ure_may_eval(JSRuntime *rt, bool (*may)(JSContext *, JSValueConst)) { rt->ure_may_eval = may; }
void ure_native(JSRuntime *rt, int (*value)(JSContext *, JSValueConst, JSValueConst, JSValue *)) { rt->ure_native = value; }
void ure_waits(JSRuntime *rt, void *(*start)(JSContext *, JSValueConst, void *, double, void (**)(void *))) { rt->ure_waits = start; }
void ure_let_go(JSRuntime *rt) {
  JSValue *v = rt->ure_kept; int n = rt->ure_kept_count;
  rt->ure_kept = NULL; rt->ure_kept_count = rt->ure_kept_size = 0;
  for (int i = 0; i < n; i++) { if (JS_IsObject(v[i])) JS_VALUE_GET_OBJ(v[i])->ure_keeps = false; JS_FreeValueRT(rt, v[i]); }
  js_free_rt(rt, v);
}
bool ure_last(JSRuntime *rt, JSValue v) { /* its safe point: whether it ends now, because nobody took it up again */
  JSObject *p = JS_VALUE_GET_OBJ(v); bool last = JS_REF_COUNT(p) == 1;
  if (last) p->ure_lingers = false;
  JS_FreeValueRT(rt, v); return last;
}
UreWeak *ure_weak(JSContext *ctx, JSValueConst v, void (*dead)(void *), void *data) {
  JSWeakRefRecord **first = get_first_weak_ref(v);
  UreWeak *w = js_malloc(ctx, sizeof *w);
  if (!w) return NULL;
  w->r.kind = JS_WEAK_REF_KIND_URE; w->r.u.ure.dead = dead; w->r.u.ure.data = data;
  w->r.next_weak_ref = *first; *first = &w->r;
  if (JS_VALUE_GET_TAG(v) == JS_TAG_OBJECT) JS_VALUE_GET_OBJ(v)->ure_lingers = true;
  return w;
}
void ure_weak_drop(JSRuntime *rt, JSValueConst v, UreWeak *w) {
  for (JSWeakRefRecord **p = get_first_weak_ref(v); *p; p = &(*p)->next_weak_ref)
    if (*p == &w->r) { *p = w->r.next_weak_ref; js_free_rt(rt, w); return; }
}

int ure_frames(JSContext *ctx, UreFrame *out, int most) {
  int n = 0;
  for (JSStackFrame *f = ctx->rt->current_stack_frame; f && n < most; f = f->prev_frame) {
    if (JS_VALUE_GET_TAG(f->cur_func) != JS_TAG_OBJECT) continue;
    JSObject *p = JS_VALUE_GET_OBJ(f->cur_func);
    UreFrame *o = &out[n++];
    *o = (UreFrame){js_dup(f->cur_func), JS_ATOM_NULL, JS_ATOM_NULL, 0, 0, f->is_constructor, true, false};
    const char *name = get_func_name(ctx, f->cur_func);
    if (name && strcmp(name, "<eval>")) o->name = JS_NewAtom(ctx, name);
    JS_FreeCString(ctx, name);
    if (js_class_has_bytecode(p->class_id)) {
      JSFunctionBytecode *b = p->u.func.function_bytecode;
      o->native = false; o->file = b->filename ? JS_DupAtom(ctx, b->filename) : JS_ATOM_NULL;
      o->line = b->line_num; o->column = b->col_num;
      if (f->cur_pc) o->line = find_line_num(ctx, b, f->cur_pc - b->byte_code_buf - 1, &o->column);
    }
  }
  return n;
}
void ure_frames_free(JSContext *ctx, UreFrame *f, int n) { for (int i = 0; i < n; i++) { JS_FreeValue(ctx, f[i].function); JS_FreeAtom(ctx, f[i].file); JS_FreeAtom(ctx, f[i].name); } }

JSValue ure_entries(JSContext *ctx, JSValueConst v, bool *pairs) {
  *pairs = false;
  if (JS_VALUE_GET_TAG(v) != JS_TAG_OBJECT) return JS_UNDEFINED;
  JSObject *p = JS_VALUE_GET_OBJ(v);
  JSMapState *s = NULL; struct list_head *el = NULL; int c = p->class_id; bool map, keys = true, values = true;
  switch (c) {
  case JS_CLASS_MAP: case JS_CLASS_WEAKMAP: map = true; s = p->u.map_state; break;
  case JS_CLASS_SET: case JS_CLASS_WEAKSET: map = false; s = p->u.map_state; break;
  case JS_CLASS_MAP_ITERATOR: case JS_CLASS_SET_ITERATOR: {
    JSMapIteratorData *it = p->u.map_iterator_data;
    map = c == JS_CLASS_MAP_ITERATOR;
    if (map) { keys = it->kind != JS_ITERATOR_KIND_VALUE; values = it->kind != JS_ITERATOR_KIND_KEY; } else if (it->kind != JS_ITERATOR_KIND_KEY_AND_VALUE) values = false;
    if (JS_IsUndefined(it->obj)) break;
    s = JS_VALUE_GET_OBJ(it->obj)->u.map_state; if (it->cur_record) el = it->cur_record->link.next;
    break;
  }
  default: return JS_UNDEFINED;
  }
  if (c == JS_CLASS_SET || c == JS_CLASS_WEAKSET) values = false;
  *pairs = keys && values;
  JSValue out = JS_NewArray(ctx); uint32_t n = 0;
  if (!s) return out;
  for (el = el ? el : s->records.next; el != &s->records; el = el->next) {
    JSMapRecord *r = list_entry(el, JSMapRecord, link);
    if (r->empty) continue;
    if (keys) JS_SetPropertyUint32(ctx, out, n++, js_dup(r->key));
    if (values) JS_SetPropertyUint32(ctx, out, n++, js_dup(map ? r->value : r->key));
  }
  return out;
}

int ure_module_requests(JSModuleDef *m) { return m->req_module_entries_count; }
JSAtom ure_module_request(JSModuleDef *m, int i, JSValueConst *attributes) { *attributes = m->req_module_entries[i].attributes; return m->req_module_entries[i].module_name; }
JSModuleDef *ure_module_requested(JSModuleDef *m, int i) { return m->req_module_entries[i].module; }
void ure_module_provide(JSModuleDef *m, int i, JSModuleDef *with) { m->req_module_entries[i].module = with; m->resolved = true; }
void ure_module_ready(JSModuleDef *m) { m->resolved = true; }
int ure_module_link(JSContext *ctx, JSModuleDef *m) { return js_create_module_function(ctx, m) < 0 || js_link_module(ctx, m) < 0 ? -1 : 0; }
enum UreModuleStatus ure_module_status(JSModuleDef *m) {
  switch (m->status) {
  case JS_MODULE_STATUS_UNLINKED: return URE_UNLINKED;
  case JS_MODULE_STATUS_LINKING: return URE_LINKING;
  case JS_MODULE_STATUS_LINKED: return URE_LINKED;
  case JS_MODULE_STATUS_EVALUATING: return URE_EVALUATING;
  default: return m->eval_has_exception ? URE_ERRORED : URE_EVALUATED;
  }
}
JSValueConst ure_module_error(JSModuleDef *m) { return m->eval_has_exception ? m->eval_exception : JS_UNDEFINED; }
static bool waits(JSModuleDef *m, JSModuleDef **seen, int *n, int most) {
  for (int i = 0; i < *n; i++) if (seen[i] == m) return false;
  if (*n < most) seen[(*n)++] = m;
  if (m->has_tla) return true;
  for (int i = 0; i < m->req_module_entries_count; i++) if (m->req_module_entries[i].module && waits(m->req_module_entries[i].module, seen, n, most)) return true;
  return false;
}
bool ure_module_waits(JSModuleDef *m, bool graph) {
  if (!graph) return m->has_tla;
  JSModuleDef *seen[4096]; int n = 0;
  return waits(m, seen, &n, 4096);
}
static void stalled(JSModuleDef *m, JSModuleDef **seen, int *n, JSModuleDef **found, int *k, int most) {
  for (int i = 0; i < *n; i++) if (seen[i] == m) return;
  if (*n == 4096 || m->status != JS_MODULE_STATUS_EVALUATING_ASYNC) return;
  seen[(*n)++] = m;
  if (m->has_tla && !m->pending_async_dependencies && *k < most) found[(*k)++] = m;
  for (int i = 0; i < m->req_module_entries_count; i++) if (m->req_module_entries[i].module) stalled(m->req_module_entries[i].module, seen, n, found, k, most);
}
int ure_module_stalled(JSModuleDef *m, JSModuleDef **found, int most) {
  JSModuleDef *seen[4096]; int n = 0, k = 0;
  stalled(m, seen, &n, found, &k, most);
  return k;
}
void ure_module_waits_at(JSContext *ctx, JSModuleDef *m, const char **file, int *line, int *column) {
  *line = *column = 0; *file = JS_AtomToCString(ctx, m->module_name);
  if (JS_VALUE_GET_TAG(m->func_obj) != JS_TAG_OBJECT) return;
  JSFunctionBytecode *b = JS_VALUE_GET_OBJ(m->func_obj)->u.func.function_bytecode;
  *line = find_line_num(ctx, b, b->ure_await, column);
}
JSValue ure_module_value(JSContext *ctx, JSModuleDef *m) { return JS_NewModuleValue(ctx, m); }

JSValueConst ure_preserved(JSRuntime *rt) { return rt->ure_preserved; }
void ure_preserve(JSContext *ctx, JSValue v) { set_value(ctx, &ctx->rt->ure_preserved, v); }

static bool ure_private(JSContext *ctx, JSAtom atom) { return !__JS_AtomIsTaggedInt(atom) && ctx->rt->atom_array[atom]->atom_type == JS_ATOM_TYPE_PRIVATE; }
static int ure_private_put(JSContext *ctx, JSValueConst obj, JSAtom atom, JSValueConst value) {
  JSObject *p = JS_VALUE_GET_OBJ(obj);
  JSProperty *pr;
  if (find_own_property(&pr, p, atom)) { set_value(ctx, &pr->u.value, js_dup(value)); return true; }
  if (!(pr = add_property(ctx, p, atom, JS_PROP_C_W_E))) return -1;
  pr->u.value = js_dup(value);
  return true;
}
JSValue ure_private_get(JSContext *ctx, JSValueConst obj, JSAtom prop) { JSProperty *pr; return find_own_property(&pr, JS_VALUE_GET_OBJ(obj), prop) ? js_dup(pr->u.value) : JS_UNINITIALIZED; }
int ure_private_set(JSContext *ctx, JSValueConst obj, JSAtom prop, JSValueConst v) { return ure_private_put(ctx, obj, prop, v); }
int ure_private_delete(JSContext *ctx, JSValueConst obj, JSAtom prop) { return delete_property(ctx, JS_VALUE_GET_OBJ(obj), prop); }
JSValue ure_get(JSContext *ctx, JSValueConst obj, JSAtom prop, JSValueConst receiver) { return JS_GetPropertyInternal(ctx, obj, prop, receiver, false); }
int ure_set(JSContext *ctx, JSValueConst obj, JSAtom prop, JSValue v) { return JS_SetPropertyInternal(ctx, obj, prop, v, 0); }
void ure_host(JSRuntime *rt, int (*meta)(JSContext *, JSModuleDef *, JSValueConst)) { rt->ure_defer = true; rt->ure_meta = meta; }
JSValue ure_code(JSContext *ctx, JSValueConst f) {
  if (JS_VALUE_GET_TAG(f) != JS_TAG_OBJECT || !js_class_has_bytecode(JS_VALUE_GET_OBJ(f)->class_id)) return JS_UNDEFINED;
  return js_dup(JS_MKPTR(JS_TAG_FUNCTION_BYTECODE, JS_VALUE_GET_OBJ(f)->u.func.function_bytecode));
}

JSValue ure_closure(JSContext *ctx, JSValue code) { return js_closure(ctx, code, NULL, NULL); }
JSContext *ure_realm(JSContext *ctx, JSValueConst f) {
  if (JS_VALUE_GET_TAG(f) != JS_TAG_OBJECT || JS_VALUE_GET_OBJ(f)->class_id == JS_CLASS_PROXY) return ctx;
  return JS_GetFunctionRealm(ctx, f);
}
int ure_atom_kind(JSContext *ctx, JSAtom a, uint32_t *index) {
  if (__JS_AtomIsTaggedInt(a)) { *index = __JS_AtomToUInt32(a); return URE_ATOM_INDEX; }
  int t = ctx->rt->atom_array[a]->atom_type;
  if (t == JS_ATOM_TYPE_PRIVATE) return URE_ATOM_PRIVATE;
  if (t != JS_ATOM_TYPE_STRING) return URE_ATOM_SYMBOL;
  return JS_AtomIsArrayIndex(ctx, index, a) ? URE_ATOM_INDEX : URE_ATOM_STRING;
}
bool ure_is_private(JSContext *ctx, JSValueConst v) { (void)ctx; return JS_VALUE_GET_TAG(v) == JS_TAG_SYMBOL && ((JSAtomStruct *)JS_VALUE_GET_PTR(v))->atom_type == JS_ATOM_TYPE_PRIVATE; }
JSValue ure_primitive(JSContext *ctx, JSValueConst box) { return js_dup(JS_VALUE_GET_OBJ(box)->u.object_data); }
bool ure_syntax(JSContext *ctx, JSValueConst e, const char **file, int *line, int *col, int *length) {
  JSRuntime *rt = ctx->rt;
  if (JS_VALUE_GET_TAG(e) != JS_TAG_OBJECT || JS_VALUE_GET_PTR(e) != rt->ure_error || !rt->ure_error_file[0]) return false;
  *file = rt->ure_error_file; *line = rt->ure_error_line; *col = rt->ure_error_col; *length = rt->ure_error_len; return true;
}
JSValue ure_new_promise(JSContext *ctx) {
  JSValue f[2], p = JS_NewPromiseCapability(ctx, f);
  if (!JS_IsException(p)) { JS_FreeValue(ctx, f[0]); JS_FreeValue(ctx, f[1]); }
  return p;
}
int ure_settle(JSContext *ctx, JSValueConst promise, JSValueConst value, bool reject) {
  JSValue f[2];
  JSPromiseData *s = JS_GetOpaque(promise, JS_CLASS_PROMISE);
  if (!s || s->promise_state != JS_PROMISE_PENDING) return 0;
  if (js_create_resolving_functions(ctx, f, promise) < 0) return -1;
  JSValue r = JS_Call(ctx, f[reject], JS_UNDEFINED, 1, &value);
  JS_FreeValue(ctx, f[0]); JS_FreeValue(ctx, f[1]); JS_FreeValue(ctx, r);
  return JS_IsException(r) ? -1 : 0;
}
void ure_allow_eval(JSContext *ctx, bool allow) { ctx->ure_no_eval = !allow; }
JSValue ure_file_of(JSContext *ctx, JSValueConst f) { return js_function_proto_fileName(ctx, f); }
size_t ure_source_len(JSValueConst v) { JSObject *p = JS_IsObject(v) ? JS_VALUE_GET_OBJ(v) : NULL; return p && js_class_has_bytecode(p->class_id) ? p->u.func.function_bytecode->source_len : 0; }
void ure_set_global(JSContext *ctx, JSValue global) { set_value(ctx, &ctx->global_obj, global); }

/* Stack traces as V8 has them. An error remembers its frames when it is made; `stack`, an accessor of its own, writes them down when it is first read. */
typedef struct { JSValue function; JSAtom file; int pc, line, column; bool constructor, async, native; JSValue self; } UreCall;
typedef struct { JSValue text; JSContext *ctx; bool busy; int n; UreCall call[]; } UreTrace;
static void ure_stack_header(JSContext *ctx, JSValueConst error, DynBuf *out);
static void ure_trace_free(JSRuntime *rt, JSValueConst v) {
  UreTrace *t = JS_GetOpaque(v, rt->ure_trace_class);
  if (!t) return;
  JS_FreeValueRT(rt, t->text);
  for (int i = 0; i < t->n; i++) { JS_FreeValueRT(rt, t->call[i].self); JS_FreeValueRT(rt, t->call[i].function); JS_FreeAtomRT(rt, t->call[i].file); }
  js_free_rt(rt, t);
}
static void ure_trace_mark(JSRuntime *rt, JSValueConst v, JS_MarkFunc *mark) {
  UreTrace *t = JS_GetOpaque(v, rt->ure_trace_class);
  if (!t) return;
  JS_MarkValue(rt, t->text, mark);
  for (int i = 0; i < t->n; i++) { JS_MarkValue(rt, t->call[i].function, mark); JS_MarkValue(rt, t->call[i].self, mark); }
}
static JSProperty *ure_data(JSContext *ctx, JSValueConst o, JSAtom a) {
  JSProperty *pr; if (JS_VALUE_GET_TAG(o) != JS_TAG_OBJECT) return NULL;
  JSShapeProperty *ps = find_own_property(&pr, JS_VALUE_GET_OBJ(o), a);
  return ps && !(ps->flags & JS_PROP_TMASK) ? pr : NULL;
}
static int ure_limit(JSContext *ctx) {
  JSProperty *pr = ure_data(ctx, ctx->error_ctor, ctx->rt->ure_limit_atom); double d;
  if (!pr) return JS_IsObject(ctx->error_ctor) ? 0 : 10;
  if (JS_VALUE_GET_TAG(pr->u.value) == JS_TAG_INT) d = JS_VALUE_GET_INT(pr->u.value); else if (JS_TAG_IS_FLOAT64(JS_VALUE_GET_TAG(pr->u.value))) d = JS_VALUE_GET_FLOAT64(pr->u.value); else return 0;
  return d >= 1 ? d > 200 ? 200 : (int)d : 0;
}
static void ure_call_of(UreCall *c, JSStackFrame *f, bool async) {
  JSObject *p = JS_VALUE_GET_OBJ(f->cur_func); bool code = js_class_has_bytecode(p->class_id);
  *c = (UreCall){js_dup(f->cur_func), JS_ATOM_NULL, code && f->cur_pc ? (int)(f->cur_pc - p->u.func.function_bytecode->byte_code_buf) - 1 : -1, 0, 0, f->is_constructor, async, !code, js_dup(f->ure_this)};
}
/* Who waits for a promise: the async function whose await reacts to it, or the promise that a reaction settles. */
static JSAsyncFunctionData *ure_waiting(JSValueConst promise) {
  for (int k = 0; k < 100; k++) {
    JSPromiseData *s = JS_GetOpaque(promise, JS_CLASS_PROMISE);
    if (!s || s->promise_state != JS_PROMISE_PENDING || list_empty(&s->promise_reactions[0]) || s->promise_reactions[0].next != s->promise_reactions[0].prev) return NULL;
    JSPromiseReactionData *r = list_entry(s->promise_reactions[0].next, JSPromiseReactionData, link);
    if (JS_VALUE_GET_TAG(r->handler) == JS_TAG_OBJECT) { JSObject *p = JS_VALUE_GET_OBJ(r->handler); if (p->class_id == JS_CLASS_ASYNC_FUNCTION_RESOLVE) return p->u.async_function_data; }
    promise = ure_promise_of(r->resolving_funcs[0]);
  }
  return NULL;
}
static int ure_trace_ready(JSContext *ctx) {
  JSRuntime *rt = ctx->rt;
  if (rt->ure_trace_class) return 0;
  static const JSClassDef def = {"StackTrace", .finalizer = ure_trace_free, .gc_mark = ure_trace_mark};
  JSClassID id = 0; JS_NewClassID(rt, &id);
  if (JS_NewClass(rt, id, &def) < 0) return -1;
  JSValue symbol = JS_NewSymbolFromAtom(ctx, JS_ATOM_stack, JS_ATOM_TYPE_PRIVATE);
  if (JS_IsException(symbol)) return -1;
  rt->ure_trace_atom = js_get_atom_index(rt, JS_VALUE_GET_PTR(symbol)); rt->ure_limit_atom = JS_NewAtom(ctx, "stackTraceLimit"); rt->ure_trace_class = id;
  return 0;
}
/* The frames of the stack from `after` on, which is left out itself, as are the innermost `skip`. */
static JSValue ure_capture(JSContext *ctx, JSValueConst after, int skip, const char *file, int line, int column, bool single) {
  if (ure_trace_ready(ctx) < 0) return JS_EXCEPTION;
  JSRuntime *rt = ctx->rt; int limit = ure_limit(ctx), n = 0;
  UreTrace *t = js_malloc(ctx, sizeof *t + (limit + 1) * sizeof(UreCall));
  if (!t) return JS_EXCEPTION;
  JSValue o = JS_NewObjectProtoClass(ctx, JS_NULL, rt->ure_trace_class);
  if (JS_IsException(o)) { js_free(ctx, t); return o; }
  JSStackFrame *f = rt->current_stack_frame; bool whole = !single;
  if (file && n < limit) t->call[n++] = (UreCall){JS_UNDEFINED, JS_NewAtom(ctx, file), -1, line, column, false, false, false, JS_UNDEFINED};
  if (single) f = NULL;
  if (JS_IsFunction(ctx, after)) { while (f && !js_same_value(ctx, f->cur_func, after)) f = f->prev_frame; if (f) f = f->prev_frame; }
  else while (f && skip-- > 0) f = f->prev_frame;
  for (; f && n < limit; f = f->prev_frame) {
    if (JS_VALUE_GET_TAG(f->cur_func) != JS_TAG_OBJECT) continue;
    JSObject *p = JS_VALUE_GET_OBJ(f->cur_func);
    if (p->class_id == JS_CLASS_C_FUNCTION && (p->u.cfunc.c_function.generic == js_function_call || p->u.cfunc.c_function.generic == js_reflect_apply || (f->is_constructor && (p->u.cfunc.c_function.generic == js_proxy_constructor || p->u.cfunc.c_function.generic == js_array_constructor)) || p->u.cfunc.c_function.generic_magic == js_function_apply)) continue;
    if (p->class_id == JS_CLASS_ASYNC_FUNCTION_RESOLVE || p->class_id == JS_CLASS_ASYNC_FUNCTION_REJECT) continue;
    ure_call_of(&t->call[n++], f, false);
    if (js_class_has_bytecode(p->class_id) && p->u.func.function_bytecode->backtrace_barrier) { whole = false; break; }
  }
  if (!f && whole) {   /* in a microtask: whoever waits for it */
    JSGCObjectHeader *owner = NULL;
    for (JSStackFrame *g = rt->current_stack_frame; g && g != rt->ure_job_from; g = g->prev_frame)
      if (JS_VALUE_GET_TAG(g->cur_func) == JS_TAG_OBJECT && js_class_has_bytecode(JS_VALUE_GET_OBJ(g->cur_func)->class_id))
        owner = g->cur_gc_obj && JS_GC_TYPE(g->cur_gc_obj) == JS_GC_OBJ_TYPE_ASYNC_FUNCTION ? g->cur_gc_obj : NULL;
    JSValueConst p = owner ? ure_promise_of(((JSAsyncFunctionData *)owner)->resolving_funcs[0]) : rt->ure_job;
    for (JSAsyncFunctionData *s; n < limit && (s = ure_waiting(p)) && s->is_active; p = ure_promise_of(s->resolving_funcs[0])) ure_call_of(&t->call[n++], &s->func_state.frame, true);
  }
  t->text = JS_UNINITIALIZED; t->ctx = ctx; t->busy = false; t->n = n;
  JS_SetOpaque(o, t);
  return o;
}
static UreTrace *ure_trace_of(JSContext *ctx, JSValueConst v) {
  if (!ctx->rt->ure_trace_class || JS_VALUE_GET_TAG(v) != JS_TAG_OBJECT) return NULL;
  for (JSObject *p = JS_VALUE_GET_OBJ(v); p; p = p->shape->proto) {
    JSProperty *pr; if (p->class_id == JS_CLASS_PROXY) return NULL;
    if (find_own_property(&pr, p, ctx->rt->ure_trace_atom)) return JS_GetOpaque(pr->u.value, ctx->rt->ure_trace_class);
  }
  return NULL;
}
static void ure_place(JSContext *ctx, UreCall *c) {
  if (c->native || c->line || JS_VALUE_GET_TAG(c->function) != JS_TAG_OBJECT) return;
  JSFunctionBytecode *b = JS_VALUE_GET_OBJ(c->function)->u.func.function_bytecode;
  c->file = b->filename ? JS_DupAtom(ctx, b->filename) : JS_ATOM_NULL; c->line = b->line_num; c->column = b->col_num;
  if (c->pc >= 0) c->line = find_line_num(ctx, b, c->pc, &c->column);
}
static int ure_trace_frames(JSContext *ctx, UreTrace *t, UreFrame *out, int most) {
  int n = 0;
  for (; t && n < t->n && n < most; n++) {
    UreCall *c = &t->call[n]; ure_place(ctx, c);
    out[n] = (UreFrame){js_dup(c->function), JS_DupAtom(ctx, c->file), JS_ATOM_NULL, c->line, c->column, c->constructor, c->native, c->async};
    const char *name = JS_VALUE_GET_TAG(c->function) == JS_TAG_OBJECT ? get_func_name(ctx, c->function) : NULL;
    if (name && *name && strcmp(name, "<eval>")) out[n].name = JS_NewAtom(ctx, name);
    JS_FreeCString(ctx, name);
  }
  return n;
}
int ure_trace(JSContext *ctx, JSValueConst error, UreFrame *out, int most) { return ure_trace_frames(ctx, ure_trace_of(ctx, error), out, most); }
int ure_thrown(JSContext *ctx, UreFrame *out, int most) {
  int n = ctx->rt->ure_trace_class ? ure_trace_frames(ctx, JS_GetOpaque(ctx->error_back_trace, ctx->rt->ure_trace_class), out, most) : 0;
  set_value(ctx, &ctx->error_back_trace, JS_UNDEFINED); return n;
}
/* A string that is a property, found without running anything. */
static const char *ure_string_in(JSContext *ctx, JSObject *p, JSAtom a) {
  for (JSProperty *pr; p && p->class_id != JS_CLASS_PROXY; p = p->shape->proto) {
    JSShapeProperty *ps = find_own_property(&pr, p, a);
    if (ps && (ps->flags & JS_PROP_TMASK) == JS_PROP_AUTOINIT) { JS_FreeValue(ctx, JS_GetProperty(ctx, JS_MKPTR(JS_TAG_OBJECT, p), a)); ps = find_own_property(&pr, p, a); }
    if (ps) return (ps->flags & JS_PROP_TMASK) == JS_PROP_NORMAL && JS_IsString(pr->u.value) ? JS_ToCString(ctx, pr->u.value) : NULL;
  }
  return NULL;
}
/* Functions, errors and what has a toString of its own: V8 writes these in messages otherwise than #<Class>. */
static bool ure_other_text(JSContext *ctx, JSValueConst v, char *out, size_t size) {
  JSObject *p = JS_VALUE_GET_OBJ(v), *q; JSProperty *pr;
  if (JS_IsFunction(ctx, v)) {
    JSValue t = js_function_toString(ctx, v, 0, NULL); const char *s = JS_ToCString(ctx, t);
    if (s) snprintf(out, size, "%s", s);
    JS_FreeCString(ctx, s); JS_FreeValue(ctx, t); return s != NULL;
  }
  if (p->class_id == JS_CLASS_ERROR) {
    const char *n = ure_string_in(ctx, p, JS_ATOM_name), *m = ure_string_in(ctx, p, JS_ATOM_message);
    snprintf(out, size, "%s%s%s", n ? n : "Error", m && *m ? ": " : "", m ? m : ""); JS_FreeCString(ctx, n); JS_FreeCString(ctx, m); return true;
  }
  for (q = p; q && q->class_id != JS_CLASS_PROXY; q = q->shape->proto) if (find_own_property(&pr, q, JS_ATOM_toString)) break;
  if (!q || q->class_id == JS_CLASS_PROXY || !q->shape->proto) return false;
  const char *tag = ure_string_in(ctx, p, JS_ATOM_Symbol_toStringTag), *c = tag ? NULL : JS_AtomToCString(ctx, ctx->rt->class_array[p->class_id].class_name);
  snprintf(out, size, "[object %s]", tag ? tag : c ? c : "Object"); JS_FreeCString(ctx, tag); JS_FreeCString(ctx, c); return true;
}
static bool ure_top(JSContext *ctx, JSValueConst self) { return JS_IsUndefined(self) || JS_IsNull(self) || JS_IsUninitialized(self) || (JS_IsObject(self) && JS_VALUE_GET_PTR(self) == JS_VALUE_GET_PTR(ctx->global_obj)); }
/* What V8 calls the type of `this`: the name of a class itself, else of the class it is of. */
static void ure_type_name(JSContext *ctx, JSValueConst self, char *out, size_t size) {
  int tag = JS_VALUE_GET_NORM_TAG(self); const char *n = NULL;
  if (tag != JS_TAG_OBJECT) { snprintf(out, size, "%s", tag == JS_TAG_BOOL ? "Boolean" : tag == JS_TAG_SYMBOL ? "Symbol" : JS_IsString(self) ? "String" : tag == JS_TAG_BIG_INT || tag == JS_TAG_SHORT_BIG_INT ? "BigInt" : "Number"); return; }
  JSObject *p = JS_VALUE_GET_OBJ(self); JSProperty *pr;
  if (p->class_id == JS_CLASS_PROXY) { snprintf(out, size, "Proxy"); return; }
  if (JS_IsFunction(ctx, self)) { n = get_func_name(ctx, self); snprintf(out, size, "%s", n && *n ? n : "Function"); JS_FreeCString(ctx, n); return; }
JSAtom known = ctx->rt->ure_class_atom; if (known && find_own_property(&pr, p, known)) { n = JS_ToCString(ctx, pr->u.value); snprintf(out, size, "%s", n); JS_FreeCString(ctx, n); return; }
  for (JSObject *q = p; q && q->class_id != JS_CLASS_PROXY; q = q->shape->proto) {
    JSShapeProperty *ps = find_own_property(&pr, q, JS_ATOM_constructor);
    if (!ps) continue;
    if ((ps->flags & JS_PROP_TMASK) == JS_PROP_NORMAL) n = JS_IsObject(pr->u.value) ? get_func_name(ctx, pr->u.value) : NULL;
    else if ((ps->flags & JS_PROP_TMASK) == JS_PROP_GETSET && pr->u.getset.getter) {   // V8 knows it otherwise. Node's Module has such a one.
      JSValue kept = JS_GetException(ctx), k = JS_Call(ctx, JS_MKPTR(JS_TAG_OBJECT, pr->u.getset.getter), self, 0, NULL);
      if (JS_IsException(k)) JS_FreeValue(ctx, JS_GetException(ctx)); else if (JS_IsObject(k)) n = get_func_name(ctx, k);
      JS_FreeValue(ctx, k); JS_Throw(ctx, kept);
    }
    break;
  }
  if (!n || !*n || !strcmp(n, "Object")) { const char *t = ure_string_in(ctx, p, JS_ATOM_Symbol_toStringTag); if (t && *t) { JS_FreeCString(ctx, n); n = t; } else JS_FreeCString(ctx, t); }
  snprintf(out, size, "%s", n && *n ? n : "Object"); JS_FreeCString(ctx, n);
}
/* As V8's CircularStructureMessageBuilder. */
static void ure_circular_key(JSContext *ctx, DynBuf *out, JSValueConst of, JSValueConst value) {
  JSObject *p = JS_VALUE_GET_OBJ(of); JSProperty *pr = p->prop; char name[200];
  if (p->fast_array) for (uint32_t i = 0; i < p->u.array.count; i++) { JSValueConst v = p->u.array.u.values[i]; if (JS_IsObject(v) && JS_VALUE_GET_PTR(v) == JS_VALUE_GET_PTR(value)) { dbuf_printf(out, "index %u", i); return; } }
  if (p->class_id != JS_CLASS_PROXY) for (int i = 0; i < p->shape->prop_count; i++) {
    JSShapeProperty *ps = &get_shape_prop(p->shape)[i];
    if (ps->atom == JS_ATOM_NULL || (ps->flags & JS_PROP_TMASK) != JS_PROP_NORMAL || !(ps->flags & JS_PROP_ENUMERABLE) || !JS_IsObject(pr[i].u.value) || JS_VALUE_GET_PTR(pr[i].u.value) != JS_VALUE_GET_PTR(value)) continue;
    ure_atom(ctx, name, sizeof name, ps->atom);
    if (*name) dbuf_printf(out, "property '%s'", name); else dbuf_putstr(out, "<anonymous>");
    return;
  }
  dbuf_putstr(out, "property 'toJSON'");
}
static void ure_circular(JSContext *ctx, JSValueConst stack, JSValueConst val) {
  int64_t n = 0, at = 0; DynBuf out; char type[100];
  if (js_get_length64(ctx, &n, stack)) return;
  JSValue *v = js_mallocz(ctx, sizeof(JSValue) * (n + 1)); if (!v) return;
  for (int64_t i = 0; i < n; i++) { v[i] = JS_GetPropertyInt64(ctx, stack, i); if (JS_IsObject(v[i]) && JS_VALUE_GET_PTR(v[i]) == JS_VALUE_GET_PTR(val)) at = i; }
  js_dbuf_init(ctx, &out); dbuf_putstr(&out, "\n    --> starting at object with constructor '");
  ure_type_name(ctx, v[at], type, sizeof type); dbuf_printf(&out, "%s'", type);
  for (int64_t i = at + 1; i < n; i++) {
    if (i == at + 3 && n - 1 > i) { dbuf_putstr(&out, "\n    |     ..."); i = n - 1; }
    dbuf_putstr(&out, "\n    |     "); ure_circular_key(ctx, &out, v[i - 1], v[i]);
    ure_type_name(ctx, v[i], type, sizeof type); dbuf_printf(&out, " -> object with constructor '%s'", type);
  }
  dbuf_putstr(&out, "\n    --- "); ure_circular_key(ctx, &out, v[n - 1], val); dbuf_putstr(&out, " closes the circle"); dbuf_putc(&out, 0);
  for (int64_t i = 0; i < n; i++) JS_FreeValue(ctx, v[i]);
  js_free(ctx, v);
  JSValue text = JS_NewStringLen(ctx, "Converting circular structure to JSON", 37), rest = JS_NewString(ctx, (char *)out.buf); dbuf_free(&out);
  text = JS_ConcatString(ctx, text, rest); const char *all = JS_ToCString(ctx, text);
  JS_ThrowTypeError(ctx, "%.100s", all ? all : ""); JS_FreeCString(ctx, all);
  JSValue e = JS_GetException(ctx); JS_DefinePropertyValue(ctx, e, JS_ATOM_message, text, JS_PROP_WRITABLE | JS_PROP_CONFIGURABLE); JS_Throw(ctx, e);
}
static void ure_forget_proto(JSContext *ctx, JSValueConst obj) {
  char name[100]; ure_type_name(ctx, obj, name, sizeof name);
  if (!strcmp(name, "Object") || JS_VALUE_GET_OBJ(obj)->class_id == JS_CLASS_PROXY) return;
  JSRuntime *rt = ctx->rt;
  if (!rt->ure_class_atom) { JSValue y = JS_NewSymbolFromAtom(ctx, JS_ATOM_constructor, JS_ATOM_TYPE_PRIVATE); if (JS_IsException(y)) { JS_FreeValue(ctx, JS_GetException(ctx)); return; } rt->ure_class_atom = js_get_atom_index(rt, JS_VALUE_GET_PTR(y)); }
  JSValue n = JS_NewString(ctx, name); if (ure_private_put(ctx, obj, rt->ure_class_atom, n) < 0) JS_FreeValue(ctx, JS_GetException(ctx)); JS_FreeValue(ctx, n);
}
JSValue ure_class_name(JSContext *ctx, JSValueConst obj) {
  JSProperty *pr; JSAtom a = ctx->rt->ure_class_atom; return a && JS_IsObject(obj) && find_own_property(&pr, JS_VALUE_GET_OBJ(obj), a) ? js_dup(pr->u.value) : JS_UNDEFINED;
}
/* The name under which `this` has the function, if there is one and only one. */
static bool ure_method_name(JSContext *ctx, JSValueConst self, JSValueConst function, const char *name, char *out, size_t size) {
  if (!JS_IsObject(self) || !JS_IsObject(function)) return false;
  JSObject *f = JS_VALUE_GET_OBJ(function); JSAtom found = JS_ATOM_NULL;
  if (name && (!strncmp(name, "get ", 4) || !strncmp(name, "set ", 4))) name += 4;
  for (int by_name = name && *name; by_name >= 0; by_name--) {
    JSAtom want = by_name ? JS_NewAtom(ctx, name) : JS_ATOM_NULL;
    for (JSObject *p = JS_VALUE_GET_OBJ(self); p && p->class_id != JS_CLASS_PROXY; p = p->shape->proto) {
      JSShapeProperty *ps = get_shape_prop(p->shape);
      for (int i = 0; i < p->shape->prop_count; i++, ps++) {
        if (ps->atom == JS_ATOM_NULL || (by_name ? ps->atom != want : !(ps->flags & JS_PROP_ENUMERABLE))) continue;
        JSProperty *pr = &p->prop[i]; int kind = ps->flags & JS_PROP_TMASK;
        if (kind == JS_PROP_NORMAL ? !JS_IsObject(pr->u.value) || JS_VALUE_GET_OBJ(pr->u.value) != f : kind != JS_PROP_GETSET || (pr->u.getset.getter != f && pr->u.getset.setter != f)) continue;
        if (found != JS_ATOM_NULL && found != ps->atom) { JS_FreeAtom(ctx, want); return false; }
        found = ps->atom;
      }
    }
    JS_FreeAtom(ctx, want);
    if (found != JS_ATOM_NULL) break;
  }
  if (found == JS_ATOM_NULL) return false;
  ure_atom(ctx, out, size, found); return true;
}
/* The name of a file that is none: "eval at f (file:1:2)". */
static bool ure_is_eval(const char *file) { return file && !strncmp(file, "eval at ", 8); }
static void ure_eval_origin(JSContext *ctx, const char *text, size_t len, DynBuf *out) {
  static const char mark[] = "//# sourceURL=";
  if (len > 14) for (const char *p = text + len - 14; p >= text; p--) if (*p == '/' && !memcmp(p, mark, 14)) {
    size_t n = strcspn(p + 14, " \t\r\n'\""); if (!n) break;
    dbuf_put(out, p + 14, n); dbuf_putc(out, 0); return;
  }
  JSStackFrame *f = ctx->rt->current_stack_frame;
  while (f && !(JS_IsObject(f->cur_func) && js_class_has_bytecode(JS_VALUE_GET_OBJ(f->cur_func)->class_id))) f = f->prev_frame;
  if (!f) return;
  UreCall c; ure_call_of(&c, f, false); ure_place(ctx, &c);
  const char *n = get_func_name(ctx, c.function), *file = c.file ? JS_AtomToCString(ctx, c.file) : NULL; bool in = ure_is_eval(file);
  dbuf_printf(out, "eval at %s (", n && *n && strcmp(n, "<eval>") && !(in && !strcmp(n, "anonymous")) ? n : in ? "eval" : "<anonymous>"); dbuf_putstr(out, file ? file : "<anonymous>");
  if (!in) dbuf_printf(out, ":%d:%d", c.line, c.column);
  dbuf_putc(out, ')'); dbuf_putc(out, 0);
  JS_FreeCString(ctx, n); JS_FreeCString(ctx, file); JS_FreeAtom(ctx, c.file); JS_FreeValue(ctx, c.function); JS_FreeValue(ctx, c.self);
}
/* As SerializeJSStackFrame in V8. */
static void ure_write_call(JSContext *ctx, DynBuf *out, JSValueConst name, JSValueConst file, int line, int column, bool constructor, bool async, JSValueConst self, JSValueConst function) {
  const char *n = JS_IsString(name) ? JS_ToCString(ctx, name) : NULL, *f = JS_IsString(file) ? JS_ToCString(ctx, file) : NULL; bool eval = ure_is_eval(f), named = n && *n && strcmp(n, "<eval>") && !(eval && !strcmp(n, "anonymous")), written = true;
  if (eval && !named) { JS_FreeCString(ctx, n); n = JS_AtomToCString(ctx, JS_ATOM_eval); named = n; }
  char type[100], method[100];
  if (async) dbuf_putstr(out, "async ");
  if (constructor) dbuf_printf(out, "new %s", named ? n : "<anonymous>");
  else if (!ure_top(ctx, self)) {
    ure_type_name(ctx, self, type, sizeof type); bool has = ure_method_name(ctx, self, function, n, method, sizeof method);
    if (named) {
      size_t t = strlen(type); bool bare = *n == '#' || !strncmp(n, "get ", 4) || !strncmp(n, "set ", 4);   // V8 leaves the type out there
      if (!bare && (strncmp(n, type, t) || n[t] != '.')) dbuf_printf(out, "%s.", type);
      if (bare) has = false;
      dbuf_putstr(out, n);
      size_t a = strlen(n), b = has ? strlen(method) : 0;
      if (has && !(a >= b && !strcmp(n + a - b, method) && (a == b || n[a - b - 1] == '.' || n[a - b - 1] == ' '))) dbuf_printf(out, " [as %s]", method);
    } else dbuf_printf(out, "%s.%s", type, has ? method : "<anonymous>");
  } else if (named) dbuf_putstr(out, n);
  else written = false;
  if (written) dbuf_putstr(out, " (");
  dbuf_putstr(out, f && *f ? f : "<anonymous>");
  if (eval) dbuf_putstr(out, ", <anonymous>");
  if (line > 0) dbuf_printf(out, ":%d:%d", line, column);
  if (written) dbuf_putc(out, ')');
  JS_FreeCString(ctx, n); JS_FreeCString(ctx, f);
}
static JSValue js_callsite_tostring(JSContext *ctx, JSValueConst this_val, int argc, JSValueConst *argv) {
  JSCallSiteData *d = JS_GetOpaque2(ctx, this_val, JS_CLASS_CALL_SITE); DynBuf b;
  if (!d) return JS_EXCEPTION;
  js_dbuf_init(ctx, &b); ure_write_call(ctx, &b, d->func_name, d->filename, d->line_num, d->col_num, d->constructor, d->async, d->self, d->method);
  JSValue r = dbuf_error(&b) ? JS_ThrowOutOfMemory(ctx) : JS_NewStringLen(ctx, (char *)b.buf, b.size); dbuf_free(&b); return r;
}
/* Those answers of a call site that are the same for all here: what 0 gives undefined, 1 null, 2 false. */
static JSValue js_callsite_none(JSContext *ctx, JSValueConst this_val, int argc, JSValueConst *argv, int magic) { return magic == 0 ? JS_UNDEFINED : magic == 1 ? JS_NULL : magic == 2 ? JS_FALSE : js_int32(0); }
static JSValue js_callsite_file(JSContext *ctx, JSValueConst this_val, int argc, JSValueConst *argv, int magic) {   // 0: the file, 1: where text became code, 2: whether it did, 3: the function's name
  JSCallSiteData *d = JS_GetOpaque2(ctx, this_val, JS_CLASS_CALL_SITE); if (!d) return JS_EXCEPTION;
  const char *f = JS_IsString(d->filename) ? JS_ToCString(ctx, d->filename) : NULL; bool eval = ure_is_eval(f); JS_FreeCString(ctx, f);
  if (magic == 3) {   // the name of its function
    const char *n = JS_IsString(d->func_name) ? JS_ToCString(ctx, d->func_name) : NULL; bool none = eval && (!n || !*n || !strcmp(n, "<eval>") || !strcmp(n, "anonymous")); JS_FreeCString(ctx, n);
    return none ? JS_AtomToString(ctx, JS_ATOM_eval) : js_dup(d->func_name);
  }
  return magic == 2 ? js_bool(eval) : eval == (magic == 1) ? js_dup(d->filename) : JS_UNDEFINED;
}
static JSValue js_callsite_isasync(JSContext *ctx, JSValueConst this_val, int argc, JSValueConst *argv) { JSCallSiteData *d = JS_GetOpaque2(ctx, this_val, JS_CLASS_CALL_SITE); return d ? js_bool(d->async) : JS_EXCEPTION; }
static JSValue js_callsite_istoplevel(JSContext *ctx, JSValueConst this_val, int argc, JSValueConst *argv) { JSCallSiteData *d = JS_GetOpaque2(ctx, this_val, JS_CLASS_CALL_SITE); return d ? js_bool(ure_top(ctx, d->self)) : JS_EXCEPTION; }
static JSValue js_callsite_type(JSContext *ctx, JSValueConst this_val, int argc, JSValueConst *argv, int magic) {
  JSCallSiteData *d = JS_GetOpaque2(ctx, this_val, JS_CLASS_CALL_SITE); char s[100];
  if (!d) return JS_EXCEPTION;
  if (magic == 0) return JS_IsUndefined(d->func) ? JS_UNDEFINED : js_dup(ure_top(ctx, d->self) ? ctx->global_obj : d->self);
  if (JS_IsUndefined(d->self) || JS_IsNull(d->self)) return JS_NULL;
  if (magic == 1) { ure_type_name(ctx, d->self, s, sizeof s); return JS_NewString(ctx, s); }
  const char *n = JS_IsString(d->func_name) ? JS_ToCString(ctx, d->func_name) : NULL; bool has = ure_method_name(ctx, d->self, d->method, n, s, sizeof s); JS_FreeCString(ctx, n); return has ? JS_NewString(ctx, s) : JS_NULL;
}

static JSValue ure_sites(JSContext *ctx, UreTrace *t) {
  JSValue a = JS_NewArray(ctx); bool strict = false;
  for (int i = 0; i < t->n && !JS_IsException(a); i++) {
    UreCall *c = &t->call[i]; ure_place(ctx, c); JSCallSiteData d = {0};
    d.constructor = c->constructor; d.async = c->async; d.native = c->native; d.line_num = c->line > 0 ? c->line : -1; d.col_num = c->line > 0 ? c->column : -1;
    d.filename = c->file != JS_ATOM_NULL ? JS_AtomToString(ctx, c->file) : JS_UNDEFINED; d.func = JS_UNDEFINED; d.func_name = JS_NULL; d.self = js_dup(c->self); d.method = js_dup(c->function);
    if (JS_VALUE_GET_TAG(c->function) == JS_TAG_OBJECT) {
      JSObject *p = JS_VALUE_GET_OBJ(c->function); const char *name = get_func_name(ctx, c->function);
      if (name && *name && strcmp(name, "<eval>")) d.func_name = JS_NewString(ctx, name);
      JS_FreeCString(ctx, name);
      /* As in V8, not the functions of strict code, nor who called them; nor those of the engine. */
      if (js_class_has_bytecode(p->class_id) && p->u.func.function_bytecode->is_strict_mode) strict = true;
      if (p->class_id == JS_CLASS_BYTECODE_FUNCTION && !strict && p->u.func.function_bytecode->func_kind == JS_FUNC_NORMAL) d.func = js_dup(c->function);
    }
    JSValue v = js_new_callsite(ctx, &d);
    if (JS_IsException(v) || JS_DefinePropertyValueUint32(ctx, a, i, v, JS_PROP_C_W_E) < 0) { JS_FreeValue(ctx, a); a = JS_EXCEPTION; }
  }
  return a;
}
static JSValue ure_format(JSContext *ctx, JSValueConst error, UreTrace *t) {
  JSRuntime *rt = ctx->rt;
  if (rt->ure_prepare && !rt->in_build_stack_trace) {
    JSValue a = ure_sites(ctx, t); if (JS_IsException(a)) return a;
    rt->in_build_stack_trace = true; JSValue r = rt->ure_prepare(ctx, error, a); rt->in_build_stack_trace = false;
    JS_FreeValue(ctx, a); return r;
  }
  DynBuf b; js_dbuf_init(ctx, &b); ure_stack_header(ctx, error, &b);
  for (int i = 0; i < t->n; i++) {
    UreCall *c = &t->call[i]; ure_place(ctx, c); const char *n = JS_VALUE_GET_TAG(c->function) == JS_TAG_OBJECT ? get_func_name(ctx, c->function) : NULL;
    JSValue name = n ? JS_NewString(ctx, n) : JS_UNDEFINED, file = c->file != JS_ATOM_NULL ? JS_AtomToString(ctx, c->file) : JS_UNDEFINED;
    dbuf_putstr(&b, "\n    at "); ure_write_call(ctx, &b, name, file, c->line, c->column, c->constructor, c->async, c->self, c->function);
    JS_FreeCString(ctx, n); JS_FreeValue(ctx, name); JS_FreeValue(ctx, file);
  }
  JSValue r = dbuf_error(&b) ? JS_ThrowOutOfMemory(ctx) : JS_NewStringLen(ctx, (char *)b.buf, b.size); dbuf_free(&b); return r;
}
static JSValue ure_get_stack(JSContext *ctx, JSValueConst self, int argc, JSValueConst *argv, int magic) {
  UreTrace *t = ure_trace_of(ctx, self);
  if (!t) return JS_UNDEFINED;
  if (JS_IsUninitialized(t->text)) {
    if (t->busy) return JS_UNDEFINED;
    JSObject *p = JS_VALUE_GET_OBJ(self); JSProperty *pr;
    while (!find_own_property(&pr, p, ctx->rt->ure_trace_atom)) p = p->shape->proto;
    JSValue holder = js_dup(JS_MKPTR(JS_TAG_OBJECT, p)), kept = js_dup(pr->u.value);
    t->busy = true; JSValue v = ure_format(ctx, holder, t); t->busy = false;
    if (!JS_IsException(v) && JS_IsUninitialized(t->text)) t->text = js_dup(v);
    for (int i = 0; i < t->n; i++) set_value(ctx, &t->call[i].self, JS_UNDEFINED);
    JS_FreeValue(ctx, holder); JS_FreeValue(ctx, kept); return v;
  }
  return js_dup(t->text);
}
static JSValue ure_set_stack(JSContext *ctx, JSValueConst self, int argc, JSValueConst *argv, int magic) {
  UreTrace *t = ure_trace_of(ctx, self);
  if (t) set_value(ctx, &t->text, js_dup(argv[0]));
  return JS_UNDEFINED;
}
/* The accessor, before anything else that the error has. */
static int ure_stack_property(JSContext *ctx, JSObject *p) {
  if (JS_IsUndefined(ctx->ure_stack[0])) {
    ctx->ure_stack[0] = JS_NewCFunctionMagic(ctx, ure_get_stack, "stack", 0, JS_CFUNC_generic_magic, 0);
    ctx->ure_stack[1] = JS_NewCFunctionMagic(ctx, ure_set_stack, "stack", 1, JS_CFUNC_generic_magic, 0);
  }
  if (find_own_property1(p, JS_ATOM_stack)) return 0;
  JSProperty *pr = add_property(ctx, p, JS_ATOM_stack, JS_PROP_CONFIGURABLE | JS_PROP_GETSET);
  if (!pr) return -1;
  pr->u.getset.getter = JS_VALUE_GET_OBJ(js_dup(ctx->ure_stack[0])); pr->u.getset.setter = JS_VALUE_GET_OBJ(js_dup(ctx->ure_stack[1])); return 0;
}
static void build_backtrace(JSContext *ctx, JSValueConst error, JSValueConst filter, const char *file, int line, int column, int flags) {
  JSRuntime *rt = ctx->rt;
  bool to = (flags & JS_BACKTRACE_FLAG_FILTER_FUNC) || can_store_error_stack(error) || can_add_backtrace(error);
  if (!to && !JS_IsUndefined(ctx->error_back_trace)) return;
  JSValue kept = JS_GetException(ctx), t = ure_capture(ctx, filter, flags & JS_BACKTRACE_FLAG_SKIP_FIRST_LEVEL ? 1 : 0, file, line, column, file && (flags & JS_BACKTRACE_FLAG_SINGLE_LEVEL));
  if (!JS_IsException(t)) {
    if (!to) set_value(ctx, &ctx->error_back_trace, js_dup(t));
    else {
      JSObject *p = JS_VALUE_GET_OBJ(error);
      if (p->class_id == JS_CLASS_ERROR) { JS_FreeValue(ctx, p->u.object_data); p->u.object_data = JS_TRUE; }
      if (ure_stack_property(ctx, p) < 0 || ure_private_put(ctx, error, rt->ure_trace_atom, t) < 0) JS_FreeValue(ctx, JS_GetException(ctx));
    }
    JS_FreeValue(ctx, t);
  } else JS_FreeValue(ctx, JS_GetException(ctx));
  JS_Throw(ctx, kept);
}
int ure_give_stack(JSContext *ctx, JSValueConst error, JSValueConst text) {
  if (ure_trace_ready(ctx) < 0) return -1;
  UreTrace *t = js_mallocz(ctx, sizeof *t); if (!t) return -1;
  JSValue o = JS_NewObjectProtoClass(ctx, JS_NULL, ctx->rt->ure_trace_class); if (JS_IsException(o)) { js_free(ctx, t); return -1; }
  t->text = js_dup(text); t->ctx = ctx; JS_SetOpaque(o, t);
  int r = ure_stack_property(ctx, JS_VALUE_GET_OBJ(error)) < 0 ? -1 : ure_private_put(ctx, error, ctx->rt->ure_trace_atom, o);
  JS_FreeValue(ctx, o); return r;
}
void ure_prepare_stack(JSRuntime *rt, JSValue (*f)(JSContext *, JSValueConst, JSValueConst)) { rt->ure_prepare = f; }

/* As ErrorUtils::ToString in V8, which writes what the error says of itself when it is made. */
static void ure_stack_header(JSContext *ctx, JSValueConst error, DynBuf *out) {
  JSValue name = JS_GetProperty(ctx, error, JS_ATOM_name), message = JS_IsException(name) ? JS_UNDEFINED : JS_GetProperty(ctx, error, JS_ATOM_message);
  if (JS_IsException(name) || JS_IsException(message)) JS_FreeValue(ctx, JS_GetException(ctx));
  const char *n = JS_IsUndefined(name) || JS_IsException(name) ? NULL : JS_ToCString(ctx, name), *m = JS_IsUndefined(message) || JS_IsException(message) ? NULL : JS_ToCString(ctx, message);
  const char *a = n ? n : "Error", *b = m ? m : "";
  dbuf_putstr(out, a); if (*a && *b) dbuf_putstr(out, ": ");
  dbuf_putstr(out, b);
  JS_FreeCString(ctx, n); JS_FreeCString(ctx, m); JS_FreeValue(ctx, name); JS_FreeValue(ctx, message);
}

int ure_bigint_words(JSContext *ctx, JSValueConst v, int *negative, uint64_t *words, int most) {
  JSBigIntBuf buf;
  JSBigInt *p = JS_VALUE_GET_TAG(v) == JS_TAG_SHORT_BIG_INT ? js_bigint_set_short(&buf, v) : JS_VALUE_GET_PTR(v), *made = NULL;
  *negative = (js_slimb_t)p->tab[p->len - 1] < 0;
  if (*negative) p = made = js_bigint_neg(ctx, p);
  int n = (p->len + 1) / 2;
  while (n > 0 && !p->tab[2 * n - 2] && (2 * n - 1 >= (int)p->len || !p->tab[2 * n - 1])) n--;
  for (int i = 0; i < n && i < most; i++) words[i] = p->tab[2 * i] | (2 * i + 1 < (int)p->len ? (uint64_t)p->tab[2 * i + 1] << 32 : 0);
  js_free(ctx, made);
  return n;
}
JSValue ure_bigint(JSContext *ctx, int negative, const uint64_t *words, int n) {
  JSBigInt *p = js_bigint_new(ctx, 2 * n + 1);
  if (!p) return JS_EXCEPTION;
  for (int i = 0; i < n; i++) { p->tab[2 * i] = (uint32_t)words[i]; p->tab[2 * i + 1] = (uint32_t)(words[i] >> 32); }
  p->tab[2 * n] = 0;
  p = js_bigint_normalize(ctx, p);
  if (negative) { JSBigInt *q = js_bigint_neg(ctx, p); js_free(ctx, p); p = q; }
  return JS_CompactBigInt(ctx, p);
}

JSValue ure_compiling(JSContext *ctx, JSValue host) { JSValue was = ctx->rt->ure_host; ctx->rt->ure_host = host; return was; }
JSValueConst ure_importer(JSRuntime *rt) { return rt->ure_importer; }
