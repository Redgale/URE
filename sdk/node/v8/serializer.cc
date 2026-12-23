// v8::ValueSerializer and v8::ValueDeserializer in V8's own format, version 15, so that what other Nodes wrote can be read and the other way round.
#include <cmath>
#include "isolate.h"

using namespace ure;
namespace {
constexpr uint32_t kVersion = 15;
const char* const kErrors = "ERFSTU";
const char* const kErrorNames[] = {"EvalError", "RangeError", "ReferenceError", "SyntaxError", "TypeError", "URIError"};
const char kViews[] = {'C', 'b', 'B', 'w', 'W', 'd', 'D', 'q', 'Q', 'h', 'f', 'F'};   // by JSTypedArrayEnum
}

struct v8::ValueSerializer::PrivateData {
  Iso* iso; JSContext* c; Delegate* d; uint8_t* p = nullptr; size_t n = 0, cap = 0; bool views_are_host = false, oom = false;
  std::unordered_map<void*, uint32_t> ids, transfers; std::vector<Val> held;
  bool custom = false;

  uint8_t* room(size_t k) {
    if (n + k > cap) { size_t want = std::max(cap * 2, n + k) + 64, got = want; void* q = d ? d->ReallocateBufferMemory(p, want, &got) : realloc(p, want); if (!q) { oom = true; return nullptr; } p = static_cast<uint8_t*>(q); cap = got; }
    uint8_t* r = p + n; n += k; return r;
  }
  void raw(const void* s, size_t k) { if (uint8_t* q = room(k); q && k) memcpy(q, s, k); }
  void tag(char t) { raw(&t, 1); }
  void varint(uint64_t v) { uint8_t b[10]; int k = 0; do { b[k++] = (v & 127) | (v > 127 ? 128 : 0); v >>= 7; } while (v); raw(b, k); }
  void zigzag(int32_t v) { varint(static_cast<uint32_t>(v) << 1 ^ static_cast<uint32_t>(v >> 31)); }
  void number(double v) { raw(&v, 8); }
  void one_byte(const std::string& s) { tag('"'); varint(s.size()); raw(s.data(), s.size()); }
  void string(JSValueConst v) {
    JSValue o = JS_DupValue(c, v); UreString s = ure_string(c, &o);
    if (!s.wide) { tag('"'); varint(s.len); raw(s.data, s.len); }
    else { size_t bytes = size_t{s.len} * 2, w = 1; for (size_t x = bytes; x > 127; x >>= 7) w++; if ((n + 1 + w) & 1) tag(0); tag('c'); varint(bytes); raw(s.data, bytes); }
    JS_FreeValue(c, o);
  }
  void bigint(JSValueConst v) { int neg, k = ure_bigint_words(c, v, &neg, nullptr, 0); std::vector<uint64_t> w(k); ure_bigint_words(c, v, &neg, w.data(), k); varint(static_cast<uint64_t>(k) * 8 << 1 | (neg && k)); raw(w.data(), w.size() * 8); }
  bool refuse(const std::string& what) {
    v8::HandleScope scope(iso->api()); auto m = make<v8::String>(c, str(c, what + " could not be cloned."));
    if (d) d->ThrowDataCloneError(m); else iso->api()->ThrowException(Exception::Error(m));
    return false;
  }
  bool refuse(JSValueConst v) {
    if (JS_IsFunction(c, v)) { JSValue s = JS_ToString(c, v); std::string t = JS_IsException(s) ? (JS_FreeValue(c, JS_GetException(c)), "function") : text(c, s); JS_FreeValue(c, s); return refuse(t); }
    v8::HandleScope scope(iso->api()); Local<v8::String> s;
    if (JS_IsObject(v) && !JS_IsError(v)) return refuse("#<" + text(c, val(share<v8::Object>(iso, v)->GetConstructorName())) + ">");
    return refuse(share<v8::Value>(iso, v)->ToDetailString(iso->local(ctx_of(c))).ToLocal(&s) ? text(c, val(s)) : "value");
  }
  bool failed() { iso->failed(c); return false; }
  bool value(JSValueConst v) {
    if (JS_IsUndefined(v)) tag('_'); else if (JS_IsNull(v)) tag('0'); else if (JS_IsBool(v)) tag(JS_VALUE_GET_BOOL(v) ? 'T' : 'F');
    else if (JS_VALUE_GET_TAG(v) == JS_TAG_INT) { int32_t k = JS_VALUE_GET_INT(v); if (k >= -(1 << 30) && k < (1 << 30)) { tag('I'); zigzag(k); } else { tag('N'); number(k); } }
    else if (JS_IsNumber(v)) { tag('N'); number(JS_VALUE_GET_FLOAT64(v)); }
    else if (JS_IsBigInt(v)) { tag('Z'); bigint(v); }
    else if (JS_IsString(v)) string(v);
    else if (JS_IsObject(v)) {
      UreView w;
      if (!views_are_host && ure_view(v, &w) && !ids.count(JS_VALUE_GET_PTR(v)) && !object(w.buffer)) return false;
      return object(v);
    } else return refuse(v);
    return !oom;
  }
  bool host(JSValueConst v) {
    tag('\\'); if (!d) return refuse(v);
    v8::HandleScope scope(iso->api()); return d->WriteHostObject(iso->api(), share<v8::Object>(iso, v)).FromMaybe(false);
  }
  struct Keys { JSContext* c; JSPropertyEnum* p = nullptr; uint32_t n = 0; ~Keys() { JS_FreePropertyEnum(c, p, n); } };
  // The own enumerable properties with string keys; `skip` array elements that were written before.
  bool properties(JSValueConst v, uint32_t* count, uint32_t skip = 0) {
    Keys k{c}; if (JS_GetOwnPropertyNames(c, &k.p, &k.n, v, JS_GPN_STRING_MASK | JS_GPN_ENUM_ONLY) < 0) return failed();
    for (uint32_t q = 0; q < k.n; q++) {
      uint32_t ix; int kind = ure_atom_kind(c, k.p[q].atom, &ix);
      if (kind == URE_ATOM_INDEX && ix < skip) continue;
      int has = JS_GetOwnProperty(c, nullptr, v, k.p[q].atom); if (has < 0) return failed(); if (!has) continue;   // a getter may have removed it
      Val x = Val::own(c, JS_GetProperty(c, v, k.p[q].atom)); if (JS_IsException(x.get())) { x.ref() = JS_UNDEFINED; return failed(); }
      if (kind == URE_ATOM_INDEX) { if (ix < (1u << 30)) { tag('I'); zigzag(static_cast<int32_t>(ix)); } else { tag('N'); number(ix); } }
      else { Val name = Val::own(c, JS_AtomToString(c, k.p[q].atom)); string(name.get()); }
      if (!value(x.get())) return false;
      ++*count;
    }
    return true;
  }
  bool object(JSValueConst v) {
    void* id = JS_VALUE_GET_PTR(v);
    if (auto f = ids.find(id); f != ids.end()) { tag('^'); varint(f->second); return !oom; }
    ids.emplace(id, static_cast<uint32_t>(ids.size())); held.emplace_back(c, v);
    if (JS_IsFunction(c, v) || JS_IsProxy(v)) return refuse(v);
    if (Instance* in = instance(v); in && !in->fields.empty()) return host(v);
    if (custom) { v8::HandleScope scope(iso->api()); bool is; if (!d->IsHostObject(iso->api(), share<v8::Object>(iso, v)).To(&is)) return false; if (is) return host(v); }
    UreView w; UreBuffer b;
    if (ure_view(v, &w)) {
      if (views_are_host) return host(v);
      tag('V'); int t = JS_GetTypedArrayType(v); tag(t < 0 ? '?' : kViews[t]); varint(w.offset); varint(w.len); varint(0); return !oom;
    }
    if (ure_buffer(v, &b)) {
      if (b.shared) { if (!d) return refuse(v); v8::HandleScope scope(iso->api()); uint32_t k; if (!d->GetSharedArrayBufferId(iso->api(), share<v8::SharedArrayBuffer>(iso, v)).To(&k)) return false; tag('u'); varint(k); return !oom; }
      if (auto f = transfers.find(id); f != transfers.end()) { tag('t'); varint(f->second); return !oom; }
      if (b.detached) return refuse("An ArrayBuffer is detached and");
      tag(b.resizable ? '~' : 'B'); varint(b.len); if (b.resizable) varint(b.max); raw(b.data, b.len); return !oom;
    }
    if (JS_IsArray(v)) {
      int64_t len; if (JS_GetLength(c, v, &len) < 0) return failed();
      Keys k{c}; if (JS_GetOwnPropertyNames(c, &k.p, &k.n, v, JS_GPN_STRING_MASK) < 0) return failed();
      bool dense = k.n >= static_cast<uint64_t>(len); uint32_t count = 0; tag(dense ? 'A' : 'a'); varint(len);
      if (dense) for (int64_t q = 0; q < len; q++) {
        JSAtom a = JS_NewAtomUInt32(c, static_cast<uint32_t>(q)); int has = JS_HasProperty(c, v, a); Val x = Val::own(c, has > 0 ? JS_GetProperty(c, v, a) : JS_UNDEFINED); JS_FreeAtom(c, a);
        if (has < 0 || JS_IsException(x.get())) { x.ref() = JS_UNDEFINED; return failed(); }
        if (!has) tag('-'); else if (!value(x.get())) return false;
      }
      if (!properties(v, &count, dense ? static_cast<uint32_t>(len) : 0)) return false;
      tag(dense ? '$' : '@'); varint(count); varint(len); return !oom;
    }
    if (JS_IsDate(v)) { v8::HandleScope scope(iso->api()); tag('D'); number(share<v8::Value>(iso, v).As<v8::Date>()->ValueOf()); return !oom; }
    if (JS_IsRegExp(v)) { Val s = Val::own(c, get(c, v, "source")), f = Val::own(c, get(c, v, "flags")); uint32_t bits = 0; for (char q : text(c, f.get())) bits |= q == 'g' ? 1 : q == 'i' ? 2 : q == 'm' ? 4 : q == 'y' ? 8 : q == 'u' ? 16 : q == 's' ? 32 : q == 'd' ? 128 : q == 'v' ? 256 : 0; tag('R'); string(s.get()); varint(bits); return !oom; }
    if (JS_IsMap(v) || JS_IsSet(v)) {
      bool map = JS_IsMap(v), pairs; Val all = Val::own(c, ure_entries(c, v, &pairs)); int64_t len; JS_GetLength(c, all.get(), &len); tag(map ? ';' : '\'');
      for (int64_t q = 0; q < len; q++) { Val x = Val::own(c, JS_GetPropertyInt64(c, all.get(), q)); if (!value(x.get())) return false; }
      tag(map ? ':' : ','); varint(len); return !oom;
    }
    if (ure_is(v, URE_BOOLEAN_OBJECT) || ure_is(v, URE_NUMBER_OBJECT) || ure_is(v, URE_STRING_OBJECT) || ure_is(v, URE_BIGINT_OBJECT)) {
      Val x = Val::own(c, ure_primitive(c, v));
      if (JS_IsBool(x.get())) tag(JS_VALUE_GET_BOOL(x.get()) ? 'y' : 'x'); else if (JS_IsNumber(x.get())) { double f; JS_ToFloat64(c, &f, x.get()); tag('n'); number(f); } else if (JS_IsBigInt(x.get())) { tag('z'); bigint(x.get()); } else { tag('s'); string(x.get()); }
      return !oom;
    }
    if (JS_IsError(v)) return error(v);
    if (Val m = Val::own(c, shared_memory_buffer(c, v)); d && !JS_IsUndefined(m.get())) { tag('m'); return object(m.get()); }
    if (is_wasm_module(v)) { if (!d) return refuse(v); v8::HandleScope scope(iso->api()); uint32_t k; if (!d->GetWasmModuleTransferId(iso->api(), share<v8::WasmModuleObject>(iso, v)).To(&k)) return iso->api()->HasPendingException() ? false : refuse(v); tag('w'); varint(k); return !oom; }
    if (is_wasm(v)) return refuse(v);
    if (ure_is(v, URE_SYMBOL_OBJECT) || JS_IsPromise(v) || JS_IsWeakMap(v) || JS_IsWeakSet(v) || JS_IsWeakRef(v) || ure_is(v, URE_GENERATOR) || ure_is(v, URE_MAP_ITERATOR) || ure_is(v, URE_SET_ITERATOR) || thing(v) || ure_is(v, URE_MODULE_NAMESPACE)) return refuse(v);
    uint32_t count = 0; tag('o'); if (!properties(v, &count)) return false; tag('{'); varint(count); return !oom;
  }
  bool error(JSValueConst v) {
    tag('r');
    auto own = [&](const char* k, JSValue* x) { Atom a(c, k); JSPropertyDescriptor q; int r = JS_GetOwnProperty(c, &q, v, a); if (r <= 0) return r; *x = q.flags & JS_PROP_GETSET ? JS_GetProperty(c, v, a) : JS_DupValue(c, q.value); JS_FreeValue(c, q.value); JS_FreeValue(c, q.getter); JS_FreeValue(c, q.setter); return JS_IsException(*x) ? -1 : 1; };
    Val n = Val::own(c, get(c, v, "name")); if (JS_IsException(n.get())) { n.ref() = JS_UNDEFINED; return failed(); }
    std::string name = JS_IsUndefined(n.get()) ? "" : text(c, n.get()); for (int k = 0; k < 6; k++) if (name == kErrorNames[k]) tag(kErrors[k]);
    JSValue x; int r = own("message", &x); if (r < 0) return failed();
    if (r) { Val s = Val::own(c, JS_ToString(c, x)); JS_FreeValue(c, x); tag('m'); string(s.get()); }
    r = own("cause", &x); if (r < 0) return failed();
    if (r) { Val k = Val::own(c, x); tag('c'); if (!value(k.get())) return false; }
    Val s = Val::own(c, get(c, v, "stack")); if (JS_IsString(s.get())) { tag('s'); string(s.get()); }
    tag('.'); return !oom;
  }
};
#define P private_
v8::ValueSerializer::ValueSerializer(Isolate* iso, Delegate* d) : private_(new PrivateData{Iso::of(iso), Iso::of(iso)->ctx(), d}) { P->custom = d && d->HasCustomHostObject(iso); }
v8::ValueSerializer::~ValueSerializer() { if (P->p) { if (P->d) P->d->FreeBufferMemory(P->p); else free(P->p); } delete P; }
void v8::ValueSerializer::WriteHeader() { P->tag('\xff'); P->varint(kVersion); }
v8::Maybe<bool> v8::ValueSerializer::WriteValue(Local<Context> x, Local<Value> v) {
  In in(x); P->c = in.js; if (P->value(val(v))) return Just(true);
  if (P->oom && !in.iso->api()->HasPendingException()) P->refuse("Data that does not fit in memory");
  return Nothing<bool>();
}
std::pair<uint8_t*, size_t> v8::ValueSerializer::Release() { auto r = std::pair(P->p, P->n); P->p = nullptr; P->n = P->cap = 0; return r; }
void v8::ValueSerializer::TransferArrayBuffer(uint32_t id, Local<ArrayBuffer> b) { P->transfers[JS_VALUE_GET_PTR(val(b))] = id; }
void v8::ValueSerializer::SetTreatArrayBufferViewsAsHostObjects(bool m) { P->views_are_host = m; }
void v8::ValueSerializer::WriteUint32(uint32_t v) { P->varint(v); }
void v8::ValueSerializer::WriteUint64(uint64_t v) { P->varint(v); }
void v8::ValueSerializer::WriteDouble(double v) { P->number(v); }
void v8::ValueSerializer::WriteRawBytes(const void* s, size_t n) { P->raw(s, n); }
static void not_cloned(v8::Isolate* i, const char* m) { i->ThrowException(v8::Exception::Error(v8::String::NewFromUtf8(i, m).ToLocalChecked())); }
bool v8::ValueSerializer::Delegate::HasCustomHostObject(Isolate*) { return false; }
v8::Maybe<bool> v8::ValueSerializer::Delegate::IsHostObject(Isolate*, Local<Object>) { return Just(false); }
v8::Maybe<bool> v8::ValueSerializer::Delegate::WriteHostObject(Isolate* i, Local<Object>) { not_cloned(i, "#<Object> could not be cloned."); return Nothing<bool>(); }
v8::Maybe<uint32_t> v8::ValueSerializer::Delegate::GetSharedArrayBufferId(Isolate* i, Local<SharedArrayBuffer>) { not_cloned(i, "#<SharedArrayBuffer> could not be cloned."); return Nothing<uint32_t>(); }
v8::Maybe<uint32_t> v8::ValueSerializer::Delegate::GetWasmModuleTransferId(Isolate*, Local<WasmModuleObject>) { return Nothing<uint32_t>(); }
bool v8::ValueSerializer::Delegate::AdoptSharedValueConveyor(Isolate*, SharedValueConveyor&&) { return false; }
void* v8::ValueSerializer::Delegate::ReallocateBufferMemory(void* p, size_t n, size_t* got) { *got = n; return realloc(p, n); }
void v8::ValueSerializer::Delegate::FreeBufferMemory(void* p) { free(p); }
v8::SharedValueConveyor::SharedValueConveyor(SharedValueConveyor&&) noexcept = default;
v8::SharedValueConveyor::~SharedValueConveyor() = default;
namespace v8::internal { class SharedObjectConveyorHandles {}; }

