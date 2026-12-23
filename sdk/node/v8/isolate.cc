// Isolates, handles, exceptions, contexts and microtasks. See isolate.h.
#ifdef __wasm__
#include <sched.h>
#include <time.h>
#include <unistd.h>
#endif
#include <sstream>
#include <thread>
#include "isolate.h"
#include <cstdio>
#include <cstdlib>
#include "v8-external-memory-accounter.h"
#include "v8-version-string.h"

using namespace ure;
using v8::FunctionCallbackInfo;
static v8::Platform* the_platform;
namespace i = v8::internal;

static thread_local Iso* t_current;
static thread_local std::vector<Iso*> t_entered;
Iso* i::Isolate::current() { return t_current; }

namespace ure {
void missing(const char* what) { fprintf(stderr, "node: %s is not available in this build\n", what); abort(); }
Thing* thing(JSValueConst v) { return static_cast<Thing*>(JS_GetOpaque(v, g_thing)); }
JSValue carry(Iso* i, Thing* t) {
  JSValue o = JS_NewObjectProtoClass(i->ctx(), JS_NULL, g_thing);
  JS_SetOpaque(o, t);
  return o;
}
Ctx* ctx_of(JSContext* c) { return static_cast<Ctx*>(JS_GetContextOpaque(c)); }
std::string text(JSContext* c, JSValueConst v) {
  size_t n; const char* s = JS_ToCStringLen(c, &n, v);
  if (!s) { JS_FreeValue(c, JS_GetException(c)); return {}; }
  std::string r(s, n); JS_FreeCString(c, s); return r;
}
JSValue str(JSContext* c, const std::string& s) { return JS_NewStringLen(c, s.data(), s.size()); }
JSValue get(JSContext* c, JSValueConst o, const char* name) { return JS_GetPropertyStr(c, o, name); }
void put(JSContext* c, JSValueConst o, const char* name, JSValue v) { JS_DefinePropertyValueStr(c, o, name, v, JS_PROP_C_W_E); }
int prop_flags(v8::PropertyAttribute a) { return (a & v8::ReadOnly ? 0 : JS_PROP_WRITABLE) | (a & v8::DontEnum ? 0 : JS_PROP_ENUMERABLE) | (a & v8::DontDelete ? 0 : JS_PROP_CONFIGURABLE); }
}  // namespace ure

// ---- Handles

Address* i::Isolate::handle(JSValue v) {
  if (next == limit) {
    if (blocks.empty() || limit == blocks.back() + kBlock) {
      Address* b = spare ? spare : static_cast<Address*>(malloc(kBlock * sizeof(Address)));
      spare = nullptr; blocks.push_back(b);
    }
    next = blocks.back(); limit = next + kBlock;
  }
  *next = pack(v);
  return next++;
}
Address* v8::HandleScope::Extend(Isolate* isolate, Address value) { Iso* i = Iso::of(isolate); return i->handle(JS_DupValueRT(i->rt, unpack(value))); }
Address* v8::HandleScope::CreateHandleForCurrentIsolate(Address value) { return Extend(Isolate::GetCurrent(), value); }
// The outermost scope is a moment at which V8 may collect; what died since is cleared here, so nothing is called on it.
void v8::HandleScope::Enter() { Iso* i = Iso::of(isolate_); prev_next_ = i->next; prev_limit_ = i->limit; i->scopes++; }
void v8::HandleScope::Leave() {
  Iso::of(isolate_)->scopes--;
  Iso* i = Iso::of(isolate_);
  while (true) {
    bool same = i->limit == prev_limit_;
    Address* from = same ? prev_next_ : i->blocks.back();
    while (i->next != from) JS_FreeValueRT(i->rt, unpack(*--i->next));
    if (same) return;
    free(i->spare); i->spare = i->blocks.back(); i->blocks.pop_back();
    i->next = i->limit = i->blocks.empty() ? nullptr : i->blocks.back() + Iso::kBlock;
    if (!prev_limit_ && i->blocks.empty()) return;
  }
}
v8::EscapableHandleScopeBase::EscapableHandleScopeBase(Isolate* isolate) { escape_slot_ = Iso::of(isolate)->handle(JS_UNDEFINED); Initialize(isolate); }
Address* v8::EscapableHandleScopeBase::EscapeSlot(Address* s) {
  if (!s) return nullptr;
  *escape_slot_ = pack(JS_DupValueRT(Iso::of(GetIsolate())->rt, unpack(*s)));
  return escape_slot_;
}
v8::SealHandleScope::SealHandleScope(Isolate* isolate) : i_isolate_(Iso::of(isolate)) { prev_sealed_level_ = i_isolate_->scopes; i_isolate_->scopes = 0; }   // the event loop: a scope in it is an outermost one
v8::SealHandleScope::~SealHandleScope() { i_isolate_->scopes = prev_sealed_level_; }

// ---- Globals

