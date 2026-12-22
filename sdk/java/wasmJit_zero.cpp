// Part of URE's OpenJDK, added to HotSpot by URE. Like HotSpot, under the GNU General Public License, version 2 only.
// Methods that run often become WebAssembly. See the header for how it fits into Zero.
#include "classfile/vmSymbols.hpp"
#include "gc/shared/barrierSet.hpp"
#include "gc/shared/cardTable.hpp"
#include "gc/shared/cardTableBarrierSet.hpp"
#include "gc/shared/threadLocalAllocBuffer.inline.hpp"
#include "interpreter/bytecode.inline.hpp"
#include "interpreter/bytecodeStream.hpp"
#include "interpreter/interpreter.hpp"
#include "interpreter/interpreterRuntime.hpp"
#include "interpreter/zero/bytecodeInterpreter.inline.hpp"
#include "memory/resourceArea.hpp"
#include "oops/constantPool.inline.hpp"
#include "oops/cpCache.inline.hpp"
#include "oops/instanceKlass.inline.hpp"
#include "oops/method.inline.hpp"
#include "oops/objArrayKlass.hpp"
#include "oops/objArrayOop.inline.hpp"
#include "oops/oop.inline.hpp"
#include "oops/resolvedFieldEntry.hpp"
#include "oops/resolvedIndyEntry.hpp"
#include "oops/resolvedMethodEntry.hpp"
#include "runtime/frame.inline.hpp"
#include "runtime/interfaceSupport.inline.hpp"
#include "runtime/javaThread.inline.hpp"
#include "runtime/safepointMechanism.inline.hpp"
#include "runtime/sharedRuntime.hpp"
#include "runtime/signature.hpp"
#include "stack_zero.inline.hpp"
#include "utilities/copy.hpp"
#include "utilities/growableArray.hpp"
#include "wasmJit_zero.hpp"

#ifdef __wasm__
extern "C" {
  // Puts the function `f` of a module into the program's table and returns its place, or -1.
  int ure_code_make(const void* at, size_t n) __attribute__((import_module("ure_v0"), import_name("ffi_code")));
  void ure_code_release(int place) __attribute__((import_module("ure_v0"), import_name("ffi_release")));
  int ure_thread_wake(const volatile void* at, int n) __attribute__((import_module("ure_v0"), import_name("thread_wake")));
  void ure_thread_yield(void) __attribute__((import_module("ure_v0"), import_name("thread_yield")));
}

// ---- What compiled code calls. The frame is as the interpreter has it before the bytecode. ----

// Calls a method whose arguments are on the frame's expression stack; its result takes their place. True if it threw.
static int jit_invoke(interpreterState istate, JavaThread* thread, Method* callee) {
  ZeroStack* stack = thread->zero_stack();
  stack->set_sp(istate->stack() + 1);
  if (callee->jit_place() != 0) WasmJit::call(callee, thread);
  else {
    thread->reset_last_Java_frame();
    Interpreter::invoke_method(callee, callee->from_interpreted_entry(), thread);
  }
  stack->set_sp(istate->stack_limit() + 1);
  return thread->has_pending_exception();
}
// A compiled method that was called did not get to its end: the interpreter runs the rest.
static int jit_finish(interpreterState istate, JavaThread* thread, int status) {
  if (status != WasmJit::overflow) WasmJit::finish(status, thread);
  return thread->has_pending_exception();
}
static int jit_overflow(interpreterState istate, JavaThread* thread) { thread->reset_last_Java_frame(); ZeroStack::handle_overflow(thread); return WasmJit::overflow; }
// Between the rounds of a loop: lets others have their turn, and the VM do what it needs a safepoint for.
JRT_ENTRY(void, jit_at_safepoint(JavaThread* current)) {} JRT_END
static int jit_poll(interpreterState istate, JavaThread* thread) {
  if (ure_thread_wake(nullptr, 0)) ure_thread_yield();
  if (SafepointMechanism::should_process(thread)) {
    thread->set_last_Java_frame();
    jit_at_safepoint(thread);
    thread->reset_last_Java_frame();
    thread->set_last_Java_frame();
  }
  return thread->has_pending_exception();
}
static oopDesc* result_of(JavaThread* thread) {
  thread->set_last_Java_frame();
  if (thread->has_pending_exception()) return nullptr;
  oop r = thread->vm_result_oop();
  thread->set_vm_result_oop(nullptr);
  return cast_from_oop<oopDesc*>(r);
}
static oopDesc* jit_new(interpreterState istate, JavaThread* thread, int index) {
  thread->set_last_Java_frame();
  InterpreterRuntime::_new(thread, istate->method()->constants(), index);
  return result_of(thread);
}
static oopDesc* array_now(JavaThread* thread, Klass* k, int length) {
  if (length < 0 || length > 4096 || !UseTLAB) return nullptr;
  ArrayKlass* ak = ArrayKlass::cast(k);
  int lh = k->layout_helper(), header = Klass::layout_helper_header_size(lh);
  size_t words = align_object_size((header + ((size_t)length << Klass::layout_helper_log2_element_size(lh)) + HeapWordSize - 1) >> LogHeapWordSize);
  HeapWord* at = thread->tlab().allocate(words);
  if (at == nullptr) return nullptr;
  memset((void*)at, 0, words * HeapWordSize);
  oopDesc::set_mark(at, markWord::prototype());
  arrayOopDesc::set_length(at, length);
  oopDesc::release_set_klass(at, ak);
  return (oopDesc*)at;
}
static oopDesc* jit_newarray(interpreterState istate, JavaThread* thread, int type, int length) {
  oopDesc* a = array_now(thread, Universe::typeArrayKlass((BasicType)type), length);
  if (a != nullptr) return a;
  thread->set_last_Java_frame();
  InterpreterRuntime::newarray(thread, (BasicType)type, length);
  return result_of(thread);
}
static oopDesc* jit_anewarray(interpreterState istate, JavaThread* thread, int index, int length) {
  ConstantPool* cp = istate->method()->constants();
  if (!cp->tag_at(index).is_unresolved_klass()) {
    Klass* k = cp->resolved_klass_at(index)->array_klass_or_null();
    oopDesc* a = k == nullptr ? nullptr : array_now(thread, k, length);
    if (a != nullptr) return a;
  }
  thread->set_last_Java_frame();
  InterpreterRuntime::anewarray(thread, cp, index, length);
  return result_of(thread);
}
static int jit_subtype(Klass* a, Klass* b) { return a->is_subtype_of(b); }
// What an interface call found last. These live as long as the VM, and forget everything when classes are unloaded.
struct Seen { Klass* klass; Method* method; Seen* next; };
static Seen* all_seen = nullptr;
void WasmJit::classes_unloaded() { for (Seen* s = all_seen; s != nullptr; s = s->next) { s->klass = nullptr; s->method = nullptr; } }
// The method that an interface call reaches, or null where the interpreter has to say what is wrong. `seen` remembers the last class.
static Method* jit_interface(ResolvedMethodEntry* entry, Klass* k, Seen* seen) {
  Method* wanted = entry->method();
  if (!k->is_instance_klass() || !k->is_subtype_of(entry->interface_klass())) return nullptr;
  InstanceKlass* ik = InstanceKlass::cast(k);
  InstanceKlass* holder = wanted->method_holder();
  itableOffsetEntry* e = (itableOffsetEntry*)ik->start_of_itable();
  for (int i = 0; i < ik->itable_length() && e->interface_klass() != nullptr; i++, e++) if (e->interface_klass() == holder) {
    Method* m = e->first_method_entry(ik)[wanted->itable_index()].method();
    if (m != nullptr) { seen->klass = k; seen->method = m; }
    return m;
  }
  return nullptr;
}
// 0: locked. Anything else: the interpreter does it again, or throws what is pending.
static int jit_monitorenter(interpreterState istate, JavaThread* thread, oopDesc* o) {
  BasicObjectLock* limit = istate->monitor_base();
  BasicObjectLock* at = (BasicObjectLock*)istate->stack_base();
  BasicObjectLock* free = nullptr;
  for (; at != limit; at++) { if (at->obj() == nullptr) free = at; else if (at->obj() == cast_to_oop(o)) break; }
  if (free == nullptr || LockingMode == LM_LEGACY) return 1;
  free->set_obj(cast_to_oop(o));
  thread->set_last_Java_frame();
  InterpreterRuntime::monitorenter(thread, free);
  thread->set_last_Java_frame();
  return thread->has_pending_exception();
}
static int jit_monitorexit(interpreterState istate, JavaThread* thread, oopDesc* o) {
  BasicObjectLock* limit = istate->monitor_base();
  if (LockingMode == LM_LEGACY) return 1;
  for (BasicObjectLock* at = (BasicObjectLock*)istate->stack_base(); at != limit; at++) if (at->obj() == cast_to_oop(o)) { InterpreterRuntime::monitorexit(at); return 0; }
  return 1;
}

// ---- The compiler ----

enum : u1 { I32 = 0x7f, I64 = 0x7e, F32 = 0x7d, F64 = 0x7c };
// Types of the functions above, by their places in each module's type section.
enum Sig { SIG_II, SIG_III, SIG_IIII, SIG_FF, SIG_DD, SIG_COUNT };

class WasmCompiler : public StackObj {
  // What a slot of a local or of the expression stack holds: I, J, F, D, R (a reference), H (the second half of J or D), or X (nothing usable).
  struct Value { char type; enum Kind : u1 { slot, constant, local, frame } kind; jlong v; };
  struct Block : public ResourceObj {
    int start, end, first_type; GrowableArray<int> next; GrowableArray<char>* locals; GrowableArray<char>* stack;
    int order, idom, forward; bool merge, loop, queued, reached, fan; GrowableArray<int> children;
  };
  struct Label { int block; };

  methodHandle _m;
  ConstantPool* _cp;
  ConstantPoolCache* _cache;
  JavaThread* _thread;
  const int _entry;
  const char* _why;                      // it cannot be compiled
  int _max_locals, _max_stack;
  GrowableArray<Block*> _blocks;         // by where they start
  GrowableArray<int> _block_at;          // bytecode to block, or -1
  GrowableArray<int> _order;             // blocks in reverse postorder
  GrowableArray<Label> _labels;          // what encloses the code being written
  GrowableArray<u1> _code;
  GrowableArray<char> _wasm_locals;
  GrowableArray<int> _names;             // the WebAssembly local of each slot and type
  bool _emit, _dead;
  // State at the current bytecode.
  GrowableArray<Value> _stack, _before;
  GrowableArray<char> _locals;
  int _bci;
  bool _this_stays;
  // WebAssembly locals: parameters 0 (frame) and 1 (thread), then these.
  int _low, _top, _rounds, _used, _a, _b, _c, _l, _f, _d;
  int _depth, _frame_size_at;            // how deep the code is nested; where the size of the frame goes once it is known
  bool _direct;                          // called with the arguments on the stack, and makes its frame itself
  int scratch(int& l, char t) { if (l < 0 && _emit) l = fresh(t); return MAX2(l, 0); }
  int A() { return scratch(_a, I32); } int B() { return scratch(_b, I32); } int C() { return scratch(_c, I32); }
  int L() { return scratch(_l, I64); } int F() { return scratch(_f, F32); } int D() { return scratch(_d, F64); }

