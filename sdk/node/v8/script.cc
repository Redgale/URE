// Scripts, functions compiled from text, modules, stack traces and messages.
#include <algorithm>
#include "isolate.h"

using namespace ure;
namespace i = v8::internal;

namespace {
struct Code : Thing {   // a compiled script, and what the host said about it
  Code() : Thing(Kind::UnboundScript) {}
  std::vector<std::pair<Ctx*, Val>> compiled;   // the engine's code belongs to one context
  std::string file, map_url;
  void mark(JSRuntime* r, JS_MarkFunc* f) override { for (auto& c : compiled) c.second.mark(r, f); }
};
struct Bound : Thing { Bound(Val c, Ctx* x) : Thing(Kind::Script), code(std::move(c)), ctx(x) {} Val code; Ctx* ctx; void mark(JSRuntime* r, JS_MarkFunc* f) override { code.mark(r, f); } };
struct Request : Thing { Request() : Thing(Kind::ModuleRequest) {} Val name, attributes; void mark(JSRuntime* r, JS_MarkFunc* f) override { name.mark(r, f); attributes.mark(r, f); } };
struct Mod : Thing {
  Mod() : Thing(Kind::Module) {}
  JSModuleDef* def = nullptr; Ctx* ctx = nullptr; Val value, requests; std::string file, map_url;
  v8::Module::SyntheticModuleEvaluationSteps steps = nullptr;
  bool linked = false, visiting = false, source = true;
  void mark(JSRuntime* r, JS_MarkFunc* f) override { value.mark(r, f); requests.mark(r, f); }
};
struct Frame : Thing { Frame() : Thing(Kind::StackFrame) {} std::string file, function; int line = 0, column = 0; bool eval = false, constructor = false; };
struct Trace : Thing { Trace() : Thing(Kind::StackTrace) {} std::vector<Val> frames; void mark(JSRuntime* r, JS_MarkFunc* f) override { for (auto& x : frames) x.mark(r, f); } };
struct Msg : Thing { Msg() : Thing(Kind::Message) {} std::string text, file, source; int line = 0, column = 0, length = 1; Val trace; void mark(JSRuntime* r, JS_MarkFunc* f) override { trace.mark(r, f); } };
/** The line of the source that a message is about. */
static void source_line(Iso* i, JSContext* c, Msg* m) {
  if (auto k = i->sources.find(m->file); k != i->sources.end()) {
    std::string t = text(c, k->second.get()); size_t p = 0;
    for (int n = 1; n < m->line && p != std::string::npos; n++) { p = t.find('\n', p); if (p != std::string::npos) p++; }
    if (p != std::string::npos) { m->source = t.substr(p, t.find('\n', p) == std::string::npos ? std::string::npos : t.find('\n', p) - p); if (m->source.ends_with('\r')) m->source.pop_back(); }
  }
}

// //# sourceMappingURL=... at the end of a text
std::string magic(const std::string& s, const char* name) {
  std::string key = std::string("# ") + name + "="; size_t at = s.rfind(key);
  if (at == std::string::npos || at < 2 || s[at - 1] != '/') return {};
  size_t from = at + key.size(), to = s.find_first_of(" \t\r\n'\"", from);
  return s.substr(from, to == std::string::npos ? to : to - from);
}
}  // namespace