namespace v8::api_internal {
static GlobalNode* node(Address* a) { return reinterpret_cast<GlobalNode*>(a); }
Address* GlobalizeReference(i::Isolate* iso, Address v) { auto* n = new GlobalNode{v}; n->iso = iso; JS_DupValueRT(iso->rt, unpack(v)); return &n->value; }
static void strong(GlobalNode* n, bool take) {
  if (n->watch) { ure_weak_drop(n->iso->rt, unpack(n->value), n->watch); n->watch = nullptr; }
  if (n->weak && take && !n->dead) JS_DupValueRT(n->iso->rt, unpack(n->value));
  n->weak = false;
}
void DisposeGlobal(Address* a) {
  if (!a) return;
  GlobalNode* n = node(a);
  if (n->dead) { for (auto& d : n->iso->dying) if (d == n) d = nullptr; }
  else if (n->weak) strong(n, false);
  else JS_FreeValueRT(n->iso->rt, unpack(n->value));
  delete n;
}
static void died(void* p) {   // inside the engine, which is freeing the object
  auto* n = static_cast<GlobalNode*>(p);
  n->watch = nullptr; n->dead = true; n->value = pack(JS_UNDEFINED);
  if (n->clear) { *n->clear = nullptr; n->clear = nullptr; }
  n->iso->dying.push_back(n);
}
static void weaken(GlobalNode* n) {
  if (n->weak || n->dead) return;
  JSValue v = unpack(n->value);
  if (!JS_IsObject(v)) return;             // other values are not collected while someone can still ask for them
  n->weak = true;
  n->watch = ure_weak(n->iso->ctx(), v, died, n);
  JS_FreeValueRT(n->iso->rt, v);
}
void MakeWeak(Address* a, void* parameter, WeakCallbackInfo<void>::Callback f, WeakCallbackType) { auto* n = node(a); n->parameter = parameter; n->callback = f; weaken(n); }
void MakeWeak(Address** a) { auto* n = node(*a); n->clear = reinterpret_cast<void**>(a); weaken(n); }
void* ClearWeak(Address* a) { auto* n = node(a); void* p = n->parameter; n->parameter = nullptr; n->callback = nullptr; if (!n->dead) strong(n, true); return p; }
bool UreIsWeak(Address* a) { return node(a)->weak; }
void MoveGlobalReference(Address** from, Address** to) { if (*from && node(*from)->clear) node(*from)->clear = reinterpret_cast<void**>(to); }
Address* Eternalize(v8::Isolate* isolate, Value* v) { return GlobalizeReference(Iso::of(isolate), pack(slot(v))); }
void UreSetReturn(Address* a, Address v) { JSRuntime* rt = Iso::current()->rt; JSValue old = unpack(*a); *a = pack(JS_DupValueRT(rt, unpack(v))); JS_FreeValueRT(rt, old); }
void ToLocalEmpty() { fprintf(stderr, "FATAL ERROR: v8::ToLocalChecked Empty MaybeLocal\n"); if (auto* f = Iso::current() ? Iso::current()->fatal : nullptr) f("v8::ToLocalChecked", "Empty MaybeLocal"); abort(); }
void FromJustIsNothing() { if (auto* f = Iso::current() ? Iso::current()->fatal : nullptr) f("v8::FromJust", "Maybe value is Nothing"); abort(); }
}  // namespace v8::api_internal
namespace v8::internal {
// The C++ collector's references are strong; the cycle collector finds them through the object that carries their owner (Instance::wrapped).
Address* GlobalizeTracedReference(Isolate* i, Address v, Address*, TracedReferenceStoreMode, TracedReferenceHandling) { return api_internal::GlobalizeReference(i, v); }
void DisposeTracedReference(Address* a) { api_internal::DisposeGlobal(a); }
void MoveTracedReference(Address** from, Address** to) { if (*to) DisposeTracedReference(*to); *to = *from; *from = nullptr; }
bool ShouldThrowOnError(Isolate*) { return true; }
}

void i::Isolate::safe_point() {
  if ((dying.empty() && lingering.empty()) || in_dying) return;
  in_dying = true;
  for (int round = 0; round < 8 && !lingering.empty(); round++) { std::vector<JSValue> all; all.swap(lingering); for (JSValue v : all) ure_last(rt, v); }
  while (!dying.empty()) {
    GlobalNode* n = dying.front(); dying.pop_front();
    if (!n || !n->callback) continue;
    v8::HandleScope scope(api());
    void* none[v8::kEmbedderFieldsInWeakCallback] = {};
    v8::WeakCallbackInfo<void>::Callback second = nullptr;
    void* parameter = n->parameter;
    n->callback(v8::WeakCallbackInfo<void>(api(), parameter, none, &second));
    if (second) { v8::WeakCallbackInfo<void>::Callback more = nullptr; second(v8::WeakCallbackInfo<void>(api(), parameter, none, &more)); }
  }
  in_dying = false;
  collect_cpp(this);
}

// ---- Exceptions

namespace {
struct Caught { Val exception, message; int depth; };
enum { kVerbose = 1, kRethrow = 2, kTerminated = 4, kCapture = 8 };
}
#define CAUGHT static_cast<Caught*>(exception_)
v8::TryCatch::TryCatch(Isolate* isolate) : i_isolate_(Iso::of(isolate)), next_(i_isolate_->top), message_obj_(nullptr), js_stack_comparable_address_(0), flags_(kCapture) {
  exception_ = new Caught{{}, {}, i_isolate_->depth};
  i_isolate_->top = this;
}
v8::TryCatch::~TryCatch() {
  Iso* i = i_isolate_; Caught* c = CAUGHT;
  i->top = next_;
  if (flags_ & kRethrow) { JS_Throw(i->ctx(), JS_DupValueRT(i->rt, c->exception.get())); i->failed(i->ctx()); }
  delete c;
}
static bool abort_flag = false;            // --abort-on-uncaught-exception
// An exception that no JavaScript will catch, with that flag: the program says whether to end here, for a core dump.
void i::Isolate::maybe_abort(JSContext* c) {
  if (!abort_flag || terminate || (abort_on_uncaught && !abort_on_uncaught(api()))) return;
  abort_flag = false;
  v8::HandleScope scope(api());
  JSValue e = JS_GetException(c);
  Local<v8::Message> m = message(c, e);
  fprintf(stderr, "%s\n\nFROM\n", text(c, val(m->Get())).c_str());
  { std::ostringstream o; v8::Message::PrintCurrentStackTrace(api(), o); fputs(o.str().c_str(), stderr); }
  fflush(stderr); abort();
}
void i::Isolate::failed(JSContext* c) {
  if (!JS_HasException(c)) return;
  if (depth == 0 && !top && terminate) { terminate = false; JS_FreeValue(c, JS_GetException(c)); return; }
  if (top) {
    auto* t = static_cast<Caught*>(top->exception_);
    if (t->depth != depth) return;         // JavaScript below may catch it
    maybe_abort(c);
    bool ended = terminate;
    JSValue e = JS_GetException(c);
    t->message = {};
    if (!ended) { v8::HandleScope scope(api()); t->message = Val(c, slot(*message(c, e))); }
    t->exception = Val::own(c, ended ? (JS_FreeValue(c, e), JS_NULL) : e);
    top->flags_ &= ~kTerminated;
    if (ended) { top->flags_ |= kTerminated; if (depth == 0) terminate = false; }
    else if (top->flags_ & kVerbose) report(c, t->exception.get(), t->message.get(), false);
    return;
  }
  if (depth) return;
  maybe_abort(c);
  JSValue e = JS_GetException(c);
  report(c, e, JS_UNDEFINED, true);
  JS_FreeValue(c, e);
}
void i::Isolate::report(JSContext* c, JSValueConst error, JSValueConst m, bool uncaught) {
  v8::HandleScope scope(api());
  Local<v8::Message> l = JS_IsUndefined(m) ? message(c, error) : share<v8::Message>(this, m);
  (void)uncaught;
  auto copy = listeners;
  for (auto& x : copy) if (x.levels & v8::Isolate::kMessageError) x.f(l, x.data.empty() ? share<Value>(this, error) : share<Value>(this, x.data.get()));
}
bool v8::TryCatch::HasCaught() const { return !CAUGHT->exception.empty() || (flags_ & kTerminated) || !CAUGHT->message.empty(); }
bool v8::TryCatch::CanContinue() const { return !(flags_ & kTerminated); }
bool v8::TryCatch::HasTerminated() const { return flags_ & kTerminated; }
v8::Local<v8::Value> v8::TryCatch::ReThrow() { if (!HasCaught()) return {}; flags_ |= kRethrow; return Undefined(i_isolate_->api()); }
v8::Local<v8::Value> v8::TryCatch::Exception() const { return HasCaught() ? share<Value>(i_isolate_, CAUGHT->exception.get()) : Local<Value>(); }
v8::Local<v8::Message> v8::TryCatch::Message() const { return CAUGHT->message.empty() ? Local<v8::Message>() : share<v8::Message>(i_isolate_, CAUGHT->message.get()); }
void v8::TryCatch::Reset() { CAUGHT->exception = {}; CAUGHT->message = {}; flags_ &= ~(kTerminated | kRethrow); }
void v8::TryCatch::SetVerbose(bool v) { flags_ = v ? flags_ | kVerbose : flags_ & ~kVerbose; }
bool v8::TryCatch::IsVerbose() const { return flags_ & kVerbose; }
void v8::TryCatch::SetCaptureMessage(bool) {}

