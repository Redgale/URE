// The parts of V8's interface that this engine has no counterpart for. What a program can ask for fails with an error that says so.
#include <signal.h>
#include "isolate.h"
#include "v8-fast-api-calls.h"
#include "v8-locker.h"
#include "v8-profiler.h"
#include "v8-snapshot.h"
#include "v8-unwinder.h"
#include "v8-wasm-trap-handler-posix.h"
#include "v8-wasm.h"

namespace v8 { struct CalleeSavedRegisters {}; }
using namespace v8;
static void refuse(Isolate* i, const char* what) { i->ThrowException(Exception::Error(String::NewFromUtf8(i, (std::string(what) + " are not available in this build of Node.js").c_str()).ToLocalChecked())); }
[[noreturn]] static void fatal(const char* what) { fprintf(stderr, "node: %s are not available in this build of Node.js\n", what); exit(1); }

// Direct calls from compiled code: there is none, so the descriptions are only kept.
CFunction::CFunction(const void* a, const CFunctionInfo* t) : address_(a), type_info_(t) {}
CFunctionInfo::CFunctionInfo(const CTypeInfo& r, unsigned int n, const CTypeInfo* a, Int64Representation i) : return_info_(r), repr_(i), arg_count_(n), arg_info_(a) {}

// Start-up snapshots
MaybeLocal<Context> Context::FromSnapshot(Isolate*, size_t, DeserializeInternalFieldsCallback, ExtensionConfiguration*, MaybeLocal<Value>, MicrotaskQueue*, DeserializeContextDataCallback, DeserializeAPIWrapperCallback) { return {}; }
internal::ValueHelper::InternalRepresentationType Context::GetDataFromSnapshotOnce(size_t) { return internal::ValueHelper::kEmpty; }
internal::ValueHelper::InternalRepresentationType Isolate::GetDataFromSnapshotOnce(size_t) { return internal::ValueHelper::kEmpty; }
bool StartupData::CanBeRehashed() const { return false; }
SnapshotCreator::SnapshotCreator(Isolate*, const Isolate::CreateParams&) { fatal("start-up snapshots"); }
SnapshotCreator::~SnapshotCreator() = default;
Isolate* SnapshotCreator::GetIsolate() { fatal("start-up snapshots"); }
void SnapshotCreator::SetDefaultContext(Local<Context>, SerializeInternalFieldsCallback, SerializeContextDataCallback, SerializeAPIWrapperCallback) { fatal("start-up snapshots"); }
size_t SnapshotCreator::AddContext(Local<Context>, SerializeInternalFieldsCallback, SerializeContextDataCallback, SerializeAPIWrapperCallback) { fatal("start-up snapshots"); }
size_t SnapshotCreator::AddData(Local<Context>, internal::Address) { fatal("start-up snapshots"); }
size_t SnapshotCreator::AddData(internal::Address) { fatal("start-up snapshots"); }
StartupData SnapshotCreator::CreateBlob(FunctionCodeHandling) { fatal("start-up snapshots"); }

// Profilers
CpuProfilingOptions::CpuProfilingOptions(CpuProfilingMode m, unsigned n, int us, MaybeLocal<Context>, CpuProfileSource s) : mode_(m), max_samples_(n), sampling_interval_us_(us), profile_source_(s) {}
static char profiler;
CpuProfiler* CpuProfiler::New(Isolate*, CpuProfilingNamingMode, CpuProfilingLoggingMode) { return reinterpret_cast<CpuProfiler*>(&profiler); }
void CpuProfiler::Dispose() {}
CpuProfilingResult CpuProfiler::Start(CpuProfilingOptions, std::unique_ptr<DiscardedSamplesDelegate>) { return {0, CpuProfilingStatus::kErrorTooManyProfilers}; }
CpuProfile* CpuProfiler::Stop(ProfilerId) { return nullptr; }
void CpuProfiler::UseDetailedSourcePositionsForProfiling(Isolate*) {}
void CpuProfile::Delete() {}
void CpuProfile::Serialize(OutputStream* s, SerializationFormat) const { s->EndOfStream(); }
HeapProfiler* Isolate::GetHeapProfiler() { return reinterpret_cast<HeapProfiler*>(&profiler); }
const HeapSnapshot* HeapProfiler::TakeHeapSnapshot(const HeapSnapshotOptions&) { refuse(Isolate::GetCurrent(), "Heap snapshots"); return reinterpret_cast<HeapSnapshot*>(&profiler); }
void HeapSnapshot::Delete() {}
void HeapSnapshot::Serialize(OutputStream* s, SerializationFormat) const { s->EndOfStream(); }
void HeapProfiler::StartTrackingHeapObjects(bool) {}
bool HeapProfiler::StartSamplingHeapProfiler(uint64_t, int, SamplingFlags) { return false; }
void HeapProfiler::StopSamplingHeapProfiler() {}
AllocationProfile* HeapProfiler::GetAllocationProfile() { return nullptr; }
void HeapProfiler::AddBuildEmbedderGraphCallback(BuildEmbedderGraphCallback, void*) {}
void HeapProfiler::RemoveBuildEmbedderGraphCallback(BuildEmbedderGraphCallback, void*) {}
void HeapProfiler::QueryObjects(Local<Context>, QueryObjectPredicate*, std::vector<Global<Object>>*) { refuse(Isolate::GetCurrent(), "Queries for objects"); }
RegisterState::RegisterState() : pc(nullptr), sp(nullptr), fp(nullptr), lr(nullptr) {}
RegisterState::~RegisterState() = default;
void Isolate::GetStackSample(const RegisterState&, void**, size_t, SampleInfo* s) { s->frames_count = 0; s->vm_state = StateTag::OTHER; }

