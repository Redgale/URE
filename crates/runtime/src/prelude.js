// Process worker. Appended to the wasm-bindgen output of crates/runtime.
// Only what Rust cannot express lives here: instantiating the program, JSPI wrapping, and fork.
// First only the runtime, so that this worker is ready when a program comes. Whatever is wrong with it shows then.
onmessage = e => { try { wasm_bindgen.initSync({ module: e.data.runtime }); } catch {} onmessage = start; };
const start = async e => {
 try {
  const { runtime, program, init, port, shared, memory, image } = e.data;
  onmessage = null;
  wasm_bindgen.initSync({ module: runtime });
  const proc = new wasm_bindgen.Process(init, port, shared), imports = {}, missing = [], needs = WebAssembly.Module.imports(program);
  // Threads need suspending even where other programs simply block. Every Linux program can wait for one; only some make them.
  const linux = needs.some(i => i.module === 'linux'), shared_libraries = needs.some(i => i.module === 'env' && i.kind === 'function') ? named(program) : null;
  const threaded = needs.some(i => i.module === 'ure_v0' && (shared && linux ? i.name === 'thread_start' : i.name.startsWith('thread_'))), suspend = !shared || (threaded && !!WebAssembly.Suspending);
  // Libraries whose thread-local variables each thread has its own copy of (dl.js, threads.js).
  const tls = [], own = threaded && suspend ? threads(() => x, proc, tls, (f, ...args) => again(f, args)) : null, lone = alone(proc);
  let x, dl, ffi, gpu, modules, deeper = 0, forking = 0, cut = 0, forked = 0, handling = 0, size = 0;
  // Fork: the calls of the thread that asks return one by one, which Asyncify records at `at`. Then both processes call everything again.
  // What the first thread's stack has free is not copied (`cut`).
  // Where the program was not built for this (no Asyncify), or a signal handler asks, there is no way back to the same point: ENOSYS, in the numbers of either kind of program.
  // Asyncify does not know the functions of libraries, so there is no way back through them. They are in modules of their own, as the browser's
  // list of calls shows.
  const among = () => {
    const most = Error.stackTraceLimit; Error.stackTraceLimit = Infinity;
    const calls = new Error().stack.split('\n').filter(l => l.includes('wasm-function[')).map(l => l.replace(/^.*?(\(|@|at )(?=[^(@]*wasm-function\[)/, '').replace(/:?wasm-function\[.*/, ''));
    Error.stackTraceLimit = most;
    return new Set(calls).size > 1;
  };
  let kept = Infinity;
  const fork = at => {
    // A function that holds a caught exception cannot be left (crates/casts/src/fork.rs). Those that it calls have their place below its own.
    const held = x.__ure_unforkable?.value >>> 0;
    if (!x.asyncify_start_unwind || !x.__stack_pointer || held && x.__stack_pointer.value >>> 0 <= held || handling || deeper || dl && among()) return linux ? -38 : -52;
    if (x.asyncify_get_state() === 2) { x.asyncify_stop_rewind(); return forked; }
    new Uint32Array(x.memory.buffer, at, 2).set([at + 8, cut = Math.min(own?.free() ?? x.__stack_pointer.value, kept)]);
    x.asyncify_start_unwind(forking = at);
    return 0;
  };
  // Memory without the unused part of the stack, and what the runtime knows. Before them: the memory's size, the lengths of the first part and
  // of what the runtime knows, where the calls are, which thread's they are, and where the stack pointer is once all calls have returned. For most programs that is
  // where fork was called; those that see the browser's frames (`xtask frames`) move it on their way back, and again on their way in.
  const pack = (at, stack) => {
    const all = new Uint8Array(x.memory.buffer), used = new Uint32Array(all.buffer, at, 1)[0], known = proc.known(), b = new Uint8Array(24 + known.length + used + all.length - stack);
    new Uint32Array(b.buffer, 0, 6).set([all.length, used, at, known.length, own?.current() ?? 0, x.__stack_pointer.value]);
    b.set(known, 24); b.set(all.subarray(0, used), 24 + known.length); b.set(all.subarray(stack), 24 + known.length + used);
    return [b, dl?.keep(size)];
  };
  const unpack = ([b, loaded], stack) => {
    const [length, used, at, known, thread, pointer] = new Uint32Array(b.buffer, 0, 6), from = 24 + known;
    proc.learn(b.subarray(24, from));
    x.memory.grow((length - x.memory.buffer.byteLength) / 65536);
    const rest = loaded && (dl = libraries(x, host, tls, shared_libraries)).again(loaded), all = new Uint8Array(x.memory.buffer);
    all.set(b.subarray(from, from + used)); all.set(b.subarray(from + used), stack);
    // The child's only thread has its stack elsewhere. What was on the first one's stays, for whoever has a pointer to it.
    if (thread) { kept = stack; const base = x.ure_thread_enter(thread); if (x.__tls_base) x.__tls_base.value = base; }
    x.__stack_pointer.value = pointer; rest?.();
    x.asyncify_start_rewind(at);
    return thread;
  };
  // Runs a thread from its first function, once more after each fork.
  const again = async (run, args) => {
    for (;;) {
      await run(...args);
      if (!forking) return;
      x.asyncify_stop_unwind();
      forked = await proc.fork(cut, pack(forking, cut));
      x.asyncify_start_rewind(forking);
      forking = 0;
    }
  };
  const host = (module, name) => {
    if (module === 'ure_v0' && name.startsWith('dl_')) return (...args) => (dl ??= libraries(x, host, tls, shared_libraries))[name](...args);
    if (module === 'env') return shared_libraries && Object.hasOwn(shared_libraries.calls, name) ? shared_libraries.calls[name] : null;
    if (module === 'ure_v0' && name.startsWith('ffi_')) return (...args) => (ffi ??= foreign(x, memory ?? x.memory))[name](...args);
    const pausing = f => suspend ? new WebAssembly.Suspending(f) : f;
    // OpenGL ES and EGL (gl.js). Only showing a picture waits, for the page; GL's other calls are the worker's own.
    if (module === 'ure_gl') {
      const g = gpu ??= graphics(() => memory ?? x.memory, proc, () => own?.current() ?? 0), f = g[name];
      if (!f) return () => g.missing(name);
      if (name !== 'eglSwapBuffers') return f;
      return pausing((...args) => { const r = f(...args); return r instanceof Promise && own?.several() ? own.during(r, 10) : r; });
    }
    if (module === 'ure_v0' && name in lone) { const f = (own?.calls ?? lone)[name]; return name === 'thread_start' || name === 'thread_wake' || name === 'thread_interrupt' || name === 'thread_ms' ? f : pausing(f); }
    if (module === 'linux' && name.startsWith('embed_')) return (modules ??= embedded(() => x, suspend))[name];
    // A new stack, while the one that asks for it waits (sdk/musl/src/ure/stack.c). Not from handlers that the browser cannot suspend.
    if (module === 'linux' && name === 'deeper') return WebAssembly.promising && WebAssembly.Suspending ? new WebAssembly.Suspending((f, arg) => handling && !suspend ? -1 : (deeper++, WebAssembly.promising(x.__ure_run)(f, arg).then(() => 0).finally(() => deeper--))) : () => -1;
    const id = proc.import_id(module, name), patience = PATIENCE[name], waits = module === 'linux' && name.startsWith('syscall') ? n => LINUX_WAITS.has(n) ? 0 : 10 : () => patience;
    if (id < 0) return null;
    if (name === 'fork') return fork;
    if (!own) return pausing((...args) => proc.call(id, 0, args));
    if (name === 'poll_signals') return pausing((...args) => own.overdue() ? own.calls.thread_yield().then(() => 0) : proc.call(id, own.current(), args));
    return pausing((...args) => { if (own.overdue()) x.ure_thread_hurry(); const r = proc.call(id, own.current(), args), ms = waits(args[0]); return !(r instanceof Promise) ? r : !own.several() ? own.still(r) : ms !== undefined ? own.during(r, ms) : r; });
  };
  for (const { module, name, kind } of needs) {
    const f = kind === 'function' ? host(module, name) : kind === 'memory' ? memory : null;
    if (f) (imports[module] ??= {})[name] = f; else missing.push(`${module}.${name}`);
  }
  try {
    if (missing.length) throw new Error(`this program needs functions URE does not provide: ${missing.join(', ')}`);
    // A worker may do this at once; the asynchronous way takes a detour through other threads.
    x = new WebAssembly.Instance(program, imports).exports;
    size = x.__indirect_function_table?.length ?? 0;
    const thread = proc.thread(), stack = proc.forked();
    proc.set_memory(memory ?? x.memory);
    // Programs that block instead of being suspended get such a stack as well, because it is about twice as large as a worker's own.
    const roomy = f => WebAssembly.promising ? WebAssembly.promising(f) : f;
    if (x.ure_signals) {
      const f = suspend ? WebAssembly.promising(x.ure_signals) : x.ure_signals;
      const run = async () => { handling++; try { return await f(); } finally { handling--; } };
      proc.set_handlers(own ? id => own.handle(id, run) : suspend ? run : () => { handling++; try { return f(); } finally { handling--; } });
    }
    const entry = thread ? x.wasi_thread_start : x._start;
    if (!entry) throw new Error(`this module has no ${thread ? 'wasi_thread_start' : '_start'} function, so it is a library, not a program`);
    // The child of another thread than the first goes on in that one's functions; here, it is the first.
    const from = image ? unpack(image, stack) : 0;
    await (from ? again(roomy(x.ure_thread_run), [from]) : again(roomy(entry), thread ?? []));
    proc.finished();
  } catch (err) { proc.crashed(String(err?.message ?? err)); }
 // Reaches the kernel as an error event: this worker could not even start its own code, or is stopping.
 } catch (err) { if (err?.message !== 'process ended') setTimeout(() => { throw err; }); }
};