v8::Local<v8::Value> v8::Isolate::ThrowException(Local<Value> e) {
  Iso* i = Iso::of(this); JSContext* c = i->ctx();
  JS_Throw(c, JS_DupValue(c, val(e)));
  i->failed(c);
  return Undefined(this);
}
bool v8::Isolate::HasPendingException() { return JS_HasException(Iso::of(this)->ctx()); }
template <JSValue (*F)(JSContext*, const char*, ...)> static v8::Local<v8::Value> new_error(v8::Local<v8::String> m, v8::Local<v8::Value> options) {
  Iso* i = Iso::current(); JSContext* c = i->ctx();
  JSValue kept = JS_GetException(c);
  F(c, "%s", "");
  JSValue e = JS_GetException(c), ctor = get(c, e, "constructor");
  JS_FreeValue(c, e);
  JSValueConst a[2] = {val(m), val(options)};
  e = JS_CallConstructor(c, ctor, options.IsEmpty() ? 1 : 2, a);
  JS_FreeValue(c, ctor);
  if (JS_IsException(e)) e = JS_GetException(c);
  if (!JS_IsUninitialized(kept)) JS_Throw(c, kept);
  return make<v8::Value>(i, e);
}
static JSValue plain_error(JSContext* c, const char*, ...) { return JS_ThrowPlainError(c, "%s", ""); }
static JSValue type_error(JSContext* c, const char*, ...) { return JS_ThrowTypeError(c, "%s", ""); }
static JSValue range_error(JSContext* c, const char*, ...) { return JS_ThrowRangeError(c, "%s", ""); }
static JSValue syntax_error(JSContext* c, const char*, ...) { return JS_ThrowSyntaxError(c, "%s", ""); }
v8::Local<v8::Value> v8::Exception::Error(Local<String> m, Local<Value> o) { return new_error<plain_error>(m, o); }
v8::Local<v8::Value> v8::Exception::TypeError(Local<String> m, Local<Value> o) { return new_error<type_error>(m, o); }
v8::Local<v8::Value> v8::Exception::RangeError(Local<String> m, Local<Value> o) { return new_error<range_error>(m, o); }
v8::Local<v8::Value> v8::Exception::SyntaxError(Local<String> m, Local<Value> o) { return new_error<syntax_error>(m, o); }
v8::Local<v8::Message> v8::Exception::CreateMessage(Isolate* isolate, Local<Value> e) { return message(Iso::of(isolate)->ctx(), val(e)); }

void v8::Isolate::TerminateExecution() { auto* i = Iso::of(this); i->terminate = true; ure_poke(i->rt); }
bool v8::Isolate::IsExecutionTerminating() { return Iso::of(this)->terminate; }
void v8::Isolate::CancelTerminateExecution() { auto* i = Iso::of(this); i->terminate = false; if (i->first && JS_HasException(i->first->js)) JS_FreeValue(i->first->js, JS_GetException(i->first->js)); }
void v8::Isolate::RequestInterrupt(InterruptCallback f, void* data) { auto* i = Iso::of(this); std::lock_guard l(i->interrupts_lock); i->interrupts.emplace_back(f, data); i->interrupted = true; ure_poke(i->rt); }
#ifdef __wasm__
static double milliseconds() { timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1e3 + t.tv_nsec / 1e6; }
#endif
// Atomics.waitAsync: its promise is settled by a task of the thread that waits, whoever wakes it.
struct Woken : v8::Task {
  Woken(Iso* i, int id, bool late) : i(i), id(id), late(late) {}
  void Run() override {
    auto n = i->waiting.extract(id);
    if (!n) return;
    Iso::Waiting& w = *n.mapped(); In in(w.c);
    late = ure_wait_cancel(w.waiter) && late;
    JSValue a = JS_NewString(in.js, late ? "timed-out" : "ok"); JS_FreeValue(in.js, JS_Call(in.js, w.done.get(), JS_UNDEFINED, 1, const_cast<JSValueConst*>(&a))); JS_FreeValue(in.js, a);
  }
  Iso* i; int id; bool late;
};
static void* wait_async(JSContext* c, JSValueConst done, void* waiter, double ms, void (**wake)(void*)) {
  Iso* i = Iso::of(c); int id = ++i->last_waiting; auto& w = i->waiting[id] = std::make_unique<Iso::Waiting>(i, id, ctx_of(c), Val(c, done), waiter);
  *wake = [](void* p) { auto* w = static_cast<Iso::Waiting*>(p); w->i->runner->PostTask(std::make_unique<Woken>(w->i, w->id, false)); };
  if (std::isfinite(ms)) i->runner->PostDelayedTask(std::make_unique<Woken>(i, id, true), ms / 1000);
  return w.get();
}
static int on_interrupt(JSContext*, void* p) {
  auto* i = static_cast<Iso*>(p);
  while (i->interrupted) {
    std::pair<v8::InterruptCallback, void*> x;
    { std::lock_guard l(i->interrupts_lock); if (i->interrupts.empty()) { i->interrupted = false; break; } x = i->interrupts.front(); i->interrupts.pop_front(); }
    v8::HandleScope scope(i->api());
    x.first(i->api(), x.second);
  }
#ifdef __wasm__
  // Threads take turns, and signals arrive, only at system calls. A computation makes none by itself.
  thread_local double since; double now = milliseconds();
  if (now - since > 20) { sched_yield(); getppid(); since = milliseconds(); }
#endif
  return i->terminate;
}

// ---- Microtasks. The engine has one queue for all contexts.

