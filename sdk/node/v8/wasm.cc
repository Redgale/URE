// WebAssembly inside Node (ADR 0043). A module that a program loads is rewritten to live in this program's memory (crates/embed), and the
// browser compiles it (crates/runtime/src/embed.js). Its functions are called with their arguments in memory, 8 bytes each, and its imports
// call back the same way. What programs see of it is JavaScript: wasm.js, which gets the functions below as one object.
#include <algorithm>
#include <cmath>
#include <map>
#include <mutex>
#include "isolate.h"
#include "v8-wasm.h"

namespace v8::internal::wasm { struct NativeModule { std::vector<uint8_t> bytes; std::string url; }; }
struct v8::WasmStreaming::WasmStreamingImpl { JSContext* c; ure::Val done, failed; std::vector<uint8_t> bytes; };

using namespace ure;

#ifdef __wasm__
#include <sys/mman.h>
#define HOST(result, name, ...) extern "C" __attribute__((__import_module__("linux"), __import_name__("embed_" #name))) result host_##name(__VA_ARGS__);
HOST(int, compile, const void* code, size_t n, char* why, size_t size)
HOST(void, free, int thing)
HOST(int, start, int module, void* me, void* memory, void* base, size_t bytes, const int* given, int count, char* why, size_t size)
HOST(void, moved, int instance, void* base, size_t bytes)
HOST(int, take, int instance, int kind, int index)
HOST(int, whose, int function, void** me)
HOST(int, quick, int instance, int function, void* at, void* out)
HOST(int, call, int instance, int function, void* at, void* out)
HOST(void, throwing, int own, int thing)
HOST(int, dead, void)
HOST(int, global, int type, int mut, const void* at, char* why, size_t size)
HOST(void, global_get, int global, int type, void* at)
HOST(void, global_set, int global, int type, const void* at)
HOST(int, table, int type, unsigned least, int most, const void* at, char* why, size_t size)
HOST(unsigned, table_size, int table)
HOST(int, table_grow, int table, unsigned by, int type, const void* at)
HOST(int, table_get, int table, unsigned index, int type, void* at)
HOST(int, table_set, int table, unsigned index, int type, const void* at)
HOST(int, tag, const char* types, size_t n)
HOST(int, exception, int tag, const char* types, size_t n, const void* at)
HOST(int, exception_get, int exception, int tag, const char* types, size_t n, void* at)
// crates/embed/src/c.rs
extern "C" bool ure_embed(const uint8_t* module, size_t n, uint8_t** out, size_t* length, char** info, size_t* info_length);
extern "C" bool ure_embed_check(const uint8_t* module, size_t n);
extern "C" const uint8_t* ure_embed_custom(const uint8_t* module, size_t n, const char* name, size_t name_length, size_t which, size_t* length);