 public:
  WasmCompiler(const methodHandle& m, int entry, JavaThread* thread) : _m(m), _cp(m->constants()), _cache(m->constants()->cache()), _thread(thread), _entry(entry), _why(nullptr),
    _max_locals(m->max_locals()), _max_stack(m->max_stack()), _emit(false), _dead(false), _bci(0), _this_stays(false), _a(-1), _b(-1), _c(-1), _l(-1), _f(-1), _d(-1), _depth(0), _frame_size_at(0), _direct(entry == 0 && !m->is_synchronized()) {}
  const char* why() const { return _why; }

  int compile() {
    if (_m->is_native() || _m->is_abstract() || _m->code_size() > 8000) { _why = "size"; return -1; }
    if (_m->has_jsrs()) { _why = "jsr"; return -1; }
    if (!BarrierSet::barrier_set()->is_a(BarrierSet::CardTableBarrierSet)) { _why = "gc"; return -1; }
    if (!find_blocks() || !find_types() || !find_order()) return -1;
    _emit = true;
    write();
    if (_why != nullptr) return -1;
    // The browser's compiler gives each value a place of 8 bytes at most, before a better one keeps most in registers.
    uint32_t size = 8 * (_wasm_locals.length() + 10) + 64;
    for (int i = 0; i < 4; i++, size >>= 7) _code.at_put(_frame_size_at + i, (u1)((size & 0x7f) | (i < 3 ? 0x80 : 0)));
    GrowableArray<u1> module;
    finish(module);
    return ure_code_make(module.adr_at(0), module.length());
  }

 private:
  // ---- Writing bytes ----
  void byte(int b) { if (_emit && !_dead) _code.append((u1)b); }
  static void leb(GrowableArray<u1>& to, uint32_t v) { do { u1 b = v & 0x7f; v >>= 7; to.append(v ? b | 0x80 : b); } while (v); }
  void leb(uint32_t v) { if (_emit && !_dead) leb(_code, v); }
  void sleb(jlong v) { if (!_emit || _dead) return; for (;;) { u1 b = v & 0x7f; v >>= 7; if ((v == 0 && !(b & 0x40)) || (v == -1 && (b & 0x40))) { _code.append(b); return; } _code.append(b | 0x80); } }
  void op(int o) { byte(o); }
  void get(int l) { byte(0x20); leb(l); }
  void set(int l) { byte(0x21); leb(l); }
  void tee(int l) { byte(0x22); leb(l); }
  void i32(int v) { byte(0x41); sleb(v); }
  void i64(jlong v) { byte(0x42); sleb(v); }
  void bytes(const void* p, int n) { for (int i = 0; i < n; i++) byte(((const u1*)p)[i]); }
  // Memory accesses say how they are aligned, as a power of two.
  void mem(int o, int align, int offset) { byte(o); leb(align); leb(offset); }
  void load(int offset) { mem(0x28, 2, offset); }
  void store(int offset) { mem(0x36, 2, offset); }
  void call(Sig sig, address f) { i32((int)(intptr_t)f); byte(0x11); leb(sig); leb(0); }
  void if_() { byte(0x04); byte(0x40); }
  void else_() { byte(0x05); }
  void end() { byte(0x0b); }
  int fresh(char wasm_type) { _wasm_locals.append(wasm_type); return 1 + _wasm_locals.length(); }

  static int width(char t) { return t == 'J' || t == 'D' ? 2 : 1; }
  static int wasm_type(char t) { switch (t) { case 'J': return I64; case 'F': return F32; case 'D': return F64; default: return I32; } }
  // The WebAssembly local for a value of this type in a local (index) or stack slot (max_locals + index).
  int name(int slot, char t) {
    int kind = t == 'J' ? 1 : t == 'F' ? 2 : t == 'D' ? 3 : 0, at = slot * 4 + kind;
    if (_names.at(at) < 0) { if (!_emit) return 0; _names.at_put(at, fresh((char)wasm_type(t))); }
    return _names.at(at);
  }
  int in_stack(int i) const { return _max_locals + i; }
  // Offsets from _low, the lowest address of the locals, and _top, the lowest of the expression stack. Both grow down.
  int local_offset(int n, char t) const { return (_max_locals - n - width(t)) * wordSize; }
  int stack_offset(int i, char t) const { return (_max_stack + 1 - i - width(t)) * wordSize; }
  void load_as(char t, int offset) { switch (t) { case 'J': mem(0x29, 2, offset); break; case 'F': mem(0x2a, 2, offset); break; case 'D': mem(0x2b, 2, offset); break; default: load(offset); } }
  void store_as(char t, int offset) { switch (t) { case 'J': mem(0x37, 2, offset); break; case 'F': mem(0x38, 2, offset); break; case 'D': mem(0x39, 2, offset); break; default: store(offset); } }

  // ---- The expression stack ----
  void fail(const char* why) { if (_why == nullptr) _why = why; }
  // Puts a value of the stack onto WebAssembly's.
  void put(const Value& v, int i) {
    switch (v.kind) {
      case Value::slot: get(name(in_stack(i), v.type)); break;
      case Value::constant:
        switch (v.type) { case 'J': i64(v.v); break; case 'F': { jint b = (jint)v.v; byte(0x43); bytes(&b, 4); break; } case 'D': byte(0x44); bytes(&v.v, 8); break; default: i32((jint)v.v); }
        break;
      case Value::local: if (v.type == 'R') { get(_low); load(local_offset((int)v.v, 'R')); } else get(name((int)v.v, v.type)); break;
      case Value::frame: get(_top); load(stack_offset(i, 'R')); break;
    }
  }
  void push(char t, Value::Kind kind, jlong v = 0) {
    _stack.append(Value{t, kind, v});
    if (width(t) == 2) _stack.append(Value{'H', kind, 0});
    if (_stack.length() > _max_stack) fail("stack");
  }
  // The value on WebAssembly's stack becomes the top of this one.
  void push_result(char t) { int i = _stack.length(); push(t, Value::slot); set(name(in_stack(i), t)); }
  // Takes the top away; with `emit`, it goes onto WebAssembly's stack. For several operands, `operands` keeps their order.
  char drop() {
    if (_stack.is_empty()) { fail("underflow"); return 'I'; }
    Value v = _stack.pop();
    if (v.type == 'H' && !_stack.is_empty()) v = _stack.pop();
    return v.type;
  }
  char pop() {
    if (_stack.is_empty()) { fail("underflow"); return 'I'; }
    int i = _stack.length() - 1;
    if (_stack.at(i).type == 'H') i--;
    if (i < 0) { fail("underflow"); return 'I'; }
    Value v = _stack.at(i);
    _stack.trunc_to(i);
    put(v, i);
    return v.type;
  }
  // Puts the operands, the first of which is `slots` below the top, in their order.
  void operands(int slots) {
    int from = _stack.length() - slots;
    if (from < 0) { fail("underflow"); return; }
    for (int i = from; i < _stack.length(); i++) if (_stack.at(i).type != 'H') put(_stack.at(i), i);
    _stack.trunc_to(from);
  }
  // Values that stand for something else get places of their own.
  void settle(int i) { Value v = _stack.at(i); if (v.type == 'H' || v.kind == Value::slot) return; put(v, i); set(name(in_stack(i), v.type)); _stack.at(i).kind = Value::slot; }
  void settle_all() { for (int i = 0; i < _stack.length(); i++) settle(i); }
  void settle_local(int n) { for (int i = 0; i < _stack.length(); i++) if (_stack.at(i).kind == Value::local && _stack.at(i).v == n) settle(i); }

  // ---- The frame ----
  void spill(const GrowableArray<Value>& s, bool refs_only) {
    for (int i = 0; i < s.length(); i++) {
      const Value& v = s.at(i);
      if (v.type == 'H' || v.kind == Value::frame || (refs_only && v.type != 'R')) continue;
      get(_top); put(v, i); store_as(v.type, stack_offset(i, v.type));
    }
  }
  void say_where(int bci, int depth) {
    get(0); i32((int)(intptr_t)(_m->code_base() + bci)); store(in_bytes(byte_offset_of(BytecodeInterpreter, _bcp)));
    get(0); get(_top); i32(stack_offset(depth, 'I')); op(0x6a); store(in_bytes(byte_offset_of(BytecodeInterpreter, _stack)));
  }
  static int used_offset() { return in_bytes(JavaThread::zero_stack_offset() + ZeroStack::native_used_offset()); }
  static int sp_offset() { return in_bytes(JavaThread::zero_stack_offset() + ZeroStack::sp_offset()); }
  static int base_offset() { return in_bytes(JavaThread::zero_stack_offset() + ZeroStack::base_offset()); }
  static int top_offset() { return in_bytes(JavaThread::top_zero_frame_offset()); }
  void leave(int code) { get(1); get(_used); store(used_offset()); i32(code); op(0x0f); }
  // The interpreter goes on from before this bytecode.
  void give_up(int code) { spill(_before, false); say_where(_bci, _before.length()); leave(code); }
  void give_up_if(int code = WasmJit::resume) { if_(); give_up(code); end(); }
  // For the rest of this block there is no code.
  void give_up_here(int code = WasmJit::unresolved) { give_up(code); if (_emit) _dead = true; }
  // Before a call that may collect garbage. Afterwards the references below are read from the frame, where the collector keeps them right.
  void ready() {
    if (!_emit) return;
    spill(_before, true);
    say_where(_bci, _before.length());
  }
  void in_frame() { for (int i = 0; i < _stack.length(); i++) if (_stack.at(i).type == 'R') _stack.at(i).kind = Value::frame; }
  // The same in a branch that is seldom taken: there they are read back at once.
  void reread() { for (int i = 0; i < _stack.length(); i++) if (_stack.at(i).type == 'R' && _stack.at(i).kind == Value::slot) { get(_top); load(stack_offset(i, 'R')); set(name(in_stack(i), 'R')); } }

