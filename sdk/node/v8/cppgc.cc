// The C++ collector, as far as Node needs it: every object belongs to a JavaScript object that carries it (v8::Object::Wrap) and goes with it.
// Weak references to one are cleared before it is destroyed. The JavaScript values it holds are found by the engine's cycle collector.
#include <vector>
#include "isolate.h"
#include "cppgc/allocation.h"
#include "cppgc/heap-statistics.h"
#include "cppgc/liveness-broker.h"
#include "cppgc/persistent.h"
#include "cppgc/platform.h"
#include "v8-cppgc.h"
#include "v8-traced-handle.h"

namespace {
struct Info { cppgc::TraceCallback trace; cppgc::internal::FinalizationCallback finalize; };
std::vector<Info> infos{{}};
std::mutex infos_lock;
struct alignas(16) Head { uint16_t info; uint16_t pad[5]; uint16_t bits; uint16_t pad2; };   // bits: 4 bytes before the object, where the headers look
static_assert(sizeof(Head) == 16);
Head* head(const void* p) { return static_cast<Head*>(const_cast<void*>(p)) - 1; }
const void* dying;
}
namespace cppgc::internal {
class VisitorFactory { public: static Visitor::Key key() { return {}; } };
class LivenessBrokerFactory { public: static LivenessBroker make() { return {}; } };
class FatalOutOfMemoryHandler {};
class HeapBase {};
static GCInfoIndex add(std::atomic<GCInfoIndex>& at, TraceCallback t, FinalizationCallback f) { std::lock_guard l(infos_lock); if (GCInfoIndex k = at.load()) return k; infos.push_back({t, f}); at = static_cast<GCInfoIndex>(infos.size() - 1); return at; }
GCInfoIndex EnsureGCInfoIndexTrait::EnsureGCInfoIndex(std::atomic<GCInfoIndex>& i, TraceCallback t, FinalizationCallback f, NameCallback) { return add(i, t, f); }
GCInfoIndex EnsureGCInfoIndexTrait::EnsureGCInfoIndex(std::atomic<GCInfoIndex>& i, TraceCallback t, FinalizationCallback f) { return add(i, t, f); }
GCInfoIndex EnsureGCInfoIndexTrait::EnsureGCInfoIndex(std::atomic<GCInfoIndex>& i, TraceCallback t, NameCallback) { return add(i, t, nullptr); }
GCInfoIndex EnsureGCInfoIndexTrait::EnsureGCInfoIndex(std::atomic<GCInfoIndex>& i, TraceCallback t) { return add(i, t, nullptr); }
void* MakeGarbageCollectedTraitInternal::Allocate(AllocationHandle&, size_t n, GCInfoIndex i) { auto* h = static_cast<Head*>(calloc(1, sizeof(Head) + n)); h->info = i; return h + 1; }
TraceDescriptor TraceTraitFromInnerAddressImpl::GetTraceDescriptor(const void* p) { return {p, infos[head(p)->info].trace}; }
[[noreturn]] void FatalImpl(const char* m, SourceLocation) { fprintf(stderr, "FATAL ERROR: %s\n", m); abort(); }

static thread_local FatalOutOfMemoryHandler oom;
static thread_local HeapBase base;
static thread_local PersistentRegion weak(base, oom);
PersistentRegion& WeakPersistentPolicy::GetPersistentRegion(const void*) { return weak; }
bool PersistentRegion::IsCreationThread() { return true; }
PersistentRegionBase::PersistentRegionBase(const FatalOutOfMemoryHandler& h) : oom_handler_(h) {}
PersistentRegionBase::~PersistentRegionBase() = default;
PersistentNode* PersistentRegionBase::RefillFreeListAndAllocateNode(void* owner, TraceRootCallback t) {
  nodes_.push_back(std::make_unique<PersistentNodeSlots>());
  for (auto& n : *nodes_.back()) { n.InitializeAsFreeNode(free_list_head_); free_list_head_ = &n; }
  return TryAllocateNodeFromFreeList(owner, t);
}
void PersistentRegionBase::Iterate(RootVisitor& v) { for (auto& s : nodes_) for (auto& n : *s) if (n.IsUsed()) n.Trace(v); }
class Clear final : public RootVisitor {
 public:
  Clear() : RootVisitor(VisitorFactory::key()) {}
  void VisitWeakRoot(const void* self, TraceDescriptor, WeakCallback f, const void* root, SourceLocation) override { if (self == dying) f(LivenessBrokerFactory::make(), root); }
};
static void clear_weak() { Clear c; weak.Iterate(c); }
}  // namespace cppgc::internal
bool cppgc::LivenessBroker::IsHeapObjectAliveImpl(const void* p) const { return p != dying; }
void cppgc::InitializeProcess(PageAllocator*, size_t) {}
void cppgc::ShutdownProcess() {}

namespace v8::internal {
class CppHeap final : public v8::CppHeap { public: CppHeap() = default; std::vector<void*> gone; };
class BasicTracedReferenceExtractor { public: static Address* slot(const TracedReferenceBase& r) { return r.slot(); } };
}
std::unique_ptr<v8::CppHeap> v8::CppHeap::Create(Platform*, const CppHeapCreateParams&) { return std::make_unique<internal::CppHeap>(); }
cppgc::AllocationHandle& v8::CppHeap::GetAllocationHandle() { return *reinterpret_cast<cppgc::AllocationHandle*>(this); }
cppgc::HeapStatistics v8::CppHeap::CollectStatistics(cppgc::HeapStatistics::DetailLevel l) { cppgc::HeapStatistics s{}; s.detail_level = l; return s; }

namespace {
class Trace final : public v8::JSVisitor {
 public:
  explicit Trace(std::function<void(ure::GlobalNode*)> f) : JSVisitor(cppgc::internal::VisitorFactory::key()), f_(std::move(f)) {}
  void Visit(const v8::TracedReferenceBase& r) override { f_(reinterpret_cast<ure::GlobalNode*>(v8::internal::BasicTracedReferenceExtractor::slot(r))); }
 private:
  std::function<void(ure::GlobalNode*)> f_;
};
void trace(void* o, std::function<void(ure::GlobalNode*)> f) { Trace t(std::move(f)); infos[head(o)->info].trace(&t, o); }
}
void ure::trace_wrapped(void* o, JSRuntime* rt, JS_MarkFunc* f) { trace(o, [&](GlobalNode* n) { if (!n->dead) JS_MarkValue(rt, unpack(n->value), f); }); }
void ure::wrapped_gone(Iso* i, void* o) {   // the engine is freeing the carrier: let go of values now, destroy the object when C++ may run
  trace(o, [&](GlobalNode* n) { if (n->dead) return; n->dead = true; JSValue v = unpack(n->value); n->value = pack(JS_UNDEFINED); JS_FreeValueRT(i->rt, v); });
  static_cast<v8::internal::CppHeap*>(i->cpp_heap)->gone.push_back(o);
}
void ure::collect_cpp(Iso* i) {
  auto* h = static_cast<v8::internal::CppHeap*>(i->cpp_heap); if (!h) return;
  while (!h->gone.empty()) { void* o = h->gone.back(); h->gone.pop_back(); dying = o; cppgc::internal::clear_weak(); dying = nullptr; if (auto* f = infos[head(o)->info].finalize) f(o); free(head(o)); }
}