static void remember(Iso* i, const std::string& file, const Val& source) { if (!file.empty() && !file.starts_with("node:")) i->sources[file] = source; }
// What is compiled while this lives belongs to these options; V8 gives code without any an empty array.
struct Compiling {
  Compiling(Ctx* x, Local<Data> options) : c(x->js), was(ure_compiling(c, options.IsEmpty() ? carry(x->iso, new Items) : JS_DupValue(c, slot(*options)))) {}
  ~Compiling() { JS_FreeValue(c, ure_compiling(c, was)); }
  JSContext* c; JSValue was;
};
namespace {
struct Text {   // the text of a script, ready for the parser, which wants a zero after it
  Text(JSContext* c, JSValueConst v, const char* before = "", const char* after = "") { s = before; size_t at = s.size(); s += text(c, v); if (s.compare(at, 2, "#!") == 0) s[at] = s[at + 1] = '/'; s += after; }
  std::string s;
};
JSValue eval(JSContext* c, const std::string& s, const std::string& file, int line, int flags) {
  JSEvalOptions o = {JS_EVAL_OPTIONS_VERSION, flags | JS_EVAL_FLAG_COMPILE_ONLY, file.empty() ? "<anonymous>" : file.c_str(), line};
  return JS_Eval2(c, s.c_str(), s.size(), &o);
}
constexpr uint32_t kTag = 0x55524532;   // of code caches: the engine's version is in what it writes
v8::ScriptCompiler::CachedData* cache(JSContext* c, JSValue code) {
  size_t n; uint8_t* p = JS_IsUndefined(code) ? nullptr : JS_WriteObject(c, &n, code, JS_WRITE_OBJ_BYTECODE);
  JS_FreeValue(c, code);
  if (!p) { if (JS_HasException(c)) JS_FreeValue(c, JS_GetException(c)); return nullptr; }
  auto* out = new uint8_t[n]; memcpy(out, p, n); js_free(c, p);
  return new v8::ScriptCompiler::CachedData(out, static_cast<int>(n), v8::ScriptCompiler::CachedData::BufferOwned);
}
JSValue from_cache(JSContext* c, v8::ScriptCompiler::CachedData* d) {
  if (!d || !d->length) return JS_UNDEFINED;
  JSValue v = JS_ReadObject(c, d->data, d->length, JS_READ_OBJ_BYTECODE);
  if (JS_IsException(v)) { JS_FreeValue(c, JS_GetException(c)); d->rejected = true; return JS_UNDEFINED; }
  return v;
}
}
v8::ScriptCompiler::CachedData::CachedData(const uint8_t* d, int n, BufferPolicy p) : data(d), length(n), rejected(false), buffer_policy(p) {}
v8::ScriptCompiler::CachedData::~CachedData() { if (buffer_policy == BufferOwned) delete[] data; }
v8::ScriptCompiler::CachedData::CompatibilityCheckResult v8::ScriptCompiler::CachedData::CompatibilityCheck(Isolate*) { return kSuccess; }
v8::ScriptCompiler::ConsumeCodeCacheTask::~ConsumeCodeCacheTask() = default;
namespace v8::internal { class BackgroundDeserializeTask {}; }
uint32_t v8::ScriptCompiler::CachedDataVersionTag() { return kTag; }
v8::ScriptCompiler::CachedData* v8::ScriptCompiler::CreateCodeCache(Local<UnboundScript> s) { auto* k = as<Code>(s); JSContext* c = k->compiled[0].first->js; return cache(c, JS_DupValue(c, k->compiled[0].second.get())); }
v8::ScriptCompiler::CachedData* v8::ScriptCompiler::CreateCodeCache(Local<UnboundModuleScript> s) { auto* m = as<Mod>(s); return m->linked ? nullptr : cache(m->ctx->js, JS_DupValue(m->ctx->js, m->value.get())); }
v8::ScriptCompiler::CachedData* v8::ScriptCompiler::CreateCodeCacheForFunction(Local<Function> f) { JSContext* c = cur(); return cache(c, ure_code(c, val(f))); }