void i::Isolate::run_microtasks() {
  if (microtasks) return;
  microtasks++;
  JSContext* c = nullptr;
  while (!terminate) {
    v8::HandleScope scope(api());
    JSContext* next_ctx = JS_GetPendingJobContext(rt);
    if (!next_ctx) break;
    In in(ctx_of(next_ctx));
    if (JS_ExecutePendingJob(rt, &c) < 0) failed(c);
    safe_point();
  }
  microtasks--;
  ure_let_go(rt);
  safe_point();
  auto copy = completed;
  for (auto& x : copy) x.first(api(), x.second);
}
namespace v8::internal {
class MicrotaskQueue : public v8::MicrotaskQueue {
 public:
  struct Native { MicrotaskCallback f; void* data; };
  static JSValue native(JSContext* c, int, JSValueConst* a) { auto* n = static_cast<Native*>(as<Pointer>(a[0])->p); n->f(n->data); delete n; return JS_HasException(c) ? JS_EXCEPTION : JS_UNDEFINED; }
  static JSValue call(JSContext* c, int, JSValueConst* a) { return JS_Call(c, a[0], JS_UNDEFINED, 0, nullptr); }
  void EnqueueMicrotask(v8::Isolate*, Local<Function> f) override { JSValueConst a = val(f); JS_EnqueueJob(ure_realm(cur(), a), call, 1, &a); }
  void EnqueueMicrotask(v8::Isolate* i, MicrotaskCallback f, void* data) override { JSValue a = carry(Iso::of(i), new Pointer(new Native{f, data})); JS_EnqueueJob(cur(), native, 1, &a); JS_FreeValue(cur(), a); }
  void AddMicrotasksCompletedCallback(MicrotasksCompletedCallbackWithData f, void* d) override { Iso::current()->completed.emplace_back(f, d); }
  void RemoveMicrotasksCompletedCallback(MicrotasksCompletedCallbackWithData f, void* d) override { std::erase(Iso::current()->completed, std::pair(f, d)); }
  void PerformCheckpoint(v8::Isolate* i) override { Iso::of(i)->run_microtasks(); }
  bool IsRunningMicrotasks() const override { return Iso::current()->microtasks; }
  int GetMicrotasksScopeDepth() const override { return 0; }
};
}
std::unique_ptr<v8::MicrotaskQueue> v8::MicrotaskQueue::New(Isolate*, MicrotasksPolicy) { return std::make_unique<i::MicrotaskQueue>(); }
static i::MicrotaskQueue the_queue;
v8::MicrotaskQueue* v8::Context::GetMicrotaskQueue() { auto* q = self<Ctx>(this)->queue; return q ? q : &the_queue; }
void v8::Isolate::SetMicrotasksPolicy(MicrotasksPolicy) {}

// ---- Isolates

static void on_reject(JSContext* c, JSValueConst promise, JSValueConst reason, bool handled, void*) {
  Iso* i = Iso::of(c);
  if (!i->reject) return;
  v8::HandleScope scope(i->api());
  i->reject(v8::PromiseRejectMessage(share<v8::Promise>(i, promise), handled ? v8::kPromiseHandlerAddedAfterReject : v8::kPromiseRejectWithNoHandler, handled ? Local<Value>() : share<Value>(i, reason)));
}
static JSValue prepare_stack(JSContext* c, JSValueConst error, JSValueConst sites) {
  Iso* i = Iso::of(c); Ctx* x = ctx_of(c);
  if (!i->prepare) return JS_UNDEFINED;
  v8::HandleScope scope(i->api()); In in(x); Local<Value> r;
  i->depth++; bool ok = i->prepare(i->local(x), share<Value>(i, error), share<v8::Array>(i, sites)).ToLocal(&r); i->depth--;
  return ok && !JS_HasException(c) ? JS_DupValue(c, val(r)) : JS_HasException(c) ? JS_EXCEPTION : JS_UNDEFINED;
}
static void on_promise(JSContext* c, JSPromiseHookType type, JSValueConst promise, JSValueConst parent, void*) {
  Iso* i = Iso::of(c); Ctx* x = ctx_of(c);
  static const int order[] = {0, 1, 2, 3};
  JSValueConst f = x->hooks[order[type]].get();
  if (JS_IsFunction(c, f)) {
    JSValueConst a[2] = {promise, parent};
    JSValue r = JS_Call(c, f, JS_UNDEFINED, type == JS_PROMISE_HOOK_INIT ? 2 : 1, a);
    if (JS_IsException(r)) i->failed(c); else JS_FreeValue(c, r);
  }
  if (i->promise_hook) { v8::HandleScope scope(i->api()); i->promise_hook(static_cast<v8::PromiseHookType>(type), share<v8::Promise>(i, promise), share<Value>(i, parent)); }
}
static void hooks_changed(Iso* i) { JS_SetPromiseHook(i->rt, i->promise_hook || i->context_hooks ? on_promise : nullptr, nullptr); }

