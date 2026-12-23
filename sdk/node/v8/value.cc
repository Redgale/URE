// Values: what they are, conversions, strings, numbers, objects, containers and buffers.
#include <cmath>
#include <cstdlib>
#include "isolate.h"

using namespace ure;
namespace i = v8::internal;
#define THIS slot(this)
#define ISO Iso::current()

namespace ure {
JSClassID g_thing, g_instance, g_exotic, g_function;   // the same in every isolate, which make them in the same order
}

// ---- What a value is

bool v8::Data::IsValue() const { return !JS_IsModule(THIS) && !IsPrivate() && !(JS_GetClassID(THIS) == g_thing && thing(THIS)->kind != Kind::External); }
bool v8::Data::IsModule() const { return JS_GetClassID(THIS) == g_thing && thing(THIS)->kind == Kind::Module; }
bool v8::Data::IsPrivate() const { return JS_IsSymbol(THIS) && Iso::current()->is_private(THIS); }
bool v8::Value::FullIsUndefined() const { return JS_IsUndefined(THIS); }
bool v8::Value::FullIsNull() const { return JS_IsNull(THIS); }
bool v8::Value::FullIsTrue() const { return JS_IsBool(THIS) && JS_VALUE_GET_BOOL(THIS); }
bool v8::Value::FullIsFalse() const { return JS_IsBool(THIS) && !JS_VALUE_GET_BOOL(THIS); }
bool v8::Value::FullIsString() const { return JS_IsString(THIS); }
bool v8::Value::IsBoolean() const { return JS_IsBool(THIS); }
bool v8::Value::IsNumber() const { return JS_IsNumber(THIS); }
bool v8::Value::IsBigInt() const { return JS_IsBigInt(THIS); }
bool v8::Value::IsSymbol() const { return JS_IsSymbol(THIS); }
bool v8::Value::IsName() const { return JS_IsString(THIS) || JS_IsSymbol(THIS); }
bool v8::Value::IsObject() const { return JS_IsObject(THIS); }
static bool integral(JSValueConst v, double* d) {
  if (JS_VALUE_GET_TAG(v) == JS_TAG_INT) { *d = JS_VALUE_GET_INT(v); return true; }
  if (!JS_IsNumber(v)) return false;
  *d = JS_VALUE_GET_FLOAT64(v);
  return std::trunc(*d) == *d && !(*d == 0 && std::signbit(*d));
}
bool v8::Value::IsInt32() const { double d; return integral(THIS, &d) && d >= INT32_MIN && d <= INT32_MAX; }
bool v8::Value::IsUint32() const { double d; return integral(THIS, &d) && d >= 0 && d <= UINT32_MAX; }
bool v8::Value::IsArray() const { return JS_IsArray(THIS); }
bool v8::Value::IsFunction() const { return JS_IsFunction(cur(), THIS); }
bool v8::Value::IsDate() const { return JS_IsDate(THIS); }
bool v8::Value::IsRegExp() const { return JS_IsRegExp(THIS); }
bool v8::Value::IsPromise() const { return JS_IsPromise(THIS); }
bool v8::Value::IsProxy() const { return JS_IsProxy(THIS); }
bool v8::Value::IsMap() const { return JS_IsMap(THIS); }
bool v8::Value::IsSet() const { return JS_IsSet(THIS); }
bool v8::Value::IsWeakMap() const { return JS_IsWeakMap(THIS); }
bool v8::Value::IsWeakSet() const { return JS_IsWeakSet(THIS); }
bool v8::Value::IsExternal() const { return JS_GetClassID(THIS) == g_thing && thing(THIS)->kind == Kind::External; }
bool v8::Value::IsNativeError() const { return JS_IsError(THIS); }
#define KIND(name, kind) bool v8::Value::name() const { return ure_is(THIS, kind); }
KIND(IsArgumentsObject, URE_ARGUMENTS) KIND(IsArrayBuffer, URE_ARRAY_BUFFER) KIND(IsSharedArrayBuffer, URE_SHARED_ARRAY_BUFFER) KIND(IsTypedArray, URE_TYPED_ARRAY) KIND(IsDataView, URE_DATA_VIEW)
KIND(IsAsyncFunction, URE_ASYNC_FUNCTION) KIND(IsGeneratorFunction, URE_GENERATOR_FUNCTION) KIND(IsGeneratorObject, URE_GENERATOR) KIND(IsNumberObject, URE_NUMBER_OBJECT) KIND(IsStringObject, URE_STRING_OBJECT)
KIND(IsBooleanObject, URE_BOOLEAN_OBJECT) KIND(IsSymbolObject, URE_SYMBOL_OBJECT) KIND(IsBigIntObject, URE_BIGINT_OBJECT) KIND(IsMapIterator, URE_MAP_ITERATOR) KIND(IsSetIterator, URE_SET_ITERATOR) KIND(IsModuleNamespaceObject, URE_MODULE_NAMESPACE)
bool v8::Value::IsArrayBufferView() const { return IsTypedArray() || IsDataView(); }
#define TYPED(name, type) bool v8::Value::Is##name() const { return JS_GetTypedArrayType(THIS) == type; } \
  v8::Local<v8::name> v8::name::New(Local<ArrayBuffer> b, size_t o, size_t n) { return typed<name>(slot(*b), o, n, type); } \
  v8::Local<v8::name> v8::name::New(Local<SharedArrayBuffer> b, size_t o, size_t n) { return typed<name>(slot(*b), o, n, type); }
template <class T> static Local<T> typed(JSValueConst b, size_t o, size_t n, JSTypedArrayEnum type) {
  JSContext* c = cur(); JSValueConst a[3] = {b, JS_NewInt64(c, o), JS_NewInt64(c, n)};
  JSValue v = JS_NewTypedArray(c, 3, a, type);
  if (JS_IsException(v)) { ISO->failed(c); return {}; }
  return make<T>(c, v);
}
TYPED(Uint8ClampedArray, JS_TYPED_ARRAY_UINT8C) TYPED(Int8Array, JS_TYPED_ARRAY_INT8) TYPED(Uint8Array, JS_TYPED_ARRAY_UINT8) TYPED(Int16Array, JS_TYPED_ARRAY_INT16) TYPED(Uint16Array, JS_TYPED_ARRAY_UINT16) TYPED(Int32Array, JS_TYPED_ARRAY_INT32)
TYPED(Uint32Array, JS_TYPED_ARRAY_UINT32) TYPED(BigInt64Array, JS_TYPED_ARRAY_BIG_INT64) TYPED(BigUint64Array, JS_TYPED_ARRAY_BIG_UINT64) TYPED(Float16Array, JS_TYPED_ARRAY_FLOAT16) TYPED(Float32Array, JS_TYPED_ARRAY_FLOAT32) TYPED(Float64Array, JS_TYPED_ARRAY_FLOAT64)

// ---- Conversions

