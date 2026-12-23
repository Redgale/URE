// Functions and objects made from C++: templates, their instances, and handlers that answer for properties.
#include "isolate.h"

using namespace ure;
namespace i = v8::internal;
using Info = v8::FunctionCallbackInfo<Value>;
template <class T> using PInfo = v8::PropertyCallbackInfo<T>;
using v8::Intercepted;

namespace {
struct Prop { Val name, value, setter, data; int flags = 0; enum { kValue, kAccessor, kNative, kLazy } kind = kValue; v8::AccessorNameGetterCallback get = nullptr; v8::AccessorNameSetterCallback set = nullptr; };
struct Tmpl : Thing {
  using Thing::Thing;
  std::vector<Prop> props;
  void mark(JSRuntime* r, JS_MarkFunc* f) override { for (auto& p : props) { p.name.mark(r, f); p.value.mark(r, f); p.setter.mark(r, f); p.data.mark(r, f); } }
};
struct ObjTmpl : Tmpl {
  ObjTmpl() : Tmpl(Kind::ObjectTemplate) {}
  int fields = 0;
  Val ctor, named_data, indexed_data;
  bool handled = false;
  v8::NamedPropertyHandlerConfiguration named{nullptr};
  v8::IndexedPropertyHandlerConfiguration indexed{static_cast<v8::IndexedPropertyGetterCallbackV2>(nullptr)};
  void mark(JSRuntime* r, JS_MarkFunc* f) override { Tmpl::mark(r, f); ctor.mark(r, f); named_data.mark(r, f); indexed_data.mark(r, f); }
};
struct FnTmpl : Tmpl {
  FnTmpl() : Tmpl(Kind::FunctionTemplate) {}
  v8::FunctionCallback callback = nullptr;
  Val fn_data, signature, parent, instance, prototype;
  std::string name;
  int length = 0;
  bool constructor = true, read_only = false;
  std::vector<std::pair<Ctx*, Val>> made;
  void mark(JSRuntime* r, JS_MarkFunc* f) override { Tmpl::mark(r, f); fn_data.mark(r, f); signature.mark(r, f); parent.mark(r, f); instance.mark(r, f); prototype.mark(r, f); for (auto& m : made) m.second.mark(r, f); }
};
struct Sig : Thing { explicit Sig(Val t) : Thing(Kind::Signature), tmpl(std::move(t)) {} Val tmpl; void mark(JSRuntime* r, JS_MarkFunc* f) override { tmpl.mark(r, f); } };
struct Dict : Thing { Dict() : Thing(Kind::DictionaryTemplate) {} std::vector<std::string> names; };
struct Fn { v8::FunctionCallback callback; Val data, tmpl; Ctx* ctx; };
}  // namespace

namespace ure {
Instance* instance(JSValueConst v) { JSClassID c = JS_GetClassID(v); return c && (c == g_instance || c == g_exotic) ? static_cast<Instance*>(JS_GetOpaque(v, c)) : nullptr; }
std::string made_by_name(Instance* n) { return as<FnTmpl>(n->made_by.get())->name; }
}

// ---- Calls from JavaScript into C++