v8::Isolate* v8::Isolate::Allocate() { auto* i = new Iso(); for (auto& r : i->roots) r = pack(JS_UNDEFINED); for (auto& d : i->data) d = nullptr; return i->api(); }
v8::Isolate* v8::Isolate::Allocate(const IsolateGroup&) { return Allocate(); }
constexpr size_t kStack = 7 << 20;   // of the 8 MB that programs have; Node sets its own limit for workers
void v8::Isolate::Initialize(Isolate* isolate, const CreateParams& p) {
  Iso* i = Iso::of(isolate);
  i->allocator = p.array_buffer_allocator_shared; i->cpp_heap = p.cpp_heap; i->fatal = p.fatal_error_callback; i->oom = p.oom_error_callback;
  i->heap_limit = p.constraints.max_old_generation_size_in_bytes();
  i->rt = JS_NewRuntime();
  JS_SetRuntimeOpaque(i->rt, i);
  JS_SetMaxStackSize(i->rt, kStack);
  JS_SetGCThreshold(i->rt, 32 << 20);
  JS_SetInterruptHandler(i->rt, on_interrupt, i);
  JS_SetHostPromiseRejectionTracker(i->rt, on_reject, nullptr); ure_prepare_stack(i->rt, prepare_stack);
  ure_linger(i->rt, [](JSRuntime* rt, JSValue v) { static_cast<Iso*>(JS_GetRuntimeOpaque(rt))->lingering.push_back(v); });
  JS_SetCanBlock(i->rt, true); ure_waits(i->rt, wait_async); ure_native(i->rt, native_value);
  ure_may_eval(i->rt, [](JSContext* c, JSValueConst text) {
    Iso* i = Iso::current(); if (!i->eval) return false;
    v8::HandleScope h(reinterpret_cast<v8::Isolate*>(i)); auto r = i->eval(share<v8::Context>(i, ctx_of(c)->object), share<v8::Value>(i, text), false); return r.codegen_allowed;
  });
  define_classes(i); setup_scripts(i);
  Iso* before = t_current; t_current = i;
  // A context of its own for values made before the first one of the embedder.
  auto* c = new Ctx(); c->js = JS_NewContextRaw(i->rt); c->iso = i; i->first = c;
  JS_SetContextOpaque(c->js, c); JS_AddIntrinsicBaseObjects(c->js); JS_AddIntrinsicEval(c->js);
  c->object = carry(i, c);
  i->roots[0] = pack(JS_UNDEFINED); i->roots[1] = pack(JS_NULL); i->roots[2] = pack(JS_TRUE); i->roots[3] = pack(JS_FALSE); i->roots[4] = pack(JS_NewStringLen(c->js, "", 0));
  if (the_platform) i->runner = the_platform->GetForegroundTaskRunner(isolate, TaskPriority::kUserBlocking);
  t_current = before;
}
void v8::Isolate::SetStackLimit(uintptr_t limit) {
  Iso* i = Iso::of(this); char here;
  JS_UpdateStackTop(i->rt);
  uintptr_t at = reinterpret_cast<uintptr_t>(&here);
  JS_SetMaxStackSize(i->rt, at > limit ? at - limit : 0);
}
void v8::Isolate::Enter() { t_entered.push_back(t_current); t_current = Iso::of(this); JS_UpdateStackTop(Iso::of(this)->rt); Iso::of(this)->thread = std::this_thread::get_id(); }
void v8::Isolate::Exit() { t_current = t_entered.empty() ? nullptr : t_entered.back(); if (!t_entered.empty()) t_entered.pop_back(); }
v8::Isolate* v8::Isolate::GetCurrent() { return t_current->api(); }
v8::Isolate* v8::Isolate::TryGetCurrent() { return t_current ? t_current->api() : nullptr; }
void v8::Isolate::Deinitialize() {
  Iso* i = Iso::of(this); Iso* before = t_current; t_current = i;
  // The process or the thread ends: callbacks of weak handles no longer run, and the engine's memory goes at once.
  ure_linger(i->rt, nullptr);
  for (auto& [id, w] : i->waiting) ure_wait_cancel(w->waiter);
  i->waiting.clear();
  i->listeners.clear(); i->sources.clear(); i->api_privates.clear();
  while (!i->blocks.empty()) { Address* from = i->blocks.back(); while (i->next != from) JS_FreeValueRT(i->rt, unpack(*--i->next)); free(from); i->blocks.pop_back(); i->next = i->limit = i->blocks.empty() ? nullptr : i->blocks.back() + Iso::kBlock; }
  t_current = before;
}
void v8::Isolate::Free(Isolate* isolate) { Iso* i = Iso::of(isolate); free(i->spare); delete i; }
v8::Isolate::CreateParams::CreateParams() = default;
v8::Isolate::CreateParams::~CreateParams() = default;
void v8::ResourceConstraints::ConfigureDefaults(uint64_t physical, uint64_t) { set_max_old_generation_size_in_bytes(physical ? std::min<uint64_t>(physical / 2, uint64_t{2} << 30) : uint64_t{2} << 30); }

v8::Isolate::DisallowJavascriptExecutionScope::DisallowJavascriptExecutionScope(Isolate* i, OnFailure f) : v8_isolate_(i), on_failure_(f), was_execution_allowed_(true) {}
v8::Isolate::DisallowJavascriptExecutionScope::~DisallowJavascriptExecutionScope() = default;
v8::Isolate::AllowJavascriptExecutionScope::AllowJavascriptExecutionScope(Isolate* i) : v8_isolate_(i), was_execution_allowed_assert_(true), was_execution_allowed_throws_(true), was_execution_allowed_dump_(true) {}
v8::Isolate::AllowJavascriptExecutionScope::~AllowJavascriptExecutionScope() = default;

bool v8::Isolate::AddMessageListenerWithErrorLevel(MessageCallback f, int levels, Local<Value> data) { Iso* i = Iso::of(this); i->listeners.push_back({f, levels, data.IsEmpty() ? Val() : Val(i->ctx(), val(data))}); return true; }
void v8::Isolate::SetCaptureStackTraceForUncaughtExceptions(bool, int, StackTrace::StackTraceOptions) {}
void v8::Isolate::SetPromiseRejectCallback(PromiseRejectCallback f) { Iso::of(this)->reject = f; }
void v8::Isolate::SetPromiseHook(PromiseHook f) { Iso::of(this)->promise_hook = f; hooks_changed(Iso::of(this)); }
void v8::Isolate::SetPrepareStackTraceCallback(PrepareStackTraceCallback f) { Iso::of(this)->prepare = f; }
void v8::Isolate::SetFatalErrorHandler(FatalErrorCallback f) { Iso::of(this)->fatal = f; }
void v8::Isolate::SetOOMErrorHandler(OOMErrorCallback f) { Iso::of(this)->oom = f; }
void v8::Isolate::SetAbortOnUncaughtExceptionCallback(AbortOnUncaughtExceptionCallback f) { Iso::of(this)->abort_on_uncaught = f; }
void v8::Isolate::SetModifyCodeGenerationFromStringsCallback(ModifyCodeGenerationFromStringsCallback2 f) { Iso::of(this)->eval = f; }
void v8::Isolate::SetHostImportModuleDynamicallyCallback(HostImportModuleDynamicallyCallback f) { Iso::of(this)->import_module = f; }
void v8::Isolate::SetHostImportModuleWithPhaseDynamicallyCallback(HostImportModuleWithPhaseDynamicallyCallback) {}
void v8::Isolate::SetHostInitializeImportMetaObjectCallback(HostInitializeImportMetaObjectCallback f) { Iso::of(this)->import_meta = f; }
void v8::Isolate::SetHostCreateShadowRealmContextCallback(HostCreateShadowRealmContextCallback) {}
void v8::Isolate::SetAllowWasmCodeGenerationCallback(AllowWasmCodeGenerationCallback f) { Iso::of(this)->wasm_allowed = f; }
void v8::Isolate::SetWasmStreamingCallback(WasmStreamingCallback f) { Iso::of(this)->wasm_streaming = f; }
void v8::Isolate::SetIdle(bool) {}
void v8::Isolate::ClearKeptObjects() { ure_let_go(Iso::of(this)->rt); }
void v8::Isolate::DumpAndResetStats() {}
void v8::Isolate::DateTimeConfigurationChangeNotification(TimeZoneDetection) { tzset(); }
void v8::Isolate::AddNearHeapLimitCallback(NearHeapLimitCallback, void*) {}
void v8::Isolate::RemoveNearHeapLimitCallback(NearHeapLimitCallback, size_t) {}
void v8::Isolate::AutomaticallyRestoreInitialHeapLimit(double) {}
int64_t v8::Isolate::AdjustAmountOfExternalAllocatedMemory(int64_t n) { return Iso::of(this)->external += n; }
void v8::ExternalMemoryAccounter::Increase(Isolate* i, size_t n) { Iso::of(i)->external += n; }
void v8::ExternalMemoryAccounter::Decrease(Isolate* i, size_t n) { Iso::of(i)->external -= n; }
void v8::ExternalMemoryAccounter::Update(Isolate* i, int64_t n) { Iso::of(i)->external += n; }
v8::ExternalMemoryAccounter::~ExternalMemoryAccounter() = default;
void v8::Isolate::AddGCPrologueCallback(GCCallbackWithData f, void* d, GCType) { Iso::of(this)->prologue.push_back({f, d}); }
void v8::Isolate::AddGCEpilogueCallback(GCCallbackWithData f, void* d, GCType) { Iso::of(this)->epilogue.push_back({f, d}); }
static void drop(std::vector<Iso::GcCallback>& v, v8::Isolate::GCCallbackWithData f, void* d) { std::erase_if(v, [&](auto& x) { return x.f == f && x.data == d; }); }
void v8::Isolate::RemoveGCPrologueCallback(GCCallbackWithData f, void* d) { drop(Iso::of(this)->prologue, f, d); }
void v8::Isolate::RemoveGCEpilogueCallback(GCCallbackWithData f, void* d) { drop(Iso::of(this)->epilogue, f, d); }
void v8::Isolate::LowMemoryNotification() {
  Iso* i = Iso::of(this);
  auto run = [&](std::vector<Iso::GcCallback> v) { for (auto& x : v) x.f(this, kGCTypeMarkSweepCompact, kNoGCCallbackFlags, x.data); };
  run(i->prologue); JS_RunGC(i->rt); run(i->epilogue);
  i->safe_point();
}
v8::CppHeap* v8::Isolate::GetCppHeap() const { return reinterpret_cast<const Iso*>(this)->cpp_heap; }
uint64_t v8::Isolate::GetHashSeed() { return 0; }
std::string v8::Isolate::GetDefaultLocale() { return "en-US"; }
v8::Local<v8::Data> v8::Isolate::GetContinuationPreservedEmbedderDataV2() { Iso* i = Iso::of(this); return share<Data>(i, ure_preserved(i->rt)); }
void v8::Isolate::SetContinuationPreservedEmbedderDataV2(Local<Data> d) { Iso* i = Iso::of(this); ure_preserve(i->ctx(), JS_DupValue(i->ctx(), val(d))); }

