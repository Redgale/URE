// The inside of the V8 interface: what stands behind v8::Isolate, handles and the objects that JavaScript does not know.
//
// A handle's slot holds a JSValue and owns a reference to it. Things that V8 keeps on its heap but that are not JavaScript values (templates,
// scripts, messages, contexts, ...) are C++ objects derived from Thing, carried by an object of one internal class of the engine, so that handles,
// reference counting and the cycle collector treat them like everything else.
#ifndef URE_V8_ISOLATE_H
#define URE_V8_ISOLATE_H
#include <atomic>
#include <cstring>
#include <deque>
#include <functional>
#include <memory>
#include <mutex>
#include <string>
#include <thread>
#include <unordered_map>
#include <vector>
#include "engine.h"
#include "v8.h"

namespace ure {
using v8::Local, v8::MaybeLocal, v8::Maybe, v8::Just, v8::Nothing, v8::Value, v8::Data;
using Address = v8::internal::Address;
using Iso = v8::internal::Isolate;

// Values and slots. The unused half of a small value is zero, so that equal values are equal slots.
inline Address pack(JSValue v) {
#if __SIZEOF_POINTER__ == 8
  switch (JS_VALUE_GET_TAG(v)) {
  case JS_TAG_INT: case JS_TAG_BOOL: case JS_TAG_NULL: case JS_TAG_UNDEFINED: case JS_TAG_UNINITIALIZED: case JS_TAG_EXCEPTION: v = JS_MKPTR(JS_VALUE_GET_TAG(v), reinterpret_cast<void*>(static_cast<uintptr_t>(static_cast<uint32_t>(JS_VALUE_GET_INT(v)))));
  }
#endif
  Address a; static_assert(sizeof a == sizeof v); memcpy(&a, &v, sizeof a); return a;
}
inline JSValue unpack(Address a) { JSValue v; memcpy(&v, &a, sizeof v); return v; }
inline JSValue& slot(const void* handle) { return *reinterpret_cast<JSValue*>(const_cast<void*>(handle)); }   // `this` of a v8::Value is its slot
template <class T> JSValue val(Local<T> l) { return l.IsEmpty() ? JS_UNDEFINED : slot(*l); }

// A strong reference held by a Thing or by the isolate.
class Val {
 public:
  Val() = default;
  Val(JSContext* c, JSValueConst v) : v_(JS_DupValue(c, v)), rt_(JS_GetRuntime(c)) {}
  static Val own(JSContext* c, JSValue v) { Val r; r.v_ = v; r.rt_ = JS_GetRuntime(c); return r; }
  Val(Val&& o) noexcept : v_(o.v_), rt_(o.rt_) { o.v_ = JS_UNDEFINED; }
  Val& operator=(Val&& o) noexcept { std::swap(v_, o.v_); std::swap(rt_, o.rt_); return *this; }
  Val(const Val& o) : v_(o.rt_ ? JS_DupValueRT(o.rt_, o.v_) : o.v_), rt_(o.rt_) {}
  Val& operator=(const Val& o) { Val c(o); return *this = std::move(c); }
  ~Val() { reset(); }
  void reset() { JSValue v = v_; v_ = JS_UNDEFINED; if (rt_) JS_FreeValueRT(rt_, v); }
  JSValueConst get() const { return v_; }
  JSValue& ref() { return v_; }
  bool empty() const { return JS_IsUndefined(v_); }
  void mark(JSRuntime* rt, JS_MarkFunc* f) const { JS_MarkValue(rt, v_, f); }
 private:
  JSValue v_ = JS_UNDEFINED;
  JSRuntime* rt_ = nullptr;
};

enum class Kind : uint8_t { Context, FunctionTemplate, ObjectTemplate, DictionaryTemplate, Signature, Array, Script, UnboundScript, Module, ModuleRequest, Message, StackTrace, StackFrame, External, Other };
struct Thing {
  explicit Thing(Kind k) : kind(k) {}
  virtual ~Thing() = default;
  virtual void mark(JSRuntime*, JS_MarkFunc*) {}
  const Kind kind;
};
Thing* thing(JSValueConst v);
template <class T> T* as(JSValueConst v) { return static_cast<T*>(thing(v)); }
template <class T, class L> T* as(Local<L> l) { return static_cast<T*>(thing(slot(*l))); }
template <class T> T* self(const void* handle) { return static_cast<T*>(thing(slot(handle))); }

struct Items : Thing { Items() : Thing(Kind::Array) {} std::vector<Val> v; void mark(JSRuntime* r, JS_MarkFunc* f) override { for (auto& x : v) x.mark(r, f); } };
struct Pointer : Thing { explicit Pointer(void* p) : Thing(Kind::External), p(p) {} void* p; };

struct Ctx : Thing {
  Ctx() : Thing(Kind::Context) {}
  JSContext* js = nullptr;
  Iso* iso = nullptr;
  JSValue object = JS_UNDEFINED;   // the value that stands for the context; it lives as long as the isolate
  std::vector<Val> data;
  std::vector<void*> pointers;
  Val function_proto, object_proto, extras, token, map, map_set, set, set_add, date, date_value, regexp, regexp_exec, proxy, object_ctor, freeze, seal, symbol_for, to_detail;
  v8::MicrotaskQueue* queue = nullptr;
  bool eval_allowed = true;
  Val wasm;                      // of wasm.cc, once the program has asked for `WebAssembly`
  Val hooks[4];
};
Ctx* ctx_of(JSContext*);

// The start of every object that has internal fields or handlers.
struct Field { Val value; void* pointer = nullptr; };
struct Handlers;
struct Instance {
  std::vector<Field> fields;
  void* wrapped = nullptr;      // of the C++ collector
  Val handlers, real;           // an ObjectTemplate with handlers, and the object that has the properties they do not answer for
  Val made_by;                  // the FunctionTemplate
  Ctx* ctx = nullptr;
};
Instance* instance(JSValueConst v);
std::string made_by_name(Instance*);
int native_value(JSContext* c, JSValueConst getter, JSValueConst obj, JSValue* value);
extern JSClassID g_thing, g_instance, g_exotic, g_function;

struct TryState;
struct GlobalNode { Address value; bool weak = false, dead = false; UreWeak* watch = nullptr; void* parameter = nullptr; void (*callback)(const v8::WeakCallbackInfo<void>&) = nullptr; void** clear = nullptr; Iso* iso; };
}  // namespace ure

