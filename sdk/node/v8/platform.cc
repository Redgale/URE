// What Node takes from V8's default platform: trace events (node --trace-events-enabled) and jobs.
#include <time.h>
#include <unistd.h>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstring>
#include <mutex>
#include <ostream>
#include <thread>
#include <unordered_set>
#include "libplatform/libplatform.h"
#include "libplatform/v8-tracing.h"

namespace v8::base { class Mutex : public std::mutex {}; }
namespace {
enum { kBool = 1, kUint, kInt, kDouble, kPointer, kString, kCopyString, kConvertable };   // types of arguments, and flags, as in trace_event_common.h
enum { kCopy = 1 << 0, kHasId = 1 << 1, kFlowIn = 1 << 8, kFlowOut = 1 << 9 };
int64_t now(clockid_t c) { timespec t; clock_gettime(c, &t); return int64_t{t.tv_sec} * 1000000 + t.tv_nsec / 1000; }
int thread() { static std::atomic<int> next{getpid()}; static thread_local int id = next++; return id; }

// Categories are never forgotten: the addresses of their flags stay in the code that asks.
constexpr size_t kMax = 200;
const char* names[kMax] = {"tracing categories exhausted", "__metadata"};
unsigned char flags[kMax];
std::atomic<size_t> used{2};
}  // namespace

