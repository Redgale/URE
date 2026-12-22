// URE: V8's engine is not here, and neither is what it uses of Abseil. Node asks it for this only.
#pragma once
namespace absl { enum class OnDeadlockCycle { kIgnore, kReport, kAbort }; inline void SetMutexDeadlockDetectionMode(OnDeadlockCycle) {} }