namespace v8::internal {
// Behind v8::Isolate*. The head is known to the headers, which read the roots and the embedder's data directly.
class Isolate : public UreIsolateHead {
 public:
  JSRuntime* rt = nullptr;
  ure::Ctx* first = nullptr;              // for what needs a context but was not given one
  std::vector<ure::Ctx*> entered, all;

  // Handles: blocks of slots. `next` runs from the start of a block to `limit`, its end.
  static constexpr int kBlock = 1022;
  std::vector<Address*> blocks;
  Address *next = nullptr, *limit = nullptr;
  Address* spare = nullptr;

  int depth = 0;                          // native callbacks on the stack
  v8::TryCatch* top = nullptr;
  std::atomic<bool> terminate{false};
  std::mutex interrupts_lock;
  std::deque<std::pair<v8::InterruptCallback, void*>> interrupts;
  std::atomic<bool> interrupted{false};

  std::deque<ure::GlobalNode*> dying;     // weak handles whose callback is due
  std::vector<JSValue> lingering;         // objects with such a handle that only this list refers to
  bool in_dying = false;
  struct Waiting { Isolate* i; int id; ure::Ctx* c; ure::Val done; void* waiter; };
  std::unordered_map<int, std::unique_ptr<Waiting>> waiting;   // Atomics.waitAsync
  int last_waiting = 0;
  int scopes = 0;                         // handle scopes that are open
  int microtasks = 0;
  std::vector<std::pair<v8::MicrotasksCompletedCallbackWithData, void*>> completed;

  struct Listener { v8::MessageCallback f; int levels; ure::Val data; };
  std::vector<Listener> listeners;
  v8::PromiseRejectCallback reject = nullptr;
  v8::PromiseHook promise_hook = nullptr;
  bool context_hooks = false;
  v8::HostImportModuleDynamicallyCallback import_module = nullptr;
  v8::HostInitializeImportMetaObjectCallback import_meta = nullptr;
  v8::ModifyCodeGenerationFromStringsCallback2 eval = nullptr;
  v8::PrepareStackTraceCallback prepare = nullptr;
  v8::Isolate::AbortOnUncaughtExceptionCallback abort_on_uncaught = nullptr;
  v8::FatalErrorCallback fatal = nullptr;
  v8::OOMErrorCallback oom = nullptr;
  struct GcCallback { v8::Isolate::GCCallbackWithData f; void* data; };
  std::vector<GcCallback> prologue, epilogue;
  std::unordered_map<std::string, ure::Val> sources;   // by file name: the text, for messages
  std::unordered_map<std::string, ure::Val> api_privates;
  v8::CppHeap* cpp_heap = nullptr;
  std::shared_ptr<v8::TaskRunner> runner;   // held as long as the isolate, as V8 does: Node counts on it
  int64_t external = 0;
  size_t heap_limit = 0;
  int script_id = 0;
  int wasm_inside = 0;                    // calls from WebAssembly on the stack
  v8::WasmStreamingCallback wasm_streaming = nullptr;
  v8::AllowWasmCodeGenerationCallback wasm_allowed = nullptr;
  std::thread::id thread;
  std::shared_ptr<v8::ArrayBuffer::Allocator> allocator;