  // ---- Locals ----
  void load_local(char t, int n) {
    if (!_emit) { push(t, Value::local, n); return; }
    push(t, Value::local, n);
  }
  void store_local(char want, int n) {
    int i = _stack.length() - 1;
    if (i >= 0 && _stack.at(i).type == 'H') i--;
    if (i < 0) { fail("underflow"); return; }
    char t = _stack.at(i).type;
    Value v = _stack.at(i);
    _stack.trunc_to(i);
    settle_local(n); if (width(t) == 2) settle_local(n + 1);
    if (n > 0 && width(_locals.at(n - 1)) == 2) { settle_local(n - 1); _locals.at_put(n - 1, 'X'); }
    if (t == 'R') { get(_low); put(v, i); store(local_offset(n, 'R')); }
    else { put(v, i); set(name(n, t)); get(_low); get(name(n, t)); store_as(t, local_offset(n, t)); }
    _locals.at_put(n, t);
    if (width(t) == 2) _locals.at_put(n + 1, 'H');
  }

  // ---- Bytecodes ----
  bool is_this(const Value& v) const { return _this_stays && v.type == 'R' && v.kind == Value::local && v.v == 0; }
  // Gives up if the reference in this WebAssembly local is null.
  void check_null(int l) { get(l); op(0x45); give_up_if(); }
  // The reference at the top goes into `l`, and is not null afterwards.
  void pop_object(int l) { bool sure = !_stack.is_empty() && is_this(_stack.top()); pop(); set(l); if (!sure) check_null(l); }
  void binary(int o, char t) { operands(2 * width(t)); op(o); push_result(t); }
  void unary(int o, char from, char to) { pop(); if (o > 0xff) { byte(o >> 8); byte(o & 0xff); } else op(o); push_result(to); }
  void shift(int o, char t) {
    operands(width(t) + 1);
    if (t == 'J') op(0xad); // the count, as i64
    op(o); push_result(t);
  }
  void divide(char t, bool rest) {
    bool j = t == 'J';
    int n = j ? L() : B();
    const Value* v = &_stack.at(MAX2(0, _stack.length() - width(t)));
    bool plain = v->kind == Value::constant && v->v != 0 && v->v != -1;
    if (plain) { operands(2 * width(t)); op(j ? (rest ? 0x81 : 0x7f) : (rest ? 0x6f : 0x6d)); push_result(t); return; }
    pop(); set(n);
    get(n); op(j ? 0x50 : 0x45); give_up_if();
    // WebAssembly traps where Java overflows: the smallest number divided by -1.
    if (rest) { pop(); get(n); op(j ? 0x81 : 0x6f); push_result(t); return; }
    int i = _stack.length() - width(t);
    pop();
    int to = name(in_stack(i), t);
    set(to);
    get(n); if (j) i64(-1); else i32(-1); op(j ? 0x51 : 0x46);
    if_(); if (j) i64(0); else i32(0); get(to); op(j ? 0x7d : 0x6b); set(to);
    else_(); get(to); get(n); op(j ? 0x7f : 0x6d); set(to); end();
    push(t, Value::slot);
  }
  void compare_long() { int i = _stack.length() - 4; pop(); set(L()); pop(); int to = name(in_stack(MAX2(i, 0)), 'J'); tee(to); get(L()); op(0x55); get(to); get(L()); op(0x53); op(0x6b); push_result('I'); }
  // NaN counts as greater or as less.
  void compare_float(char t, bool nan_greater) {
    int i = _stack.length() - 2 * width(t), n = t == 'F' ? F() : D(), f = t == 'F' ? 0 : 6;
    pop(); set(n); pop();
    int x = name(in_stack(MAX2(i, 0)), t);
    set(x);
    if (nan_greater) { get(x); get(n); op(0x5f + f); op(0x45); get(x); get(n); op(0x5d + f); op(0x6b); } // !(x <= n) - (x < n)
    else { get(x); get(n); op(0x5e + f); get(x); get(n); op(0x60 + f); op(0x45); op(0x6b); }              // (x > n) - !(x >= n)
    push_result('I');
  }
  // The array and the index at the top become the address of the element, without the header.
  void element(int shift) {
    pop(); set(B());
    pop_object(A());
    get(B()); get(A()); load(arrayOopDesc::length_offset_in_bytes()); op(0x4f); give_up_if();
    get(A()); get(B()); if (shift) { i32(shift); op(0x74); } op(0x6a);
  }
  void load_element(BasicType bt, char t, int o, int align) { element(align); mem(o, align > 2 ? 2 : align, arrayOopDesc::base_offset_in_bytes(bt)); push_result(t); }
  void store_element(BasicType bt, char t, int o, int align) {
    int v = t == 'J' ? L() : t == 'F' ? F() : t == 'D' ? D() : C();
    pop(); set(v);
    element(align);
    get(v); 
    if (bt == T_BYTE) { // of booleans, only one bit is kept
      get(A()); load(oopDesc::klass_offset_in_bytes()); load(in_bytes(Klass::layout_helper_offset())); i32(Klass::layout_helper_boolean_diffbit()); op(0x71);
      if_(); get(C()); i32(1); op(0x71); set(C()); end();
      op(0x1a); get(C());
    }
    mem(o, align > 2 ? 2 : align, arrayOopDesc::base_offset_in_bytes(bt));
  }
  // Tells the collector that a reference was written at the address in this local.
  void mark_card(int l, int offset) {
    CardTable* ct = barrier_set_cast<CardTableBarrierSet>(BarrierSet::barrier_set())->card_table();
    get(l); if (offset) { i32(offset); op(0x6a); }
    i32(CardTable::card_shift()); op(0x76); i32((int)(intptr_t)ct->byte_map_base()); op(0x6a); i32(CardTable::dirty_card_val()); mem(0x3a, 0, 0);
  }
  // Whether the class in `k` (a local) is `wanted` or below it, as 0 or 1.
  void subtype(int k, Klass* wanted) {
    int at = wanted->super_check_offset();
    get(k); load(at); i32((int)(intptr_t)wanted); op(0x46);
    if (at == in_bytes(Klass::secondary_super_cache_offset())) {
      byte(0x04); byte(I32); i32(1); else_(); get(k); i32((int)(intptr_t)wanted); call(SIG_II, (address)jit_subtype); end();
    }
  }

  static char type_of(BasicType t) { switch (t) { case T_LONG: return 'J'; case T_FLOAT: return 'F'; case T_DOUBLE: return 'D'; case T_OBJECT: case T_ARRAY: return 'R'; case T_VOID: return 'V'; default: return 'I'; } }

  void field(const BytecodeStream& s) {
    Bytecodes::Code code = s.code();
    bool write = code == Bytecodes::_putfield || code == Bytecodes::_putstatic, fixed = code == Bytecodes::_getstatic || code == Bytecodes::_putstatic;
    int index = Bytes::get_native_u2(s.bcp() + 1);
    ResolvedFieldEntry* e = _cache->resolved_field_entry_at(index);
    BasicType bt = Signature::basic_type(_cp->signature_ref_at(index, code));
    char t = type_of(bt);
    if (!e->is_resolved(code)) {
      give_up_here();
      if (write) drop();
      if (!fixed) drop();
      if (!write) push(t, Value::slot);
      return;
    }
    int offset = e->field_offset(), v = t == 'J' ? L() : t == 'F' ? F() : t == 'D' ? D() : C();
    if (write) { pop(); set(v); }
    if (fixed) { i32((int)(intptr_t)e->field_holder()); load(in_bytes(Klass::java_mirror_offset())); load(0); set(A()); } else pop_object(A());
    get(A());
    if (!write) {
      switch (bt) {
        case T_BOOLEAN: case T_BYTE: mem(0x2c, 0, offset); break;
        case T_CHAR: mem(0x2f, 1, offset); break;
        case T_SHORT: mem(0x2e, 1, offset); break;
        default: load_as(t, offset);
      }
      push_result(t);
      return;
    }
    get(v);
    switch (bt) {
      case T_BOOLEAN: i32(1); op(0x71); mem(0x3a, 0, offset); break;
      case T_BYTE: mem(0x3a, 0, offset); break;
      case T_CHAR: case T_SHORT: mem(0x3b, 1, offset); break;
      default: store_as(t, offset);
    }
    if (t == 'R') mark_card(A(), offset);
  }

  void constant(const BytecodeStream& s) {
    Bytecodes::Code raw = s.raw_code();
    if (raw == Bytecodes::_fast_aldc || raw == Bytecodes::_fast_aldc_w) {
      int index = raw == Bytecodes::_fast_aldc ? s.bcp()[1] : Bytes::get_native_u2(s.bcp() + 1);
      resolved_reference(index);
      return;
    }
    int index = s.code() == Bytecodes::_ldc ? s.bcp()[1] : Bytes::get_Java_u2(s.bcp() + 1);
    constantTag tag = _cp->tag_at(index);
    if (tag.is_int()) push('I', Value::constant, _cp->int_at(index));
    else if (tag.is_float()) { jfloat f = _cp->float_at(index); push('F', Value::constant, jint_cast(f)); }
    else if (tag.is_long()) push('J', Value::constant, _cp->long_at(index));
    else if (tag.is_double()) { jdouble d = _cp->double_at(index); push('D', Value::constant, jlong_cast(d)); }
    else if (tag.is_klass()) { i32((int)(intptr_t)_cp->resolved_klass_at(index)); load(in_bytes(Klass::java_mirror_offset())); load(0); push_result('R'); }
    else if (tag.is_dynamic_constant() || tag.is_dynamic_constant_in_error()) { give_up_here(WasmJit::resume); push(type_of(_cp->basic_type_for_constant_at(index)), Value::slot); }
    else { give_up_here(); push('R', Value::slot); }
  }
  // An object that the constant pool keeps, such as a string.
  void resolved_reference(int index) {
    oop there = _cp->resolved_reference_at(index);
    if (there == nullptr || there == Universe::the_null_sentinel()) { give_up_here(); push('R', Value::slot); return; }
    read_reference(index);
    push_result('R');
  }
  void read_reference(int index) {
    // The handle does not move; the array that it holds does.
    i32((int)(intptr_t)*(oop**)((address)_cache + in_bytes(ConstantPoolCache::resolved_references_offset())));
    load(0); load(objArrayOopDesc::base_offset_in_bytes() + index * heapOopSize);
  }