static Val compile(Ctx* x, Local<v8::String> source, const std::string& file, int line, Local<Data> options, v8::ScriptCompiler::CachedData* cached) {
  JSContext* c = x->js; Val text(c, val(source)); Compiling now(x, options);
  JSValue v = from_cache(c, cached);
  if (JS_IsUndefined(v)) { Text t(c, text.get()); v = eval(c, t.s, file, line, JS_EVAL_TYPE_GLOBAL); }
  if (JS_IsException(v)) { x->iso->sources[file] = text; return {}; }
  remember(x->iso, file, text);
  auto* k = new Code; k->compiled.emplace_back(x, Val::own(c, v)); k->file = file; k->map_url = magic(ure::text(c, text.get()), "sourceMappingURL");
  return Val::own(c, carry(x->iso, k));
}
static std::string name_of(JSContext* c, Local<Value> v) { return v.IsEmpty() || v->IsUndefined() ? "" : text(c, val(v)); }
v8::MaybeLocal<v8::UnboundScript> v8::ScriptCompiler::CompileUnboundScript(Isolate* iso, Source* s, CompileOptions, NoCacheReason) {
  Iso* i = Iso::of(iso); Ctx* x = i->entered.back();
  Val k = compile(x, s->source_string, name_of(x->js, s->resource_name), std::max(s->resource_line_offset, 0) + 1, s->host_defined_options, s->cached_data.get());
  if (k.empty()) { i->failed(x->js); return {}; }
  return share<UnboundScript>(i, k.get());
}
v8::Local<v8::Script> v8::UnboundScript::BindToCurrentContext() { Iso* i = Iso::current(); return make<Script>(i, new Bound(Val(i->ctx(), slot(this)), i->entered.back())); }
static Local<Value> string_or_undefined(const std::string& s) { Iso* i = Iso::current(); return s.empty() ? Undefined(i->api()) : make<Value>(i, str(i->ctx(), s)).As<v8::Primitive>(); }
v8::Local<v8::Value> v8::UnboundScript::GetSourceMappingURL() { return string_or_undefined(self<Code>(this)->map_url); }
v8::Local<v8::Value> v8::UnboundScript::GetSourceURL() { return string_or_undefined({}); }
v8::Local<v8::Value> v8::UnboundModuleScript::GetSourceMappingURL() { return string_or_undefined(self<Mod>(this)->map_url); }
v8::Local<v8::Value> v8::UnboundModuleScript::GetSourceURL() { return string_or_undefined({}); }
v8::MaybeLocal<v8::Script> v8::Script::Compile(Local<Context> x, Local<String> source, ScriptOrigin* o) {
  In in(x); Val k = compile(as<Ctx>(x), source, o ? name_of(in.js, o->ResourceName()) : "", o ? o->LineOffset() + 1 : 1, o ? o->GetHostDefinedOptions() : Local<Data>(), nullptr);
  if (k.empty()) { in.iso->failed(in.js); return {}; }
  return make<Script>(in.iso, new Bound(k, as<Ctx>(x)));
}
v8::MaybeLocal<v8::Value> v8::Script::Run(Local<Context> x) {
  In in(x); auto* k = as<Code>(self<Bound>(this)->code.get()); Ctx* to = as<Ctx>(x); JSValue code = JS_UNDEFINED;
  for (auto& c : k->compiled) if (c.first == to) code = JS_DupValue(in.js, c.second.get());
  if (JS_IsUndefined(code)) {   // compiled for another context: carried over as the engine writes it
    std::unique_ptr<ScriptCompiler::CachedData> d(cache(k->compiled[0].first->js, JS_DupValue(in.js, k->compiled[0].second.get())));
    code = from_cache(in.js, d.get());
    if (JS_IsUndefined(code)) { JS_ThrowInternalError(in.js, "the script cannot run in this context"); in.iso->failed(in.js); return {}; }
    k->compiled.emplace_back(to, Val(in.js, code));
  }
  return maybe<v8::Value>(in.js, JS_EvalFunction(in.js, code));
}
// The text becomes the body of a function. Its first line is line 1: the head stands on a line before it.
v8::MaybeLocal<v8::Function> v8::ScriptCompiler::CompileFunction(Local<Context> x, Source* s, size_t n, Local<String>* names, size_t extensions, Local<Object>* extension, CompileOptions, NoCacheReason) {
  In in(x); JSContext* c = in.js; std::string file = name_of(c, s->resource_name); Compiling now(as<Ctx>(x), s->host_defined_options);
  JSValue v = from_cache(c, s->cached_data.get());
  if (JS_IsUndefined(v)) {
    // Objects whose properties are variables of the function: it is made within `with`.
    std::string outer = "(", inner = ")";
    for (size_t k = extensions; k--;) { std::string e = "$" + std::to_string(k); outer = "(function (" + e + ") {with (" + e + ") {return " + outer; inner += "}})"; }
    std::string head = outer + "function (";
    for (size_t k = 0; k < n; k++) head += (k ? "," : "") + text(c, val(names[k]));
    Text t(c, val(s->source_string), (head + ") {\n").c_str(), ("\n}" + inner).c_str());
    v = eval(c, t.s, file, s->resource_line_offset > 0 ? s->resource_line_offset : -1, JS_EVAL_TYPE_GLOBAL)   /* -1: line 0 */;
    if (!JS_IsException(v)) v = JS_EvalFunction(c, v);
    for (size_t k = 0; k < extensions && !JS_IsException(v); k++) { JSValueConst o = val(extension[k]); JSValue f = JS_Call(c, v, JS_UNDEFINED, 1, &o); JS_FreeValue(c, v); v = f; }
    // The text must be the body and nothing after it.
    if (size_t l = ure_source_len(v); l && l + outer.size() + inner.size() != t.s.size()) { JS_FreeValue(c, v); v = JS_ThrowSyntaxError(c, "Unexpected token '}'"); }
  } else v = ure_closure(c, v);   // the cache holds the function itself
  if (JS_IsException(v)) { in.iso->sources[file] = Val(c, val(s->source_string)); in.iso->failed(c); return {}; }
  remember(in.iso, file, Val(c, val(s->source_string)));
  return make<Function>(in.iso, v);
}
v8::ScriptOrigin v8::Function::GetScriptOrigin() const {
  JSContext* c = cur(); Iso* i = Iso::current(); JSValue f = ure_file_of(c, slot(this)); std::string url, file = JS_IsString(f) ? text(c, f) : "";
  if (auto k = i->sources.find(file); k != i->sources.end()) url = magic(text(c, k->second.get()), "sourceMappingURL");
  return ScriptOrigin(make<v8::Value>(c, f), 0, 0, false, -1, string_or_undefined(url));
}
void v8::ScriptOrigin::VerifyHostDefinedOptions() const {}