// vm.measureMemory: what the engine uses in all, as it does not count by context
namespace {
struct Measure final : MeasureMemoryDelegate {
  Measure(Isolate* i, Local<Context> c, Local<Promise::Resolver> r, MeasureMemoryMode m) : iso(i), context(i, c), resolver(i, r), mode(m) {}
  bool ShouldMeasure(Local<Context>) override { return true; }
  void MeasurementComplete(Result m) override {
    HandleScope scope(iso); Local<Context> c = context.Get(iso); Context::Scope in(c);
    auto key = [&](const char* s) { return String::NewFromUtf8(iso, s).ToLocalChecked(); };
    double n = static_cast<double>(m.unattributed_size_in_bytes);
    auto range = [&](double low) { Local<Value> r[] = {Number::New(iso, low), Number::New(iso, n)}; Local<Object> o = Object::New(iso); o->Set(c, key("jsMemoryEstimate"), Number::New(iso, n)).Check(); o->Set(c, key("jsMemoryRange"), Array::New(iso, r, 2)).Check(); return o; };
    Local<Object> all = Object::New(iso); all->Set(c, key("total"), range(n)).Check();
    if (mode == MeasureMemoryMode::kDetailed) { all->Set(c, key("current"), range(0)).Check(); all->Set(c, key("other"), Array::New(iso)).Check(); }
    resolver.Get(iso)->Resolve(c, all).Check();
  }
  Isolate* iso; Global<Context> context; Global<Promise::Resolver> resolver; MeasureMemoryMode mode;
};
}
std::unique_ptr<MeasureMemoryDelegate> MeasureMemoryDelegate::Default(Isolate* i, Local<Context> c, Local<Promise::Resolver> r, MeasureMemoryMode m) { return std::make_unique<Measure>(i, c, r, m); }
bool Isolate::MeasureMemory(std::unique_ptr<MeasureMemoryDelegate> d, MeasureMemoryExecution) { HeapStatistics h; GetHeapStatistics(&h); d->MeasurementComplete({{}, {}, h.used_heap_size(), 0, 0}); return true; }

// One group of isolates; an isolate is used by the thread that made it, so there is nothing to lock.
IsolateGroup::IsolateGroup(internal::IsolateGroup*&& g) : isolate_group_(g) {}
IsolateGroup::IsolateGroup(IsolateGroup&&) = default;
IsolateGroup::IsolateGroup(const IsolateGroup&) = default;
IsolateGroup& IsolateGroup::operator=(IsolateGroup&&) = default;
IsolateGroup& IsolateGroup::operator=(const IsolateGroup&) = default;
IsolateGroup::~IsolateGroup() = default;
IsolateGroup IsolateGroup::GetDefault() { return IsolateGroup(nullptr); }
IsolateGroup IsolateGroup::Create() { return IsolateGroup(nullptr); }
bool IsolateGroup::CanCreateNewGroups() { return false; }
void Locker::Initialize(Isolate* i) { has_lock_ = false; top_level_ = true; isolate_ = reinterpret_cast<internal::Isolate*>(i); }
Locker::~Locker() = default;

std::string SourceLocation::ToString() const { return loc_.line() ? std::string(loc_.function_name()) + "@" + loc_.file_name() + ":" + std::to_string(loc_.line()) : std::string(); }

// WebAssembly inside programs
bool v8::TryHandleWebAssemblyTrapPosix(int, siginfo_t*, void*) { return false; }
CompiledWasmModule::CompiledWasmModule(std::shared_ptr<internal::wasm::NativeModule> m, std::string s) : native_module_(std::move(m)), source_url_(std::move(s)) {}
Local<ArrayBuffer> WasmMemoryObject::Buffer() { return {}; }
CompiledWasmModule WasmModuleObject::GetCompiledModule() { return CompiledWasmModule(nullptr, {}); }
MaybeLocal<WasmModuleObject> WasmModuleObject::FromCompiledModule(Isolate* i, const CompiledWasmModule&) { refuse(i, "WebAssembly modules"); return {}; }
std::shared_ptr<WasmStreaming> WasmStreaming::Unpack(Isolate*, Local<Value>) { return nullptr; }
void WasmStreaming::OnBytesReceived(const uint8_t*, size_t) {}
void WasmStreaming::Finish(const ModuleCachingCallback&) {}
void WasmStreaming::Abort(MaybeLocal<Value>) {}
void WasmStreaming::SetUrl(const char*, size_t) {}

// Abseil comes with V8 and isn't here; Node only turns off a check of its locks.
namespace absl { inline namespace lts_20260817 { enum class OnDeadlockCycle; void SetMutexDeadlockDetectionMode(OnDeadlockCycle) {} } }