namespace {
struct Native {   // what a callback needs around it
  explicit Native(Ctx* c) : iso(c->iso), js(c->js), scope(c->iso->api()) { iso->entered.push_back(c); iso->depth++; kept = JS_HasException(js) ? JS_GetException(js) : JS_UNINITIALIZED; }
  ~Native() { iso->depth--; iso->entered.pop_back(); }
  // Whether the callback threw. An exception that was on its way before is put back.
  bool threw() {
    if (iso->terminate) { JS_ThrowInternalError(js, "terminated"); JSValue e = JS_GetException(js); JS_SetUncatchableError(js, e); JS_Throw(js, e); JS_FreeValue(js, kept); return true; }
    if (JS_HasException(js)) { JS_FreeValue(js, kept); return true; }
    if (!JS_IsUninitialized(kept)) JS_Throw(js, kept);
    return false;
  }
  Iso* iso; JSContext* js; v8::HandleScope scope; JSValue kept;
};
bool descends(JSValueConst made_by, JSValueConst tmpl) { for (JSValueConst t = made_by; !JS_IsUndefined(t); t = as<FnTmpl>(t)->parent.get()) if (JS_VALUE_GET_PTR(t) == JS_VALUE_GET_PTR(tmpl)) return true; return false; }
}
namespace v8::internal {
class FunctionCallbackArguments {
 public:
  static JSValue call(JSContext*, JSValueConst self, JSValueConst receiver, int argc, JSValueConst* argv, int flags) {
    auto* f = static_cast<Fn*>(JS_GetOpaque(self, g_function));
    Ctx* x = f->ctx; Iso* i = x->iso; JSContext* c = x->js;
    bool constructing = flags & JS_CALL_FLAG_CONSTRUCTOR;
    JSValue that;
    if (constructing) {
      JSValue proto = JS_GetPropertyStr(c, receiver, "prototype");
      if (JS_IsException(proto)) return proto;
      if (!JS_IsObject(proto)) { JS_FreeValue(c, proto); proto = JS_DupValue(c, x->object_proto.get()); }
      auto* t = f->tmpl.empty() ? nullptr : as<FnTmpl>(f->tmpl.get());
      that = t ? instantiate(x, t->instance.get(), proto, f->tmpl.get()) : JS_NewObjectProto(c, proto);
      JS_FreeValue(c, proto);
      if (JS_IsException(that)) return that;
    } else {
      if (!f->tmpl.empty()) if (auto* t = as<FnTmpl>(f->tmpl.get()); !t->signature.empty()) {
        Instance* n = instance(receiver);
        if (!n || n->made_by.empty() || !descends(n->made_by.get(), as<Sig>(t->signature.get())->tmpl.get())) return JS_ThrowTypeError(c, "Illegal invocation");
      }
      that = JS_IsUndefined(receiver) || JS_IsNull(receiver) ? JS_GetGlobalObject(c) : JS_DupValue(c, receiver);
    }
    if (!f->callback) { if (constructing) return that; JS_FreeValue(c, that); return JS_UNDEFINED; }
    using I = Info;
    constexpr int before = 1, head = before + I::kFirstJSArgumentIndex;
    Address few[head + 8], *all = argc <= 8 ? few : static_cast<Address*>(malloc((head + argc) * sizeof(Address))), *a = all + before;
    a[I::kNewTargetIndex] = pack(constructing ? receiver : JS_UNDEFINED);
    a[I::kArgcIndex] = argc;
    a[I::kFrameTypeIndex] = UreInt(constructing ? Internals::kFrameTypeApiConstructExit : Internals::kFrameTypeApiCallExit);
    a[I::kIsolateIndex] = reinterpret_cast<uintptr_t>(i->api());
    a[I::kReturnValueIndex] = pack(JS_UNDEFINED);
    a[I::kContextIndex] = pack(x->object);
    a[I::kTargetIndex] = pack(f->data.get());
    a[I::kReceiverIndex] = pack(that);
    for (int k = 0; k < argc; k++) a[I::kFirstJSArgumentIndex + k] = pack(JS_DupValue(c, argv[k]));   // a string's slot may be replaced by its flat form
    bool threw;
    { Native native(x); f->callback(*reinterpret_cast<const Info*>(a)); threw = native.threw(); }
    for (int k = 0; k < argc; k++) JS_FreeValue(c, unpack(a[I::kFirstJSArgumentIndex + k]));
    JSValue r = unpack(a[I::kReturnValueIndex]); that = unpack(a[I::kReceiverIndex]);
    if (all != few) free(all);
    if (constructing && !JS_IsObject(r)) std::swap(r, that);
    JS_FreeValue(c, that);
    if (threw) { JS_FreeValue(c, r); r = JS_EXCEPTION; }
    if (i->dying.size() + i->lingering.size() > 1000) i->safe_point();   // a long run of JavaScript that makes many
    return r;
  }
};
class PropertyCallbackArguments {
 public:
  // Calls `f` with the information a property callback gets. Returns what it set, or an exception.
  template <class T, class F> static JSValue call(Ctx* x, JSValueConst holder, JSValueConst data, JSValue first, F f, bool* threw) {
    using I = PInfo<Value>;
    Address a[I::kFullArgsLength] = {};
    a[I::kFrameTypeIndex] = UreInt(Internals::kFrameTypeApiNamedAccessorExit);
    a[I::kIsolateIndex] = reinterpret_cast<uintptr_t>(x->iso->api());
    a[I::kReturnValueIndex] = pack(first);
    a[I::kCallbackInfoIndex] = pack(data);
    a[I::kHolderIndex] = pack(holder);
    a[I::kShouldThrowOnErrorIndex] = Internals::IntegralToSmi(Internals::kDontThrow);
    a[I::kValueIndex] = pack(JS_UNDEFINED);
    { Native native(x); f(*reinterpret_cast<const PInfo<T>*>(a)); *threw = native.threw(); }
    JSValue r = unpack(a[I::kReturnValueIndex]);
    if (*threw) { JS_FreeValue(x->js, r); return JS_EXCEPTION; }
    return r;
  }
};
}  // namespace v8::internal
using PArgs = i::PropertyCallbackArguments;

JSValue ure::new_function(Ctx* x, v8::FunctionCallback f, JSValueConst data, JSValueConst tmpl, int length, bool constructor) {
  JSContext* c = x->js; JSValue o = JS_NewObjectProtoClass(c, x->function_proto.get(), g_function);
  JS_SetOpaque(o, new Fn{f, Val(c, data), Val(c, tmpl), x});
  JS_SetConstructorBit(c, o, constructor);
  JS_DefinePropertyValueStr(c, o, "length", JS_NewInt32(c, length), JS_PROP_CONFIGURABLE);
  JS_DefinePropertyValueStr(c, o, "name", str(c, tmpl_name(tmpl)), JS_PROP_CONFIGURABLE);
  return o;
}
std::string ure::tmpl_name(JSValueConst t) { return JS_IsUndefined(t) ? "" : as<FnTmpl>(t)->name; }

