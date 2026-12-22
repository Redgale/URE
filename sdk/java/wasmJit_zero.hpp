// Part of URE's OpenJDK, added to HotSpot by URE. Like HotSpot, under the GNU General Public License, version 2 only.
#ifndef CPU_ZERO_WASMJIT_ZERO_HPP
#define CPU_ZERO_WASMJIT_ZERO_HPP

#include "interpreter/zero/bytecodeInterpreter.hpp"
#include "memory/allocation.hpp"

// A compiler for methods that run often: it writes WebAssembly, which the browser turns into machine code.
//
// Compiled code works on the frame of Zero's interpreter. Locals are always written to the frame as well, and before anything
// that can stop, throw or collect garbage, so is the expression stack. So whatever looks at frames finds what it knows, and
// compiled code can give up at any bytecode: it returns, and the interpreter goes on from there. That is how it handles
// everything rare: exceptions, whatever is not resolved yet, and returning with locks held.
class WasmJitCode : public CHeapObj<mtCode> {
 public:
  int _bci;               // where it begins: 0, or the start of a loop
  int _place;             // in the program's function table, or 0 if this cannot be compiled
  int _unresolved;        // how often it gave up at something that is resolved by now
  int _versions;
  WasmJitCode* _next;
};

class WasmJit : AllStatic {
 public:
  enum { finished = 0, resume = 1, unresolved = 2, overflow = 3 };
  // Runs compiled code from this bytecode, making it first if there is none. True if the method has returned; else the
  // interpreter has to go on, and the frame says where.
  static bool run(interpreterState istate, int bci, JavaThread* thread);
  // The same at the start of a synchronized method, which it locks first.
  static bool enter(interpreterState istate, JavaThread* thread);
  // Other methods are called with their arguments on top of the stack, where the result goes, and make their frames themselves.
  // Their place in the table is Method::jit_place. This compiles one if it can.
  static bool prepare(Method* method, JavaThread* thread);
  static void call(Method* method, JavaThread* thread);
  static void finish(int status, JavaThread* thread);
  static void release(Method* method);
  static void classes_unloaded();
};

#endif // CPU_ZERO_WASMJIT_ZERO_HPP