bool v8::Value::BooleanValue(Isolate* iso) const { return JS_ToBool(Iso::of(iso)->ctx(), THIS) > 0; }
v8::Local<v8::Boolean> v8::Value::ToBoolean(Isolate* iso) const { return Boolean::New(iso, BooleanValue(iso)); }
v8::Maybe<double> v8::Value::NumberValue(Local<Context> x) const { In in(x); double d; if (JS_ToFloat64(in.js, &d, THIS) < 0) { in.iso->failed(in.js); return Nothing<double>(); } return Just(d); }
v8::Maybe<int32_t> v8::Value::Int32Value(Local<Context> x) const { In in(x); int32_t d; if (JS_ToInt32(in.js, &d, THIS) < 0) { in.iso->failed(in.js); return Nothing<int32_t>(); } return Just(d); }
v8::Maybe<uint32_t> v8::Value::Uint32Value(Local<Context> x) const { In in(x); uint32_t d; if (JS_ToUint32(in.js, &d, THIS) < 0) { in.iso->failed(in.js); return Nothing<uint32_t>(); } return Just(d); }
static int64_t saturate(double d) { return std::isnan(d) ? 0 : d >= 9223372036854775808.0 ? INT64_MAX : d < -9223372036854775808.0 ? INT64_MIN : static_cast<int64_t>(d); }
v8::Maybe<int64_t> v8::Value::IntegerValue(Local<Context> x) const { double d; if (!NumberValue(x).To(&d)) return Nothing<int64_t>(); return Just(saturate(d)); }
v8::MaybeLocal<v8::Number> v8::Value::ToNumber(Local<Context> x) const { double d; if (!NumberValue(x).To(&d)) return {}; return Number::New(Isolate::GetCurrent(), d); }
v8::MaybeLocal<v8::String> v8::Value::ToString(Local<Context> x) const { In in(x); return maybe<String>(in.js, JS_ToString(in.js, THIS)); }
v8::MaybeLocal<v8::Object> v8::Value::ToObject(Local<Context> x) const { In in(x); return maybe<Object>(in.js, JS_ToObject(in.js, THIS)); }
v8::MaybeLocal<v8::String> v8::Value::ToDetailString(Local<Context> x) const {
  In in(x); JSContext* c = in.js; JSValueConst v = THIS;
  if (JS_IsSymbol(v)) { JSValue d = get(c, v, "description"); std::string s = "Symbol(" + (JS_IsUndefined(d) ? "" : text(c, d)) + ")"; JS_FreeValue(c, d); return make<String>(c, str(c, s)); }
  if (JS_IsObject(v) && !JS_IsError(v) && !JS_IsFunction(c, v)) {
    JSValue s = JS_ToString(c, v);
    if (JS_IsException(s)) JS_FreeValue(c, JS_GetException(c));
    else { std::string t = text(c, s); if (t != "[object Object]") return make<String>(c, s); JS_FreeValue(c, s); }
    return make<String>(c, str(c, "#<" + text(c, val(Local<Object>::Cast(share<Value>(in.iso, v))->GetConstructorName())) + ">"));
  }
  JSValue s = JS_ToString(c, v);
  if (JS_IsException(s)) {
    // No room for a call of toString, as when that is what the error is about.
    JS_FreeValue(c, JS_GetException(c));
    std::string t[2]; const char* names[2] = {"name", "message"};
    for (int i = 0; JS_IsError(v) && i < 2; i++) { JSValue p = get(c, v, names[i]); if (JS_IsString(p)) t[i] = text(c, p); JS_FreeValue(c, p); }
    s = str(c, t[0].empty() ? "[object]" : t[1].empty() ? t[0] : t[0] + ": " + t[1]);
  }
  return make<String>(c, s);
}
v8::Local<v8::String> v8::Value::TypeOf(Isolate* iso) {
  JSValueConst v = THIS; JSContext* c = Iso::of(iso)->ctx();
  const char* s = JS_IsUndefined(v) ? "undefined" : JS_IsBool(v) ? "boolean" : JS_IsNumber(v) ? "number" : JS_IsBigInt(v) ? "bigint" : JS_IsString(v) ? "string" : JS_IsSymbol(v) ? "symbol" : JS_IsFunction(c, v) ? "function" : "object";
  return make<String>(c, str(c, s));
}
v8::Maybe<bool> v8::Value::Equals(Local<Context> x, Local<Value> o) const { In in(x); return maybe(in.js, JS_IsEqual(in.js, THIS, val(o))); }
bool v8::Value::StrictEquals(Local<Value> o) const { return JS_IsStrictEqual(cur(), THIS, val(o)); }
bool v8::Value::SameValue(Local<Value> o) const { return JS_IsSameValue(cur(), THIS, val(o)); }
v8::Maybe<bool> v8::Value::InstanceOf(Local<Context> x, Local<Object> o) { In in(x); return maybe(in.js, JS_IsInstanceOf(in.js, THIS, val(o))); }

// ---- Numbers

static double number(JSValueConst v) { return JS_VALUE_GET_TAG(v) == JS_TAG_INT ? JS_VALUE_GET_INT(v) : JS_VALUE_GET_FLOAT64(v); }
v8::Local<v8::Number> v8::Number::New(Isolate* iso, double d) { Iso* i = Iso::of(iso); return make<Number>(i, JS_NewNumber(i->ctx(), d)); }
v8::Local<v8::Number> v8::Number::NewFromInt32(Isolate* iso, int32_t n) { return make<Number>(Iso::of(iso), JS_NewInt32(nullptr, n)); }
v8::Local<v8::Number> v8::Number::NewFromUint32(Isolate* iso, uint32_t n) { return make<Number>(Iso::of(iso), JS_NewNumber(Iso::of(iso)->ctx(), n)); }
double v8::Number::Value() const { return number(THIS); }
v8::Local<v8::Integer> v8::Integer::New(Isolate* iso, int32_t n) { return make<Integer>(Iso::of(iso), JS_NewInt32(nullptr, n)); }
v8::Local<v8::Integer> v8::Integer::NewFromUnsigned(Isolate* iso, uint32_t n) { return make<Integer>(Iso::of(iso), JS_NewNumber(Iso::of(iso)->ctx(), n)); }
int64_t v8::Integer::Value() const { return saturate(number(THIS)); }
int32_t v8::Int32::Value() const { return static_cast<int32_t>(number(THIS)); }
uint32_t v8::Uint32::Value() const { return static_cast<uint32_t>(number(THIS)); }
bool v8::Boolean::Value() const { return JS_VALUE_GET_BOOL(THIS); }
v8::Local<v8::BigInt> v8::BigInt::New(Isolate* iso, int64_t n) { return make<BigInt>(Iso::of(iso), JS_NewBigInt64(Iso::of(iso)->ctx(), n)); }
v8::Local<v8::BigInt> v8::BigInt::NewFromUnsigned(Isolate* iso, uint64_t n) { return make<BigInt>(Iso::of(iso), JS_NewBigUint64(Iso::of(iso)->ctx(), n)); }
v8::MaybeLocal<v8::BigInt> v8::BigInt::NewFromWords(Local<Context> x, int sign, int n, const uint64_t* w) { In in(x); if (n > (1 << 14)) { JS_ThrowRangeError(in.js, "Maximum BigInt size exceeded"); in.iso->failed(in.js); return {}; } return maybe<BigInt>(in.js, ure_bigint(in.js, sign, w, n)); }
uint64_t v8::BigInt::Uint64Value(bool* lossless) const { int neg; uint64_t w = 0; int n = ure_bigint_words(cur(), THIS, &neg, &w, 1); if (lossless) *lossless = n == 0 || (n == 1 && !neg); return neg ? 0 - w : w; }
int64_t v8::BigInt::Int64Value(bool* lossless) const { int neg; uint64_t w = 0; int n = ure_bigint_words(cur(), THIS, &neg, &w, 1); if (lossless) *lossless = n == 0 || (n == 1 && w <= uint64_t(INT64_MAX) + (neg ? 1 : 0)); return static_cast<int64_t>(neg ? 0 - w : w); }
int v8::BigInt::WordCount() const { int neg; return ure_bigint_words(cur(), THIS, &neg, nullptr, 0); }
void v8::BigInt::ToWordsArray(int* sign, int* count, uint64_t* w) const { int neg; int n = ure_bigint_words(cur(), THIS, &neg, w, *count); if (sign) *sign = neg; *count = n; }

// ---- Strings