// ---- Properties whose value C++ gives when it is asked for

namespace {
struct Lookup : Thing { Lookup() : Thing(Kind::Other) {} v8::AccessorNameGetterCallback get; v8::AccessorNameSetterCallback set; Val name, data; bool lazy; int flags; void mark(JSRuntime* r, JS_MarkFunc* f) override { name.mark(r, f); data.mark(r, f); } };
void replace(JSContext* c, JSValueConst o, Lookup* l, JSValueConst v) { Atom a(c, l->name.get()); JS_DefineProperty(c, o, a, v, JS_UNDEFINED, JS_UNDEFINED, l->flags | JS_PROP_HAS_VALUE | JS_PROP_HAS_WRITABLE | JS_PROP_HAS_CONFIGURABLE | JS_PROP_HAS_ENUMERABLE); }
void native_get(const Info& info) {
  Iso* i = Iso::current(); auto* l = as<Lookup>(info.Data()); JSValueConst that = val(info.This()); bool threw;
  JSValue v = PArgs::call<Value>(i->entered.back(), that, l->data.get(), JS_UNDEFINED, [&](const PInfo<Value>& p) { l->get(share<v8::Name>(i, l->name.get()), p); }, &threw);
  if (threw) return;
  if (l->lazy) replace(i->ctx(), that, l, v);
  info.GetReturnValue().Set(make<Value>(i, v));
}
void native_set(const Info& info);
}
int ure::native_value(JSContext* c, JSValueConst getter, JSValueConst obj, JSValue* value) {
  auto* f = static_cast<Fn*>(JS_GetOpaque(getter, g_function)); if (!f || f->callback != native_get) return 0;
  *value = JS_Call(c, getter, obj, 0, nullptr); return JS_IsException(*value) ? -1 : 1;
}
namespace {
void native_set(const Info& info) {
  Iso* i = Iso::current(); auto* l = as<Lookup>(info.Data()); JSValueConst that = val(info.This()); bool threw;
  if (!l->set) return replace(i->ctx(), that, l, val(info[0]));
  JS_FreeValue(i->ctx(), PArgs::call<void>(i->entered.back(), that, l->data.get(), JS_TRUE, [&](const PInfo<void>& p) { l->set(share<v8::Name>(i, l->name.get()), info[0], p); }, &threw));
}
int define_native(Ctx* x, JSValueConst o, JSValueConst name, v8::AccessorNameGetterCallback get, v8::AccessorNameSetterCallback set, JSValueConst data, int flags, bool lazy) {
  JSContext* c = x->js; auto* l = new Lookup; l->get = get; l->set = set; l->name = Val(c, name); l->data = Val(c, data); l->lazy = lazy; l->flags = flags;
  JSValue d = carry(x->iso, l), g = new_function(x, native_get, d, JS_UNDEFINED, 0, false), s = flags & JS_PROP_WRITABLE ? new_function(x, native_set, d, JS_UNDEFINED, 1, false) : JS_UNDEFINED;
  Atom a(c, name); int r = JS_DefineProperty(c, o, a, JS_UNDEFINED, g, s, (flags & ~JS_PROP_WRITABLE) | JS_PROP_HAS_GET | JS_PROP_HAS_SET | JS_PROP_HAS_CONFIGURABLE | JS_PROP_HAS_ENUMERABLE);
  JS_FreeValue(c, d); JS_FreeValue(c, g); JS_FreeValue(c, s);
  return r;
}
}
v8::Maybe<bool> v8::Object::SetNativeDataProperty(Local<Context> x, Local<Name> n, AccessorNameGetterCallback g, AccessorNameSetterCallback s, Local<v8::Value> d, PropertyAttribute a, SideEffectType, SideEffectType) { In in(x); return maybe(in.js, define_native(as<Ctx>(x), slot(this), val(n), g, s, val(d), prop_flags(a), false)); }
v8::Maybe<bool> v8::Object::SetLazyDataProperty(Local<Context> x, Local<Name> n, AccessorNameGetterCallback g, Local<v8::Value> d, PropertyAttribute a, SideEffectType, SideEffectType) { In in(x); return maybe(in.js, define_native(as<Ctx>(x), slot(this), val(n), g, nullptr, val(d), prop_flags(a), true)); }

// ---- From templates to objects