  void invoke(const BytecodeStream& s) {
    Bytecode_invoke call_site(_m, s.bci());
    Symbol* sig = call_site.signature();
    Bytecodes::Code code = call_site.invoke_code();
    int slots = ArgumentSizeComputer(sig).size() + (call_site.has_receiver() ? 1 : 0);
    ResultTypeFinder finder(sig);
    char result = type_of(finder.type());
    if (!_emit) { for (int i = 0; i < slots; i++) { if (_stack.is_empty()) { fail("underflow"); return; } _stack.pop(); } if (result != 'V') push(result, Value::slot); return; }

    Method* callee = nullptr;
    int appendix = -1, parameters = slots;
    ResolvedMethodEntry* e = nullptr;
    if (code == Bytecodes::_invokedynamic) {
      ResolvedIndyEntry* i = _cache->resolved_indy_entry_at(Bytes::get_native_u4(s.bcp() + 1));
      if (i->is_resolved()) { callee = i->method(); if (i->has_appendix()) appendix = i->resolved_references_index(); }
    } else {
      e = _cache->resolved_method_entry_at(Bytes::get_native_u2(s.bcp() + 1));
      if (!e->is_resolved(code)) e = nullptr;
      else if (code == Bytecodes::_invokehandle) { callee = e->method(); if (e->has_appendix()) appendix = e->resolved_references_index(); }
      else if (code == Bytecodes::_invokestatic || code == Bytecodes::_invokespecial || (code == Bytecodes::_invokevirtual && e->is_vfinal())) callee = e->method();
    }
    int from = _stack.length() - slots;
    if (from < 0) { fail("underflow"); return; }
    bool odd = code == Bytecodes::_invokeinterface && e != nullptr && (e->is_vfinal() || (e->is_forced_virtual() && e->is_vfinal()));
    if ((callee == nullptr && e == nullptr) || odd) {
      give_up_here(odd ? WasmJit::resume : WasmJit::unresolved);
      _stack.trunc_to(from);
      if (result != 'V') push(result, Value::slot);
      return;
    }
    // The receiver.
    bool looks = code != Bytecodes::_invokestatic && code != Bytecodes::_invokedynamic && code != Bytecodes::_invokehandle;
    if (looks) {
      bool sure = is_this(_stack.at(from));
      if (!sure || callee == nullptr) { put(_stack.at(from), from); set(A()); }
      if (!sure) check_null(A());
    }
    if (callee != nullptr && inlined(callee, from, result)) return;
    int target = C();
    if (callee == nullptr) {
      get(A()); load(oopDesc::klass_offset_in_bytes()); set(B());
      if (code == Bytecodes::_invokevirtual || e->is_forced_virtual()) {
        get(B()); load(in_bytes(Klass::vtable_start_offset()) + e->table_index() * vtableEntry::size_in_bytes() + in_bytes(vtableEntry::method_offset())); set(target);
      } else {
        Seen* seen = NEW_C_HEAP_OBJ(Seen, mtCode);
        *seen = Seen{nullptr, nullptr, all_seen}; all_seen = seen;
        i32((int)(intptr_t)seen); load(0); get(B()); op(0x46);
        if_(); i32((int)(intptr_t)seen); load(4); set(target);
        else_(); i32((int)(intptr_t)e); get(B()); i32((int)(intptr_t)seen); call(SIG_III, (address)jit_interface); tee(target); op(0x45); give_up_if(); end();
      }
    }
    // The arguments become the locals of the method that is called.
    spill(_before, true);
    for (int i = from; i < _stack.length(); i++) { const Value& v = _stack.at(i); if (v.type != 'H' && v.type != 'R') { get(_top); put(v, i); store_as(v.type, stack_offset(i, v.type)); } }
    int depth = _stack.length();
    if (appendix >= 0) { get(_top); read_reference(appendix); store(stack_offset(depth, 'R')); depth++; }
    say_where(_bci, depth);
    get(1); get(_top); i32((_max_stack + 1 - depth) * wordSize); op(0x6a); store(sp_offset());
    if (callee != nullptr) i32((int)(intptr_t)callee); else get(target);
    load(in_bytes(Method::jit_place_offset())); tee(A());
    byte(0x04); byte(I32);
    i32(0); get(1); get(A()); byte(0x11); leb(SIG_II); leb(0); tee(A());
    byte(0x04); byte(I32); get(0); get(1); get(A()); call(SIG_III, (address)jit_finish); else_(); i32(0); end();
    else_(); get(0); get(1); if (callee != nullptr) i32((int)(intptr_t)callee); else get(target); call(SIG_III, (address)jit_invoke); end();
    // The frame's own end is the stack's again, also where there is an exception now.
    set(A()); get(1); get(_top); i32(wordSize); op(0x6a); store(sp_offset());
    get(A()); if_(); leave(WasmJit::resume); end();
    _stack.trunc_to(from);
    in_frame();
    if (result == 'R') push('R', Value::frame);
    else if (result != 'V') { get(_top); load_as(result, stack_offset(from, result)); push_result(result); }
  }
  // Methods that only return, or read a field, need no call. The receiver has been checked, and is in A() unless it is `this`.
  bool inlined(Method* m, int from, char result) {
    if (m->is_native() || m->is_abstract() || m->is_synchronized() || m->code_size() > 5 || m->number_of_breakpoints() > 0) return false;
    if (m->is_empty_method()) { _stack.trunc_to(from); return true; }
    if (m->is_static() || m->code_size() != 5 || m->java_code_at(0) != Bytecodes::_aload_0 || m->java_code_at(1) != Bytecodes::_getfield) return false;
    int index = Bytes::get_native_u2(m->code_base() + 2);
    ResolvedFieldEntry* e = m->constants()->cache()->resolved_field_entry_at(index);
    if (!e->is_resolved(Bytecodes::_getfield)) return false;
    BasicType bt = Signature::basic_type(m->constants()->signature_ref_at(index, Bytecodes::_getfield));
    if (bt != m->result_type() && !((bt == T_OBJECT || bt == T_ARRAY) && result == 'R')) return false;
    put(_stack.at(from), from);
    _stack.trunc_to(from);
    int offset = e->field_offset();
    switch (bt) { case T_BOOLEAN: case T_BYTE: mem(0x2c, 0, offset); break; case T_CHAR: mem(0x2f, 1, offset); break; case T_SHORT: mem(0x2e, 1, offset); break; default: load_as(result, offset); }
    push_result(result);
    return true;
  }

  void allocate(const BytecodeStream& s) {
    int index = s.get_index_u2(), i = _stack.length();
    if (!_emit) { push('R', Value::slot); return; }
    if (_cp->tag_at(index).is_unresolved_klass() || !InstanceKlass::cast(_cp->resolved_klass_at(index))->is_initialized()) { give_up_here(); push('R', Value::slot); return; }
    InstanceKlass* k = InstanceKlass::cast(_cp->resolved_klass_at(index));
    int to = name(in_stack(i), 'R');
    bool quick = UseTLAB && k->can_be_fastpath_allocated() && k->size_helper() < 64;
    if (quick) {
      int size = k->size_helper() * HeapWordSize, top = in_bytes(Thread::tlab_top_offset());
      get(1); load(top); tee(A()); i32(size); op(0x6a); tee(B()); get(1); load(in_bytes(Thread::tlab_end_offset())); op(0x4d);
      if_();
      get(1); get(B()); store(top);
      get(A()); i32((int)markWord::prototype().value()); store(oopDesc::mark_offset_in_bytes());
      get(A()); i32((int)(intptr_t)k); store(oopDesc::klass_offset_in_bytes());
      int at = oopDesc::header_size() * HeapWordSize;
      for (; at + 8 <= size; at += 8) { get(A()); i64(0); mem(0x37, 2, at); }
      if (at < size) { get(A()); i32(0); store(at); }
      get(A()); set(to);
      else_();
    }
    ready();
    get(0); get(1); i32(index); call(SIG_III, (address)jit_new);
    tee(to); op(0x45); if_(); leave(WasmJit::resume); end();
    reread();
    if (quick) end();
    push('R', Value::slot);
  }
  void allocate_array(int what, address f) {
    if (!_emit) { drop(); push('R', Value::slot); return; }
    pop(); set(C());
    ready();
    get(_top); get(C()); store(stack_offset(_before.length() - 1, 'I'));
    get(0); get(1); i32(what); get(C()); call(SIG_IIII, f);
    in_frame();
    int i = _stack.length();
    tee(name(in_stack(i), 'R')); op(0x45); if_(); leave(WasmJit::resume); end();
    push('R', Value::slot);
  }
  void check_type(const BytecodeStream& s, bool cast) {
    int index = s.get_index_u2(), i = _stack.length() - 1;
    if (!_emit) { drop(); push(cast ? 'R' : 'I', Value::slot); return; }
    if (_cp->tag_at(index).is_unresolved_klass() || _cp->tag_at(index).is_unresolved_klass_in_error()) { give_up_here(); drop(); push(cast ? 'R' : 'I', Value::slot); return; }
    Klass* wanted = _cp->resolved_klass_at(index);
    if (cast) {
      Value v = _stack.at(i);
      put(v, i); tee(A());
      if_(); get(A()); load(oopDesc::klass_offset_in_bytes()); set(B()); subtype(B(), wanted); op(0x45); give_up_if(); end();
      return; // the same object is still there
    }
    pop(); set(A()); i32(0); set(C());
    get(A()); if_(); get(A()); load(oopDesc::klass_offset_in_bytes()); set(B()); subtype(B(), wanted); set(C()); end();
    get(C()); push_result('I');
  }
  void store_object_element() {
    if (!_emit) { drop(); drop(); drop(); return; }
    pop(); set(C());
    element(LogBytesPerHeapOop); set(B());
    // Any object may go into an array of its own class; for others somebody has to look.
    get(C());
    if_();
    get(A()); load(oopDesc::klass_offset_in_bytes()); load(in_bytes(ObjArrayKlass::element_klass_offset())); tee(A()); get(C()); load(oopDesc::klass_offset_in_bytes()); op(0x47);
    if_(); get(C()); load(oopDesc::klass_offset_in_bytes()); get(A()); call(SIG_II, (address)jit_subtype); op(0x45); give_up_if(); end();
    end();
    get(B()); get(C()); store(objArrayOopDesc::base_offset_in_bytes());
    mark_card(B(), objArrayOopDesc::base_offset_in_bytes());
  }
  void monitor(bool enter) {
    if (!_emit) { drop(); return; }
    int i = _stack.length() - 1;
    put(_stack.at(i), i); set(A()); check_null(A());
    ready();
    get(0); get(1); get(A()); call(SIG_III, (address)(enter ? (address)jit_monitorenter : (address)jit_monitorexit));
    // Whatever went wrong, all of the stack is needed there.
    if_(); for (int k = 0; k < _before.length(); k++) { Value v = _before.at(k); if (v.type != 'H' && v.type != 'R') { get(_top); put(v, k); store_as(v.type, stack_offset(k, v.type)); } } leave(WasmJit::resume); end();
    drop();
    in_frame();
  }
  // Copies the top values and puts them `under` slots further down as well.
  void duplicate(int count, int under) {
    int n = _stack.length(), from = n - count - under;
    if (from < 0) { fail("underflow"); return; }
    settle_range(from);
    GrowableArray<Value> old;
    for (int i = from; i < n; i++) old.append(_stack.at(i));
    // First onto WebAssembly's stack, in the new order, then into their new places from the top down.
    GrowableArray<char> types;
    for (int k = 0; k < count; k++) types.append(old.at(under + k).type);
    for (int k = 0; k < under + count; k++) types.append(old.at(k).type);
    for (int k = 0; k < count; k++) { Value v = old.at(under + k); if (v.type != 'H') put(v, from + under + k); }
    for (int k = 0; k < under + count; k++) { Value v = old.at(k); if (v.type != 'H') put(v, from + k); }
    _stack.trunc_to(from);
    for (int k = 0; k < types.length(); k++) _stack.append(Value{types.at(k), Value::slot, 0});
    if (_stack.length() > _max_stack) { fail("stack"); return; }
    for (int k = types.length() - 1; k >= 0; k--) if (types.at(k) != 'H') set(name(in_stack(from + k), types.at(k)));
  }
  void settle_range(int from) { for (int i = from; i < _stack.length(); i++) settle(i); }