// ---- Modules

static Mod* mod_of(JSContext* c, JSModuleDef* m) { JSValue v = JS_GetModulePrivateValue(c, m); Mod* r = JS_IsUndefined(v) ? nullptr : as<Mod>(v); JS_FreeValue(c, v); return r; }
static JSValue new_module(Ctx* x, JSModuleDef* def, const std::string& file) {
  auto* m = new Mod; m->def = def; m->ctx = x; m->file = file; m->value = Val::own(x->js, ure_module_value(x->js, def));
  JSValue o = carry(x->iso, m); JS_SetModulePrivateValue(x->js, def, JS_DupValue(x->js, o));
  return o;
}
v8::MaybeLocal<v8::Module> v8::ScriptCompiler::CompileModule(Isolate* iso, Source* s, CompileOptions, NoCacheReason) {
  Iso* i = Iso::of(iso); Ctx* x = i->entered.back(); JSContext* c = x->js; std::string file = name_of(c, s->resource_name); Compiling now(x, s->host_defined_options);
  JSValue v = from_cache(c, s->cached_data.get()); Val source(c, val(s->source_string));
  if (JS_IsUndefined(v)) { Text t(c, source.get()); v = eval(c, t.s, file, std::max(s->resource_line_offset, 0) + 1, JS_EVAL_TYPE_MODULE); }
  if (JS_IsException(v)) { i->sources[file] = source; i->failed(c); return {}; }
  remember(i, file, source);
  auto* def = static_cast<JSModuleDef*>(JS_VALUE_GET_PTR(v));
  JSValue o = new_module(x, def, file); as<Mod>(o)->map_url = magic(text(c, source.get()), "sourceMappingURL");
  JS_FreeValue(c, v);
  return make<Module>(i, o);
}
v8::Local<v8::UnboundModuleScript> v8::Module::GetUnboundModuleScript() { return share<UnboundModuleScript>(Iso::current(), slot(this)); }
v8::Module::Status v8::Module::GetStatus() const {
  switch (ure_module_status(self<Mod>(this)->def)) { case URE_UNLINKED: return self<Mod>(this)->linked ? kInstantiated : kUninstantiated; case URE_LINKING: return kInstantiating; case URE_LINKED: return kInstantiated; case URE_EVALUATING: return kEvaluating; case URE_ERRORED: return kErrored; default: return kEvaluated; }
}
v8::Local<v8::Value> v8::Module::GetException() const { return share<v8::Value>(Iso::current(), ure_module_error(self<Mod>(this)->def)); }
int v8::Module::GetIdentityHash() const { return static_cast<int>(ure_hash(Iso::current()->rt, slot(this))) | 1; }
bool v8::Module::IsSourceTextModule() const { return self<Mod>(this)->source; }
bool v8::Module::HasTopLevelAwait() const { return ure_module_waits(self<Mod>(this)->def, false); }
bool v8::Module::IsGraphAsync() const { return ure_module_waits(self<Mod>(this)->def, true); }
v8::Local<v8::Value> v8::Module::GetModuleNamespace() { auto* m = self<Mod>(this); return make<v8::Value>(m->ctx->iso, JS_GetModuleNamespace(m->ctx->js, m->def)); }
std::pair<v8::LocalVector<v8::Module>, v8::LocalVector<v8::Message>> v8::Module::GetStalledTopLevelAwaitMessages(Isolate* isolate) {
  std::pair<LocalVector<Module>, LocalVector<Message>> out{LocalVector<Module>(isolate), LocalVector<Message>(isolate)};
  Iso* i = Iso::of(isolate); JSContext* c = i->ctx(); JSModuleDef* found[64]; int n = ure_module_stalled(self<Mod>(this)->def, found, 64);
  for (int k = 0; k < n; k++) {
    const char* file; auto* m = new Msg; m->trace = Val::own(c, carry(i, new Trace));
    ure_module_waits_at(c, found[k], &file, &m->line, &m->column); m->file = file ? file : ""; JS_FreeCString(c, file); m->text = "Top-level await promise never resolved";
    source_line(i, c, m); out.second.push_back(make<Message>(i, m));
    if (JSValue w = JS_GetModulePrivateValue(c, found[k]); !JS_IsUndefined(w)) out.first.push_back(make<Module>(i, w));
  }
  return out;
}
// Attributes as V8 gives them: key, value, position, for each.
static JSValue attributes(Ctx* x, JSValueConst o, bool position) {
  JSContext* c = x->js; auto* a = new Items; JSPropertyEnum* names; uint32_t n;
  if (JS_IsObject(o) && JS_GetOwnPropertyNames(c, &names, &n, o, JS_GPN_STRING_MASK) >= 0) {
    for (uint32_t k = 0; k < n; k++) { a->v.push_back(Val::own(c, JS_AtomToValue(c, names[k].atom))); a->v.push_back(Val::own(c, JS_GetProperty(c, o, names[k].atom))); if (position) a->v.emplace_back(c, JS_NewInt32(c, 0)); }
    JS_FreePropertyEnum(c, names, n);
  }
  return carry(x->iso, a);
}
v8::Local<v8::FixedArray> v8::Module::GetModuleRequests() const {
  auto* m = self<Mod>(this); JSContext* c = m->ctx->js;
  if (m->requests.empty()) {
    auto* all = new Items;
    for (int k = 0; k < ure_module_requests(m->def); k++) {
      auto* r = new Request; JSValueConst at; r->name = Val::own(c, JS_AtomToValue(c, ure_module_request(m->def, k, &at))); r->attributes = Val::own(c, attributes(m->ctx, at, true));
      all->v.push_back(Val::own(c, carry(m->ctx->iso, r)));
    }
    m->requests = Val::own(c, carry(m->ctx->iso, all));
  }
  return share<FixedArray>(m->ctx->iso, m->requests.get());
}
v8::Local<v8::String> v8::ModuleRequest::GetSpecifier() const { return share<String>(Iso::current(), self<Request>(this)->name.get()); }
v8::Local<v8::FixedArray> v8::ModuleRequest::GetImportAttributes() const { return share<FixedArray>(Iso::current(), self<Request>(this)->attributes.get()); }
v8::ModuleImportPhase v8::ModuleRequest::GetPhase() const { return ModuleImportPhase::kEvaluation; }