struct v8::ValueDeserializer::PrivateData {
  Iso* iso; JSContext* c; const uint8_t *p, *end; Delegate* d; uint32_t version = 0;
  std::vector<Val> objects; std::unordered_map<uint32_t, Val> transfers, shared;

  bool varint(uint64_t* v) { *v = 0; for (int s = 0; p < end; s += 7) { uint8_t b = *p++; if (s < 64) *v |= uint64_t{b & 127u} << s; if (!(b & 128)) return true; } return false; }
  bool u32(uint32_t* v) { uint64_t w; if (!varint(&w)) return false; *v = static_cast<uint32_t>(w); return true; }
  bool f64(double* v) { if (end - p < 8) return false; memcpy(v, p, 8); p += 8; if (std::isnan(*v)) *v = std::nan(""); return true; }
  bool tag(uint8_t* t) { do { if (p >= end) return false; *t = *p++; } while (!*t); return true; }
  uint8_t peek() { const uint8_t* q = p; while (q < end && !*q) q++; return q < end ? *q : 0; }
  static inline const JSValue none = JS_EXCEPTION;   // malformed data, or something was thrown
  JSValue bytes(const uint8_t** s, size_t* n) { uint64_t k; if (!varint(&k) || k > static_cast<uint64_t>(end - p)) return none; *s = p; *n = k; p += k; return JS_UNDEFINED; }
  JSValue string(uint8_t t) {
    const uint8_t* s; size_t n; if (JS_IsException(bytes(&s, &n))) return none;
    if (t == 'S') return JS_NewStringLen(c, reinterpret_cast<const char*>(s), n);
    if (t == '"') return ure_new_latin1(c, s, n);
    if (t != 'c' || n & 1) return none;
    std::vector<uint16_t> w(n / 2); memcpy(w.data(), s, n); return JS_NewStringUTF16(c, w.data(), w.size());
  }
  JSValue string() { uint8_t t; return tag(&t) ? string(t) : none; }
  JSValue bigint() { uint32_t f; if (!u32(&f)) return none; size_t n = f >> 1; if (n > static_cast<size_t>(end - p) || n & 7) return none; std::vector<uint64_t> w(n / 8); memcpy(w.data(), p, n); p += n; return ure_bigint(c, f & 1, w.data(), static_cast<int>(w.size())); }
  size_t reserve() { objects.emplace_back(); return objects.size() - 1; }
  JSValue keep(size_t id, JSValue v) { if (!JS_IsException(v)) objects[id] = Val(c, v); return v; }
  JSValue boxed(JSValue v) { if (JS_IsException(v)) return v; JSValue o = JS_CallConstructor(c, ctx_of(c)->object_ctor.get(), 1, const_cast<JSValueConst*>(&v)); JS_FreeValue(c, v); return o; }
  bool properties(JSValueConst o, uint8_t until, uint32_t* count) {
    for (*count = 0;; ++*count) {
      if (peek() == until) { uint8_t t; return tag(&t); }
      JSValue k = value(); if (JS_IsException(k)) return false;
      if (!JS_IsString(k) && !JS_IsNumber(k)) { JS_FreeValue(c, k); return false; }
      JSValue v = value(); if (JS_IsException(v)) { JS_FreeValue(c, k); return false; }
      Atom a(c, k); JS_FreeValue(c, k); if (JS_DefinePropertyValue(c, o, a, v, JS_PROP_C_W_E) < 0) return false;
    }
  }
  JSValue view(JSValue buffer) {   // a view follows its buffer
    if (JS_IsException(buffer) || peek() != 'V') return buffer;
    uint8_t t, k; tag(&t); uint32_t from, n, flags = 0; if (!tag(&k) || !u32(&from) || !u32(&n) || (version >= 14 && !u32(&flags))) { JS_FreeValue(c, buffer); return none; }
    size_t id = reserve(); JSValueConst a[3] = {buffer, JS_NewUint32(c, from), JS_UNDEFINED}; JSValue v = none;
    if (k == '?') { v8::HandleScope scope(iso->api()); JSValue g = JS_GetGlobalObject(c), f = get(c, g, "DataView"); a[2] = JS_NewUint32(c, n); v = JS_CallConstructor(c, f, 3, a); JS_FreeValue(c, g); JS_FreeValue(c, f); }
    else for (int q = 0; q < 12; q++) if (kViews[q] == static_cast<char>(k)) { static const int size[] = {1, 1, 1, 2, 2, 4, 4, 8, 8, 2, 4, 8}; if (n % size[q] || from % size[q]) break; a[2] = JS_NewUint32(c, n / size[q]); v = JS_NewTypedArray(c, 3, a, static_cast<JSTypedArrayEnum>(q)); }
    JS_FreeValue(c, buffer); return keep(id, v);
  }
  JSValue value() {
    uint8_t t; if (!tag(&t)) return none;
    uint32_t n; double f;
    switch (t) {
    case '?': return u32(&n) ? value() : none;
    case '_': return JS_UNDEFINED; case '-': return JS_UNDEFINED; case '0': return JS_NULL; case 'T': return JS_TRUE; case 'F': return JS_FALSE;
    case 'I': return u32(&n) ? JS_NewInt32(c, static_cast<int32_t>(n >> 1 ^ -(n & 1))) : none;
    case 'U': return u32(&n) ? JS_NewUint32(c, n) : none;
    case 'N': return f64(&f) ? JS_NewNumber(c, f) : none;
    case 'Z': return bigint();
    case 'S': case '"': case 'c': return string(t);
    case '^': return u32(&n) && n < objects.size() ? JS_DupValue(c, objects[n].get()) : none;
    case 'o': { size_t id = reserve(); JSValue o = keep(id, JS_NewObject(c)); uint32_t got, k; if (!properties(o, '{', &got) || !u32(&k) || k != got) { JS_FreeValue(c, o); return none; } return o; }
    case 'a': case 'A': {
      uint32_t len, got, k, l; if (!u32(&len)) return none;
      size_t id = reserve(); JSValue o = keep(id, JS_NewArray(c)); bool ok = t == 'a' || len <= static_cast<uint64_t>(end - p);
      for (uint32_t q = 0; ok && t == 'A' && q < len; q++) { if (peek() == '-') { uint8_t h; tag(&h); continue; } JSValue v = value(); ok = !JS_IsException(v) && JS_DefinePropertyValueUint32(c, o, q, v, JS_PROP_C_W_E) >= 0; }
      ok = ok && JS_SetLength(c, o, len) >= 0 && properties(o, t == 'a' ? '@' : '$', &got) && u32(&k) && u32(&l) && k == got && l == len;
      if (!ok) { JS_FreeValue(c, o); return none; }
      return o;
    }
    case 'D': { size_t id = reserve(); return f64(&f) ? keep(id, JS_NewDate(c, f)) : none; }
    case 'y': case 'x': { size_t id = reserve(); return keep(id, boxed(JS_NewBool(c, t == 'y'))); }
    case 'n': { size_t id = reserve(); return f64(&f) ? keep(id, boxed(JS_NewNumber(c, f))) : none; }
    case 'z': { size_t id = reserve(); return keep(id, boxed(bigint())); }
    case 's': { size_t id = reserve(); return keep(id, boxed(string())); }
    case 'R': { size_t id = reserve(); JSValue s = string(); if (JS_IsException(s) || !u32(&n)) return none; v8::HandleScope scope(iso->api()); Local<v8::RegExp> r; if (!v8::RegExp::New(iso->local(ctx_of(c)), make<v8::String>(c, s), static_cast<v8::RegExp::Flags>(n)).ToLocal(&r)) return none; return keep(id, JS_DupValue(c, val(r))); }
    case ';': case '\'': {
      size_t id = reserve(); Ctx* x = ctx_of(c); bool map = t == ';'; JSValue o = keep(id, JS_CallConstructor(c, map ? x->map.get() : x->set.get(), 0, nullptr)); uint32_t got = 0;
      while (peek() != (map ? ':' : ',')) {
        JSValue a[2] = {value(), JS_UNDEFINED}; bool ok = !JS_IsException(a[0]); if (ok && map) ok = !JS_IsException(a[1] = value());
        JSValue r = ok ? JS_Call(c, map ? x->map_set.get() : x->set_add.get(), o, 1 + map, const_cast<JSValueConst*>(a)) : none;
        JS_FreeValue(c, a[0]); JS_FreeValue(c, a[1]); JS_FreeValue(c, r); if (JS_IsException(r)) { JS_FreeValue(c, o); return none; }
        got += 1 + map;
      }
      uint8_t e; tag(&e); if (!u32(&n) || n != got) { JS_FreeValue(c, o); return none; }
      return o;
    }
    case 'B': case '~': {
      size_t id = reserve(); uint64_t len, max; if (!varint(&len) || (t == '~' && !varint(&max)) || len > static_cast<uint64_t>(end - p)) return none;
      JSValue b;
      if (t == '~') { JSValue g = JS_GetGlobalObject(c), k = get(c, g, "ArrayBuffer"), o = JS_NewObject(c); put(c, o, "maxByteLength", JS_NewInt64(c, max)); JSValueConst a[2] = {JS_NewInt64(c, len), o}; b = JS_CallConstructor(c, k, 2, a); JS_FreeValue(c, g); JS_FreeValue(c, k); JS_FreeValue(c, o); }
      else { v8::HandleScope scope(iso->api()); auto l = v8::ArrayBuffer::New(iso->api(), len); b = JS_DupValue(c, val(l)); }
      UreBuffer u; if (ure_buffer(b, &u) && len) memcpy(u.data, p, len);
      p += len; return view(keep(id, b));
    }
    case 't': { size_t id = reserve(); if (!u32(&n) || !transfers.count(n)) return none; return view(keep(id, JS_DupValue(c, transfers[n].get()))); }
    case 'u': {
      size_t id = reserve(); if (!u32(&n)) return none;
      if (shared.count(n)) return view(keep(id, JS_DupValue(c, shared[n].get())));
      v8::HandleScope scope(iso->api()); Local<v8::SharedArrayBuffer> s; if (!d || !d->GetSharedArrayBufferFromId(iso->api(), n).ToLocal(&s)) return none; return view(keep(id, JS_DupValue(c, val(s))));
    }
    case 'r': return error();
    case 'm': { size_t id = reserve(); Val b = Val::own(c, value()); if (JS_IsException(b.get())) return none; JSValue m = shared_memory(c, b.get()); return JS_IsUndefined(m) || JS_IsException(m) ? none : keep(id, m); }
    case 'w': { size_t id = reserve(); if (!u32(&n)) return none; v8::HandleScope scope(iso->api()); Local<v8::WasmModuleObject> m; if (!d || !d->GetWasmModuleFromId(iso->api(), n).ToLocal(&m)) return none; return keep(id, JS_DupValue(c, val(m))); }
    case '\\': { size_t id = reserve(); v8::HandleScope scope(iso->api()); Local<v8::Object> o; if (!d || !d->ReadHostObject(iso->api()).ToLocal(&o)) return none; return keep(id, JS_DupValue(c, val(o))); }
    default: return none;
    }
  }
  JSValue error() {
    size_t id = reserve(); const char* name = "Error"; Val m, s; JSValue o = JS_UNDEFINED;
    auto build = [&] { if (!JS_IsUndefined(o)) return; JSValue g = JS_GetGlobalObject(c), k = get(c, g, name); JSValueConst a = m.get(); o = JS_CallConstructor(c, k, m.empty() ? 0 : 1, &a); JS_FreeValue(c, g); JS_FreeValue(c, k); keep(id, o); };
    for (uint8_t t; tag(&t);) {
      if (t == '.') { build(); if (!s.empty()) ure_give_stack(c, o, s.get()); return o; }
      if (t == 'm') { m = Val::own(c, string()); if (JS_IsException(m.get())) { m.ref() = JS_UNDEFINED; break; } }
      else if (t == 's') { s = Val::own(c, string()); if (JS_IsException(s.get())) { s.ref() = JS_UNDEFINED; break; } }
      else if (t == 'c') { build(); JSValue v = value(); if (JS_IsException(v)) break; JS_DefinePropertyValueStr(c, o, "cause", v, JS_PROP_WRITABLE | JS_PROP_CONFIGURABLE); }
      else if (const char* q = strchr(kErrors, t)) name = kErrorNames[q - kErrors];
      else break;
    }
    JS_FreeValue(c, o); return none;
  }
};
v8::ValueDeserializer::ValueDeserializer(Isolate* iso, const uint8_t* s, size_t n, Delegate* d) : private_(new PrivateData{Iso::of(iso), Iso::of(iso)->ctx(), s, s + n, d}) {}
v8::ValueDeserializer::~ValueDeserializer() { delete P; }
v8::Maybe<bool> v8::ValueDeserializer::ReadHeader(Local<Context> x) {
  if (P->p < P->end && *P->p == 0xff) { P->p++; if (P->u32(&P->version) && P->version <= kVersion) return Just(true); }
  In in(x); JS_ThrowPlainError(in.js, "Unable to deserialize cloned data due to invalid or unsupported version."); in.iso->failed(in.js); return Nothing<bool>();
}
v8::MaybeLocal<v8::Value> v8::ValueDeserializer::ReadValue(Local<Context> x) {
  In in(x); P->c = in.js; JSValue v = P->value();
  if (JS_IsException(v)) { if (!in.iso->api()->HasPendingException() && !(in.iso->top && in.iso->top->HasCaught())) { JS_ThrowPlainError(in.js, "Unable to deserialize cloned data."); } in.iso->failed(in.js); return {}; }
  return make<Value>(in.iso, v);
}
void v8::ValueDeserializer::TransferArrayBuffer(uint32_t id, Local<ArrayBuffer> b) { P->transfers[id] = Val(P->c, val(b)); }
void v8::ValueDeserializer::TransferSharedArrayBuffer(uint32_t id, Local<SharedArrayBuffer> b) { P->shared[id] = Val(P->c, val(b)); }
uint32_t v8::ValueDeserializer::GetWireFormatVersion() const { return P->version; }
bool v8::ValueDeserializer::ReadUint32(uint32_t* v) { return P->u32(v); }
bool v8::ValueDeserializer::ReadUint64(uint64_t* v) { return P->varint(v); }
bool v8::ValueDeserializer::ReadDouble(double* v) { return P->f64(v); }
bool v8::ValueDeserializer::ReadRawBytes(size_t n, const void** s) { if (n > static_cast<size_t>(P->end - P->p)) return false; *s = P->p; P->p += n; return true; }
v8::MaybeLocal<v8::Object> v8::ValueDeserializer::Delegate::ReadHostObject(Isolate* i) { not_cloned(i, "Unable to deserialize cloned data."); return {}; }
v8::MaybeLocal<v8::WasmModuleObject> v8::ValueDeserializer::Delegate::GetWasmModuleFromId(Isolate* i, uint32_t) { not_cloned(i, "Unable to deserialize cloned data."); return {}; }
v8::MaybeLocal<v8::SharedArrayBuffer> v8::ValueDeserializer::Delegate::GetSharedArrayBufferFromId(Isolate* i, uint32_t) { not_cloned(i, "Unable to deserialize cloned data."); return {}; }
const v8::SharedValueConveyor* v8::ValueDeserializer::Delegate::GetSharedValueConveyor(Isolate*) { return nullptr; }