static UreString chars(const void* h) { return ure_string(cur(), &slot(h)); }
static size_t length_of(const void* s, int n) { return n >= 0 ? n : strlen(static_cast<const char*>(s)); }
v8::MaybeLocal<v8::String> v8::String::NewFromUtf8(Isolate* iso, const char* s, NewStringType, int n) { size_t len = length_of(s, n); if (len > kMaxLength) return {}; return maybe<String>(Iso::of(iso)->ctx(), ure_new_utf8(Iso::of(iso)->ctx(), s, len)); }
v8::Local<v8::String> v8::String::NewFromUtf8Literal(Isolate* iso, const char* s, NewStringType, int n) { return make<String>(Iso::of(iso), JS_NewStringLen(Iso::of(iso)->ctx(), s, n)); }
v8::MaybeLocal<v8::String> v8::String::NewFromOneByte(Isolate* iso, const uint8_t* s, NewStringType, int n) { size_t len = length_of(s, n); if (len > kMaxLength) return {}; return maybe<String>(Iso::of(iso)->ctx(), ure_new_latin1(Iso::of(iso)->ctx(), s, len)); }
v8::MaybeLocal<v8::String> v8::String::NewFromTwoByte(Isolate* iso, const uint16_t* s, NewStringType, int n) {
  size_t len = 0; if (n >= 0) len = n; else while (s[len]) len++;
  if (len > kMaxLength) return {};
  JSContext* c = Iso::of(iso)->ctx(); uint16_t all = 0;
  for (size_t k = 0; k < len; k++) all |= s[k];
  if (all < 256) { std::string t(len, 0); for (size_t k = 0; k < len; k++) t[k] = static_cast<char>(s[k]); return maybe<String>(c, ure_new_latin1(c, reinterpret_cast<const uint8_t*>(t.data()), len)); }
  return maybe<String>(c, JS_NewStringUTF16(c, s, len));
}
namespace v8::internal { class ExternalString { public: static void give_back(v8::String::ExternalStringResourceBase* r) { r->Dispose(); } }; }
// Strings whose text lives with the embedder are copied; it gets its resource back at once.
v8::MaybeLocal<v8::String> v8::String::NewExternalOneByte(Isolate* iso, ExternalOneByteStringResource* r) { auto s = NewFromOneByte(iso, reinterpret_cast<const uint8_t*>(r->data()), NewStringType::kNormal, r->length()); if (!s.IsEmpty()) r->Unaccount(iso), i::ExternalString::give_back(r); return s; }
v8::MaybeLocal<v8::String> v8::String::NewExternalTwoByte(Isolate* iso, ExternalStringResource* r) { auto s = NewFromTwoByte(iso, r->data(), NewStringType::kNormal, r->length()); if (!s.IsEmpty()) r->Unaccount(iso), i::ExternalString::give_back(r); return s; }
bool v8::String::IsExternalOneByte() const { return false; }
bool v8::String::IsExternalTwoByte() const { return false; }
const v8::String::ExternalOneByteStringResource* v8::String::GetExternalOneByteStringResource() const { return nullptr; }
v8::Local<v8::String> v8::String::Concat(Isolate* iso, Local<String> a, Local<String> b) {
  JSContext* c = Iso::of(iso)->ctx(); UreString x = ure_string(c, &slot(*a)), y = ure_string(c, &slot(*b));
  if (size_t{x.len} + y.len > kMaxLength) return {};
  auto at = [](const UreString& s, uint32_t k) { return s.wide ? static_cast<const uint16_t*>(s.data)[k] : static_cast<const uint8_t*>(s.data)[k]; };
  if (!x.wide && !y.wide) { std::string t(static_cast<const char*>(x.data), x.len); t.append(static_cast<const char*>(y.data), y.len); return make<String>(c, ure_new_latin1(c, reinterpret_cast<const uint8_t*>(t.data()), t.size())); }
  std::u16string t; t.reserve(x.len + y.len);
  for (uint32_t k = 0; k < x.len; k++) t.push_back(at(x, k));
  for (uint32_t k = 0; k < y.len; k++) t.push_back(at(y, k));
  return make<String>(c, JS_NewStringUTF16(c, reinterpret_cast<const uint16_t*>(t.data()), t.size()));
}
int v8::String::Length() const { return chars(this).len; }
bool v8::String::IsOneByte() const { return !chars(this).wide; }
bool v8::String::ContainsOnlyOneByte() const { UreString s = chars(this); if (!s.wide) return true; for (uint32_t k = 0; k < s.len; k++) if (static_cast<const uint16_t*>(s.data)[k] > 255) return false; return true; }
size_t v8::String::Utf8LengthV2(Isolate*) const {
  UreString s = chars(this); size_t n = s.len;
  if (!s.wide) { auto* p = static_cast<const uint8_t*>(s.data); for (uint32_t k = 0; k < s.len; k++) n += p[k] >> 7; return n; }
  auto* p = static_cast<const uint16_t*>(s.data);
  for (uint32_t k = 0; k < s.len; k++) { if (p[k] < 0x80) continue; if (p[k] < 0x800) n++; else if ((p[k] & 0xfc00) == 0xd800 && k + 1 < s.len && (p[k + 1] & 0xfc00) == 0xdc00) { n += 2; k++; } else n += 2; }
  return n;
}
size_t v8::String::WriteUtf8V2(Isolate*, char* out, size_t capacity, int flags, size_t* processed) const {
  UreString s = chars(this); size_t n = 0, end = capacity - (flags & WriteFlags::kNullTerminate ? 1 : 0); uint32_t k = 0;
  for (; k < s.len; k++) {
    uint32_t c = s.wide ? static_cast<const uint16_t*>(s.data)[k] : static_cast<const uint8_t*>(s.data)[k];
    if (c < 0x80) { if (n + 1 > end) break; out[n++] = static_cast<char>(c); continue; }
    if (c < 0x800) { if (n + 2 > end) break; out[n++] = static_cast<char>(0xc0 | c >> 6); out[n++] = static_cast<char>(0x80 | (c & 63)); continue; }
    if ((c & 0xf800) == 0xd800) {
      uint32_t d = k + 1 < s.len ? static_cast<const uint16_t*>(s.data)[k + 1] : 0;
      if (c < 0xdc00 && (d & 0xfc00) == 0xdc00) {
        if (n + 4 > end) break;
        c = 0x10000 + ((c & 0x3ff) << 10 | (d & 0x3ff)); k++;
        out[n++] = static_cast<char>(0xf0 | c >> 18); out[n++] = static_cast<char>(0x80 | (c >> 12 & 63)); out[n++] = static_cast<char>(0x80 | (c >> 6 & 63)); out[n++] = static_cast<char>(0x80 | (c & 63));
        continue;
      }
      if (flags & WriteFlags::kReplaceInvalidUtf8) c = 0xfffd;
    }
    if (n + 3 > end) break;
    out[n++] = static_cast<char>(0xe0 | c >> 12); out[n++] = static_cast<char>(0x80 | (c >> 6 & 63)); out[n++] = static_cast<char>(0x80 | (c & 63));
  }
  if (flags & WriteFlags::kNullTerminate) out[n++] = 0;
  if (processed) *processed = k;
  return n;
}
template <class T> static void write(UreString s, uint32_t offset, uint32_t length, T* out, int flags) {
  if (s.wide ? sizeof(T) == 2 : sizeof(T) == 1) memcpy(out, static_cast<const T*>(s.data) + offset, length * sizeof(T));
  else for (uint32_t k = 0; k < length; k++) out[k] = static_cast<T>(s.wide ? static_cast<const uint16_t*>(s.data)[offset + k] : static_cast<const uint8_t*>(s.data)[offset + k]);
  if (flags & v8::String::WriteFlags::kNullTerminate) out[length] = 0;
}
void v8::String::WriteV2(Isolate*, uint32_t o, uint32_t n, uint16_t* out, int flags) const { write(chars(this), o, n, out, flags); }
void v8::String::WriteOneByteV2(Isolate*, uint32_t o, uint32_t n, uint8_t* out, int flags) const { write(chars(this), o, n, out, flags); }
v8::String::ValueView::ValueView(Isolate* iso, Local<String> s) : flat_str_(s) { UreString u = ure_string(Iso::of(iso)->ctx(), &slot(*s)); data8_ = static_cast<const uint8_t*>(u.data); length_ = u.len; is_one_byte_ = !u.wide; }
v8::String::ValueView::~ValueView() = default;
int v8::Name::GetIdentityHash() { if (JS_IsString(THIS)) chars(this); return static_cast<int>(ure_hash(ISO->rt, THIS)) | 1; }