template <class F> static bool link(Local<v8::Context> x, Local<v8::Module> l, F& find) {
  auto* m = as<Mod>(l); if (m->linked || m->visiting) return true;
  m->visiting = true; bool ok = true;
  ure_module_ready(m->def);
  for (int k = 0; ok && k < ure_module_requests(m->def); k++) {
    v8::HandleScope scope(m->ctx->iso->api()); Local<v8::Module> to;
    if (!ure_module_requested(m->def, k)) { if (!find(k, l).ToLocal(&to)) { ok = false; break; } ure_module_provide(m->def, k, as<Mod>(to)->def); }
    else to = share<v8::Module>(m->ctx->iso, [&] { JSValue v = JS_GetModulePrivateValue(m->ctx->js, ure_module_requested(m->def, k)); JS_FreeValue(m->ctx->js, v); return v; }());
    ok = link(x, to, find);
  }
  m->visiting = false;
  return ok;
}
static void linked(Mod* m) { if (m->linked) return; m->linked = true; for (int k = 0; k < ure_module_requests(m->def); k++) if (JSModuleDef* d = ure_module_requested(m->def, k)) if (Mod* o = mod_of(m->ctx->js, d)) linked(o); }
template <class F> static Maybe<bool> link_all(Local<v8::Context> x, v8::Module* self_, F find) {
  In in(x); auto* m = self<Mod>(self_);
  if (!link(x, share<v8::Module>(in.iso, slot(self_)), find)) return Nothing<bool>();
  if (ure_module_link(in.js, m->def) < 0) { in.iso->failed(in.js); return Nothing<bool>(); }
  linked(m); return Just(true);
}
v8::Maybe<bool> v8::Module::InstantiateModule(Local<Context> x, ResolveModuleByIndexCallback f, ResolveSourceByIndexCallback) { return link_all(x, this, [&](int k, Local<Module> m) { return f(x, k, m); }); }
v8::Maybe<bool> v8::Module::InstantiateModule(Local<Context> x, ResolveModuleCallback f, ResolveSourceCallback) {
  return link_all(x, this, [&](int k, Local<Module> m) { auto r = m->GetModuleRequests()->Get(k).As<ModuleRequest>(); return f(x, r->GetSpecifier(), r->GetImportAttributes(), m); });
}
v8::MaybeLocal<v8::Value> v8::Module::Evaluate(Local<Context> x) { In in(x); auto* m = self<Mod>(this); return maybe<v8::Value>(in.js, JS_EvalFunction(in.js, JS_DupValue(in.js, m->value.get()))); }