  // One bytecode that does not end a block.
  void step(const BytecodeStream& s) {
    Bytecodes::Code c = s.code();
    switch (c) {
      case Bytecodes::_nop: break;
      case Bytecodes::_aconst_null: push('R', Value::constant, 0); break;
      case Bytecodes::_iconst_m1: case Bytecodes::_iconst_0: case Bytecodes::_iconst_1: case Bytecodes::_iconst_2: case Bytecodes::_iconst_3: case Bytecodes::_iconst_4: case Bytecodes::_iconst_5:
        push('I', Value::constant, (int)c - (int)Bytecodes::_iconst_0); break;
      case Bytecodes::_lconst_0: case Bytecodes::_lconst_1: push('J', Value::constant, (int)c - (int)Bytecodes::_lconst_0); break;
      case Bytecodes::_fconst_0: case Bytecodes::_fconst_1: case Bytecodes::_fconst_2: push('F', Value::constant, jint_cast((jfloat)((int)c - (int)Bytecodes::_fconst_0))); break;
      case Bytecodes::_dconst_0: case Bytecodes::_dconst_1: push('D', Value::constant, jlong_cast((jdouble)((int)c - (int)Bytecodes::_dconst_0))); break;
      case Bytecodes::_bipush: push('I', Value::constant, (jbyte)s.bcp()[1]); break;
      case Bytecodes::_sipush: push('I', Value::constant, (jshort)Bytes::get_Java_u2(s.bcp() + 1)); break;
      case Bytecodes::_ldc: case Bytecodes::_ldc_w: case Bytecodes::_ldc2_w: constant(s); break;

#define LOADS(x, t) case Bytecodes::_##x##load: load_local(t, s.get_index()); break; \
      case Bytecodes::_##x##load_0: case Bytecodes::_##x##load_1: case Bytecodes::_##x##load_2: case Bytecodes::_##x##load_3: load_local(t, (int)c - (int)Bytecodes::_##x##load_0); break; \
      case Bytecodes::_##x##store: store_local(t, s.get_index()); break; \
      case Bytecodes::_##x##store_0: case Bytecodes::_##x##store_1: case Bytecodes::_##x##store_2: case Bytecodes::_##x##store_3: store_local(t, (int)c - (int)Bytecodes::_##x##store_0); break;
      LOADS(i, 'I') LOADS(l, 'J') LOADS(f, 'F') LOADS(d, 'D') LOADS(a, 'R')

      case Bytecodes::_iaload: load_element(T_INT, 'I', 0x28, 2); break;
      case Bytecodes::_laload: load_element(T_LONG, 'J', 0x29, 3); break;
      case Bytecodes::_faload: load_element(T_FLOAT, 'F', 0x2a, 2); break;
      case Bytecodes::_daload: load_element(T_DOUBLE, 'D', 0x2b, 3); break;
      case Bytecodes::_aaload: load_element(T_OBJECT, 'R', 0x28, 2); break;
      case Bytecodes::_baload: load_element(T_BYTE, 'I', 0x2c, 0); break;
      case Bytecodes::_caload: load_element(T_CHAR, 'I', 0x2f, 1); break;
      case Bytecodes::_saload: load_element(T_SHORT, 'I', 0x2e, 1); break;
      case Bytecodes::_iastore: store_element(T_INT, 'I', 0x36, 2); break;
      case Bytecodes::_lastore: store_element(T_LONG, 'J', 0x37, 3); break;
      case Bytecodes::_fastore: store_element(T_FLOAT, 'F', 0x38, 2); break;
      case Bytecodes::_dastore: store_element(T_DOUBLE, 'D', 0x39, 3); break;
      case Bytecodes::_bastore: store_element(T_BYTE, 'I', 0x3a, 0); break;
      case Bytecodes::_castore: store_element(T_CHAR, 'I', 0x3b, 1); break;
      case Bytecodes::_sastore: store_element(T_SHORT, 'I', 0x3b, 1); break;
      case Bytecodes::_aastore: store_object_element(); break;

      case Bytecodes::_pop: _stack.pop(); break;
      case Bytecodes::_pop2: _stack.pop(); _stack.pop(); break;
      case Bytecodes::_dup: { Value v = _stack.top(); if (v.kind == Value::constant || v.kind == Value::local) { push(v.type, v.kind, v.v); } else duplicate(1, 0); break; }
      case Bytecodes::_dup_x1: duplicate(1, 1); break;
      case Bytecodes::_dup_x2: duplicate(1, 2); break;
      case Bytecodes::_dup2: duplicate(2, 0); break;
      case Bytecodes::_dup2_x1: duplicate(2, 1); break;
      case Bytecodes::_dup2_x2: duplicate(2, 2); break;
      case Bytecodes::_swap: { int n = _stack.length(); Value a = _stack.at(n - 2), b = _stack.at(n - 1); put(b, n - 1); put(a, n - 2); _stack.trunc_to(n - 2); push(b.type, Value::slot); push(a.type, Value::slot); set(name(in_stack(n - 1), a.type)); set(name(in_stack(n - 2), b.type)); break; }

      case Bytecodes::_iadd: binary(0x6a, 'I'); break; case Bytecodes::_ladd: binary(0x7c, 'J'); break; case Bytecodes::_fadd: binary(0x92, 'F'); break; case Bytecodes::_dadd: binary(0xa0, 'D'); break;
      case Bytecodes::_isub: binary(0x6b, 'I'); break; case Bytecodes::_lsub: binary(0x7d, 'J'); break; case Bytecodes::_fsub: binary(0x93, 'F'); break; case Bytecodes::_dsub: binary(0xa1, 'D'); break;
      case Bytecodes::_imul: binary(0x6c, 'I'); break; case Bytecodes::_lmul: binary(0x7e, 'J'); break; case Bytecodes::_fmul: binary(0x94, 'F'); break; case Bytecodes::_dmul: binary(0xa2, 'D'); break;
      case Bytecodes::_fdiv: binary(0x95, 'F'); break; case Bytecodes::_ddiv: binary(0xa3, 'D'); break;
      case Bytecodes::_idiv: divide('I', false); break; case Bytecodes::_irem: divide('I', true); break; case Bytecodes::_ldiv: divide('J', false); break; case Bytecodes::_lrem: divide('J', true); break;
      case Bytecodes::_frem: operands(2); call(SIG_FF, (address)SharedRuntime::frem); push_result('F'); break;
      case Bytecodes::_drem: operands(4); call(SIG_DD, (address)SharedRuntime::drem); push_result('D'); break;
      case Bytecodes::_iand: binary(0x71, 'I'); break; case Bytecodes::_ior: binary(0x72, 'I'); break; case Bytecodes::_ixor: binary(0x73, 'I'); break;
      case Bytecodes::_land: binary(0x83, 'J'); break; case Bytecodes::_lor: binary(0x84, 'J'); break; case Bytecodes::_lxor: binary(0x85, 'J'); break;
      case Bytecodes::_ishl: shift(0x74, 'I'); break; case Bytecodes::_ishr: shift(0x75, 'I'); break; case Bytecodes::_iushr: shift(0x76, 'I'); break;
      case Bytecodes::_lshl: shift(0x86, 'J'); break; case Bytecodes::_lshr: shift(0x87, 'J'); break; case Bytecodes::_lushr: shift(0x88, 'J'); break;
      case Bytecodes::_ineg: i32(0); pop(); op(0x6b); push_result('I'); break; case Bytecodes::_lneg: i64(0); pop(); op(0x7d); push_result('J'); break;
      case Bytecodes::_fneg: unary(0x8c, 'F', 'F'); break; case Bytecodes::_dneg: unary(0x9a, 'D', 'D'); break;
      case Bytecodes::_iinc: {
        int n = s.get_index(), by = s.is_wide() ? (jshort)Bytes::get_Java_u2(s.bcp() + 4) : (jbyte)s.bcp()[2];
        settle_local(n);
        get(_low); get(name(n, 'I')); i32(by); op(0x6a); tee(name(n, 'I')); store(local_offset(n, 'I'));
        break;
      }
      case Bytecodes::_i2l: unary(0xac, 'I', 'J'); break; case Bytecodes::_i2f: unary(0xb2, 'I', 'F'); break; case Bytecodes::_i2d: unary(0xb7, 'I', 'D'); break;
      case Bytecodes::_l2i: unary(0xa7, 'J', 'I'); break; case Bytecodes::_l2f: unary(0xb4, 'J', 'F'); break; case Bytecodes::_l2d: unary(0xb9, 'J', 'D'); break;
      // The saturating conversions are just Java's.
      case Bytecodes::_f2i: unary(0xfc00, 'F', 'I'); break; case Bytecodes::_d2i: unary(0xfc02, 'D', 'I'); break; case Bytecodes::_f2l: unary(0xfc04, 'F', 'J'); break; case Bytecodes::_d2l: unary(0xfc06, 'D', 'J'); break;
      case Bytecodes::_f2d: unary(0xbb, 'F', 'D'); break; case Bytecodes::_d2f: unary(0xb6, 'D', 'F'); break;
      case Bytecodes::_i2b: unary(0xc0, 'I', 'I'); break; case Bytecodes::_i2s: unary(0xc1, 'I', 'I'); break;
      case Bytecodes::_i2c: pop(); i32(0xffff); op(0x71); push_result('I'); break;
      case Bytecodes::_lcmp: compare_long(); break;
      case Bytecodes::_fcmpl: compare_float('F', false); break; case Bytecodes::_fcmpg: compare_float('F', true); break;
      case Bytecodes::_dcmpl: compare_float('D', false); break; case Bytecodes::_dcmpg: compare_float('D', true); break;

      case Bytecodes::_getfield: case Bytecodes::_putfield: case Bytecodes::_getstatic: case Bytecodes::_putstatic: field(s); break;
      case Bytecodes::_invokevirtual: case Bytecodes::_invokespecial: case Bytecodes::_invokestatic: case Bytecodes::_invokeinterface: case Bytecodes::_invokedynamic: invoke(s); break;
      case Bytecodes::_new: allocate(s); break;
      case Bytecodes::_newarray: allocate_array(s.bcp()[1], (address)jit_newarray); break;
      case Bytecodes::_anewarray: allocate_array(s.get_index_u2(), (address)jit_anewarray); break;
      case Bytecodes::_multianewarray: { give_up_here(WasmJit::resume); int n = s.bcp()[3]; for (int i = 0; i < n; i++) drop(); push('R', Value::slot); break; }
      case Bytecodes::_arraylength: pop_object(A()); get(A()); load(arrayOopDesc::length_offset_in_bytes()); push_result('I'); break;
      case Bytecodes::_checkcast: check_type(s, true); break;
      case Bytecodes::_instanceof: check_type(s, false); break;
      case Bytecodes::_monitorenter: monitor(true); break;
      case Bytecodes::_monitorexit: monitor(false); break;
      default: fail(Bytecodes::name(c));
    }
  }