static JSValue function_of(Ctx* x, JSValueConst tmpl, const std::string& name = {});
static JSValue made_from(Ctx* x, JSValueConst v, const std::string& name) {
  Thing* t = JS_GetClassID(v) == g_thing ? thing(v) : nullptr;
  if (t && t->kind == Kind::FunctionTemplate) return function_of(x, v, name);
  if (t && t->kind == Kind::ObjectTemplate) return instantiate(x, v, JS_UNDEFINED, JS_UNDEFINED);
  return JS_DupValue(x->js, v);
}
static void apply(Ctx* x, JSValueConst o, Tmpl* t) {
  JSContext* c = x->js;
  for (auto& p : t->props) {
    Atom a(c, p.name.get()); std::string name = JS_IsString(p.name.get()) ? text(c, p.name.get()) : "";
    if (p.kind == Prop::kValue) JS_DefinePropertyValue(c, o, a, made_from(x, p.value.get(), name), p.flags);
    else if (p.kind == Prop::kAccessor) JS_DefinePropertyGetSet(c, o, a, p.value.empty() ? JS_UNDEFINED : function_of(x, p.value.get(), "get " + name), p.setter.empty() ? JS_UNDEFINED : function_of(x, p.setter.get(), "set " + name), p.flags & ~JS_PROP_WRITABLE);
    else define_native(x, o, p.name.get(), p.get, p.set, p.data.get(), p.flags, p.kind == Prop::kLazy);
  }
}
JSValue ure::instantiate(Ctx* x, JSValueConst tmpl, JSValueConst proto, JSValueConst made_by) {
  JSContext* c = x->js; auto* t = JS_IsUndefined(tmpl) ? nullptr : as<ObjTmpl>(tmpl);
  Val p(c, proto), by(c, made_by);
  if (p.empty()) {
    if (t && !t->ctor.empty()) { by = t->ctor; JSValue f = function_of(x, by.get()); p = Val::own(c, get(c, f, "prototype")); JS_FreeValue(c, f); }
    else p = x->object_proto;
  }
  bool exotic = t && t->handled;
  JSValue o = JS_NewObjectProtoClass(c, p.get(), exotic ? g_exotic : g_instance);
  if (JS_IsException(o)) return o;
  auto* n = new Instance; n->ctx = x; n->made_by = by;
  if (t) n->fields.resize(t->fields);
  if (exotic) { n->handlers = Val(c, tmpl); n->real = Val::own(c, JS_NewObjectProto(c, JS_NULL)); }
  JS_SetOpaque(o, n);
  if (t) apply(x, exotic ? n->real.get() : o, t);
  return o;
}
static JSValue function_of(Ctx* x, JSValueConst tmpl, const std::string& name) {
  JSContext* c = x->js; auto* t = as<FnTmpl>(tmpl);
  for (auto& m : t->made) if (m.first == x) return JS_DupValue(c, m.second.get());
  if (t->name.empty()) t->name = name;
  JSValue f = new_function(x, t->callback, t->fn_data.get(), tmpl, t->length, t->constructor);
  t->made.emplace_back(x, Val(c, f));
  if (t->constructor) {
    JSValue proto = t->prototype.empty() ? JS_NewObject(c) : instantiate(x, t->prototype.get(), JS_UNDEFINED, JS_UNDEFINED);
    JS_DefinePropertyValueStr(c, proto, "constructor", JS_DupValue(c, f), JS_PROP_WRITABLE | JS_PROP_CONFIGURABLE);
    if (!t->parent.empty()) { JSValue pf = function_of(x, t->parent.get()), pp = get(c, pf, "prototype"); JS_SetPrototype(c, proto, pp); JS_FreeValue(c, pf); JS_FreeValue(c, pp); }
    JS_DefinePropertyValueStr(c, f, "prototype", proto, t->read_only ? 0 : JS_PROP_WRITABLE);
  }
  apply(x, f, t);
  return f;
}
v8::Local<v8::FunctionTemplate> v8::FunctionTemplate::New(Isolate* iso, FunctionCallback f, Local<v8::Value> data, Local<Signature> sig, int length, ConstructorBehavior b, SideEffectType, const CFunction*, uint16_t, uint16_t, uint16_t) {
  Iso* i = Iso::of(iso); JSContext* c = i->ctx(); auto* t = new FnTmpl;
  t->callback = f; t->fn_data = Val(c, val(data)); t->signature = Val(c, val(sig)); t->length = length; t->constructor = b == ConstructorBehavior::kAllow;
  return make<FunctionTemplate>(i, t);
}
v8::Local<v8::FunctionTemplate> v8::FunctionTemplate::NewWithCFunctionOverloads(Isolate* iso, FunctionCallback f, Local<v8::Value> data, Local<Signature> sig, int length, ConstructorBehavior b, SideEffectType s, const MemorySpan<const CFunction>&) { return New(iso, f, data, sig, length, b, s); }
v8::MaybeLocal<v8::Function> v8::FunctionTemplate::GetFunction(Local<Context> x) { In in(x); return maybe<Function>(in.js, function_of(as<Ctx>(x), slot(this))); }
static Local<v8::ObjectTemplate> part(const void* h, Val& v, bool instance) {
  Iso* i = Iso::current();
  if (v.empty()) { auto* t = new ObjTmpl; if (instance) t->ctor = Val(i->ctx(), slot(h)); v = Val::own(i->ctx(), carry(i, t)); }
  return share<v8::ObjectTemplate>(i, v.get());
}
v8::Local<v8::ObjectTemplate> v8::FunctionTemplate::InstanceTemplate() { return part(this, self<FnTmpl>(this)->instance, true); }
v8::Local<v8::ObjectTemplate> v8::FunctionTemplate::PrototypeTemplate() { return part(this, self<FnTmpl>(this)->prototype, false); }
void v8::FunctionTemplate::Inherit(Local<FunctionTemplate> p) { self<FnTmpl>(this)->parent = Val(cur(), val(p)); }
void v8::FunctionTemplate::SetClassName(Local<String> n) { self<FnTmpl>(this)->name = text(cur(), val(n)); }
void v8::FunctionTemplate::SetLength(int n) { self<FnTmpl>(this)->length = n; }
void v8::FunctionTemplate::ReadOnlyPrototype() { self<FnTmpl>(this)->read_only = true; }
bool v8::FunctionTemplate::HasInstance(Local<v8::Value> v) { Instance* n = instance(val(v)); return n && !n->made_by.empty() && descends(n->made_by.get(), slot(this)); }
v8::Local<v8::Signature> v8::Signature::New(Isolate* iso, Local<FunctionTemplate> t) { Iso* i = Iso::of(iso); return make<Signature>(i, new Sig(Val(i->ctx(), val(t)))); }