namespace {
constexpr size_t kPage = 65536;

// Memory that others may still have a buffer on when the module's has moved away.
struct Region {
  explicit Region(size_t n) : size(n), at(mmap(nullptr, n, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0)) {}
  ~Region() { if (at != MAP_FAILED) munmap(at, size); }
  Region(const Region&) = delete;
  bool grow(size_t n) { if (n <= size) return true; if (mremap(at, size, n, 0) == MAP_FAILED) return false; size = n; return true; }
  size_t size; void* at;
};
struct Inst;
// A memory. Threads that share it each have a `Mem` of their own on it.
struct Space { std::shared_ptr<Region> region; size_t bytes = 0; unsigned most = 0; bool shared = false; std::vector<Inst*> users; };
std::mutex shared_lock; std::map<void*, std::weak_ptr<Space>> shared_spaces;   // by where they are
struct Mem : Thing {
  Mem() : Thing(Kind::Other) {}
  std::shared_ptr<Space> space; Val buffer; size_t seen = 0;   // the size that `buffer` has
  void mark(JSRuntime* r, JS_MarkFunc* f) override { buffer.mark(r, f); }
};
// Something of the browser's.
struct Handle : Thing { explicit Handle(int n) : Thing(Kind::Other), n(n) {} ~Handle() override { host_free(n); } int n; };
struct Type { std::string takes, gives; bool callable = true; };
struct Import : Type { Val f; };
struct Inst : Thing {
  Inst() : Thing(Kind::Other) {}
  ~Inst() override { if (memory) std::erase(space->users, this); if (n >= 0) host_free(n); }
  void mark(JSRuntime* r, JS_MarkFunc* f) override { mem.mark(r, f); for (auto& i : imports) i.f.mark(r, f); }
  int n = -1; Ctx* ctx = nullptr; bool quick = false, memory = false; std::shared_ptr<Space> space; Val mem, itself; std::vector<Import> imports; std::unordered_map<int, Type> types;
  std::shared_ptr<std::unordered_map<int, void*>> made = std::make_shared<std::unordered_map<int, void*>>();   // its functions that JavaScript has
};
struct Fn : Thing { Fn() : Thing(Kind::Other) {} ~Fn() override { host_free(n); } void mark(JSRuntime* r, JS_MarkFunc* f) override { inst.mark(r, f); } Val inst; Inst* i; int index, n; const Type* type; };
// What wasm.js gives, for each context.
struct State : Thing {
  State() : Thing(Kind::Other) {}
  Val error, list, exception, module_bytes, module, buffer, memory;
  void mark(JSRuntime* r, JS_MarkFunc* f) override { for (Val* v : {&error, &list, &exception, &module_bytes, &module, &buffer, &memory}) v->mark(r, f); }
};
State* state(JSContext* c) { return as<State>(ctx_of(c)->wasm.get()); }
Mem* mem(JSValueConst v) { return as<Mem>(v); }
int number(JSValueConst v) { return as<Handle>(v)->n; }

JSAtom key(JSContext* c, const char* name) {
  Val& v = Iso::of(c)->api_privates[name];
  if (v.empty()) v = Val::own(c, JS_NewPrivateSymbol(c, name));
  return JS_ValueToAtom(c, v.get());
}
constexpr const char *kFunction = "ure:wasm:function", *kKind = "ure:wasm:kind", *kThing = "ure:wasm:thing";
JSValue mine(JSContext* c, JSValueConst o, const char* name) { if (!JS_IsObject(o) || JS_IsProxy(o)) return JS_UNINITIALIZED; JSAtom a = key(c, name); JSValue v = ure_private_get(c, o, a); JS_FreeAtom(c, a); return v; }
void give(JSContext* c, JSValueConst o, const char* name, JSValue v) { JSAtom a = key(c, name); ure_private_set(c, o, a, v); JS_FreeAtom(c, a); JS_FreeValue(c, v); }
Fn* function_of(JSContext* c, JSValueConst v) { if (!JS_IsFunction(c, v)) return nullptr; JSValue t = mine(c, v, kFunction); if (JS_IsUninitialized(t)) return nullptr; auto* f = as<Fn>(t); JS_FreeValue(c, t); return f; }

// Values of the program's that modules hold, by number; 0 is null.
struct Ref { Val v; Iso* iso = nullptr; };
std::vector<Ref> refs(1); std::vector<int> spare;
int refer(JSContext* c, JSValueConst v) {
  for (int k = 0, n; k < 4 && (n = host_dead()); k++) if (refs[n].iso == Iso::of(c)) { Val gone; std::swap(gone, refs[n].v); refs[n].iso = nullptr; spare.push_back(n); }
  int n; if (spare.empty()) { n = static_cast<int>(refs.size()); refs.emplace_back(); } else { n = spare.back(); spare.pop_back(); }
  refs[n] = {Val(c, v), Iso::of(c)}; return n;
}

JSValue function(JSContext* c, Inst* i, JSValueConst inst, int index);
char letter(const std::string& s) { return s == "i32" ? 'i' : s == "i64" ? 'j' : s == "f32" ? 'f' : s == "f64" ? 'd' : s == "externref" ? 'e' : s == "funcref" ? 'a' : 'v'; }

bool to(JSContext* c, char type, JSValueConst v, uint64_t* at) {
  *at = 0;
  switch (type) {
  case 'i': return JS_ToInt32(c, reinterpret_cast<int32_t*>(at), v) == 0;
  case 'j': return JS_ToBigInt64(c, reinterpret_cast<int64_t*>(at), v) == 0;
  case 'f': { double d; if (JS_ToFloat64(c, &d, v)) return false; auto f = static_cast<float>(d); memcpy(at, &f, 4); return true; }
  case 'd': return JS_ToFloat64(c, reinterpret_cast<double*>(at), v) == 0;
  case 'e': if (!JS_IsNull(v)) *at = refer(c, v); return true;
  case 'a': if (JS_IsNull(v)) return true; if (Fn* f = function_of(c, v)) { *at = f->n; return true; } JS_ThrowTypeError(c, "WebAssembly objects are opaque: function-typed object expected"); return false;
  default: JS_ThrowTypeError(c, "type incompatibility when transforming from/to JS"); return false;
  }
}
JSValue from(JSContext* c, char type, const uint64_t* at) {
  switch (type) {
  case 'i': return JS_NewInt32(c, static_cast<int32_t>(*at));
  case 'j': return JS_NewBigInt64(c, static_cast<int64_t>(*at));
  case 'f': { float f; memcpy(&f, at, 4); return JS_NewNumber(c, f); }
  case 'd': { double d; memcpy(&d, at, 8); return JS_NewNumber(c, d); }
  case 'e': { int n = static_cast<int>(*at); return n ? JS_DupValue(c, refs[n].v.get()) : JS_NULL; }
  case 'a': { int n = static_cast<int>(*at); if (!n) return JS_NULL; void* me; int index = host_whose(n, &me); auto* i = static_cast<Inst*>(me); return function(c, i, i->itself.get(), index); }
  default: return JS_ThrowTypeError(c, "type incompatibility when transforming from/to JS");
  }
}

// Runs function `f` of a module (-1: what it does at its start) with its arguments and results at `at`.
bool run(JSContext* c, Inst* i, int f, uint64_t* at) {
  alignas(8) char out[256]; Iso* iso = Iso::of(c); int before = iso->wasm_inside, thing;
  int r = i->quick ? host_quick(i->n, f, at, out) : host_call(i->n, f, at, out);
  if (!r) return true;
  // Our own functions do not return when a module that they called ends early, unless it is by what they threw themselves.
  if (iso->wasm_inside != before) { fprintf(stderr, "node: the stack ended inside a function that WebAssembly called\n"); abort(); }
  memcpy(&thing, out, 4);
  if (r == 2) { JS_Throw(c, JS_DupValue(c, refs[thing].v.get())); return false; }
  if (r == 4) { JS_ThrowRangeError(c, "Maximum call stack size exceeded"); return false; }
  JSValue a = r == 3 ? carry(iso, new Handle(thing)) : JS_NewString(c, out), e;
  if (r == 3) e = JS_Call(c, state(c)->exception.get(), JS_UNDEFINED, 1, const_cast<JSValueConst*>(&a)); else e = JS_CallConstructor(c, state(c)->error.get(), 1, const_cast<JSValueConst*>(&a));
  JS_FreeValue(c, a); if (!JS_IsException(e)) JS_Throw(c, e);
  return false;
}
JSValue called(JSContext* c, JSValueConst, int argc, JSValueConst* argv, int, JSValueConst* data) {
  Fn* f = as<Fn>(data[0]); const Type& t = *f->type;
  if (!t.callable) return JS_ThrowTypeError(c, "type incompatibility when transforming from/to JS");
  size_t n = std::max({t.takes.size(), t.gives.size(), size_t{1}});
  auto* at = static_cast<uint64_t*>(alloca(n * 8));
  for (size_t k = 0; k < t.takes.size(); k++) if (!to(c, t.takes[k], k < static_cast<size_t>(argc) ? argv[k] : JS_UNDEFINED, at + k)) return JS_EXCEPTION;
  if (!run(c, f->i, f->index, at)) return JS_EXCEPTION;
  if (t.gives.empty()) return JS_UNDEFINED;
  if (t.gives.size() == 1) return from(c, t.gives[0], at);
  JSValue a = JS_NewArray(c);
  for (size_t k = 0; k < t.gives.size(); k++) JS_DefinePropertyValueUint32(c, a, k, from(c, t.gives[k], at + k), JS_PROP_C_W_E);
  return a;
}
// The one function of JavaScript's that stands for a module's, as long as somebody has it.
JSValue function(JSContext* c, Inst* i, JSValueConst inst, int index) {
  if (auto k = i->made->find(index); k != i->made->end()) return JS_DupValue(c, JS_MKPTR(JS_TAG_OBJECT, k->second));
  auto* f = new Fn; f->inst = Val(c, inst); f->i = i; f->index = index; f->n = host_take(i->n, 'f', index); f->type = &i->types.at(index);
  JSValue t = carry(Iso::of(c), f), v = JS_NewCFunctionData2(c, called, std::to_string(index).c_str(), static_cast<int>(f->type->takes.size()), 0, 1, const_cast<JSValueConst*>(&t));
  give(c, v, kFunction, t);
  struct Made { std::shared_ptr<std::unordered_map<int, void*>> all; int index; };
  ure_weak(c, v, [](void* p) { auto* m = static_cast<Made*>(p); m->all->erase(m->index); delete m; }, new Made{i->made, index});
  (*i->made)[index] = JS_VALUE_GET_PTR(v);
  return v;
}

// ---- What modules call

JSValue trap(JSContext* c, const char* why) { JSValue a = JS_NewString(c, why), e = JS_CallConstructor(c, state(c)->error.get(), 1, const_cast<JSValueConst*>(&a)); JS_FreeValue(c, a); return e; }

extern "C" __attribute__((__export_name__("__ure_embed_call"))) int ure_embed_call(Inst* i, int index, uint64_t* at) {
  In in(i->ctx); JSContext* c = in.js; const Import& f = i->imports[index]; in.iso->wasm_inside++;
  auto* args = static_cast<JSValue*>(alloca(f.takes.size() * sizeof(JSValue) + 1)); size_t n = f.takes.size();
  for (size_t k = 0; k < n; k++) args[k] = from(c, f.takes[k], at + k);
  JSValue r = JS_Call(c, f.f.get(), JS_UNDEFINED, static_cast<int>(n), const_cast<JSValueConst*>(args)); bool ok = !JS_IsException(r);
  for (size_t k = 0; k < n; k++) JS_FreeValue(c, args[k]);
  if (ok && f.gives.size() == 1) ok = to(c, f.gives[0], r, at);
  else if (ok && f.gives.size() > 1) {
    JSValue a = JS_IsObject(r) ? JS_Call(c, state(c)->list.get(), JS_UNDEFINED, 1, const_cast<JSValueConst*>(&r)) : JS_ThrowTypeError(c, "multi-return value must be iterable"); int64_t len = 0;
    ok = !JS_IsException(a) && JS_GetLength(c, a, &len) == 0;
    if (ok && len != static_cast<int64_t>(f.gives.size())) { JS_ThrowTypeError(c, "multi-return length mismatch"); ok = false; }
    for (size_t k = 0; ok && k < f.gives.size(); k++) { JSValue v = JS_GetPropertyUint32(c, a, k); ok = !JS_IsException(v) && to(c, f.gives[k], v, at + k); JS_FreeValue(c, v); }
    JS_FreeValue(c, a);
  }
  JS_FreeValue(c, r); in.iso->wasm_inside--;
  if (ok) return 0;
  JSValue e = JS_GetException(c), t = mine(c, e, kThing);
  if (JS_IsUninitialized(t)) host_throwing(1, refer(c, e)); else { host_throwing(0, number(t)); JS_FreeValue(c, t); }
  JS_FreeValue(c, e); return 1;
}
int grow(Mem* mem, unsigned by) {
  Space* m = mem->space.get(); size_t before = m->bytes / kPage, now = before + by;
  if (now > m->most || now > 65535) return -1;
  size_t bytes = now * kPage;
  if (!m->region->grow(bytes)) {
    if (m->shared) return -1;
    // Room for more, so that a memory that grows page by page is not copied each time.
    auto r = std::make_shared<Region>(std::min(bytes + bytes / 2, size_t{m->most} * kPage) / kPage * kPage);
    if (r->at == MAP_FAILED && (r = std::make_shared<Region>(bytes))->at == MAP_FAILED) return -1;
    memcpy(r->at, m->region->at, m->bytes); m->region = std::move(r);
  }
  m->bytes = bytes;
  for (Inst* i : m->users) host_moved(i->n, m->region->at, bytes);
  if (!mem->buffer.empty() && !m->shared) { JS_DetachArrayBuffer(cur(), mem->buffer.get()); mem->buffer.reset(); }
  return static_cast<int>(before);
}
extern "C" __attribute__((__export_name__("__ure_embed_grow"))) int ure_embed_grow(Mem* m, unsigned by) { return grow(m, by); }
// memory.atomic.wait32 and 64, and notify: with those of JavaScript's, so that each wakes the other. -1: what is to be thrown is told.
extern "C" __attribute__((__export_name__("__ure_embed_wait"))) int ure_embed_wait(Inst* i, void* at, int size, int64_t value, int64_t ns) {
  JSContext* c = i->ctx->js;
  if (!i->space->shared) { host_throwing(1, refer(c, Val::own(c, trap(c, "Atomics.wait cannot be called in this context")).get())); return -1; }
  In in(i->ctx); int r = ure_wait(c, at, size, value, ns);
  if (r < 0) { JSValue e = JS_GetException(c); host_throwing(1, refer(c, e)); JS_FreeValue(c, e); }
  return r;
}
extern "C" __attribute__((__export_name__("__ure_embed_notify"))) int ure_embed_notify(void* at, unsigned n) { return ure_notify(at, static_cast<int>(std::min(n, 0x7fffffffu))); }

// ---- What wasm.js calls

#define DO(name) JSValue name(JSContext* c, JSValueConst, int argc, JSValueConst* a)
unsigned count(JSContext* c, JSValueConst v) { int64_t n = 0; JS_ToInt64(c, &n, v); return static_cast<unsigned>(n); }
std::string words(JSContext* c, JSValueConst v) { return text(c, v); }
int list(JSContext* c, JSValueConst v) { int64_t n = 0; JS_GetLength(c, v, &n); return static_cast<int>(n); }
Val item(JSContext* c, JSValueConst v, int k) { return Val::own(c, JS_GetPropertyUint32(c, v, k)); }
JSValue made(JSContext* c, int n, const char* why) { return n < 0 ? n == -3 ? JS_ThrowRangeError(c, "%s", why) : JS_ThrowTypeError(c, "%s", why) : carry(Iso::of(c), new Handle(n)); }

DO(errors) { auto* s = state(c); s->error = Val(c, a[0]); s->list = Val(c, a[1]); s->exception = Val(c, a[2]); return JS_UNDEFINED; }
DO(module) { auto* s = state(c); s->module_bytes = Val(c, a[0]); s->module = Val(c, a[1]); s->buffer = Val(c, a[2]); s->memory = Val(c, a[3]); return JS_UNDEFINED; }
DO(brand) { std::string kind = words(c, a[1]); give(c, a[0], kKind, kind == "Module" ? JS_TRUE : kind == "Memory" ? JS_FALSE : JS_NULL); return JS_UNDEFINED; }
DO(thrown) { give(c, a[0], kThing, JS_DupValue(c, a[1])); return JS_UNDEFINED; }
// A copy of what a buffer or a view on one holds; undefined if it is neither.
DO(bytes) {
  UreBuffer b; UreView w; const uint8_t* p; size_t n;
  if (ure_view(a[0], &w)) { p = w.data; n = w.len; } else if (ure_buffer(a[0], &b)) { p = b.data; n = b.len; } else return JS_UNDEFINED;
  return JS_NewArrayBufferCopy(c, p, n);
}
DO(allowed) {
  Iso* i = Iso::of(c); Ctx* x = ctx_of(c); v8::HandleScope scope(i->api());
  if (!i->wasm_allowed || i->wasm_allowed(i->local(x), v8::String::Empty(i->api()))) return JS_UNDEFINED;
  std::string m = "WebAssembly." + words(c, a[0]) + ": Wasm code generation disallowed by embedder"; JSValue s = str(c, m), e = JS_CallConstructor(c, a[1], 1, const_cast<JSValueConst*>(&s));
  JS_FreeValue(c, s); return JS_IsException(e) ? e : JS_Throw(c, e);
}
// a[1] throws what it is told.
JSValue refuse(JSContext* c, JSValueConst f, const char* s, size_t n) { JSValue m = JS_NewStringLen(c, s, n), r = JS_Call(c, f, JS_UNDEFINED, 1, const_cast<JSValueConst*>(&m)); JS_FreeValue(c, m); JS_FreeValue(c, r); return JS_EXCEPTION; }
DO(embed) {
  UreBuffer b; ure_buffer(a[0], &b); uint8_t* code = nullptr; char* info = nullptr; size_t n = 0, m = 0; char why[512];
  if (!ure_embed(b.data, b.len, &code, &n, &info, &m)) {
    // The browser says it as programs expect it. What it would take and we do not has our own words.
    int h = host_compile(b.data, b.len, why, sizeof why); const char* s = strstr(why, "(): ");
    if (h >= 0) host_free(h);
    JSValue r = h >= 0 || !s ? refuse(c, a[1], info, m) : refuse(c, a[1], s + 4, strlen(s + 4)); free(info); return r;
  }
  int h = host_compile(code, n, why, sizeof why); free(code);
  if (h < 0) { free(info); return refuse(c, a[1], why, strlen(why)); }
  JSValue r = JS_NewArray(c); JS_DefinePropertyValueUint32(c, r, 0, carry(Iso::of(c), new Handle(h)), JS_PROP_C_W_E); JS_DefinePropertyValueUint32(c, r, 1, JS_NewStringLen(c, info, m), JS_PROP_C_W_E);
  free(info); return r;
}
DO(check) { UreBuffer b; ure_buffer(a[0], &b); return JS_NewBool(c, ure_embed_check(b.data, b.len)); }
DO(custom) {
  UreBuffer b; ure_buffer(a[0], &b); std::string name = words(c, a[1]); JSValue r = JS_NewArray(c); size_t n;
  for (int k = 0; const uint8_t* p = ure_embed_custom(b.data, b.len, name.data(), name.size(), k, &n); k++) JS_DefinePropertyValueUint32(c, r, k, JS_NewArrayBufferCopy(c, p, n), JS_PROP_C_W_E);
  return r;
}
DO(memory) {
  auto m = std::make_shared<Space>(); m->bytes = size_t{count(c, a[0])} * kPage; m->shared = JS_ToBool(c, a[2]); double most = 0; JS_ToFloat64(c, &most, a[1]); m->most = most < 0 ? 65535 : static_cast<unsigned>(std::min(most, 65535.0));
  // One that several threads use stays where it is, so there is room behind it from the start.
  size_t room = m->shared ? std::min(std::max(m->bytes * 2, m->bytes + (size_t{16} << 20)), size_t{m->most} * kPage) : m->bytes;
  if (count(c, a[0]) < 65536) m->region = std::make_shared<Region>(std::max(room, kPage));
  if (m->region && m->region->at == MAP_FAILED && room > m->bytes) m->region = std::make_shared<Region>(std::max(m->bytes, kPage));
  if (!m->region || m->region->at == MAP_FAILED) return JS_ThrowRangeError(c, "WebAssembly.Memory(): could not allocate memory");
  if (m->shared) { std::lock_guard l(shared_lock); std::erase_if(shared_spaces, [](auto& s) { return s.second.expired(); }); shared_spaces[m->region->at] = m; }
  auto* r = new Mem; r->space = std::move(m); return carry(Iso::of(c), r);
}
DO(pages) { return JS_NewInt64(c, mem(a[0])->space->bytes / kPage); }
DO(grown) { return JS_NewInt32(c, grow(mem(a[0]), count(c, a[1]))); }
// What keeps the memory that a buffer is on.
struct Held { std::shared_ptr<Region> region; std::shared_ptr<Space> space; };
DO(buffer) {
  Mem* m = mem(a[0]); Space* s = m->space.get();
  if (m->buffer.empty() || m->seen != s->bytes) {
    v8::HandleScope scope(Iso::of(c)->api()); auto* held = new Held{s->region, s->shared ? m->space : nullptr}; auto* gone = wasm_memory_gone; m->seen = s->bytes;
    if (s->shared) m->buffer = Val(c, val(v8::SharedArrayBuffer::New(Iso::of(c)->api(), v8::SharedArrayBuffer::NewBackingStore(s->region->at, s->bytes, gone, held))));
    else { m->buffer = Val(c, val(v8::ArrayBuffer::New(Iso::of(c)->api(), v8::ArrayBuffer::NewBackingStore(s->region->at, s->bytes, gone, held)))); ure_buffer_key(m->buffer.get(), true); }
  }
  return JS_DupValue(c, m->buffer.get());
}
// (module, memory or null, functions, globals tables and tags, types of functions, whether others may keep its functions, whether it calls nobody, how to fail)
DO(start) {
  auto* i = new Inst; Val self = Val::own(c, carry(Iso::of(c), i)); i->ctx = ctx_of(c);
  if (!JS_IsNull(a[1])) { i->mem = Val(c, a[1]); i->space = mem(a[1])->space; i->memory = true; }
  for (int k = 0, n = list(c, a[2]); k < n; k += 3) { Import f; f.f = item(c, a[2], k); f.takes = words(c, item(c, a[2], k + 1).get()); f.gives = words(c, item(c, a[2], k + 2).get()); i->imports.push_back(std::move(f)); }
  std::vector<int> given;
  for (int k = 0, n = list(c, a[3]); k < n; k += 3) { given.push_back(words(c, item(c, a[3], k).get())[0]); given.push_back(static_cast<int>(count(c, item(c, a[3], k + 1).get()))); given.push_back(number(item(c, a[3], k + 2).get())); }
  JSPropertyEnum* names; uint32_t n;
  if (JS_GetOwnPropertyNames(c, &names, &n, a[4], JS_GPN_STRING_MASK) < 0) return JS_EXCEPTION;
  for (uint32_t k = 0; k < n; k++) {
    Val t = Val::own(c, JS_GetProperty(c, a[4], names[k].atom)), from = item(c, t.get(), 0), to = item(c, t.get(), 1), key = Val::own(c, JS_AtomToString(c, names[k].atom)); Type& y = i->types[static_cast<int>(count(c, key.get()))];
    for (int q = 0, m = list(c, from.get()); q < m; q++) y.takes += letter(words(c, item(c, from.get(), q).get()));
    for (int q = 0, m = list(c, to.get()); q < m; q++) y.gives += letter(words(c, item(c, to.get(), q).get()));
    y.callable = JS_ToBool(c, item(c, t.get(), 2).get());
  }
  JS_FreePropertyEnum(c, names, n);
  i->quick = JS_ToBool(c, a[6]);
  Space* m = i->space.get(); char why[512];
  i->n = host_start(number(a[0]), i, m ? mem(a[1]) : nullptr, m ? m->region->at : nullptr, m ? m->bytes : 0, given.data(), static_cast<int>(given.size() / 3), why, sizeof why);
  if (m) m->users.push_back(i);
  if (i->n < 0) { if (m) m->users.pop_back(); i->memory = false; return refuse(c, a[7], why, strlen(why)); }
  // A table can hold its functions after everything else has forgotten it.
  if (JS_ToBool(c, a[5])) i->itself = self;
  return JS_DupValue(c, self.get());
}
DO(init) { uint64_t none = 0; return run(c, as<Inst>(a[0]), -1, &none) ? JS_UNDEFINED : JS_EXCEPTION; }
DO(take) { return carry(Iso::of(c), new Handle(host_take(as<Inst>(a[0])->n, words(c, a[1])[0], static_cast<int>(count(c, a[2]))))); }
DO(function_) { return function(c, as<Inst>(a[0]), a[0], static_cast<int>(count(c, a[1]))); }
DO(signature) { Fn* f = function_of(c, a[0]); return f ? str(c, f->type->takes + ":" + f->type->gives) : JS_UNDEFINED; }
DO(global) { uint64_t at; char why[512], t = words(c, a[0])[0]; if (!to(c, t, a[2], &at)) return JS_EXCEPTION; return made(c, host_global(t, JS_ToBool(c, a[1]), &at, why, sizeof why), why); }
DO(global_get) { uint64_t at = 0; char t = words(c, a[1])[0]; if (t == 'v') return from(c, t, &at); host_global_get(number(a[0]), t, &at); return from(c, t, &at); }
DO(global_set) { uint64_t at; char t = words(c, a[1])[0]; if (!to(c, t, a[2], &at)) return JS_EXCEPTION; host_global_set(number(a[0]), t, &at); return JS_UNDEFINED; }
DO(table) { uint64_t at; char why[512], t = words(c, a[0])[0]; double most; JS_ToFloat64(c, &most, a[2]); if (!to(c, t, a[3], &at)) return JS_EXCEPTION; return made(c, host_table(t, count(c, a[1]), most < 0 ? -1 : static_cast<int>(static_cast<unsigned>(std::min(most, 4294967294.0))), &at, why, sizeof why), why); }
DO(table_size) { return JS_NewInt64(c, host_table_size(number(a[0]))); }
DO(table_grow) { uint64_t at; char t = words(c, a[2])[0]; if (!to(c, t, a[3], &at)) return JS_EXCEPTION; return JS_NewInt32(c, host_table_grow(number(a[0]), count(c, a[1]), t, &at)); }
DO(table_get) { uint64_t at = 0; char t = words(c, a[2])[0]; if (host_table_get(number(a[0]), count(c, a[1]), t, &at)) return JS_ThrowRangeError(c, "invalid address"); return from(c, t, &at); }
DO(table_set) { uint64_t at; char t = words(c, a[2])[0]; if (!to(c, t, a[3], &at)) return JS_EXCEPTION; if (host_table_set(number(a[0]), count(c, a[1]), t, &at)) return JS_ThrowRangeError(c, "invalid address"); return JS_UNDEFINED; }
DO(tag) { std::string t = words(c, a[0]); return carry(Iso::of(c), new Handle(host_tag(t.data(), t.size()))); }
DO(exception) { std::string t = words(c, a[1]); std::vector<uint64_t> at(t.size() + 1); for (size_t k = 0; k < t.size(); k++) if (!to(c, t[k], item(c, a[2], k).get(), &at[k])) return JS_EXCEPTION; return carry(Iso::of(c), new Handle(host_exception(number(a[0]), t.data(), t.size(), at.data()))); }
DO(payload) {
  std::string t = words(c, a[2]); std::vector<uint64_t> at(t.size() + 1); if (!host_exception_get(number(a[0]), number(a[1]), t.data(), t.size(), at.data())) return JS_UNDEFINED;
  JSValue r = JS_NewArray(c); for (size_t k = 0; k < t.size(); k++) JS_DefinePropertyValueUint32(c, r, k, from(c, t[k], &at[k]), JS_PROP_C_W_E); return r;
}
DO(stream) {
  Iso* i = Iso::of(c); auto impl = std::make_unique<v8::WasmStreaming::WasmStreamingImpl>(); impl->c = c; impl->done = Val(c, a[1]); impl->failed = Val(c, a[2]);
  struct Held : Pointer { explicit Held(std::shared_ptr<v8::WasmStreaming> w) : Pointer(&s), s(std::move(w)) {} std::shared_ptr<v8::WasmStreaming> s; };
  JSValue data = carry(i, new Held(std::make_shared<v8::WasmStreaming>(std::move(impl)))), f = new_function(ctx_of(c), i->wasm_streaming, data, JS_UNDEFINED, 1, false), r = JS_Call(c, f, JS_UNDEFINED, 1, a);
  JS_FreeValue(c, data); JS_FreeValue(c, f); return r;
}
}  // namespace