v8::Local<v8::Symbol> v8::Symbol::New(Isolate* iso, Local<String> d) { JSContext* c = Iso::of(iso)->ctx(); return make<Symbol>(c, d.IsEmpty() ? JS_NewSymbol(c, nullptr, false) : JS_NewSymbol(c, text(c, val(d)).c_str(), false)); }
v8::Local<v8::Symbol> v8::Symbol::For(Isolate* iso, Local<String> d) { JSContext* c = Iso::of(iso)->ctx(); return make<Symbol>(c, JS_NewSymbol(c, text(c, val(d)).c_str(), true)); }
v8::Local<v8::Value> v8::Symbol::Description(Isolate* iso) const { JSContext* c = Iso::of(iso)->ctx(); return make<v8::Value>(c, get(c, THIS, "description")); }
static Local<v8::Symbol> well_known(v8::Isolate* iso, const char* name) { JSContext* c = Iso::of(iso)->ctx(); JSValue g = JS_GetGlobalObject(c), s = get(c, g, "Symbol"), v = get(c, s, name); JS_FreeValue(c, g); JS_FreeValue(c, s); return make<v8::Symbol>(c, v); }
v8::Local<v8::Symbol> v8::Symbol::GetIterator(Isolate* i) { return well_known(i, "iterator"); }
v8::Local<v8::Symbol> v8::Symbol::GetToStringTag(Isolate* i) { return well_known(i, "toStringTag"); }
v8::Local<v8::Symbol> v8::Symbol::GetDispose(Isolate* i) { return well_known(i, "dispose"); }
v8::Local<v8::Symbol> v8::Symbol::GetAsyncDispose(Isolate* i) { return well_known(i, "asyncDispose"); }
v8::Local<v8::Private> v8::Private::New(Isolate* iso, Local<String> d) { JSContext* c = Iso::of(iso)->ctx(); return make<Private>(c, JS_NewPrivateSymbol(c, d.IsEmpty() ? "" : text(c, val(d)).c_str())); }
v8::Local<v8::Private> v8::Private::ForApi(Isolate* iso, Local<String> d) {
  Iso* i = Iso::of(iso); JSContext* c = i->ctx(); std::string s = text(c, val(d)); Val& v = i->api_privates[s];
  if (v.empty()) v = Val::own(c, JS_NewPrivateSymbol(c, s.c_str()));
  return share<Private>(i, v.get());
}

// ---- Objects