v8::Local<v8::ObjectTemplate> v8::ObjectTemplate::New(Isolate* iso, Local<FunctionTemplate> ctor) { Iso* i = Iso::of(iso); auto* t = new ObjTmpl; t->ctor = Val(i->ctx(), val(ctor)); return make<ObjectTemplate>(i, t); }
v8::MaybeLocal<v8::Object> v8::ObjectTemplate::NewInstance(Local<Context> x) { In in(x); return maybe<Object>(in.js, instantiate(as<Ctx>(x), slot(this), JS_UNDEFINED, JS_UNDEFINED)); }
void v8::ObjectTemplate::SetInternalFieldCount(int n) { self<ObjTmpl>(this)->fields = n; }
void v8::ObjectTemplate::SetHandler(const NamedPropertyHandlerConfiguration& h) { auto* t = self<ObjTmpl>(this); t->named = h; t->named_data = Val(cur(), val(h.data)); t->named.data = {}; t->handled = true; }
void v8::ObjectTemplate::SetHandler(const IndexedPropertyHandlerConfiguration& h) { auto* t = self<ObjTmpl>(this); t->indexed = h; t->indexed_data = Val(cur(), val(h.data)); t->indexed.data = {}; t->handled = true; }

static Prop& add(const void* h, Local<v8::Name> n, v8::PropertyAttribute a) { auto& v = self<Tmpl>(h)->props; Prop p; p.name = Val(cur(), val(n)); p.flags = prop_flags(a); v.push_back(std::move(p)); return v.back(); }
void v8::Template::Set(Local<Name> n, Local<Data> v, PropertyAttribute a) { add(this, n, a).value = Val(cur(), val(v)); }
void v8::Template::SetAccessorProperty(Local<Name> n, Local<FunctionTemplate> g, Local<FunctionTemplate> s, PropertyAttribute a) { Prop& p = add(this, n, a); p.kind = Prop::kAccessor; p.value = Val(cur(), val(g)); p.setter = Val(cur(), val(s)); }
void v8::Template::SetNativeDataProperty(Local<Name> n, AccessorNameGetterCallback g, AccessorNameSetterCallback s, Local<v8::Value> d, PropertyAttribute a, SideEffectType, SideEffectType) { Prop& p = add(this, n, a); p.kind = Prop::kNative; p.get = g; p.set = s; p.data = Val(cur(), val(d)); }
void v8::Template::SetLazyDataProperty(Local<Name> n, AccessorNameGetterCallback g, Local<v8::Value> d, PropertyAttribute a, SideEffectType, SideEffectType) { Prop& p = add(this, n, a); p.kind = Prop::kLazy; p.get = g; p.data = Val(cur(), val(d)); }

v8::Local<v8::DictionaryTemplate> v8::DictionaryTemplate::New(Isolate* iso, MemorySpan<const std::string_view> names) { auto* d = new Dict; for (auto n : names) d->names.emplace_back(n); return make<DictionaryTemplate>(Iso::of(iso), d); }
v8::Local<v8::Object> v8::DictionaryTemplate::NewInstance(Local<Context> x, MemorySpan<MaybeLocal<v8::Value>> values) {
  In in(x); auto* d = self<Dict>(this); JSValue o = JS_NewObject(in.js); size_t k = 0;
  for (auto& m : values) { Local<v8::Value> v; if (m.ToLocal(&v)) put(in.js, o, d->names[k].c_str(), JS_DupValue(in.js, val(v))); k++; }
  return make<Object>(in.iso, o);
}

// ---- Functions