  static Isolate* current();
  static Isolate* of(v8::Isolate* i) { return reinterpret_cast<Isolate*>(i); }
  static Isolate* of(JSContext* c) { return static_cast<Isolate*>(JS_GetRuntimeOpaque(JS_GetRuntime(c))); }
  v8::Isolate* api() { return reinterpret_cast<v8::Isolate*>(this); }
  JSContext* ctx() { return entered.empty() ? first->js : entered.back()->js; }

  bool is_private(JSValueConst symbol) { return ure_is_private(ctx(), symbol); }
  Address* handle(JSValue v);             // takes the reference
  void maybe_abort(JSContext* c);
  void failed(JSContext* c);              // an operation threw: hand the exception to who waits for it
  void report(JSContext* c, JSValueConst error, JSValueConst message, bool uncaught);
  void safe_point();                      // run what must not run inside the engine
  void run_microtasks();
  template <class T> v8::Local<T> make(JSValue v);
  v8::Local<v8::Context> local(ure::Ctx* c);
};
}  // namespace v8::internal

namespace ure {
template <class T> Local<T> local(Address* s) { static_assert(sizeof(Local<T>) == sizeof s); Local<T> l; memcpy(static_cast<void*>(&l), &s, sizeof s); return l; }
template <class T> Local<T> make(Iso* i, JSValue v) { return local<T>(i->handle(v)); }
template <class T> Local<T> make(JSContext* c, JSValue v) { return local<T>(Iso::of(c)->handle(v)); }
template <class T> Local<T> share(Iso* i, JSValueConst v) { return local<T>(i->handle(JS_DupValueRT(i->rt, v))); }
template <class T> Local<T> borrow(const JSValue* v) { return local<T>(reinterpret_cast<Address*>(const_cast<JSValue*>(v))); }   // a handle to a slot that someone else owns
// The result of an operation that may have thrown.
template <class T> MaybeLocal<T> maybe(JSContext* c, JSValue v) { if (JS_IsException(v)) { Iso::of(c)->failed(c); return {}; } return make<T>(c, v); }
inline Maybe<bool> maybe(JSContext* c, int r) { if (r < 0) { Iso::of(c)->failed(c); return Nothing<bool>(); } return Just(r != 0); }
JSValue carry(Iso* i, Thing* t);
template <class T> Local<T> make(Iso* i, Thing* t) { return make<T>(i, carry(i, t)); }

inline JSContext* js(Local<v8::Context> c) { return as<Ctx>(c)->js; }
inline JSContext* cur() { return Iso::current()->ctx(); }
// An operation runs in the context it was given.
struct In {
  explicit In(Local<v8::Context> c) : In(as<Ctx>(c)) {}
  explicit In(Ctx* c) : iso(c->iso), js(c->js) { iso->entered.push_back(c); }
  ~In() { iso->entered.pop_back(); }
  In(const In&) = delete;
  Iso* iso; JSContext* js;
};
struct Atom {
  Atom(JSContext* c, JSValueConst v) : c(c), a(JS_ValueToAtom(c, v)) {}
  Atom(JSContext* c, const char* s) : c(c), a(JS_NewAtom(c, s)) {}
  ~Atom() { JS_FreeAtom(c, a); }
  Atom(const Atom&) = delete;
  operator JSAtom() const { return a; }
  JSContext* c; JSAtom a;
};
std::string text(JSContext* c, JSValueConst v);     // UTF-8, never throws
JSValue str(JSContext* c, const std::string& s);
JSValue get(JSContext* c, JSValueConst o, const char* name);
void put(JSContext* c, JSValueConst o, const char* name, JSValue v);
int prop_flags(v8::PropertyAttribute a);
void define_classes(Iso*);
void setup_context(Ctx*);
void setup_scripts(Iso*);
void define_wasm(Ctx*, JSValueConst global);
bool is_wasm_module(JSValueConst v);
bool is_wasm(JSValueConst v);                    // whether it is an object of any of WebAssembly's classes
JSValue shared_memory_buffer(JSContext* c, JSValueConst v);   // of a WebAssembly.Memory that threads can share, else undefined
JSValue shared_memory(JSContext* c, JSValueConst buffer);     // the other way
void wasm_memory_gone(void*, size_t, void*);       // of the buffers on a module's memory
std::string tmpl_name(JSValueConst function_template);
JSValue new_function(Ctx* c, v8::FunctionCallback f, JSValueConst data, JSValueConst tmpl, int length, bool constructor);
JSValue instantiate(Ctx* c, JSValueConst object_template, JSValueConst proto, JSValueConst made_by);
void trace_wrapped(void* object, JSRuntime* rt, JS_MarkFunc* f);
void wrapped_gone(Iso*, void* object);
void collect_cpp(Iso*);
[[noreturn]] void missing(const char* what);        // asked for something this interface does not have
Local<v8::Message> message(JSContext* c, JSValueConst error);
}  // namespace ure

template <class T> v8::Local<T> v8::internal::Isolate::make(JSValue v) { return ure::make<T>(this, v); }
#endif