v8::Local<v8::Object> v8::Object::New(Isolate* iso) { JSContext* c = Iso::of(iso)->ctx(); return make<Object>(c, JS_NewObject(c)); }
v8::Local<v8::Object> v8::Object::New(Isolate* iso, Local<v8::Value> proto, Local<Name>* names, Local<v8::Value>* values, size_t n) {
  JSContext* c = Iso::of(iso)->ctx(); JSValue o = JS_NewObjectProto(c, val(proto));
  for (size_t k = 0; k < n; k++) { Atom a(c, val(names[k])); JS_DefinePropertyValue(c, o, a, JS_DupValue(c, val(values[k])), JS_PROP_C_W_E); }
  return make<Object>(c, o);
}
// The object that has the properties for which the handlers of `o` do not answer: `o` itself if it has none.
static JSValueConst real(JSValueConst o) { Instance* n = instance(o); return n && !n->real.empty() ? n->real.get() : o; }
v8::Maybe<bool> v8::Object::Set(Local<Context> x, Local<v8::Value> k, Local<v8::Value> v) {
  In in(x); Atom a(in.js, val(k));
  if (a == JS_ATOM_NULL || ure_set(in.js, THIS, a, JS_DupValue(in.js, val(v))) < 0) { in.iso->failed(in.js); return Nothing<bool>(); }
  return Just(true);
}
v8::Maybe<bool> v8::Object::Set(Local<Context> x, uint32_t k, Local<v8::Value> v) { In in(x); if (JS_SetPropertyUint32(in.js, THIS, k, JS_DupValue(in.js, val(v))) < 0) { in.iso->failed(in.js); return Nothing<bool>(); } return Just(true); }
v8::MaybeLocal<v8::Value> v8::Object::Get(Local<Context> x, Local<v8::Value> k) { In in(x); Atom a(in.js, val(k)); return maybe<v8::Value>(in.js, a == JS_ATOM_NULL ? JS_EXCEPTION : JS_GetProperty(in.js, THIS, a)); }
v8::MaybeLocal<v8::Value> v8::Object::Get(Local<Context> x, uint32_t k) { In in(x); return maybe<v8::Value>(in.js, JS_GetPropertyUint32(in.js, THIS, k)); }
v8::Maybe<bool> v8::Object::Has(Local<Context> x, Local<v8::Value> k) { In in(x); Atom a(in.js, val(k)); return maybe(in.js, a == JS_ATOM_NULL ? -1 : JS_HasProperty(in.js, THIS, a)); }
v8::Maybe<bool> v8::Object::Has(Local<Context> x, uint32_t k) { In in(x); JSAtom a = JS_NewAtomUInt32(in.js, k); int r = JS_HasProperty(in.js, THIS, a); JS_FreeAtom(in.js, a); return maybe(in.js, r); }
v8::Maybe<bool> v8::Object::Delete(Local<Context> x, Local<v8::Value> k) { In in(x); Atom a(in.js, val(k)); return maybe(in.js, a == JS_ATOM_NULL ? -1 : JS_DeleteProperty(in.js, THIS, a, 0)); }
v8::Maybe<bool> v8::Object::Delete(Local<Context> x, uint32_t k) { In in(x); JSAtom a = JS_NewAtomUInt32(in.js, k); int r = JS_DeleteProperty(in.js, THIS, a, 0); JS_FreeAtom(in.js, a); return maybe(in.js, r); }
static Maybe<bool> define(Local<v8::Context> x, JSValueConst o, JSValueConst k, JSValueConst v, int flags) { In in(x); Atom a(in.js, k); return maybe(in.js, a == JS_ATOM_NULL ? -1 : JS_DefinePropertyValue(in.js, o, a, JS_DupValue(in.js, v), flags)); }
v8::Maybe<bool> v8::Object::CreateDataProperty(Local<Context> x, Local<Name> k, Local<v8::Value> v) { return define(x, THIS, val(k), val(v), JS_PROP_C_W_E); }
v8::Maybe<bool> v8::Object::DefineOwnProperty(Local<Context> x, Local<Name> k, Local<v8::Value> v, PropertyAttribute at) { return define(x, THIS, val(k), val(v), prop_flags(at)); }
struct v8::PropertyDescriptor::PrivateData { Local<v8::Value> value, getter, setter; int8_t enumerable = -1, configurable = -1, writable = -1; };
v8::PropertyDescriptor::PropertyDescriptor() : private_(new PrivateData) {}
v8::PropertyDescriptor::PropertyDescriptor(Local<v8::Value> v) : private_(new PrivateData) { private_->value = v; }
v8::PropertyDescriptor::PropertyDescriptor(Local<v8::Value> v, bool w) : private_(new PrivateData) { private_->value = v; private_->writable = w; }
v8::PropertyDescriptor::PropertyDescriptor(Local<v8::Value> g, Local<v8::Value> s) : private_(new PrivateData) { private_->getter = g; private_->setter = s; }
v8::PropertyDescriptor::~PropertyDescriptor() { delete private_; }
#define DESC(name, field) v8::Local<v8::Value> v8::PropertyDescriptor::name() const { return private_->field; } bool v8::PropertyDescriptor::has_##name() const { return !private_->field.IsEmpty(); }
DESC(value, value) DESC(get, getter) DESC(set, setter)
#define FLAG(name) bool v8::PropertyDescriptor::name() const { return private_->name > 0; } bool v8::PropertyDescriptor::has_##name() const { return private_->name >= 0; }
FLAG(enumerable) FLAG(configurable) FLAG(writable)
void v8::PropertyDescriptor::set_enumerable(bool v) { private_->enumerable = v; }
void v8::PropertyDescriptor::set_configurable(bool v) { private_->configurable = v; }
v8::Maybe<bool> v8::Object::DefineProperty(Local<Context> x, Local<Name> k, PropertyDescriptor& d) {
  In in(x); Atom a(in.js, val(k)); int f = 0;
  if (d.has_enumerable()) f |= JS_PROP_HAS_ENUMERABLE | (d.enumerable() ? JS_PROP_ENUMERABLE : 0);
  if (d.has_configurable()) f |= JS_PROP_HAS_CONFIGURABLE | (d.configurable() ? JS_PROP_CONFIGURABLE : 0);
  if (d.has_writable()) f |= JS_PROP_HAS_WRITABLE | (d.writable() ? JS_PROP_WRITABLE : 0);
  if (d.has_value()) f |= JS_PROP_HAS_VALUE;
  if (d.has_get()) f |= JS_PROP_HAS_GET;
  if (d.has_set()) f |= JS_PROP_HAS_SET;
  return maybe(in.js, JS_DefineProperty(in.js, THIS, a, val(d.value()), val(d.get()), val(d.set()), f));
}
v8::MaybeLocal<v8::Value> v8::Object::GetOwnPropertyDescriptor(Local<Context> x, Local<Name> k) {
  In in(x); JSContext* c = in.js; Atom a(c, val(k)); JSPropertyDescriptor d;
  int r = JS_GetOwnProperty(c, &d, THIS, a);
  if (r < 0) { in.iso->failed(c); return {}; }
  if (!r) return Undefined(in.iso->api());
  JSValue o = JS_NewObject(c);
  if (d.flags & JS_PROP_GETSET) { put(c, o, "get", d.getter); put(c, o, "set", d.setter); JS_FreeValue(c, d.value); }
  else { put(c, o, "value", d.value); put(c, o, "writable", JS_NewBool(c, d.flags & JS_PROP_WRITABLE)); JS_FreeValue(c, d.getter); JS_FreeValue(c, d.setter); }
  put(c, o, "enumerable", JS_NewBool(c, d.flags & JS_PROP_ENUMERABLE)); put(c, o, "configurable", JS_NewBool(c, d.flags & JS_PROP_CONFIGURABLE));
  return make<v8::Value>(c, o);
}
// Looks for a property on an object and those it inherits from: 1 found, 0 not, -1 thrown.
static int find(JSContext* c, JSValueConst from, JSAtom a, bool own, JSValue* value, int* flags) {
  JSValue o = JS_DupValue(c, from);
  while (JS_IsObject(o)) {
    JSPropertyDescriptor d; int r = JS_GetOwnProperty(c, &d, real(o), a);
    if (r) {
      JS_FreeValue(c, o);
      if (r < 0) return r;
      if (flags) *flags = d.flags;
      if (value) *value = d.flags & JS_PROP_GETSET ? JS_IsUndefined(d.getter) ? JS_UNDEFINED : JS_Call(c, d.getter, from, 0, nullptr) : JS_DupValue(c, d.value);
      JS_FreeValue(c, d.value); JS_FreeValue(c, d.getter); JS_FreeValue(c, d.setter);
      return value && JS_IsException(*value) ? -1 : 1;
    }
    JSValue p = own ? JS_NULL : JS_GetPrototype(c, o);
    JS_FreeValue(c, o); o = p;
  }
  return JS_IsException(o) ? -1 : 0;
}
static v8::PropertyAttribute attributes(int f) { return static_cast<v8::PropertyAttribute>((f & (JS_PROP_WRITABLE | JS_PROP_GETSET) ? 0 : v8::ReadOnly) | (f & JS_PROP_ENUMERABLE ? 0 : v8::DontEnum) | (f & JS_PROP_CONFIGURABLE ? 0 : v8::DontDelete)); }
v8::Maybe<bool> v8::Object::GetPropertyAttributes(Local<Context> x, Local<v8::Value> k, PropertyAttribute* out) {
  In in(x); Atom a(in.js, val(k)); JSPropertyDescriptor d; JSValue o = JS_DupValue(in.js, THIS); *out = None;
  while (JS_IsObject(o)) {
    int r = JS_GetOwnProperty(in.js, &d, o, a);
    if (r < 0) { JS_FreeValue(in.js, o); in.iso->failed(in.js); return Nothing<bool>(); }
    if (r) { *out = attributes(d.flags); JS_FreeValue(in.js, d.value); JS_FreeValue(in.js, d.getter); JS_FreeValue(in.js, d.setter); JS_FreeValue(in.js, o); return Just(true); }
    JSValue p = JS_GetPrototype(in.js, o); JS_FreeValue(in.js, o); o = p;
  }
  return Just(false);
}
v8::Maybe<bool> v8::Object::HasOwnProperty(Local<Context> x, Local<Name> k) { In in(x); Atom a(in.js, val(k)); return maybe(in.js, JS_GetOwnProperty(in.js, nullptr, THIS, a)); }
v8::Maybe<bool> v8::Object::HasRealNamedProperty(Local<Context> x, Local<Name> k) { In in(x); Atom a(in.js, val(k)); return maybe(in.js, find(in.js, THIS, a, true, nullptr, nullptr)); }
v8::MaybeLocal<v8::Value> v8::Object::GetRealNamedProperty(Local<Context> x, Local<Name> k) { In in(x); Atom a(in.js, val(k)); JSValue v; int r = find(in.js, THIS, a, false, &v, nullptr); if (r < 0) in.iso->failed(in.js); if (r <= 0) return {}; return make<v8::Value>(in.iso, v); }
v8::Maybe<v8::PropertyAttribute> v8::Object::GetRealNamedPropertyAttributes(Local<Context> x, Local<Name> k) { In in(x); Atom a(in.js, val(k)); int f; int r = find(in.js, THIS, a, false, nullptr, &f); if (r < 0) in.iso->failed(in.js); return r <= 0 ? Nothing<PropertyAttribute>() : Just(attributes(f)); }
v8::Maybe<bool> v8::Object::HasPrivate(Local<Context> x, Local<Private> k) { JSContext* c = js(x); Atom a(c, slot(*k)); JSValue v = ure_private_get(c, THIS, a); JS_FreeValue(c, v); return Just(!JS_IsUninitialized(v)); }
v8::Maybe<bool> v8::Object::SetPrivate(Local<Context> x, Local<Private> k, Local<v8::Value> v) { JSContext* c = js(x); Atom a(c, slot(*k)); return maybe(c, ure_private_set(c, THIS, a, val(v))); }
v8::Maybe<bool> v8::Object::DeletePrivate(Local<Context> x, Local<Private> k) { JSContext* c = js(x); Atom a(c, slot(*k)); return maybe(c, ure_private_delete(c, THIS, a)); }
v8::MaybeLocal<v8::Value> v8::Object::GetPrivate(Local<Context> x, Local<Private> k) { JSContext* c = js(x); Atom a(c, slot(*k)); JSValue v = ure_private_get(c, THIS, a); return make<v8::Value>(c, JS_IsUninitialized(v) ? JS_UNDEFINED : v); }