  // ---- Blocks ----
  static bool ends_block(Bytecodes::Code c) {
    switch (c) {
      case Bytecodes::_ifeq: case Bytecodes::_ifne: case Bytecodes::_iflt: case Bytecodes::_ifge: case Bytecodes::_ifgt: case Bytecodes::_ifle: case Bytecodes::_if_icmpeq: case Bytecodes::_if_icmpne:
      case Bytecodes::_if_icmplt: case Bytecodes::_if_icmpge: case Bytecodes::_if_icmpgt: case Bytecodes::_if_icmple: case Bytecodes::_if_acmpeq: case Bytecodes::_if_acmpne: case Bytecodes::_ifnull: case Bytecodes::_ifnonnull:
      case Bytecodes::_goto: case Bytecodes::_goto_w: case Bytecodes::_tableswitch: case Bytecodes::_lookupswitch: case Bytecodes::_athrow:
      case Bytecodes::_ireturn: case Bytecodes::_lreturn: case Bytecodes::_freturn: case Bytecodes::_dreturn: case Bytecodes::_areturn: case Bytecodes::_return: return true;
      default: return false;
    }
  }
  static address switch_table(address bcp) { return align_up(bcp + 1, jintSize); }
  // Where a block goes from its last bytecode: for a condition the place after it first, for a switch the default first.
  void targets(const BytecodeStream& s, GrowableArray<int>& to) {
    int bci = s.bci();
    switch (s.code()) {
      case Bytecodes::_goto: to.append(bci + (jshort)Bytes::get_Java_u2(s.bcp() + 1)); break;
      case Bytecodes::_goto_w: to.append(bci + (jint)Bytes::get_Java_u4(s.bcp() + 1)); break;
      case Bytecodes::_tableswitch: { address t = switch_table(s.bcp()); jint low = Bytes::get_Java_u4(t + 4), high = Bytes::get_Java_u4(t + 8); to.append(bci + (jint)Bytes::get_Java_u4(t)); for (jint i = 0; i <= high - low; i++) to.append(bci + (jint)Bytes::get_Java_u4(t + 12 + 4 * i)); break; }
      // The interpreter may have rewritten the bytecode, but not the table.
      case Bytecodes::_lookupswitch: { address t = switch_table(s.bcp()); jint n = Bytes::get_Java_u4(t + 4); to.append(bci + (jint)Bytes::get_Java_u4(t)); for (jint i = 0; i < n; i++) to.append(bci + (jint)Bytes::get_Java_u4(t + 12 + 8 * i)); break; }
      case Bytecodes::_athrow: case Bytecodes::_ireturn: case Bytecodes::_lreturn: case Bytecodes::_freturn: case Bytecodes::_dreturn: case Bytecodes::_areturn: case Bytecodes::_return: break;
      default: to.append(s.next_bci()); if (ends_block(s.code())) to.append(bci + (jshort)Bytes::get_Java_u2(s.bcp() + 1));
    }
  }
  bool find_blocks() {
    int size = _m->code_size();
    _block_at.at_grow(size - 1, -1);
    GrowableArray<bool> starts;
    starts.at_grow(size - 1, false);
    starts.at_put(0, true); starts.at_put(_entry, true);
    ExceptionTable handlers(_m());
    for (int i = 0; i < handlers.length(); i++) starts.at_put(handlers.handler_pc(i), true);
    BytecodeStream s(_m);
    _this_stays = !_m->is_static();
    while (s.next() != Bytecodes::_illegal) {
      if (s.code() == Bytecodes::_astore_0 || (s.code() == Bytecodes::_astore && s.get_index() == 0)) _this_stays = false;
      if (!ends_block(s.code())) continue;
      GrowableArray<int> to;
      targets(s, to);
      for (int i = 0; i < to.length(); i++) starts.at_put(to.at(i), true);
      if (s.next_bci() < size) starts.at_put(s.next_bci(), true);
    }
    for (int i = 0; i < size; i++) if (starts.at(i)) {
      Block* b = new Block();
      b->start = i; b->end = size; b->locals = b->stack = nullptr; b->order = b->idom = -1; b->forward = 0; b->merge = b->loop = b->queued = b->reached = b->fan = false;
      if (_blocks.is_nonempty()) _blocks.last()->end = i;
      _block_at.at_put(i, _blocks.append(b));
    }
    if (_blocks.length() > 1500) { fail("blocks"); return false; }
    return true;
  }
  // What was there before meets what another way brings. True if that changed anything.
  bool meet(Block* b, const GrowableArray<char>& locals, const GrowableArray<char>& stack) {
    if (b->locals == nullptr) {
      b->locals = new GrowableArray<char>(locals.length()); b->stack = new GrowableArray<char>(stack.length());
      b->locals->appendAll(&locals); b->stack->appendAll(&stack);
      return true;
    }
    if (b->stack->length() != stack.length()) { fail("depth"); return false; }
    for (int i = 0; i < stack.length(); i++) if (b->stack->at(i) != stack.at(i)) { fail("mixed"); return false; }
    bool changed = false;
    for (int i = 0; i < locals.length(); i++) if (b->locals->at(i) != locals.at(i) && b->locals->at(i) != 'X') { b->locals->at_put(i, 'X'); changed = true; }
    return changed;
  }
  void to_handlers(GrowableArray<int>& work) {
    ExceptionTable handlers(_m());
    for (int i = 0; i < handlers.length(); i++) if (_bci >= handlers.start_pc(i) && _bci < handlers.end_pc(i)) {
      GrowableArray<char> one; one.append('R');
      reach(_block_at.at(handlers.handler_pc(i)), one, work);
    }
  }
  void reach(int block, const GrowableArray<char>& stack, GrowableArray<int>& work) { Block* b = _blocks.at(block); if (meet(b, _locals, stack) && !b->queued) { b->queued = true; work.append(block); } }
  void enter(Block* b) {
    _stack.clear(); _locals.clear();
    for (int i = 0; i < b->stack->length(); i++) _stack.append(Value{b->stack->at(i), Value::slot, 0});
    _locals.appendAll(b->locals);
  }
  // Follows all ways through the method to learn what each slot holds at the start of each block.
  bool find_types() {
    GrowableArray<int> work;
    _names.at_grow((_max_locals + _max_stack + 2) * 4 - 1, -1);
    _low = _top = _rounds = _used = 0;
    for (int i = 0; i < _max_locals; i++) _locals.append('X');
    int n = 0;
    if (!_m->is_static()) _locals.at_put(n++, 'R');
    for (SignatureStream ss(_m->signature()); !ss.at_return_type(); ss.next()) { char t = type_of(ss.type()); _locals.at_put(n++, t); if (width(t) == 2) _locals.at_put(n++, 'H'); }
    reach(0, GrowableArray<char>(), work);
    while (work.is_nonempty() && _why == nullptr) {
      Block* b = _blocks.at(work.pop());
      b->queued = false;
      enter(b);
      BytecodeStream s(_m, b->start);
      GrowableArray<int> to;
      while (s.next() != Bytecodes::_illegal && _why == nullptr) {
        _bci = s.bci();
        to_handlers(work);
        if (ends_block(s.code())) {
          int taken = 0;
          switch (s.code()) { case Bytecodes::_goto: case Bytecodes::_goto_w: break; case Bytecodes::_tableswitch: case Bytecodes::_lookupswitch: drop(); break;
            case Bytecodes::_ifeq: case Bytecodes::_ifne: case Bytecodes::_iflt: case Bytecodes::_ifge: case Bytecodes::_ifgt: case Bytecodes::_ifle: case Bytecodes::_ifnull: case Bytecodes::_ifnonnull: drop(); break;
            case Bytecodes::_if_icmpeq: case Bytecodes::_if_icmpne: case Bytecodes::_if_icmplt: case Bytecodes::_if_icmpge: case Bytecodes::_if_icmpgt: case Bytecodes::_if_icmple: case Bytecodes::_if_acmpeq: case Bytecodes::_if_acmpne: drop(); drop(); break;
            default: taken = 1; }
          targets(s, to);
          b->fan = s.code() == Bytecodes::_tableswitch || s.code() == Bytecodes::_lookupswitch;
          break;
        }
        step(s);
        to_handlers(work);
        if (s.next_bci() >= b->end) { to.append(s.next_bci()); break; }
      }
      b->next.clear();
      GrowableArray<char> stack;
      for (int i = 0; i < _stack.length(); i++) stack.append(_stack.at(i).type);
      for (int i = 0; i < to.length() && _why == nullptr; i++) { int t = _block_at.at(to.at(i)); b->next.append(t); reach(t, stack, work); }
    }
    return _why == nullptr;
  }
  // Which blocks are reached from the entry, in what order, and what every way to each of them passes.
  bool find_order() {
    int entry = _block_at.at(_entry);
    if (_blocks.at(entry)->locals == nullptr) { fail("unreached"); return false; }
    GrowableArray<int> stack, at, post;
    stack.append(entry); at.append(0); _blocks.at(entry)->reached = true;
    while (stack.is_nonempty()) {
      Block* b = _blocks.at(stack.last());
      int i = at.last();
      if (i < b->next.length()) { at.at_put(at.length() - 1, i + 1); int t = b->next.at(i); if (!_blocks.at(t)->reached) { _blocks.at(t)->reached = true; stack.append(t); at.append(0); } }
      else { post.append(stack.pop()); at.pop(); }
    }
    for (int i = post.length() - 1; i >= 0; i--) _blocks.at(post.at(i))->order = _order.append(post.at(i));
    GrowableArray<GrowableArray<int>*> from;
    for (int i = 0; i < _blocks.length(); i++) from.append(new GrowableArray<int>());
    for (int i = 0; i < _order.length(); i++) { Block* b = _blocks.at(_order.at(i)); for (int k = 0; k < b->next.length(); k++) from.at(b->next.at(k))->append(_order.at(i)); }
    _blocks.at(entry)->idom = entry;
    for (bool changed = true; changed;) {
      changed = false;
      for (int i = 1; i < _order.length(); i++) {
        int x = _order.at(i), d = -1;
        for (int k = 0; k < from.at(x)->length(); k++) { int p = from.at(x)->at(k); if (_blocks.at(p)->idom >= 0) d = d < 0 ? p : common(d, p); }
        if (_blocks.at(x)->idom != d) { _blocks.at(x)->idom = d; changed = true; }
      }
    }
    for (int i = 0; i < _order.length(); i++) {
      int x = _order.at(i);
      Block* b = _blocks.at(x);
      bool many = b->fan;
      for (int k = 0; k < b->next.length(); k++) {
        Block* t = _blocks.at(b->next.at(k));
        if (t->order > b->order) { if (++t->forward > 1 || many) t->merge = true; continue; }
        int up = x; while (up != entry && up != b->next.at(k)) up = _blocks.at(up)->idom;
        if (up != b->next.at(k)) { fail("irreducible"); return false; }
        t->loop = true;
      }
      if (x != entry) _blocks.at(b->idom)->children.append(x);
    }
    return true;
  }
  int common(int a, int b) { while (a != b) { while (_blocks.at(a)->order > _blocks.at(b)->order) a = _blocks.at(a)->idom; while (_blocks.at(b)->order > _blocks.at(a)->order) b = _blocks.at(b)->idom; } return a; }