v8::MaybeLocal<v8::Function> v8::Function::New(Local<Context> x, FunctionCallback f, Local<Data> data, int length, ConstructorBehavior b, SideEffectType) { In in(x); return maybe<Function>(in.js, new_function(as<Ctx>(x), f, val(data), JS_UNDEFINED, length, b == ConstructorBehavior::kAllow)); }
namespace { struct Args { Args(int n, Local<Value>* a) : v(n) { for (int k = 0; k < n; k++) v[k] = val(a[k]); } std::vector<JSValueConst> v; }; }
v8::MaybeLocal<v8::Value> v8::Function::Call(Local<Context> x, Local<v8::Value> that, int n, Local<v8::Value>* a) {
  In in(x); Args args(n, a); JSValue f = JS_DupValue(in.js, slot(this)), r = JS_Call(in.js, f, val(that), n, args.v.data()); JS_FreeValue(in.js, f);
  return maybe<v8::Value>(in.js, r);
}
v8::MaybeLocal<v8::Object> v8::Function::NewInstance(Local<Context> x, int n, Local<v8::Value>* a) const { In in(x); Args args(n, a); return maybe<Object>(in.js, JS_CallConstructor(in.js, slot(this), n, args.v.data())); }
void v8::Function::SetName(Local<String> n) { JS_DefinePropertyValueStr(cur(), slot(this), "name", JS_DupValue(cur(), val(n)), JS_PROP_CONFIGURABLE); }

// ---- Objects with handlers