v8::MaybeLocal<v8::Array> v8::Object::GetPropertyNames(Local<Context> x, KeyCollectionMode mode, PropertyFilter filter, IndexFilter index, KeyConversionMode conversion) {
  In in(x); JSContext* c = in.js; JSValue out = JS_NewArray(c), o = JS_DupValue(c, THIS); uint32_t n = 0;
  std::unordered_map<JSAtom, bool> seen; std::vector<JSAtom> held;
  auto done = [&](bool ok) -> MaybeLocal<Array> { for (JSAtom a : held) JS_FreeAtom(c, a); JS_FreeValue(c, o); if (ok) return make<Array>(c, out); JS_FreeValue(c, out); in.iso->failed(c); return {}; };
  int mask = (filter & SKIP_STRINGS ? 0 : JS_GPN_STRING_MASK) | (filter & SKIP_SYMBOLS ? 0 : JS_GPN_SYMBOL_MASK);
  while (JS_IsObject(o)) {
    JSPropertyEnum* names; uint32_t count;
    if (JS_GetOwnPropertyNames(c, &names, &count, o, mask | JS_GPN_SET_ENUM) < 0) return done(false);
    for (uint32_t k = 0; k < count; k++) {
      JSAtom a = names[k].atom;
      if (mode == KeyCollectionMode::kIncludePrototypes) { if (seen.count(a)) continue; seen[a] = true; held.push_back(JS_DupAtom(c, a)); }
      if ((filter & ONLY_ENUMERABLE) && !names[k].is_enumerable) continue;
      if (filter & (ONLY_WRITABLE | ONLY_CONFIGURABLE)) {
        JSPropertyDescriptor d; if (JS_GetOwnProperty(c, &d, o, a) <= 0) continue;
        JS_FreeValue(c, d.value); JS_FreeValue(c, d.getter); JS_FreeValue(c, d.setter);
        if ((filter & ONLY_WRITABLE && !(d.flags & (JS_PROP_WRITABLE | JS_PROP_GETSET))) || (filter & ONLY_CONFIGURABLE && !(d.flags & JS_PROP_CONFIGURABLE))) continue;
      }
      JSValue v = JS_AtomToValue(c, a); uint32_t ix = 0; bool is_index = false;
      if (JS_IsString(v)) { UreString s = ure_string(c, &v); if (!s.wide && s.len && s.len < 11) { auto* p = static_cast<const char*>(s.data); is_index = s.len == 1 || p[0] != '0'; uint64_t t = 0; for (uint32_t q = 0; q < s.len; q++) { if (p[q] < '0' || p[q] > '9') { is_index = false; break; } t = t * 10 + p[q] - '0'; } if (t >= UINT32_MAX) is_index = false; ix = static_cast<uint32_t>(t); } }
      else if (JS_IsNumber(v)) { is_index = true; JS_ToUint32(c, &ix, v); }
      if (is_index && index == IndexFilter::kSkipIndices) { JS_FreeValue(c, v); continue; }
      if (is_index && conversion == KeyConversionMode::kKeepNumbers) { JS_FreeValue(c, v); v = JS_NewUint32(c, ix); }
      else if (JS_IsNumber(v) && conversion == KeyConversionMode::kConvertToString) { JSValue s = JS_ToString(c, v); JS_FreeValue(c, v); v = s; }
      JS_SetPropertyUint32(c, out, n++, v);
    }
    JS_FreePropertyEnum(c, names, count);
    JSValue p = mode == KeyCollectionMode::kOwnOnly ? JS_NULL : JS_GetPrototype(c, o);
    JS_FreeValue(c, o); o = p;
  }
  return JS_IsException(o) ? done(false) : done(true);
}
v8::MaybeLocal<v8::Array> v8::Object::GetOwnPropertyNames(Local<Context> x) { return GetPropertyNames(x, KeyCollectionMode::kOwnOnly, static_cast<PropertyFilter>(ONLY_ENUMERABLE | SKIP_SYMBOLS), IndexFilter::kIncludeIndices); }
v8::Local<v8::Value> v8::Object::GetPrototypeV2() { JSContext* c = cur(); JSValue p = JS_GetPrototype(c, THIS); if (JS_IsException(p)) { JS_FreeValue(c, JS_GetException(c)); p = JS_NULL; } return make<v8::Value>(c, p); }
v8::Maybe<bool> v8::Object::SetPrototypeV2(Local<Context> x, Local<v8::Value> p) { In in(x); return maybe(in.js, JS_SetPrototype(in.js, THIS, val(p))); }
v8::Maybe<bool> v8::Object::SetIntegrityLevel(Local<Context> x, IntegrityLevel l) { In in(x); return maybe(in.js, l == IntegrityLevel::kFrozen ? JS_FreezeObject(in.js, THIS) : JS_SealObject(in.js, THIS)); }
v8::Local<v8::String> v8::Object::GetConstructorName() {
  JSContext* c = cur(); std::string s;
  if (Instance* n = instance(THIS); n && !n->made_by.empty()) if (auto name = made_by_name(n); !name.empty()) return make<String>(c, str(c, name));
  if (JSValue n = ure_class_name(c, THIS); JS_IsString(n)) { Local<String> l = make<String>(c, n); if (JSValue o = JS_GetPrototype(c, THIS); JS_IsNull(o)) return l; else JS_FreeValue(c, o); }
  JSValue o = JS_IsProxy(THIS) ? JS_NULL : JS_GetPrototype(c, THIS), kept = JS_GetException(c);
  if (JS_IsObject(o)) {
    JSValue k = get(c, THIS, "constructor");
    if (JS_IsObject(k)) { JSValue n = get(c, k, "name"); if (JS_IsString(n)) s = text(c, n); JS_FreeValue(c, n); }
    JS_FreeValue(c, k);
  }
  JS_FreeValue(c, o);
  if (JS_HasException(c)) JS_FreeValue(c, JS_GetException(c));
  if (!JS_IsUninitialized(kept)) JS_Throw(c, kept);
  return make<String>(c, str(c, s.empty() ? "Object" : s));
}
bool v8::Object::IsConstructor() const { return JS_IsConstructor(cur(), THIS); }
v8::MaybeLocal<v8::Array> v8::Object::PreviewEntries(bool* pairs) { JSContext* c = cur(); JSValue v = ure_entries(c, THIS, pairs); if (JS_IsUndefined(v)) return {}; return make<Array>(c, v); }
v8::MaybeLocal<v8::Context> v8::Object::GetCreationContext() {
  Iso* i = ISO; Ctx* x = nullptr;
  if (Instance* n = instance(THIS)) x = n->ctx;
  else if (JSContext* c = ure_realm(nullptr, THIS)) x = ctx_of(c);
  if (!x) x = i->entered.empty() ? i->all.empty() ? i->first : i->all.front() : i->entered.back();
  return i->local(x);
}
v8::Local<v8::Context> v8::Object::GetCreationContextChecked() { return GetCreationContext().ToLocalChecked(); }
// Both are null once it was revoked.
static JSValue or_null(JSContext* c, JSValue v) { if (!JS_IsException(v)) return v; JS_FreeValue(c, JS_GetException(c)); return JS_NULL; }
v8::Local<v8::Value> v8::Proxy::GetTarget() { JSContext* c = cur(); return make<v8::Value>(c, or_null(c, JS_GetProxyTarget(c, THIS))); }
v8::Local<v8::Value> v8::Proxy::GetHandler() { JSContext* c = cur(); return make<v8::Value>(c, or_null(c, JS_GetProxyHandler(c, THIS))); }

int v8::Object::InternalFieldCount() const { Instance* n = instance(THIS); return n ? static_cast<int>(n->fields.size()) : 0; }
static Field* field(const void* o, int k) { Instance* n = instance(slot(o)); return n && size_t(k) < n->fields.size() ? &n->fields[k] : nullptr; }
v8::Local<v8::Data> v8::Object::SlowGetInternalField(int k) { Field* f = field(this, k); return share<Data>(ISO, f ? f->value.get() : JS_UNDEFINED); }
void v8::Object::SetInternalField(int k, Local<Data> v) { if (Field* f = field(this, k)) { f->value = Val(cur(), slot(*v)); f->pointer = nullptr; } }
void* v8::Object::SlowGetAlignedPointerFromInternalField(int k, EmbedderDataTypeTag) { Field* f = field(this, k); return f ? f->pointer : nullptr; }
void* v8::Object::SlowGetAlignedPointerFromInternalField(Isolate*, int k, EmbedderDataTypeTag) { Field* f = field(this, k); return f ? f->pointer : nullptr; }
void v8::Object::SetAlignedPointerInInternalField(int k, void* p, EmbedderDataTypeTag) { if (Field* f = field(this, k)) f->pointer = p; }
void v8::Object::Wrap(Isolate*, Address o, CppHeapPointerTag, void* p) { if (Instance* n = instance(unpack(o))) n->wrapped = p; }
void* v8::Object::Unwrap(Isolate*, Address o, CppHeapPointerTagRange) { Instance* n = instance(unpack(o)); return n ? n->wrapped : nullptr; }

// ---- Arrays, maps, sets, dates, expressions, JSON