  // ---- Structured code from blocks, after Ramsey, "Beyond Relooper" (2022) ----
  void write() {
    _low = fresh(I32); _top = fresh(I32); _rounds = fresh(I32); _used = fresh(I32);
    if (_direct) make_frame();
    else { get(1); load(used_offset()); set(_used); get(1); get(_used); frame_size(); op(0x6a); store(used_offset()); }
    get(0); load(in_bytes(byte_offset_of(BytecodeInterpreter, _locals))); i32((_max_locals - 1) * wordSize); op(0x6b); set(_low);
    get(0); load(in_bytes(byte_offset_of(BytecodeInterpreter, _stack_base))); i32((_max_stack + 1) * wordSize); op(0x6b); set(_top);
    i32(ROUNDS); set(_rounds);
    Block* b = _blocks.at(_block_at.at(_entry));
    for (int i = 0; i < b->locals->length(); i++) { char t = b->locals->at(i); if (t == 'I' || t == 'J' || t == 'F' || t == 'D') { get(_low); load_as(t, local_offset(i, t)); set(name(i, t)); } }
    for (int i = 0; i < b->stack->length(); i++) { char t = b->stack->at(i); if (t != 'H') { get(_top); load_as(t, stack_offset(i, t)); set(name(in_stack(i), t)); } }
    tree(_block_at.at(_entry));
    _dead = false;
    op(0x00);
    end();
  }
  static const int ROUNDS = 2000;
  void frame_size() { byte(0x41); _frame_size_at = _code.length(); for (int i = 0; i < 4; i++) byte(0); }
  // As InterpreterFrame::build. The arguments are where the stack ends.
  void make_frame() {
    int sp = _low, more = _max_locals - _m->size_of_parameters(), state = align_up((int)sizeof(BytecodeInterpreter), wordSize), words = more + 2 + state / wordSize + _max_stack;
    get(1); load(used_offset()); set(_used);
    get(1); load(sp_offset()); tee(sp);
    get(1); load(base_offset()); op(0x6b); i32(words * wordSize); op(0x48);
    get(_used); frame_size(); op(0x6a); tee(_top); i32(ZeroStack::native_limit()); op(0x4a); op(0x72);
    if_(); get(0); get(1); call(SIG_II, (address)jit_overflow); op(0x0f); end();
    get(1); get(_top); store(used_offset());
    // From here on, the frame's state is at parameter 0, and `sp` at its lowest word.
    get(sp); i32(words * wordSize); op(0x6b); set(sp);
    get(sp); i32(_max_stack * wordSize); op(0x6a); set(0);
    int fp = _max_stack * wordSize + state + wordSize;
    for (int i = 0; i < more; i++) { get(sp); i32(0); store(fp + (1 + i) * wordSize); }
    get(sp); get(1); load(top_offset()); store(fp);
    get(sp); i32(ZeroFrame::INTERPRETER_FRAME); store(fp - wordSize);
    get(1); get(sp); i32(fp); op(0x6a); store(top_offset());
#define STATE(name) in_bytes(byte_offset_of(BytecodeInterpreter, name))
    get(0); get(sp); i32(fp + _max_locals * wordSize); op(0x6a); store(STATE(_locals));
    get(0); i32((int)(intptr_t)_m()); store(STATE(_method));
    get(0); i32((int)(intptr_t)_m->method_holder()); load(in_bytes(Klass::java_mirror_offset())); load(0); store(STATE(_mirror));
    get(0); get(0); store(STATE(_self_link));
    get(0); i32(0); store(STATE(_prev_link));
    get(0); get(1); store(STATE(_thread));
    get(0); i32((int)(intptr_t)_m->code_base()); store(STATE(_bcp));
    get(0); i32((int)(intptr_t)_cache); store(STATE(_constants));
    get(0); i32(BytecodeInterpreter::method_resume); store(STATE(_msg));
    get(0); i32(0); store(STATE(_result._to_call._bcp_advance));
    get(0); i32(0); store(STATE(_result._to_call._callee));
    get(0); i32(0); store(STATE(_oop_temp));
    get(0); get(0); store(STATE(_monitor_base));
    get(0); get(0); store(STATE(_stack_base));
    get(0); get(0); i32(wordSize); op(0x6b); store(STATE(_stack));
    get(0); get(sp); i32(wordSize); op(0x6b); store(STATE(_stack_limit));
#undef STATE
    get(1); get(sp); store(sp_offset());
  }
  // The result takes the place of the arguments, and the frame is gone.
  void drop_frame(bool result) {
    get(1); get(1); load(top_offset()); load(0); store(top_offset());
    if (!result) return;
    int i = _stack.length() - 1; if (_stack.at(i).type == 'H') i--;
    char t = _stack.at(i).type;
    get(_low); i32((_max_locals - width(t)) * wordSize); op(0x6a); put(_stack.at(i), i);
    switch (_m->result_type()) { case T_BOOLEAN: i32(1); op(0x71); break; case T_BYTE: op(0xc0); break; case T_CHAR: i32(0xffff); op(0x71); break; case T_SHORT: op(0xc1); break; default: break; }
    store_as(t, 0);
  }
  void tree(int x) {
    // This uses the stack too.
    if (_depth > 150 || _why != nullptr) { fail("nested"); return; }
    _depth++;
    while (x >= 0 && !_blocks.at(x)->loop) x = within(x, _blocks.at(x)->children.length() - 1);
    if (x >= 0) loop(x);
    _depth--;
  }
  void loop(int x) {
    Block* b = _blocks.at(x);
    _dead = false;
    byte(0x03); byte(0x40);
    _labels.append(Label{x});
    // Loops without calls would never let anybody else run.
    enter(b); keep_before(); _bci = b->start;
    get(_rounds); i32(1); op(0x6b); tee(_rounds); op(0x45);
    if_(); i32(ROUNDS); set(_rounds); spill(_before, false); say_where(_bci, _before.length()); get(0); get(1); call(SIG_II, (address)jit_poll);
    if_(); leave(WasmJit::resume); end(); reread(); end();
    int y = within(x, b->children.length() - 1);
    if (y >= 0) tree(y);
    _dead = false;
    _labels.pop();
    end();
  }
  // The blocks below x that are reached in several ways each follow a WebAssembly block that they are the end of; the latest is outermost.
  // Returns that latest one, which comes next.
  int within(int x, int upto) {
    Block* b = _blocks.at(x);
    // children are in reverse postorder
    while (upto >= 0 && !_blocks.at(b->children.at(upto))->merge) upto--;
    if (upto < 0) { body(x); return -1; }
    int y = b->children.at(upto);
    _dead = false;
    byte(0x02); byte(0x40);
    _labels.append(Label{y});
    int inner = within(x, upto - 1);
    if (inner >= 0) tree(inner);
    _dead = false;
    _labels.pop();
    end();
    return y;
  }
  int depth_of(int block) { for (int i = _labels.length() - 1; i >= 0; i--) if (_labels.at(i).block == block) return _labels.length() - 1 - i; fail("label"); return 0; }
  bool has_label(int from, int to) { return _blocks.at(to)->order <= _blocks.at(from)->order || _blocks.at(to)->merge; }
  void go(int from, int to) { if (has_label(from, to)) { byte(0x0c); leb(depth_of(to)); } else tree(to); }
  void keep_before() { _before.clear(); _before.appendAll(&_stack); }