void v8::Isolate::GetHeapStatistics(HeapStatistics* h) {
  Iso* i = Iso::of(this); JSMemoryUsage m; memset(&m, 0, sizeof m); JS_ComputeMemoryUsage(i->rt, &m);
  h->total_heap_size_ = m.malloc_size; h->used_heap_size_ = m.memory_used_size; h->total_physical_size_ = m.malloc_size;
  h->heap_size_limit_ = i->heap_limit ? i->heap_limit : size_t{2} << 30;
  h->total_available_size_ = h->heap_size_limit_ > h->used_heap_size_ ? h->heap_size_limit_ - h->used_heap_size_ : 0;
  h->malloced_memory_ = m.malloc_size; h->peak_malloced_memory_ = m.malloc_size; h->external_memory_ = std::max<int64_t>(i->external, 0);
  h->number_of_native_contexts_ = i->all.size();
}
v8::HeapStatistics::HeapStatistics() { memset(static_cast<void*>(this), 0, sizeof *this); }
v8::HeapSpaceStatistics::HeapSpaceStatistics() : space_name_("heap"), space_size_(0), space_used_size_(0), space_available_size_(0), physical_space_size_(0) {}
v8::HeapCodeStatistics::HeapCodeStatistics() { memset(static_cast<void*>(this), 0, sizeof *this); }
size_t v8::Isolate::NumberOfHeapSpaces() { return 1; }
bool v8::Isolate::GetHeapSpaceStatistics(HeapSpaceStatistics* s, size_t n) {
  if (n) return false;
  HeapStatistics h; GetHeapStatistics(&h);
  s->space_name_ = "heap"; s->space_size_ = h.total_heap_size(); s->space_used_size_ = h.used_heap_size(); s->space_available_size_ = h.total_available_size(); s->physical_space_size_ = h.total_physical_size();
  return true;
}
bool v8::Isolate::GetHeapCodeAndMetadataStatistics(HeapCodeStatistics*) { return true; }

// ---- Contexts

bool v8::Isolate::InContext() { return !Iso::of(this)->entered.empty(); }
v8::Local<v8::Context> i::Isolate::local(Ctx* c) { return share<v8::Context>(this, c->object); }
v8::Local<v8::Context> v8::Isolate::GetCurrentContext() { Iso* i = Iso::of(this); return i->entered.empty() ? Local<Context>() : i->local(i->entered.back()); }
void v8::Context::Enter() { Ctx* c = self<Ctx>(this); c->iso->entered.push_back(c); }
void v8::Context::Exit() { self<Ctx>(this)->iso->entered.pop_back(); }