v8::Local<v8::Array> v8::Array::New(Isolate* iso, int n) { JSContext* c = Iso::of(iso)->ctx(); JSValue a = JS_NewArray(c); if (n > 0) JS_SetLength(c, a, n); return make<Array>(c, a); }
v8::Local<v8::Array> v8::Array::New(Isolate* iso, Local<v8::Value>* v, size_t n) { JSContext* c = Iso::of(iso)->ctx(); JSValue a = JS_NewArray(c); for (size_t k = 0; k < n; k++) JS_SetPropertyUint32(c, a, k, JS_DupValue(c, val(v[k]))); return make<Array>(c, a); }
v8::MaybeLocal<v8::Array> v8::Array::New(Local<Context> x, size_t n, std::function<MaybeLocal<v8::Value>()> next) {
  In in(x); Val a = Val::own(in.js, JS_NewArray(in.js));
  for (size_t k = 0; k < n; k++) { HandleScope scope(in.iso->api()); Local<v8::Value> v; if (!next().ToLocal(&v)) return {}; JS_SetPropertyUint32(in.js, a.get(), k, JS_DupValue(in.js, val(v))); }
  return share<Array>(in.iso, a.get());
}
uint32_t v8::Array::Length() const { int64_t n = 0; JS_GetLength(cur(), THIS, &n); return static_cast<uint32_t>(n); }
v8::Maybe<void> v8::Array::Iterate(Local<Context> x, IterationCallback f, void* data) {
  In in(x);
  for (uint32_t k = 0; k < Length(); k++) {
    HandleScope scope(in.iso->api()); Local<v8::Value> v;
    if (!Get(x, k).ToLocal(&v)) return Nothing<void>();
    auto r = f(k, v, data);
    if (r == CallbackResult::kException) return Nothing<void>();
    if (r == CallbackResult::kBreak) break;
  }
  return JustVoid();
}
v8::Local<v8::Map> v8::Map::New(Isolate* iso) { Ctx* x = ctx_of(Iso::of(iso)->ctx()); return make<Map>(x->js, JS_CallConstructor(x->js, x->map.get(), 0, nullptr)); }
v8::Local<v8::Set> v8::Set::New(Isolate* iso) { Ctx* x = ctx_of(Iso::of(iso)->ctx()); return make<Set>(x->js, JS_CallConstructor(x->js, x->set.get(), 0, nullptr)); }
v8::MaybeLocal<v8::Map> v8::Map::Set(Local<Context> x, Local<v8::Value> k, Local<v8::Value> v) { In in(x); JSValueConst a[2] = {val(k), val(v)}; return maybe<Map>(in.js, JS_Call(in.js, as<Ctx>(x)->map_set.get(), THIS, 2, a)); }
v8::MaybeLocal<v8::Set> v8::Set::Add(Local<Context> x, Local<v8::Value> k) { In in(x); JSValueConst a = val(k); return maybe<Set>(in.js, JS_Call(in.js, as<Ctx>(x)->set_add.get(), THIS, 1, &a)); }
v8::MaybeLocal<v8::Value> v8::Date::New(Local<Context> x, double t) { In in(x); return maybe<v8::Value>(in.js, JS_NewDate(in.js, t)); }
double v8::Date::ValueOf() const { JSContext* c = cur(); double d = 0; JSValue v = JS_Call(c, ctx_of(c)->date_value.get(), THIS, 0, nullptr); JS_ToFloat64(c, &d, v); JS_FreeValue(c, v); return d; }
v8::MaybeLocal<v8::RegExp> v8::RegExp::New(Local<Context> x, Local<String> p, Flags f) {
  In in(x); std::string s;
  for (auto [bit, ch] : {std::pair{kHasIndices, 'd'}, {kGlobal, 'g'}, {kIgnoreCase, 'i'}, {kMultiline, 'm'}, {kDotAll, 's'}, {kUnicode, 'u'}, {kUnicodeSets, 'v'}, {kSticky, 'y'}}) if (f & bit) s += ch;
  JSValue flags = str(in.js, s); JSValueConst a[2] = {val(p), flags}; JSValue r = JS_CallConstructor(in.js, as<Ctx>(x)->regexp.get(), 2, a); JS_FreeValue(in.js, flags);
  return maybe<RegExp>(in.js, r);
}
v8::MaybeLocal<v8::Object> v8::RegExp::Exec(Local<Context> x, Local<String> s) { In in(x); JSValueConst a = val(s); return maybe<Object>(in.js, JS_Call(in.js, as<Ctx>(x)->regexp_exec.get(), THIS, 1, &a)); }
v8::MaybeLocal<v8::String> v8::JSON::Stringify(Local<Context> x, Local<v8::Value> v, Local<String> gap) { In in(x); return maybe<String>(in.js, JS_JSONStringify(in.js, val(v), JS_UNDEFINED, val(gap))); }

v8::Local<v8::External> v8::External::New(Isolate* iso, void* p, ExternalPointerTypeTag) { return make<External>(Iso::of(iso), new Pointer(p)); }
void* v8::External::Value(ExternalPointerTypeTag) const { return self<Pointer>(this)->p; }
int v8::FixedArray::Length() const { return static_cast<int>(self<Items>(this)->v.size()); }
v8::Local<v8::Data> v8::FixedArray::Get(int k) const { return share<Data>(ISO, self<Items>(this)->v[k].get()); }
v8::Local<v8::PrimitiveArray> v8::PrimitiveArray::New(Isolate* iso, int n) { auto* a = new Items; a->v.resize(n); return make<PrimitiveArray>(Iso::of(iso), a); }
void v8::PrimitiveArray::Set(Isolate* iso, int k, Local<Primitive> v) { self<Items>(this)->v[k] = Val(Iso::of(iso)->ctx(), val(v)); }

// ---- Promises

v8::MaybeLocal<v8::Promise::Resolver> v8::Promise::Resolver::New(Local<Context> x) { In in(x); return maybe<Resolver>(in.js, ure_new_promise(in.js)); }
v8::Local<v8::Promise> v8::Promise::Resolver::GetPromise() { return share<Promise>(ISO, THIS); }
v8::Maybe<bool> v8::Promise::Resolver::Resolve(Local<Context> x, Local<v8::Value> v) { In in(x); return maybe(in.js, ure_settle(in.js, THIS, val(v), false) < 0 ? -1 : 1); }
v8::Maybe<bool> v8::Promise::Resolver::Reject(Local<Context> x, Local<v8::Value> v) { In in(x); return maybe(in.js, ure_settle(in.js, THIS, val(v), true) < 0 ? -1 : 1); }
v8::Promise::PromiseState v8::Promise::State() { switch (JS_PromiseState(cur(), THIS)) { case JS_PROMISE_FULFILLED: return kFulfilled; case JS_PROMISE_REJECTED: return kRejected; default: return kPending; } }
v8::Local<v8::Value> v8::Promise::Result() { JSContext* c = cur(); return make<v8::Value>(c, JS_PromiseResult(c, THIS)); }
v8::MaybeLocal<v8::Promise> v8::Promise::Then(Local<Context> x, Local<Function> a, Local<Function> b) { In in(x); return maybe<Promise>(in.js, JS_PromiseThen(in.js, THIS, val(a), val(b))); }
void v8::Promise::MarkAsHandled() { JS_PromiseMarkAsHandled(cur(), THIS); }
void v8::Promise::MarkAsSilent() {}

// ---- Buffers. A backing store and the buffers on it share the memory; the last one frees it.