static JSValue interface(JSContext* c) {
  static const char source[] = {
#embed "wasm.js"
    , 0};
  static const struct { const char* name; JSCFunction* f; } all[] = {{"errors", errors}, {"module", module}, {"brand", brand}, {"thrown", thrown}, {"bytes", bytes}, {"allowed", allowed}, {"embed", embed}, {"check", check}, {"custom", custom}, {"memory", memory}, {"pages", pages},
    {"grow", grown}, {"buffer", buffer}, {"start", start}, {"init", init}, {"take", take}, {"function", function_}, {"signature", signature}, {"global", global}, {"globalGet", global_get}, {"globalSet", global_set}, {"table", table}, {"tableSize", table_size}, {"tableGrow", table_grow},
    {"tableGet", table_get}, {"tableSet", table_set}, {"tag", tag}, {"exception", exception}, {"payload", payload}};
  Ctx* x = ctx_of(c); Iso* i = Iso::of(c); In in(x); x->wasm = Val::own(c, carry(i, new State));
  JSValue n = JS_NewObjectProto(c, JS_NULL); for (auto& f : all) put(c, n, f.name, JS_NewCFunction(c, f.f, f.name, 8));
  JSEvalOptions o = {JS_EVAL_OPTIONS_VERSION, JS_EVAL_TYPE_GLOBAL, "node:internal/webassembly", 1};
  JSValue f = JS_Eval2(c, source, sizeof source - 1, &o); if (JS_IsException(f)) { JS_FreeValue(c, n); return f; }
  JSValue a[] = {n, i->wasm_streaming ? JS_NewCFunction(c, stream, "stream", 3) : JS_UNDEFINED}, r = JS_Call(c, f, JS_UNDEFINED, 2, const_cast<JSValueConst*>(a));
  JS_FreeValue(c, a[0]); JS_FreeValue(c, a[1]); JS_FreeValue(c, f); return r;
}
void ure::wasm_memory_gone(void*, size_t, void* p) { delete static_cast<Held*>(p); }
void ure::define_wasm(Ctx* x, JSValueConst global) { ure_lazy(x->js, global, "WebAssembly", interface); }