namespace {
struct Key {   // a property asked for: by name or by index
  Key(JSContext* c, JSAtom a) : c(c) { kind = ure_atom_kind(c, a, &index); if (kind != URE_ATOM_PRIVATE) v = JS_AtomToValue(c, a); }
  ~Key() { JS_FreeValue(c, v); }
  Local<v8::Name> name(Iso* i) { return share<v8::Name>(i, v); }
  JSContext* c; int kind; uint32_t index = 0; JSValue v = JS_UNDEFINED;
};
struct Asked {
  Asked(JSContext* c, JSValueConst o, JSAtom a) : n(instance(o)), t(as<ObjTmpl>(n->handlers.get())), x(n->ctx), key(c, a), holder(o) {
    symbol_only = key.kind == URE_ATOM_SYMBOL && (static_cast<int>(t->named.flags) & static_cast<int>(v8::PropertyHandlerFlags::kOnlyInterceptStrings));
  }
  // Runs the handler for a name or for an index, whichever the key is. Says whether it answered; *r is its answer.
  template <class T, class N, class X, class... A> bool ask(N named, X indexed, JSValue first, JSValue* r, A... args) {
    bool is_index = key.kind == URE_ATOM_INDEX;
    *r = JS_UNDEFINED;
    if (key.kind == URE_ATOM_PRIVATE || symbol_only) return false;
    // Without handlers for indices, the ones for names get them as names.
    bool by_index = is_index && indexed;
    if (!by_index && (!named || (is_index && t->indexed.getter))) return false;
    Intercepted yes = Intercepted::kNo; bool threw;
    *r = PArgs::call<T>(x, holder, by_index ? t->indexed_data.get() : t->named_data.get(), first, [&](const PInfo<T>& p) { yes = by_index ? indexed(key.index, args..., p) : named(key.name(x->iso), args..., p); }, &threw);
    if (threw) return true;
    if (yes == Intercepted::kNo) { JS_FreeValue(x->js, *r); *r = JS_UNDEFINED; return false; }
    return true;
  }
  Instance* n; ObjTmpl* t; Ctx* x; Key key; JSValueConst holder; bool symbol_only;
};
bool own_real(JSContext* c, Instance* n, JSAtom a, JSPropertyDescriptor* d) { return JS_GetOwnProperty(c, d, n->real.get(), a) > 0; }
void drop(JSContext* c, JSPropertyDescriptor& d) { JS_FreeValue(c, d.value); JS_FreeValue(c, d.getter); JS_FreeValue(c, d.setter); }

JSValue x_get(JSContext* c, JSValueConst o, JSAtom a, JSValueConst receiver) {
  Asked q(c, o, a); JSValue r;
  if (q.key.kind == URE_ATOM_PRIVATE) return JS_UNDEFINED;
  if (q.ask<Value>(q.t->named.getter, q.t->indexed.getter, JS_UNDEFINED, &r)) return r;
  if (own_real(c, q.n, a, nullptr)) return ure_get(c, q.n->real.get(), a, receiver);
  JSValue p = JS_GetPrototype(c, o); r = JS_IsObject(p) ? ure_get(c, p, a, receiver) : JS_UNDEFINED; JS_FreeValue(c, p);
  return r;
}
int from_attributes(JSContext* c, JSValue r) { int32_t v = 0; JS_ToInt32(c, &v, r); JS_FreeValue(c, r); return prop_flags(static_cast<v8::PropertyAttribute>(v)); }
int x_own(JSContext* c, JSPropertyDescriptor* d, JSValueConst o, JSAtom a) {
  Asked q(c, o, a); JSValue r;
  if (q.key.kind == URE_ATOM_PRIVATE) return 0;
  if (q.ask<Value>(q.t->named.descriptor, q.t->indexed.descriptor, JS_UNDEFINED, &r)) {
    if (JS_IsException(r)) return -1;
    if (JS_IsObject(r)) {
      if (d) {
        auto flag = [&](const char* s, int f) { JSValue v = get(c, r, s); int b = JS_ToBool(c, v) > 0 ? f : 0; JS_FreeValue(c, v); return b; };
        JSValue g = get(c, r, "get"), s = get(c, r, "set"); bool accessor = !JS_IsUndefined(g) || !JS_IsUndefined(s);
        d->flags = flag("enumerable", JS_PROP_ENUMERABLE) | flag("configurable", JS_PROP_CONFIGURABLE) | (accessor ? JS_PROP_GETSET : flag("writable", JS_PROP_WRITABLE));
        d->getter = g; d->setter = s; d->value = accessor ? JS_UNDEFINED : get(c, r, "value");
      }
      JS_FreeValue(c, r); return 1;
    }
    JS_FreeValue(c, r);
  }
  int flags = -1;
  if (q.ask<v8::Integer>(q.t->named.query, q.t->indexed.query, JS_NewInt32(c, 0), &r)) { if (JS_IsException(r)) return -1; flags = from_attributes(c, r); if (!d) return 1; }
  if ((flags >= 0 || (!q.t->named.query && !q.t->named.descriptor)) && q.ask<Value>(q.t->named.getter, q.t->indexed.getter, JS_UNDEFINED, &r)) {
    if (JS_IsException(r)) return -1;
    if (d) *d = {flags < 0 ? JS_PROP_C_W_E : flags, r, JS_UNDEFINED, JS_UNDEFINED}; else JS_FreeValue(c, r);
    return 1;
  }
  return own_real(c, q.n, a, d);
}
int x_has(JSContext* c, JSValueConst o, JSAtom a) {
  int r = x_own(c, nullptr, o, a);
  if (r) return r;
  JSValue p = JS_GetPrototype(c, o); r = JS_IsObject(p) ? JS_HasProperty(c, p, a) : 0; JS_FreeValue(c, p);
  return r;
}
int x_set(JSContext* c, JSValueConst o, JSAtom a, JSValueConst v, JSValueConst receiver, int flags) {
  Asked q(c, o, a); JSValue r; Local<Value> l = borrow<Value>(&v);
  if (q.ask<void>(q.t->named.setter, q.t->indexed.setter, JS_TRUE, &r, l)) { if (JS_IsException(r)) return -1; JS_FreeValue(c, r); return 1; }
  if (own_real(c, q.n, a, nullptr)) return ure_set(c, q.n->real.get(), a, JS_DupValue(c, v));
  JSValue p = JS_GetPrototype(c, o);
  while (JS_IsObject(p)) {
    JSPropertyDescriptor d; int k = JS_GetOwnProperty(c, &d, p, a);
    if (k) {
      JS_FreeValue(c, p);
      if (k < 0) return -1;
      if (d.flags & JS_PROP_GETSET) { JSValue w = JS_IsUndefined(d.setter) ? JS_UNDEFINED : JS_Call(c, d.setter, receiver, 1, &v); drop(c, d); JS_FreeValue(c, w); return JS_IsException(w) ? -1 : 1; }
      bool writable = d.flags & JS_PROP_WRITABLE; drop(c, d);
      if (!writable) return 0;
      break;
    }
    JSValue up = JS_GetPrototype(c, p); JS_FreeValue(c, p); p = up; if (!JS_IsObject(p)) break;
    continue;
  }
  if (JS_IsException(p)) return -1;
  (void)flags;
  return JS_DefinePropertyValue(c, q.n->real.get(), a, JS_DupValue(c, v), JS_PROP_C_W_E);
}
int x_define(JSContext* c, JSValueConst o, JSAtom a, JSValueConst v, JSValueConst g, JSValueConst s, int flags) {
  Asked q(c, o, a);
  if (q.key.kind == URE_ATOM_PRIVATE) return ure_private_set(c, o, a, v);
  {
    v8::HandleScope scope(q.x->iso->api());
    Local<Value> none;
    auto l = [&](int f, JSValueConst w) { return flags & f ? share<Value>(q.x->iso, w) : none; };
    auto run = [&](v8::PropertyDescriptor& d) {
      if (flags & JS_PROP_HAS_ENUMERABLE) d.set_enumerable(flags & JS_PROP_ENUMERABLE);
      if (flags & JS_PROP_HAS_CONFIGURABLE) d.set_configurable(flags & JS_PROP_CONFIGURABLE);
      JSValue r;
      if (!q.ask<void>(q.t->named.definer, q.t->indexed.definer, JS_TRUE, &r, std::cref(d))) return 0;
      if (JS_IsException(r)) return -1;
      JS_FreeValue(c, r); return 1;
    };
    int r;
    if (flags & (JS_PROP_HAS_GET | JS_PROP_HAS_SET)) { v8::PropertyDescriptor d(l(JS_PROP_HAS_GET, g), l(JS_PROP_HAS_SET, s)); r = run(d); }
    else if (flags & JS_PROP_HAS_WRITABLE) { v8::PropertyDescriptor d(l(JS_PROP_HAS_VALUE, v), bool(flags & JS_PROP_WRITABLE)); r = run(d); }
    else { v8::PropertyDescriptor d(l(JS_PROP_HAS_VALUE, v)); r = run(d); }
    if (r) return r;
  }
  return JS_DefineProperty(c, q.n->real.get(), a, v, g, s, flags);
}
int x_delete(JSContext* c, JSValueConst o, JSAtom a) {
  Asked q(c, o, a); JSValue r;
  if (q.ask<v8::Boolean>(q.t->named.deleter, q.t->indexed.deleter, JS_TRUE, &r)) { if (JS_IsException(r)) return -1; int b = JS_ToBool(c, r); JS_FreeValue(c, r); if (b <= 0) return b; }
  return JS_DeleteProperty(c, q.n->real.get(), a, 0) < 0 ? -1 : 1;
}
int x_names(JSContext* c, JSPropertyEnum** out, uint32_t* count, JSValueConst o) {
  Instance* n = instance(o); auto* t = as<ObjTmpl>(n->handlers.get()); std::vector<JSAtom> all; std::unordered_map<JSAtom, bool> seen;
  auto add = [&](JSAtom a) { if (seen[a]) JS_FreeAtom(c, a); else { seen[a] = true; all.push_back(a); } };
  auto list = [&](v8::NamedPropertyEnumeratorCallback f, JSValueConst data) {
    if (!f) return true;
    bool threw; JSValue r = PArgs::call<v8::Array>(n->ctx, o, data, JS_UNDEFINED, [&](const PInfo<v8::Array>& p) { f(p); }, &threw);
    if (threw) return false;
    int64_t len = 0; if (JS_IsObject(r)) JS_GetLength(c, r, &len);
    for (int64_t k = 0; k < len; k++) { JSValue v = JS_GetPropertyInt64(c, r, k); add(JS_ValueToAtom(c, v)); JS_FreeValue(c, v); }
    JS_FreeValue(c, r); return true;
  };
  bool ok = list(t->indexed.enumerator, t->indexed_data.get()) && list(t->named.enumerator, t->named_data.get());
  JSPropertyEnum* names; uint32_t k = 0;
  if (ok && JS_GetOwnPropertyNames(c, &names, &k, n->real.get(), JS_GPN_STRING_MASK | JS_GPN_SYMBOL_MASK) >= 0) { for (uint32_t q = 0; q < k; q++) add(JS_DupAtom(c, names[q].atom)); JS_FreePropertyEnum(c, names, k); }
  if (!ok) { for (JSAtom a : all) JS_FreeAtom(c, a); return -1; }
  *out = static_cast<JSPropertyEnum*>(js_malloc(c, sizeof(JSPropertyEnum) * (all.size() + 1))); *count = all.size();
  for (size_t q = 0; q < all.size(); q++) (*out)[q] = {false, all[q]};
  return 0;
}
}  // namespace