namespace {
struct Store { void* data; size_t len, max; v8::BackingStore::DeleterCallback deleter; void* deleter_data; bool shared, resizable; };
using StorePtr = std::shared_ptr<v8::BackingStore>;
Store* store(const v8::BackingStore* s) { return reinterpret_cast<Store*>(const_cast<v8::BackingStore*>(s)); }
void free_data(void* p, size_t, void*) { free(p); }
std::unique_ptr<v8::BackingStore> new_store(Store s) { return std::unique_ptr<v8::BackingStore>(reinterpret_cast<v8::BackingStore*>(new Store(s))); }
void* store_realloc(JSRuntime*, void* opaque, void* p, size_t n) {
  auto* s = static_cast<StorePtr*>(opaque);
  if (!n) { delete s; return nullptr; }
  if (s->use_count() > 1 || store(s->get())->deleter != free_data) return nullptr;
  Store* t = store(s->get()); t->data = realloc(p, n); t->len = n; return t->data;
}
JSValue buffer_on(JSContext* c, StorePtr s) {
  Store* t = store(s.get());
  static uint8_t nothing[16];
  return JS_NewArrayBuffer(c, t->data ? static_cast<uint8_t*>(t->data) : nothing, t->len, 0, store_realloc, new StorePtr(std::move(s)), t->shared);
}
StorePtr store_of(JSValueConst v) {
  UreBuffer b; ure_buffer(v, &b);
  if (b.realloc == store_realloc) return *static_cast<StorePtr*>(b.opaque);
  if (b.detached) return StorePtr(new_store({nullptr, 0, 0, free_data, nullptr, b.shared, false}));
  StorePtr s(new_store({b.data, b.len, b.max, free_data, nullptr, b.shared, b.resizable}));
  ure_buffer_own(v, store_realloc, new StorePtr(s));
  return s;
}
class Malloc : public v8::ArrayBuffer::Allocator {
  void* Allocate(size_t n) override { return calloc(1, n ? n : 1); }
  void* AllocateUninitialized(size_t n) override { return malloc(n ? n : 1); }
  void Free(void* p, size_t) override { free(p); }
};
JSValue new_buffer(JSContext* c, size_t n, bool zero, bool shared) {
  if (n > INT32_MAX) return JS_ThrowRangeError(c, "Array buffer allocation failed");
  void* p = zero ? calloc(1, n ? n : 1) : malloc(n ? n : 1);
  if (!p) return JS_ThrowRangeError(c, "Array buffer allocation failed");
  return buffer_on(c, new_store({p, n, n, free_data, nullptr, shared, false}));
}
}
v8::BackingStore::~BackingStore() { Store* s = reinterpret_cast<Store*>(this); if (s->deleter && s->data) s->deleter(s->data, s->len, s->deleter_data); }
void* v8::BackingStore::Data() const { return store(this)->data; }
size_t v8::BackingStore::ByteLength() const { return store(this)->len; }
size_t v8::BackingStore::MaxByteLength() const { return store(this)->max; }
bool v8::BackingStore::IsResizableByUserJavaScript() const { return store(this)->resizable; }
v8::ArrayBuffer::Allocator* v8::ArrayBuffer::Allocator::NewDefaultAllocator() { return new Malloc; }
std::unique_ptr<v8::BackingStore> v8::ArrayBuffer::NewBackingStore(Isolate*, size_t n, BackingStoreInitializationMode m, BackingStoreOnFailureMode f) {
  void* p = m == BackingStoreInitializationMode::kZeroInitialized ? calloc(1, n ? n : 1) : malloc(n ? n : 1);
  if (!p) { if (f == BackingStoreOnFailureMode::kReturnNull) return nullptr; if (auto* o = ISO->oom) o("v8::ArrayBuffer::NewBackingStore", {}); abort(); }
  return new_store({p, n, n, free_data, nullptr, false, false});
}
std::unique_ptr<v8::BackingStore> v8::ArrayBuffer::NewBackingStore(void* p, size_t n, BackingStore::DeleterCallback d, void* data) { return new_store({p, n, n, d, data, false, false}); }
std::unique_ptr<v8::BackingStore> v8::SharedArrayBuffer::NewBackingStore(void* p, size_t n, BackingStore::DeleterCallback d, void* data) { return new_store({p, n, n, d, data, true, false}); }
v8::Local<v8::ArrayBuffer> v8::ArrayBuffer::New(Isolate* iso, size_t n, BackingStoreInitializationMode m) { JSContext* c = Iso::of(iso)->ctx(); return make<ArrayBuffer>(c, new_buffer(c, n, m == BackingStoreInitializationMode::kZeroInitialized, false)); }
v8::Local<v8::ArrayBuffer> v8::ArrayBuffer::New(Isolate* iso, std::shared_ptr<BackingStore> s) { JSContext* c = Iso::of(iso)->ctx(); return make<ArrayBuffer>(c, buffer_on(c, std::move(s))); }
v8::Local<v8::SharedArrayBuffer> v8::SharedArrayBuffer::New(Isolate* iso, size_t n, BackingStoreInitializationMode) { JSContext* c = Iso::of(iso)->ctx(); return make<SharedArrayBuffer>(c, new_buffer(c, n, true, true)); }
v8::MaybeLocal<v8::SharedArrayBuffer> v8::SharedArrayBuffer::MaybeNew(Isolate* iso, size_t n, BackingStoreInitializationMode) { JSContext* c = Iso::of(iso)->ctx(); return maybe<SharedArrayBuffer>(c, new_buffer(c, n, true, true)); }
v8::Local<v8::SharedArrayBuffer> v8::SharedArrayBuffer::New(Isolate* iso, std::shared_ptr<BackingStore> s) { JSContext* c = Iso::of(iso)->ctx(); return make<SharedArrayBuffer>(c, buffer_on(c, std::move(s))); }
static UreBuffer buffer(const void* h) { UreBuffer b{}; ure_buffer(slot(h), &b); return b; }
static size_t copy_out(const void* h, size_t from, size_t n) { size_t len = buffer(h).len; return from >= len ? 0 : std::min(n, len - from); }
#define BUFFER(T) \
  size_t v8::T::ByteLength() const { return buffer(this).len; } \
  void* v8::T::Data() const { return buffer(this).data; } \
  std::shared_ptr<v8::BackingStore> v8::T::GetBackingStore() { return store_of(THIS); } \
  size_t v8::T::CopyArrayBufferBytes(size_t from, size_t n, Local<T> to, size_t at) const { UreBuffer d = buffer(*to); n = at >= d.len || d.immutable ? 0 : std::min(copy_out(this, from, n), d.len - at); if (n) memmove(d.data + at, buffer(this).data + from, n); return n; }
BUFFER(ArrayBuffer) BUFFER(SharedArrayBuffer)
bool v8::ArrayBuffer::IsDetachable() const { UreBuffer b = buffer(this); return !b.immutable && !(b.realloc == store_realloc && store(static_cast<StorePtr*>(b.opaque)->get())->deleter == wasm_memory_gone); }
bool v8::ArrayBuffer::IsImmutable() const { return buffer(this).immutable; }
bool v8::ArrayBuffer::WasDetached() const { return buffer(this).detached; }
// The key itself is not kept: Node sets one so that nothing can detach the buffer, and never detaches with it.
v8::Maybe<bool> v8::ArrayBuffer::Detach(Local<v8::Value>) {
  if (buffer(this).key) { JS_ThrowTypeError(cur(), "Provided key doesn't match [[ArrayBufferDetachKey]]"); return Nothing<bool>(); }
  JS_DetachArrayBuffer(cur(), THIS); return Just(true);
}
void v8::ArrayBuffer::SetDetachKey(Local<v8::Value> k) { ure_buffer_key(THIS, !k.IsEmpty() && !k->IsUndefined()); }
static UreView view(const void* h) { UreView v{}; ure_view(slot(h), &v); return v; }
v8::Local<v8::ArrayBuffer> v8::ArrayBufferView::Buffer() { return share<ArrayBuffer>(ISO, view(this).buffer); }
size_t v8::ArrayBufferView::ByteOffset() { return view(this).offset; }
size_t v8::ArrayBufferView::ByteLength() { return view(this).len; }
size_t v8::ArrayBufferView::CopyContents(void* to, size_t n) { UreView v = view(this); n = std::min(n, v.len); if (n) memcpy(to, v.data, n); return n; }
bool v8::ArrayBufferView::HasBuffer() const { return true; }
size_t v8::TypedArray::Length() { return view(this).count; }
static JSValue data_view(JSValueConst b, size_t o, size_t n) {
  JSContext* c = cur(); JSValue g = JS_GetGlobalObject(c), k = get(c, g, "DataView"); JSValueConst a[3] = {b, JS_NewInt64(c, o), JS_NewInt64(c, n)};
  JSValue v = JS_CallConstructor(c, k, 3, a); JS_FreeValue(c, g); JS_FreeValue(c, k); return v;
}
v8::Local<v8::DataView> v8::DataView::New(Local<ArrayBuffer> b, size_t o, size_t n) { return make<DataView>(ISO, data_view(val(b), o, n)); }
v8::Local<v8::DataView> v8::DataView::New(Local<SharedArrayBuffer> b, size_t o, size_t n) { return make<DataView>(ISO, data_view(val(b), o, n)); }