static int synthetic(JSContext* c, JSModuleDef* d) {
  Mod* m = mod_of(c, d); Iso* i = m->ctx->iso; v8::HandleScope scope(i->api()); In in(m->ctx);
  i->depth++; bool ok = !m->steps(i->local(m->ctx), make<v8::Module>(i, JS_GetModulePrivateValue(c, d))).IsEmpty(); i->depth--;
  return ok && !JS_HasException(c) ? 0 : -1;
}
v8::Local<v8::Module> v8::Module::CreateSyntheticModule(Isolate* iso, Local<String> name, const MemorySpan<const Local<String>>& exports, SyntheticModuleEvaluationSteps f) {
  Iso* i = Iso::of(iso); Ctx* x = i->entered.back(); std::string file = text(x->js, val(name)); JSModuleDef* d = JS_NewCModule(x->js, file.c_str(), synthetic);
  for (auto& e : exports) JS_AddModuleExport(x->js, d, text(x->js, val(e)).c_str());
  JSValue o = new_module(x, d, file); as<Mod>(o)->steps = f; as<Mod>(o)->source = false; ure_module_ready(d);
  return make<Module>(i, o);
}
v8::Maybe<bool> v8::Module::SetSyntheticModuleExport(Isolate* iso, Local<String> name, Local<v8::Value> v) {
  Iso* i = Iso::of(iso); auto* m = self<Mod>(this); JSContext* c = m->ctx->js; std::string n = text(c, val(name));
  if (JS_SetModuleExport(c, m->def, n.c_str(), JS_DupValue(c, val(v))) < 0) { JS_ThrowReferenceError(c, "Export '%s' is not defined in module", n.c_str()); i->failed(c); return Nothing<bool>(); }
  return Just(true);
}
static int on_meta(JSContext* c, JSModuleDef* d, JSValueConst meta) {
  Iso* i = Iso::of(c); Mod* m = mod_of(c, d); if (!i->import_meta || !m) return 0;
  v8::HandleScope scope(i->api()); In in(m->ctx); i->depth++;
  i->import_meta(i->local(m->ctx), make<v8::Module>(i, JS_GetModulePrivateValue(c, d)), share<v8::Object>(i, meta));
  i->depth--; return JS_HasException(c) ? -1 : 0;
}
static void on_import(JSContext* c, const char* base, const char* name, JSValue token, JSValueConst at, void*) {
  Iso* i = Iso::of(c); Ctx* x = ctx_of(c); v8::HandleScope scope(i->api()); In in(x); Local<v8::Promise> p; std::string file = base ? base : "";
  JSValue host = JS_DupValue(c, ure_importer(i->rt)); bool ok = false;
  if (!JS_IsObject(host)) host = carry(i, new Items);
  i->depth++;
  if (i->import_module) ok = i->import_module(i->local(x), make<Data>(i, host), make<Value>(c, str(c, file)), make<v8::String>(c, str(c, name)), make<v8::FixedArray>(i, attributes(x, at, false))).ToLocal(&p);
  else JS_ThrowTypeError(c, "import() is not available here");
  i->depth--;
  JS_FinishDynamicImport(c, token, ok ? JS_DupValue(c, val(p)) : JS_UNDEFINED, ok ? JS_UNDEFINED : JS_GetException(c));
}
void ure::setup_scripts(Iso* i) { ure_host(i->rt, on_meta); JS_SetDynamicImportFunc(i->rt, on_import, nullptr); }