// ---- The engine's classes for all this

static void end_thing(JSRuntime*, JSValueConst v) { delete thing(v); }
static void mark_thing(JSRuntime* rt, JSValueConst v, JS_MarkFunc* f) { if (Thing* t = thing(v)) t->mark(rt, f); }
static void end_instance(JSRuntime* rt, JSValueConst v) { Instance* n = instance(v); if (!n) return; if (n->wrapped) wrapped_gone(static_cast<Iso*>(JS_GetRuntimeOpaque(rt)), n->wrapped); delete n; }
static void mark_instance(JSRuntime* rt, JSValueConst v, JS_MarkFunc* f) {
  Instance* n = instance(v); if (!n) return;
  for (auto& x : n->fields) x.value.mark(rt, f);
  n->handlers.mark(rt, f); n->real.mark(rt, f); n->made_by.mark(rt, f);
  if (n->wrapped) trace_wrapped(n->wrapped, rt, f);
}
static void end_function(JSRuntime*, JSValueConst v) { delete static_cast<Fn*>(JS_GetOpaque(v, g_function)); }
static void mark_function(JSRuntime* rt, JSValueConst v, JS_MarkFunc* f) { if (auto* n = static_cast<Fn*>(JS_GetOpaque(v, g_function))) { n->data.mark(rt, f); n->tmpl.mark(rt, f); } }
void ure::define_classes(Iso* i) {
  static JSClassExoticMethods exotic = {x_own, x_names, x_delete, x_define, x_has, x_get, x_set};
  static const JSClassDef defs[] = {{"Internal", end_thing, mark_thing, nullptr, nullptr}, {"Object", end_instance, mark_instance, nullptr, nullptr}, {"Object", end_instance, mark_instance, nullptr, &exotic}, {"Function", end_function, mark_function, i::FunctionCallbackArguments::call, nullptr}};
  JSClassID* ids[] = {&g_thing, &g_instance, &g_exotic, &g_function};
  static std::mutex lock; std::lock_guard l(lock);
  for (int k = 0; k < 4; k++) { JSClassID id = 0; JS_NewClassID(i->rt, &id); *ids[k] = id; JS_NewClass(i->rt, id, &defs[k]); }
}