static JSValue member(JSContext* c, JSValueConst o, const char* a, const char* b = nullptr) {
  JSValue v = get(c, o, a);
  if (!b) return v;
  JSValue w = get(c, v, b); JS_FreeValue(c, v); return w;
}
// The functions V8 offers to embedders: trace events from JavaScript.
namespace {
struct TraceData final : v8::ConvertableToTraceFormat { explicit TraceData(std::string s) : json(std::move(s)) {} void AppendAsTraceFormat(std::string* o) const override { *o += json; } std::string json; };
const uint8_t* category(const FunctionCallbackInfo<Value>& a, int k) { return the_platform->GetTracingController()->GetCategoryGroupEnabled(text(cur(), val(a[k])).c_str()); }
void category_enabled(const FunctionCallbackInfo<Value>& a) { a.GetReturnValue().Set(*category(a, 0) != 0); }
void trace(const FunctionCallbackInfo<Value>& a) {   // phase, category, name, id, data
  JSContext* c = cur(); const uint8_t* on = category(a, 1);
  if (!*on) return a.GetReturnValue().Set(false);
  int32_t phase = 0, id = 0; JS_ToInt32(c, &phase, val(a[0]));
  if (!a[2]->IsString() || text(c, val(a[2])).empty()) { JS_ThrowTypeError(c, "Trace event name must be a string with a length above 0"); return; }
  unsigned flags = 1; if (a[3]->IsNumber()) { JS_ToInt32(c, &id, val(a[3])); flags |= 2; } else if (!a[3]->IsNullOrUndefined()) { JS_ThrowTypeError(c, "Trace event id must be a number"); return; }
  int n = 0; const char* key = "data"; uint8_t type = 8; uint64_t none = 0; std::unique_ptr<v8::ConvertableToTraceFormat> data;
  if (!a[4]->IsUndefined()) { JSValue j = JS_JSONStringify(c, val(a[4]), JS_UNDEFINED, JS_UNDEFINED); if (JS_IsException(j)) return; data = std::make_unique<TraceData>(JS_IsUndefined(j) ? "null" : text(c, j)); JS_FreeValue(c, j); n = 1; }
  the_platform->GetTracingController()->AddTraceEvent(static_cast<char>(phase), on, text(c, val(a[2])).c_str(), nullptr, static_cast<uint64_t>(id), 0, n, &key, &type, &none, &data, flags);
  a.GetReturnValue().Set(true);
}
}
void ure::setup_context(Ctx* x) {
  JSContext* c = x->js; JSValue g = JS_GetGlobalObject(c);
  auto keep = [&](Val& to, JSValue v) { to = Val::own(c, v); };
  auto proto = [&](Val& to, const char* cls, const char* method) { JSValue p = member(c, g, cls, "prototype"); keep(to, method ? get(c, p, method) : JS_DupValue(c, p)); JS_FreeValue(c, p); };
  proto(x->function_proto, "Function", nullptr); proto(x->object_proto, "Object", nullptr);
  keep(x->map, member(c, g, "Map")); proto(x->map_set, "Map", "set");
  keep(x->set, member(c, g, "Set")); proto(x->set_add, "Set", "add");
  keep(x->date, member(c, g, "Date")); proto(x->date_value, "Date", "valueOf");
  keep(x->regexp, member(c, g, "RegExp")); proto(x->regexp_exec, "RegExp", "exec");
  keep(x->object_ctor, member(c, g, "Object")); keep(x->freeze, member(c, g, "Object", "freeze")); keep(x->seal, member(c, g, "Object", "seal"));
  keep(x->symbol_for, member(c, g, "Symbol", "for"));
  // V8's own console tells only its inspector.
  JSValue console = JS_NewObject(c); auto nothing = [](const FunctionCallbackInfo<Value>&) {};
  for (const char* n : {"debug", "error", "info", "log", "warn", "dir", "dirxml", "table", "trace", "group", "groupCollapsed", "groupEnd", "clear", "count", "countReset", "assert", "profile", "profileEnd", "time", "timeLog", "timeEnd", "timeStamp", "context", "createTask"}) {
    JSValue f = new_function(x, nothing, JS_UNDEFINED, JS_UNDEFINED, n == std::string("context"), false); JS_DefinePropertyValueStr(c, f, "name", str(c, n), JS_PROP_CONFIGURABLE); put(c, console, n, f);
  }
  { JSValue y = member(c, g, "Symbol", "toStringTag"); JSAtom a = JS_ValueToAtom(c, y); JS_DefinePropertyValue(c, console, a, str(c, "console"), JS_PROP_CONFIGURABLE); JS_FreeAtom(c, a); JS_FreeValue(c, y); }
  JS_DefinePropertyValueStr(c, g, "console", console, JS_PROP_WRITABLE | JS_PROP_CONFIGURABLE);
  { Atom a(c, "InternalError"); JS_DeleteProperty(c, g, a, 0); }
  keep(x->extras, JS_NewObject(c));
  put(c, x->extras.get(), "isTraceCategoryEnabled", new_function(x, category_enabled, JS_UNDEFINED, JS_UNDEFINED, 1, false)); put(c, x->extras.get(), "getContinuationPreservedEmbedderData", new_function(x, [](const FunctionCallbackInfo<Value>& a) { Iso* i = Iso::current(); a.GetReturnValue().Set(share<Value>(i, ure_preserved(i->rt))); }, JS_UNDEFINED, JS_UNDEFINED, 0, false));
  put(c, x->extras.get(), "setContinuationPreservedEmbedderData", new_function(x, [](const FunctionCallbackInfo<Value>& a) { ure_preserve(cur(), JS_DupValue(cur(), val(a[0]))); }, JS_UNDEFINED, JS_UNDEFINED, 1, false));
  put(c, x->extras.get(), "trace", new_function(x, trace, JS_UNDEFINED, JS_UNDEFINED, 5, false));
  JS_FreeValue(c, g);
}
static std::atomic<bool> expose_gc;
static bool no_eval;
static void flag(std::string a) { for (char& c : a) if (c == '_') c = '-'; if (a.starts_with("--expose-gc")) expose_gc = true; if (a.starts_with("--no-expose-gc")) expose_gc = false; if (a == "--abort-on-uncaught-exception") abort_flag = true; if (a == "--no-abort-on-uncaught-exception") abort_flag = false; if (a == "--disallow-code-generation-from-strings") no_eval = true; }
v8::Local<v8::Context> v8::Context::New(Isolate* isolate, ExtensionConfiguration*, MaybeLocal<ObjectTemplate> global, MaybeLocal<Value>, DeserializeInternalFieldsCallback, MicrotaskQueue* queue, DeserializeContextDataCallback, DeserializeAPIWrapperCallback) {
  Iso* i = Iso::of(isolate);
  auto* x = new Ctx(); x->iso = i; x->queue = queue; x->js = JS_NewContext(i->rt);
  JSContext* c = x->js;
  JS_SetContextOpaque(c, x); JS_AddIntrinsicBigInt(c); 
  x->object = carry(i, x); i->all.push_back(x);
  if (no_eval) { x->eval_allowed = false; ure_allow_eval(c, false); }
  setup_context(x);
  // As in V8, an object of its own is between the global object and Object.prototype.
  JSValue old = JS_GetGlobalObject(c), object = JS_GetPrototype(c, old), proto = JS_NewObjectProto(c, object);
  JS_DefinePropertyValueStr(c, proto, "constructor", JS_DupValue(c, x->object_ctor.get()), JS_PROP_WRITABLE | JS_PROP_CONFIGURABLE); JS_FreeValue(c, object);
  Local<ObjectTemplate> t;
  if (global.ToLocal(&t)) {
    In in(x);
    // The global object is made from the template and takes over what the engine put on its own.
    JSValue g = instantiate(x, val(t), proto, JS_UNDEFINED);
    Instance* n = instance(g);
    JSValueConst to = n && !n->real.empty() ? n->real.get() : g;
    JSPropertyEnum* names; uint32_t count;
    JS_GetOwnPropertyNames(c, &names, &count, old, JS_GPN_STRING_MASK | JS_GPN_SYMBOL_MASK);
    for (uint32_t k = 0; k < count; k++) {
      JSPropertyDescriptor d;
      if (JS_GetOwnProperty(c, &d, old, names[k].atom) > 0) {
        JS_DefineProperty(c, to, names[k].atom, d.value, d.getter, d.setter, d.flags | JS_PROP_HAS_CONFIGURABLE | JS_PROP_HAS_ENUMERABLE | (d.flags & JS_PROP_GETSET ? JS_PROP_HAS_GET | JS_PROP_HAS_SET : JS_PROP_HAS_VALUE | JS_PROP_HAS_WRITABLE));
        JS_FreeValue(c, d.value); JS_FreeValue(c, d.getter); JS_FreeValue(c, d.setter);
      }
    }
    JS_FreePropertyEnum(c, names, count);
    JS_DefinePropertyValueStr(c, to, "globalThis", JS_DupValue(c, g), JS_PROP_WRITABLE | JS_PROP_CONFIGURABLE);
    define_wasm(x, to); ure_set_global(c, g);
  }
  else { JS_SetPrototype(c, old, proto); define_wasm(x, old); }
  JS_FreeValue(c, proto); JS_FreeValue(c, old);
  if (expose_gc) { In in(x); JSValue g = JS_GetGlobalObject(c), f = new_function(x, [](const FunctionCallbackInfo<Value>& a) { a.GetIsolate()->LowMemoryNotification(); }, JS_UNDEFINED, JS_UNDEFINED, 0, false); JS_DefinePropertyValueStr(c, g, "gc", f, JS_PROP_WRITABLE | JS_PROP_CONFIGURABLE); JS_FreeValue(c, g); }
  return i->local(x);
}
v8::Local<v8::Object> v8::Context::Global() { Ctx* c = self<Ctx>(this); return make<Object>(c->iso, JS_GetGlobalObject(c->js)); }
v8::Local<v8::Object> v8::Context::GetExtrasBindingObject() { Ctx* c = self<Ctx>(this); return share<Object>(c->iso, c->extras.get()); }
uint32_t v8::Context::GetNumberOfEmbedderDataFields() { Ctx* c = self<Ctx>(this); return std::max(c->data.size(), c->pointers.size()); }
void v8::Context::SetEmbedderData(int n, Local<Value> v) { Ctx* c = self<Ctx>(this); if (c->data.size() <= size_t(n)) c->data.resize(n + 1); c->data[n] = Val(c->js, val(v)); }
v8::Local<v8::Value> v8::Context::SlowGetEmbedderData(int n) { Ctx* c = self<Ctx>(this); return share<Value>(c->iso, size_t(n) < c->data.size() ? c->data[n].get() : JS_UNDEFINED); }
void v8::Context::SetAlignedPointerInEmbedderData(int n, void* p, EmbedderDataTypeTag) { Ctx* c = self<Ctx>(this); if (c->pointers.size() <= size_t(n)) c->pointers.resize(n + 1); c->pointers[n] = p; }
void* v8::Context::SlowGetAlignedPointerFromEmbedderData(int n, EmbedderDataTypeTag) { Ctx* c = self<Ctx>(this); return size_t(n) < c->pointers.size() ? c->pointers[n] : nullptr; }
void v8::Context::SetSecurityToken(Local<Value> v) { Ctx* c = self<Ctx>(this); c->token = Val(c->js, val(v)); }
v8::Local<v8::Value> v8::Context::GetSecurityToken() { Ctx* c = self<Ctx>(this); return share<Value>(c->iso, c->token.get()); }
void v8::Context::AllowCodeGenerationFromStrings(bool v) { Ctx* x = self<Ctx>(this); x->eval_allowed = v; ure_allow_eval(x->js, v); }
bool v8::Context::IsCodeGenerationFromStringsAllowed() const { return self<Ctx>(this)->eval_allowed; }
void v8::Context::SetPromiseHooks(Local<Function> init, Local<Function> before, Local<Function> after, Local<Function> resolve) {
  Ctx* c = self<Ctx>(this); Local<Function> f[] = {init, before, after, resolve};
  for (int k = 0; k < 4; k++) { c->hooks[k] = f[k].IsEmpty() ? Val() : Val(c->js, val(f[k])); if (!f[k].IsEmpty()) c->iso->context_hooks = true; }
  hooks_changed(c->iso);
}