// ---- Stack traces

static JSValue frame(Iso* i, JSContext* c, const UreFrame& f) {
  auto* o = new Frame; auto name = [&](JSAtom a) { JSValue v = a == JS_ATOM_NULL ? JS_UNDEFINED : JS_AtomToValue(c, a); std::string s = JS_IsUndefined(v) ? "" : text(c, v); JS_FreeValue(c, v); return s; };
  o->file = name(f.file); o->function = name(f.name); o->line = f.line; o->column = f.column; o->constructor = f.constructor;
  return carry(i, o);
}
v8::Local<v8::StackTrace> v8::StackTrace::CurrentStackTrace(Isolate* iso, int limit, StackTraceOptions) {
  Iso* i = Iso::of(iso); JSContext* c = i->ctx(); std::vector<UreFrame> f(std::clamp(limit, 0, 200) + 32); int n = ure_frames(c, f.data(), static_cast<int>(f.size())); auto* t = new Trace;
  for (int k = 0; k < n && static_cast<int>(t->frames.size()) < limit; k++) if (!f[k].native) t->frames.push_back(Val::own(c, frame(i, c, f[k])));
  ure_frames_free(c, f.data(), n);
  return make<StackTrace>(i, t);
}
int v8::StackTrace::GetFrameCount() const { return static_cast<int>(self<Trace>(this)->frames.size()); }
v8::Local<v8::StackFrame> v8::StackTrace::GetFrame(Isolate* iso, uint32_t k) const { return share<StackFrame>(Iso::of(iso), self<Trace>(this)->frames[k].get()); }
static Local<v8::String> name_or_none(const std::string& s) { Iso* i = Iso::current(); return s.empty() ? Local<v8::String>() : make<v8::String>(i, str(i->ctx(), s)); }
v8::Local<v8::String> v8::StackFrame::GetFunctionName() const { return name_or_none(self<Frame>(this)->function); }
v8::Local<v8::String> v8::StackFrame::GetScriptName() const { return name_or_none(self<Frame>(this)->file); }
v8::Local<v8::String> v8::StackFrame::GetScriptNameOrSourceURL() const { return GetScriptName(); }
v8::Location v8::StackFrame::GetLocation() const { auto* f = self<Frame>(this); return Location(std::max(f->line - 1, 0), std::max(f->column - 1, 0)); }
int v8::StackFrame::GetScriptId() const { return static_cast<int>(std::hash<std::string>()(self<Frame>(this)->file) & 0x3fffffff); }
bool v8::StackFrame::IsEval() const { return self<Frame>(this)->eval; }