  void body(int x) {
    Block* b = _blocks.at(x);
    _dead = false;
    enter(b);
    BytecodeStream s(_m, b->start);
    while (_why == nullptr && s.next() != Bytecodes::_illegal) {
      _bci = s.bci();
      keep_before();
      if (ends_block(s.code())) { last(x, s); return; }
      step(s);
      if (_dead) return;
      if (s.next_bci() >= b->end) { settle_all(); go(x, _block_at.at(s.next_bci())); return; }
    }
  }
  void last(int x, const BytecodeStream& s) {
    Block* b = _blocks.at(x);
    int o = 0, slots = 1;
    switch (s.code()) {
      case Bytecodes::_goto: case Bytecodes::_goto_w: settle_all(); go(x, b->next.at(0)); return;
      case Bytecodes::_athrow: give_up(WasmJit::resume); return;
      case Bytecodes::_ireturn: case Bytecodes::_lreturn: case Bytecodes::_freturn: case Bytecodes::_dreturn: case Bytecodes::_areturn: case Bytecodes::_return: {
        // With locks, and where the VM wants to stop, the interpreter returns.
        if (_m->is_synchronized() || _m->has_monitor_bytecodes() || s.raw_code() == Bytecodes::_return_register_finalizer) { give_up(WasmJit::resume); return; }
        get(1); load(in_bytes(JavaThread::polling_word_offset())); i32((int)SafepointMechanism::poll_bit()); op(0x71); give_up_if();
        if (_direct) { drop_frame(s.code() != Bytecodes::_return); leave(WasmJit::finished); return; }
        int depth = 0;
        if (s.code() != Bytecodes::_return) { int i = _stack.length() - 1; if (_stack.at(i).type == 'H') i--; char t = _stack.at(i).type; get(_top); put(_stack.at(i), i); store_as(t, stack_offset(0, t)); depth = width(t); }
        say_where(_bci, depth);
        leave(WasmJit::finished);
        return;
      }
      case Bytecodes::_tableswitch: {
        address t = switch_table(s.bcp());
        jint low = Bytes::get_Java_u4(t + 4), n = b->next.length() - 1;
        int i = _stack.length() - 1; Value v = _stack.pop(); settle_all();
        put(v, i); if (low) { i32(low); op(0x6b); }
        byte(0x0e); leb(n); for (int k = 1; k <= n; k++) leb(depth_of(b->next.at(k))); leb(depth_of(b->next.at(0)));
        return;
      }
      case Bytecodes::_lookupswitch: {
        address t = switch_table(s.bcp());
        int n = b->next.length() - 1, i = _stack.length() - 1; Value v = _stack.pop(); settle_all();
        put(v, i); set(C());
        if (n > 0) search(b, t, 1, n);
        byte(0x0c); leb(depth_of(b->next.at(0)));
        return;
      }
      case Bytecodes::_ifeq: o = 0x46; break; case Bytecodes::_ifne: o = 0x47; break; case Bytecodes::_iflt: o = 0x48; break; case Bytecodes::_ifge: o = 0x4e; break; case Bytecodes::_ifgt: o = 0x4a; break; case Bytecodes::_ifle: o = 0x4c; break;
      case Bytecodes::_ifnull: o = 0x46; break; case Bytecodes::_ifnonnull: o = 0x47; break;
      case Bytecodes::_if_icmpeq: case Bytecodes::_if_acmpeq: o = 0x46; slots = 2; break; case Bytecodes::_if_icmpne: case Bytecodes::_if_acmpne: o = 0x47; slots = 2; break;
      case Bytecodes::_if_icmplt: o = 0x48; slots = 2; break; case Bytecodes::_if_icmpge: o = 0x4e; slots = 2; break; case Bytecodes::_if_icmpgt: o = 0x4a; slots = 2; break; case Bytecodes::_if_icmple: o = 0x4c; slots = 2; break;
      default: fail("end"); return;
    }
    int from = _stack.length() - slots;
    for (int i = 0; i < from; i++) settle(i);
    operands(slots);
    if (slots == 1) { if (o == 0x46) op(0x45); else if (o != 0x47) { i32(0); op(o); } } else op(o);
    int otherwise = b->next.at(0), taken = b->next.at(1);
    if (has_label(x, taken)) { byte(0x0d); leb(depth_of(taken)); go(x, otherwise); return; }
    if_(); _labels.append(Label{-1});
    tree(taken);
    _dead = false;
    _labels.pop(); end();
    go(x, otherwise);
  }
  // The keys are sorted.
  void search(Block* b, address t, int from, int to) {
    if (to - from < 4) { for (int k = from; k <= to; k++) { get(C()); i32((jint)Bytes::get_Java_u4(t + 8 * k)); op(0x46); byte(0x0d); leb(depth_of(b->next.at(k))); } return; }
    int middle = (from + to) / 2;
    get(C()); i32((jint)Bytes::get_Java_u4(t + 8 * middle)); op(0x4c);
    if_(); _labels.append(Label{-1}); search(b, t, from, middle); else_(); search(b, t, middle + 1, to); _labels.pop(); end();
  }

  // ---- The module ----
  static void text(GrowableArray<u1>& to, const char* s) { leb(to, (uint32_t)strlen(s)); for (; *s; s++) to.append((u1)*s); }
  static void section(GrowableArray<u1>& to, int id, const GrowableArray<u1>& body) { to.append((u1)id); leb(to, body.length()); to.appendAll(&body); }
  void finish(GrowableArray<u1>& m) {
    const u1 magic[] = {0, 'a', 's', 'm', 1, 0, 0, 0};
    for (u1 b : magic) m.append(b);
    { GrowableArray<u1> s; const char* types[SIG_COUNT] = {"ii", "iii", "iiii", "ff", "dd"}; leb(s, SIG_COUNT);
      for (const char* t : types) { u1 w = *t == 'f' ? F32 : *t == 'd' ? F64 : I32; s.append(0x60); leb(s, (uint32_t)strlen(t)); for (; *t; t++) s.append(w); s.append(1); s.append(w); } section(m, 1, s); }
    { GrowableArray<u1> s; s.append(2); text(s, "env"); text(s, "memory"); s.append(2); s.append(0); s.append(0); text(s, "env"); text(s, "table"); s.append(1); s.append(0x70); s.append(0); s.append(0); section(m, 2, s); }
    { GrowableArray<u1> s; s.append(1); s.append(SIG_II); section(m, 3, s); }
    { GrowableArray<u1> s; s.append(1); text(s, "f"); s.append(0); s.append(0); section(m, 7, s); }
    GrowableArray<u1> f;
    leb(f, _wasm_locals.length());
    for (int i = 0; i < _wasm_locals.length(); i++) { f.append(1); f.append((u1)_wasm_locals.at(i)); }
    f.appendAll(&_code);
    GrowableArray<u1> s; s.append(1); leb(s, f.length()); s.appendAll(&f);
    section(m, 10, s);
  }
};

static WasmJitCode* code_for(Method* m, int bci, JavaThread* thread) {
  WasmJitCode* c = m->jit_code();
  while (c != nullptr && c->_bci != bci) c = c->_next;
  if (c != nullptr && c->_place != 0) {
    // What was not resolved then is now: once more, with that. Some things never are, so not for ever.
    if (c->_unresolved < 20 || c->_versions >= 5) return c;
    ure_code_release(c->_place);
  } else if (c != nullptr) return c;
  else {
    c = new WasmJitCode();
    c->_bci = bci; c->_versions = 0; c->_next = m->jit_code();
    m->set_jit_code(c);
  }
  bool direct = bci == 0 && !m->is_synchronized();
  if (direct) m->set_jit_place(0);
  c->_place = 0; c->_unresolved = 0; c->_versions++;
  ResourceMark rm(thread);
  methodHandle mh(thread, m);
  WasmCompiler compiler(mh, bci, thread);
  int place = compiler.compile();
  if (TraceWasmJit) tty->print_cr("%s %s @ %d%s%s", place > 0 ? "compiled" : "not compiled", m->external_name(), bci, compiler.why() ? ": " : "", compiler.why() ? compiler.why() : "");
  if (place > 0) { c->_place = place; if (direct) m->set_jit_place(place); }
  else m->set_jit_count(-100000);
  return c;
}
typedef int (*Compiled)(interpreterState, JavaThread*);

bool WasmJit::prepare(Method* m, JavaThread* thread) { return !m->is_synchronized() && code_for(m, 0, thread)->_place != 0; }
void WasmJit::call(Method* m, JavaThread* thread) {
  ZeroStack* stack = thread->zero_stack();
  intptr_t* sp = stack->sp();
  int r = ((Compiled)(intptr_t)m->jit_place())(nullptr, thread);
  if (r == finished) stack->set_sp(sp + m->size_of_parameters() - type2size[m->result_type()]);
  else if (r != overflow) finish(r, thread);
}
void WasmJit::finish(int status, JavaThread* thread) {
  interpreterState istate = thread->top_zero_frame()->as_interpreter_frame()->interpreter_state();
  if (status == unresolved) {
    Method* m = istate->method();
    for (WasmJitCode* c = m->jit_code(); c != nullptr; c = c->_next) if (c->_bci == 0) { if (++c->_unresolved >= 20) code_for(m, 0, thread); break; }
  }
  ZeroInterpreter::main_loop(0, thread);
}
bool WasmJit::enter(interpreterState istate, JavaThread* thread) {
  Method* m = istate->method();
  if (LockingMode == LM_LEGACY || code_for(m, 0, thread)->_place == 0) return false;
  // As the interpreter does at a method's entry.
  thread->set_do_not_unlock_if_synchronized(true);
  BasicObjectLock* mon = &istate->monitor_base()[-1];
  mon->set_obj(m->is_static() ? m->constants()->pool_holder()->java_mirror() : *(oop*)istate->locals());
  thread->set_last_Java_frame();
  InterpreterRuntime::monitorenter(thread, mon);
  thread->set_last_Java_frame();
  if (thread->has_pending_exception()) { istate->set_msg(BytecodeInterpreter::method_resume); istate->set_bcp_advance(0); return false; }
  thread->set_do_not_unlock_if_synchronized(false);
  return run(istate, 0, thread);
}
bool WasmJit::run(interpreterState istate, int bci, JavaThread* thread) {
  Method* m = istate->method();
  // The start of a method can be where a loop starts too, but its code makes a frame of its own.
  if (bci == 0 && !m->is_synchronized()) return false;
  WasmJitCode* c = code_for(m, bci, thread);
  if (c->_place == 0) return false;
  int r = ((Compiled)(intptr_t)c->_place)(istate, thread);
  if (r == finished) { istate->set_msg(BytecodeInterpreter::return_from_method); return true; }
  if (r == unresolved) c->_unresolved++;
  istate->set_msg(BytecodeInterpreter::method_resume);
  istate->set_bcp_advance(0);
  thread->set_last_Java_frame();
  return false;
}
void WasmJit::release(Method* m) {
  for (WasmJitCode* c = m->jit_code(); c != nullptr;) { WasmJitCode* next = c->_next; if (c->_place > 0) ure_code_release(c->_place); delete c; c = next; }
  m->set_jit_code(nullptr); m->set_jit_place(0);
}
#endif // __wasm__