// ---- V8 itself

void v8::V8::InitializePlatform(Platform* p) { the_platform = p; }
void v8::V8::DisposePlatform() { the_platform = nullptr; }
bool v8::V8::Initialize(int) { return true; }
bool v8::V8::Dispose() { return true; }
const char* v8::V8::GetVersion() { return V8_VERSION_STRING; }
void v8::V8::SetEntropySource(EntropySource) {}
bool v8::V8::EnableWebAssemblyTrapHandler(bool) { return false; }
size_t v8::V8::GetWasmMemoryReservationSizeInBytes(WasmMemoryType, size_t n) { return n; }
void v8::V8::SetFlagsFromString(const char* s) { flag(s); }
void v8::V8::SetFlagsFromString(const char* s, size_t n) { flag(std::string(s, n)); }
// Flags of V8 change how it works inside, which is not here; those that programs commonly give are taken and do nothing.
void v8::V8::SetFlagsFromCommandLine(int* argc, char** argv, bool remove) {
  static const char* const known[] = {"max-old-space-size", "max-semi-space-size", "max-heap-size", "min-semi-space-size", "stack-size", "stack-trace-limit", "expose-gc", "harmony", "jitless", "optimize-for-size", "allow-natives-syntax", "abort-on-uncaught-exception", "no-opt", "no-flush-bytecode", "trace-", "prof", "log", "no-harmony", "interpreted-frames-native-stack", "single-threaded", "predictable", "disallow-code-generation-from-strings", "turbo", "no-turbo", "sparkplug", "maglev", "no-maglev", "huge-max-old-generation-size", "js-", "no-js-", "random-seed", "stress", "external-memory-max-reasonable-size", "perf-", "heap-growing-percent", "initial-old-space-size", "track-heap-objects", "concurrent", "no-concurrent", "incremental", "gc-", "always-", "experimental-wasm", "wasm-", "liftoff", "no-liftoff", "verify", "lite-mode", "use-strict", "enable-source-at-csa-bind", "detailed-line-info", "percent"};
  int kept = 1;
  for (int k = 1; k < *argc; k++) {
    std::string a = argv[k]; bool ours = false; flag(a);
    if (a.starts_with("--")) { a = a.substr(2); for (char& ch : a) if (ch == '_') ch = '-'; for (auto* n : known) ours |= a.starts_with(n); }
    if (!ours || !remove) argv[kept++] = argv[k];
  }
  if (remove) *argc = kept;
}