// ---- V8's own interface

static bool kind(JSValueConst v, bool module) { JSContext* c = cur(); JSValue k = mine(c, v, kKind); return JS_IsBool(k) && JS_VALUE_GET_BOOL(k) == module; }
bool ure::is_wasm_module(JSValueConst v) { return kind(v, true); }
bool ure::is_wasm(JSValueConst v) { return !JS_IsUninitialized(mine(cur(), v, kKind)); }
JSValue ure::shared_memory_buffer(JSContext* c, JSValueConst v) {
  if (!kind(v, false)) return JS_UNDEFINED;
  JSValue b = JS_Call(c, state(c)->buffer.get(), JS_UNDEFINED, 1, &v); UreBuffer u{}; if (ure_buffer(b, &u) && u.shared) return b;
  JS_FreeValue(c, b); return JS_UNDEFINED;
}
JSValue ure::shared_memory(JSContext* c, JSValueConst buffer) {
  UreBuffer u{}; std::shared_ptr<Space> s;
  if (!ure_buffer(buffer, &u)) return JS_UNDEFINED;
  { std::lock_guard l(shared_lock); if (auto f = shared_spaces.find(u.data); f != shared_spaces.end()) s = f->second.lock(); }
  if (!s) return JS_UNDEFINED;
  JSValue g = JS_GetGlobalObject(c), w = get(c, g, "WebAssembly"); JS_FreeValue(c, g); JS_FreeValue(c, w);   // makes sure of the interface
  auto* m = new Mem; m->space = std::move(s); JSValue a[] = {carry(Iso::of(c), m), JS_NewInt64(c, m->space->most)}, r = JS_Call(c, state(c)->memory.get(), JS_UNDEFINED, 2, const_cast<JSValueConst*>(a)); JS_FreeValue(c, a[0]); return r;
}
bool v8::Value::IsWasmMemoryObject() const { return kind(slot(this), false); }
bool v8::Value::IsWasmModuleObject() const { return kind(slot(this), true); }
v8::Local<v8::ArrayBuffer> v8::WasmMemoryObject::Buffer() { JSContext* c = cur(); JSValueConst me = slot(this); return make<ArrayBuffer>(c, JS_Call(c, state(c)->buffer.get(), JS_UNDEFINED, 1, &me)); }
v8::CompiledWasmModule v8::WasmModuleObject::GetCompiledModule() {
  JSContext* c = cur(); JSValueConst me = slot(this); JSValue b = JS_Call(c, state(c)->module_bytes.get(), JS_UNDEFINED, 1, &me); UreBuffer u{}; ure_buffer(b, &u);
  auto m = std::make_shared<internal::wasm::NativeModule>(); m->bytes.assign(u.data, u.data + u.len); JS_FreeValue(c, b); return CompiledWasmModule(std::move(m), {});
}
v8::MaybeLocal<v8::WasmModuleObject> v8::WasmModuleObject::FromCompiledModule(Isolate* iso, const CompiledWasmModule& m) {
  JSContext* c = Iso::of(iso)->ctx(); JSValue g = JS_GetGlobalObject(c), w = get(c, g, "WebAssembly"); JS_FreeValue(c, g); JS_FreeValue(c, w);   // makes sure of the interface
  const auto& bytes = m.native_module_->bytes; JSValue b = JS_NewArrayBufferCopy(c, bytes.data(), bytes.size()), r = JS_Call(c, state(c)->module.get(), JS_UNDEFINED, 1, const_cast<JSValueConst*>(&b)); JS_FreeValue(c, b); return maybe<WasmModuleObject>(c, r);
}
v8::WasmStreaming::WasmStreaming(std::unique_ptr<WasmStreamingImpl> i) : impl_(std::move(i)) {}
v8::WasmStreaming::~WasmStreaming() = default;
std::shared_ptr<v8::WasmStreaming> v8::WasmStreaming::Unpack(Isolate*, Local<Value> v) { return *static_cast<std::shared_ptr<WasmStreaming>*>(as<Pointer>(v)->p); }
void v8::WasmStreaming::OnBytesReceived(const uint8_t* p, size_t n) { impl_->bytes.insert(impl_->bytes.end(), p, p + n); }
void v8::WasmStreaming::Finish(const ModuleCachingCallback&) { JSContext* c = impl_->c; JSValue b = JS_NewArrayBufferCopy(c, impl_->bytes.data(), impl_->bytes.size()); JS_FreeValue(c, JS_Call(c, impl_->done.get(), JS_UNDEFINED, 1, const_cast<JSValueConst*>(&b))); JS_FreeValue(c, b); }
void v8::WasmStreaming::Abort(MaybeLocal<Value> e) { JSContext* c = impl_->c; Local<Value> v; if (!e.ToLocal(&v)) return; JSValueConst a = val(v); JS_FreeValue(c, JS_Call(c, impl_->failed.get(), JS_UNDEFINED, 1, &a)); }
void v8::WasmStreaming::SetUrl(const char*, size_t) {}
#else
// Where there is no browser to compile it, as when Node for URE is tried out on Linux, programs find no `WebAssembly`.
void ure::define_wasm(Ctx*, JSValueConst) {}
void ure::wasm_memory_gone(void*, size_t, void*) {}
bool ure::is_wasm_module(JSValueConst) { return false; }
bool ure::is_wasm(JSValueConst) { return false; }
JSValue ure::shared_memory_buffer(JSContext*, JSValueConst) { return JS_UNDEFINED; }
JSValue ure::shared_memory(JSContext*, JSValueConst) { return JS_UNDEFINED; }
bool v8::Value::IsWasmMemoryObject() const { return false; }
bool v8::Value::IsWasmModuleObject() const { return false; }
v8::Local<v8::ArrayBuffer> v8::WasmMemoryObject::Buffer() { return {}; }
v8::CompiledWasmModule v8::WasmModuleObject::GetCompiledModule() { return CompiledWasmModule(nullptr, {}); }
v8::MaybeLocal<v8::WasmModuleObject> v8::WasmModuleObject::FromCompiledModule(Isolate*, const CompiledWasmModule&) { return {}; }
v8::WasmStreaming::WasmStreaming(std::unique_ptr<WasmStreamingImpl> i) : impl_(std::move(i)) {}
v8::WasmStreaming::~WasmStreaming() = default;
std::shared_ptr<v8::WasmStreaming> v8::WasmStreaming::Unpack(Isolate*, Local<Value>) { return nullptr; }
void v8::WasmStreaming::OnBytesReceived(const uint8_t*, size_t) {}
void v8::WasmStreaming::Finish(const ModuleCachingCallback&) {}
void v8::WasmStreaming::Abort(MaybeLocal<Value>) {}
void v8::WasmStreaming::SetUrl(const char*, size_t) {}
#endif
v8::CompiledWasmModule::CompiledWasmModule(std::shared_ptr<internal::wasm::NativeModule> m, std::string s) : native_module_(std::move(m)), source_url_(std::move(s)) {}