// ---- Messages: what was thrown and where, taken from the error's own stack trace

Local<v8::Message> ure::message(JSContext* c, JSValueConst e) {
  Iso* i = Iso::of(c); auto* m = new Msg; JSValue kept = JS_HasException(c) ? JS_GetException(c) : JS_UNINITIALIZED;
  auto* trace = new Trace; m->trace = Val::own(c, carry(i, trace));
  Local<v8::Message> out = make<v8::Message>(i, m);
  { v8::HandleScope scope(i->api()); Local<v8::String> s; if (share<Value>(i, e)->ToDetailString(i->local(i->entered.empty() ? ctx_of(c) : i->entered.back())).ToLocal(&s)) m->text = "Uncaught " + text(c, val(s)); }
  UreFrame f[64]; int n = JS_IsObject(e) ? ure_trace(c, e, f, 64) : 0; if (!n && !JS_IsError(e)) n = ure_thrown(c, f, 64);
  for (int k = 0; k < n; k++) if (f[k].line) trace->frames.push_back(Val::own(c, frame(i, c, f[k])));
  ure_frames_free(c, f, n);
  if (!trace->frames.empty()) { auto* k = as<Frame>(trace->frames[0].get()); m->file = k->file; m->line = k->line; m->column = k->column; }
  if (JS_IsError(e) || m->line) {
    const char* file; int line, column;
    if (ure_syntax(c, e, &file, &line, &column, &m->length) && strcmp(file, "<input>") && strncmp(file, "eval at ", 8)) { m->file = file; m->line = line; m->column = column; }
    source_line(i, c, m);
  }
  if (!JS_IsUninitialized(kept)) JS_Throw(c, kept);
  return out;
}
#define MSG self<Msg>(this)
void v8::Message::PrintCurrentStackTrace(Isolate* isolate, std::ostream& out, PrintCurrentStackTraceFilterCallback) {
  HandleScope scope(isolate); auto t = StackTrace::CurrentStackTrace(isolate, 64); JSContext* c = Iso::of(isolate)->ctx();
  for (int k = 0; k < t->GetFrameCount(); k++) {
    auto f = t->GetFrame(isolate, k); std::string name = f->GetFunctionName().IsEmpty() ? "" : text(c, val(f->GetFunctionName())), file = f->GetScriptName().IsEmpty() ? "" : text(c, val(f->GetScriptName()));
    std::string at = file + ":" + std::to_string(f->GetLineNumber()) + ":" + std::to_string(f->GetColumn());
    out << "    at " << (name.empty() ? at : name + " (" + at + ")") << "\n";
  }
}
static Local<v8::String> some(const std::string& s) { Iso* i = Iso::current(); return make<v8::String>(i, str(i->ctx(), s)); }
v8::Local<v8::String> v8::Message::Get() const { return some(MSG->text); }
v8::MaybeLocal<v8::String> v8::Message::GetSourceLine(Local<Context>) const { return some(MSG->source); }
v8::Local<v8::Value> v8::Message::GetScriptResourceName() const { return MSG->file.empty() ? Local<Value>(Undefined(Isolate::GetCurrent())) : Local<Value>(some(MSG->file)); }
v8::ScriptOrigin v8::Message::GetScriptOrigin() const { return ScriptOrigin(GetScriptResourceName()); }
v8::Local<v8::StackTrace> v8::Message::GetStackTrace() const { return share<StackTrace>(Iso::current(), MSG->trace.get()); }
v8::Maybe<int> v8::Message::GetLineNumber(Local<Context>) const { return Just(MSG->line); }
int v8::Message::GetStartColumn() const { return std::max(MSG->column - 1, 0); }
int v8::Message::GetEndColumn() const { return std::max(MSG->column - 1 + MSG->length, MSG->length ? 1 : 0); }
int v8::Message::ErrorLevel() const { return Isolate::kMessageError; }