namespace v8::platform::tracing {
void TraceObject::Initialize(char phase, const uint8_t* enabled, const char* name, const char* scope, uint64_t id, uint64_t bind_id, int n, const char** arg_names, const uint8_t* types, const uint64_t* values, std::unique_ptr<ConvertableToTraceFormat>* convertables, unsigned int f, int64_t ts, int64_t tts) {
  pid_ = getpid(); tid_ = thread(); phase_ = phase; category_enabled_flag_ = enabled; name_ = name; scope_ = scope; id_ = id; bind_id_ = bind_id; flags_ = f; ts_ = ts; tts_ = tts; duration_ = cpu_duration_ = 0;
  num_args_ = n > kTraceMaxNumArgs ? kTraceMaxNumArgs : n;
  std::vector<const char**> copied;
  if (f & kCopy) { copied.push_back(&name_); copied.push_back(&scope_); }
  for (int k = 0; k < num_args_; k++) {
    arg_names_[k] = arg_names[k]; arg_types_[k] = types[k]; arg_values_[k].as_uint = 0; arg_convertables_[k].reset();
    if (types[k] == kConvertable) arg_convertables_[k] = std::move(convertables[k]); else arg_values_[k].as_uint = values[k];
    if (f & kCopy) copied.push_back(&arg_names_[k]);
    if (types[k] == kCopyString) copied.push_back(&arg_values_[k].as_string);
  }
  size_t size = 0; for (auto p : copied) if (*p) size += strlen(*p) + 1;
  delete[] parameter_copy_storage_; parameter_copy_storage_ = size ? new char[size] : nullptr;
  char* at = parameter_copy_storage_; for (auto p : copied) if (*p) { size_t l = strlen(*p) + 1; memcpy(at, *p, l); *p = at; at += l; }
}
TraceObject::~TraceObject() { delete[] parameter_copy_storage_; }
void TraceObject::UpdateDuration(int64_t ts, int64_t tts) { duration_ = ts - ts_; cpu_duration_ = tts - tts_; }

TraceBufferChunk::TraceBufferChunk(uint32_t seq) : seq_(seq) {}
void TraceBufferChunk::Reset(uint32_t seq) { next_free_ = 0; seq_ = seq; }
TraceObject* TraceBufferChunk::AddTraceEvent(size_t* index) { *index = next_free_++; return &chunk_[*index]; }

void TraceConfig::AddIncludedCategory(const char* c) { included_categories_.emplace_back(c); }
bool TraceConfig::IsCategoryGroupEnabled(const char* group) const {
  for (std::string g = group; !g.empty();) { size_t e = g.find(','); std::string one = g.substr(0, e); for (auto& c : included_categories_) if (c == one) return true; g = e == std::string::npos ? "" : g.substr(e + 1); }
  return false;
}

namespace {
class Json final : public TraceWriter {
 public:
  Json(std::ostream& s, const std::string& tag) : s_(s) { s_ << "{\"" << tag << "\":["; }
  ~Json() override { s_ << "]}"; }
  void Flush() override {}
  void AppendTraceEvent(TraceObject* e) override {
    if (comma_) s_ << ",";
    comma_ = true;
    s_ << "{\"pid\":" << e->pid() << ",\"tid\":" << e->tid() << ",\"ts\":" << e->ts() << ",\"tts\":" << e->tts() << ",\"ph\":\"" << e->phase() << "\",\"cat\":\"" << TracingController::GetCategoryGroupName(e->category_enabled_flag()) << "\",\"name\":\"" << e->name() << "\",\"dur\":" << e->duration() << ",\"tdur\":" << e->cpu_duration();
    if (e->flags() & (kFlowIn | kFlowOut)) { s_ << ",\"bind_id\":\"" << hex(e->bind_id()) << "\""; if (e->flags() & kFlowIn) s_ << ",\"flow_in\":true"; if (e->flags() & kFlowOut) s_ << ",\"flow_out\":true"; }
    if (e->flags() & kHasId) { if (e->scope()) s_ << ",\"scope\":\"" << e->scope() << "\""; s_ << ",\"id\":\"" << hex(e->id()) << "\""; }
    s_ << ",\"args\":{";
    for (int k = 0; k < e->num_args(); k++) { if (k) s_ << ","; s_ << "\"" << e->arg_names()[k] << "\":"; value(e, k); }
    s_ << "}}";
  }
 private:
  static std::string hex(uint64_t v) { char b[24]; snprintf(b, sizeof b, "0x%llx", static_cast<unsigned long long>(v)); return b; }
  void text(const char* p) {
    if (!p) { s_ << "\"nullptr\""; return; }
    s_ << '"';
    for (; *p; p++) { unsigned char c = *p; if (c == '"' || c == '\\') s_ << '\\' << *p; else if (c == '\n') s_ << "\\n"; else if (c == '\t') s_ << "\\t"; else if (c == '\r') s_ << "\\r"; else if (c < 32) { char b[8]; snprintf(b, sizeof b, "\\u%04x", c); s_ << b; } else s_ << *p; }
    s_ << '"';
  }
  void value(TraceObject* e, int k) {
    auto v = e->arg_values()[k];
    switch (e->arg_types()[k]) {
      case kBool: s_ << (v.as_uint ? "true" : "false"); break;
      case kUint: s_ << v.as_uint; break;
      case kInt: s_ << v.as_int; break;
      case kDouble: if (std::isfinite(v.as_double)) { char b[40]; snprintf(b, sizeof b, "%.17g", v.as_double); s_ << b; } else s_ << (std::isnan(v.as_double) ? "\"NaN\"" : v.as_double < 0 ? "\"-Infinity\"" : "\"Infinity\""); break;
      case kPointer: s_ << '"' << hex(v.as_uint) << '"'; break;
      case kConvertable: { std::string o; e->arg_convertables()[k]->AppendAsTraceFormat(&o); s_ << o; break; }
      default: text(v.as_string);
    }
  }
  std::ostream& s_; bool comma_ = false;
};
}
TraceWriter* TraceWriter::CreateJSONTraceWriter(std::ostream& s) { return new Json(s, "traceEvents"); }
TraceWriter* TraceWriter::CreateJSONTraceWriter(std::ostream& s, const std::string& tag) { return new Json(s, tag); }

TracingController::TracingController() : mutex_(new base::Mutex) {}
TracingController::~TracingController() { StopTracing(); }
void TracingController::Initialize(TraceBuffer* b) { trace_buffer_.reset(b); }
int64_t TracingController::CurrentTimestampMicroseconds() { return now(CLOCK_MONOTONIC); }
int64_t TracingController::CurrentCpuTimestampMicroseconds() { return now(CLOCK_THREAD_CPUTIME_ID); }
uint64_t TracingController::AddTraceEvent(char phase, const uint8_t* e, const char* name, const char* scope, uint64_t id, uint64_t bind, int32_t n, const char** an, const uint8_t* at, const uint64_t* av, std::unique_ptr<ConvertableToTraceFormat>* ac, unsigned int f) { return AddTraceEventWithTimestamp(phase, e, name, scope, id, bind, n, an, at, av, ac, f, CurrentTimestampMicroseconds()); }
uint64_t TracingController::AddTraceEventWithTimestamp(char phase, const uint8_t* e, const char* name, const char* scope, uint64_t id, uint64_t bind, int32_t n, const char** an, const uint8_t* at, const uint64_t* av, std::unique_ptr<ConvertableToTraceFormat>* ac, unsigned int f, int64_t ts) {
  uint64_t handle = 0; if (!recording_) return 0;
  int64_t tts = CurrentCpuTimestampMicroseconds();
  if (TraceObject* o = trace_buffer_->AddTraceEvent(&handle)) { std::lock_guard l(*mutex_); o->Initialize(phase, e, name, scope, id, bind, n, an, at, av, ac, f, ts, tts); }
  return handle;
}
void TracingController::UpdateTraceEventDuration(const uint8_t*, const char*, uint64_t h) { if (TraceObject* o = trace_buffer_->GetEventByHandle(h)) o->UpdateDuration(CurrentTimestampMicroseconds(), CurrentCpuTimestampMicroseconds()); }
const char* TracingController::GetCategoryGroupName(const uint8_t* f) { return names[f - flags]; }
const uint8_t* TracingController::GetCategoryGroupEnabled(const char* group) {
  auto find = [&]() -> uint8_t* { for (size_t k = 0; k < used; k++) if (!strcmp(names[k], group)) return &flags[k]; return nullptr; };
  if (auto* f = find()) return f;
  std::lock_guard l(*mutex_);
  if (auto* f = find()) return f;
  if (used == kMax) return &flags[0];
  size_t k = used; names[k] = strdup(group); UpdateCategoryGroupEnabledFlag(k); used = k + 1;
  return &flags[k];
}
void TracingController::UpdateCategoryGroupEnabledFlag(size_t k) { __atomic_store_n(&flags[k], recording_ && (k == 1 || (k && trace_config_->IsCategoryGroupEnabled(names[k]))) ? ENABLED_FOR_RECORDING : 0, __ATOMIC_RELAXED); }
void TracingController::UpdateCategoryGroupEnabledFlags() { for (size_t k = 0; k < used; k++) UpdateCategoryGroupEnabledFlag(k); }
void TracingController::StartTracing(TraceConfig* c) {
  trace_config_.reset(c); std::unordered_set<v8::TracingController::TraceStateObserver*> all;
  { std::lock_guard l(*mutex_); recording_ = true; UpdateCategoryGroupEnabledFlags(); all = observers_; }
  for (auto* o : all) o->OnTraceEnabled();
}
void TracingController::StopTracing() {
  bool on = true; if (!recording_.compare_exchange_strong(on, false)) return;
  std::unordered_set<v8::TracingController::TraceStateObserver*> all;
  { std::lock_guard l(*mutex_); UpdateCategoryGroupEnabledFlags(); all = observers_; }
  for (auto* o : all) o->OnTraceDisabled();
  if (trace_buffer_) trace_buffer_->Flush();
}
void TracingController::AddTraceStateObserver(v8::TracingController::TraceStateObserver* o) { { std::lock_guard l(*mutex_); observers_.insert(o); if (!recording_) return; } o->OnTraceEnabled(); }
void TracingController::RemoveTraceStateObserver(v8::TracingController::TraceStateObserver* o) { std::lock_guard l(*mutex_); observers_.erase(o); }
}  // namespace v8::platform::tracing

namespace {
class Job final : public v8::JobHandle, v8::JobDelegate {   // runs on the thread that waits for it
 public:
  explicit Job(std::unique_ptr<v8::JobTask> t) : task_(std::move(t)) {}
  void NotifyConcurrencyIncrease() override {}
  void Join() override { while (task_ && task_->GetMaxConcurrency(0) > 0) task_->Run(this); task_.reset(); }
  void Cancel() override { task_.reset(); }
  void CancelAndDetach() override { task_.reset(); }
  bool IsActive() override { return task_ && task_->GetMaxConcurrency(0) > 0; }
  bool IsValid() override { return task_ != nullptr; }
  bool ShouldYield() override { return false; }
  uint8_t GetTaskId() override { return 0; }
  bool IsJoiningThread() const override { return true; }
 private:
  std::unique_ptr<v8::JobTask> task_;
};
}
std::unique_ptr<v8::JobHandle> v8::platform::NewDefaultJobHandle(Platform*, TaskPriority, std::unique_ptr<JobTask> t, size_t) { return std::make_unique<Job>(std::move(t)); }
double v8::Platform::SystemClockTimeMillis() { return now(CLOCK_REALTIME) / 1000.0; }
