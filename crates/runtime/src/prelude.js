// Process worker. Appended to the wasm-bindgen output of crates/runtime.
// Only what Rust cannot express lives here: instantiating the program, JSPI wrapping, and fork.
onmessage = async e => {
 try {
  const { runtime, program, init, port, shared, memory, image } = e.data;
  onmessage = null;
  wasm_bindgen.initSync({ module: runtime });
  const proc = new wasm_bindgen.Process(init, port, shared), suspend = !shared, imports = {}, missing = [];
  let x, dl, forking = 0, forked = 0, handling = 0;
  // Fork: the program's calls return one by one, which Asyncify records at `at`. Then both processes call everything again.
  // Where the program was not built for this (no Asyncify), or a signal handler asks, there is no way back to the same point.
  const fork = at => {
    if (!x.asyncify_start_unwind || !x.__stack_pointer || handling) return -52;
    if (x.asyncify_get_state() === 2) { x.asyncify_stop_rewind(); return forked; }
    new Uint32Array(x.memory.buffer, at, 2).set([at + 8, x.__stack_pointer.value]);
    x.asyncify_start_unwind(forking = at);
    return 0;
  };
  // Memory without the unused part of the stack, after its size and the length of the first part.
  const pack = (at, stack) => {
    const all = new Uint8Array(x.memory.buffer), used = new Uint32Array(all.buffer, at, 1)[0], b = new Uint8Array(12 + used + all.length - stack);
    new Uint32Array(b.buffer, 0, 3).set([all.length, used, at]);
    b.set(all.subarray(0, used), 12); b.set(all.subarray(stack), 12 + used);
    return b;
  };
  const unpack = (b, stack) => {
    const [size, used, at] = new Uint32Array(b.buffer, 0, 3);
    x.memory.grow((size - x.memory.buffer.byteLength) / 65536);
    const all = new Uint8Array(x.memory.buffer);
    all.set(b.subarray(12, 12 + used)); all.set(b.subarray(12 + used), stack);
    x.__stack_pointer.value = stack;
    x.asyncify_start_rewind(at);
  };
  const host = (module, name) => {
    if (module === 'ure_v0' && name.startsWith('dl_')) return (...args) => (dl ??= libraries(x, host))[name](...args);
    const id = proc.import_id(module, name), f = (...args) => proc.call(id, args);
    return id < 0 ? null : name === 'fork' ? fork : suspend ? new WebAssembly.Suspending(f) : f;
  };
  for (const { module, name, kind } of WebAssembly.Module.imports(program)) {
    const f = kind === 'function' ? host(module, name) : kind === 'memory' ? memory : null;
    if (f) (imports[module] ??= {})[name] = f; else missing.push(`${module}.${name}`);
  }
  try {
    if (missing.length) throw new Error(`this program needs functions URE does not provide: ${missing.join(', ')}`);
    x = (await WebAssembly.instantiate(program, imports)).exports;
    const thread = proc.thread(), stack = proc.forked();
    proc.set_memory(memory ?? x.memory);
    // Programs that block instead of being suspended get such a stack as well, because it is about twice as large as a worker's own.
    const own = f => WebAssembly.promising ? WebAssembly.promising(f) : f;
    if (x.ure_signals) {
      const f = suspend ? WebAssembly.promising(x.ure_signals) : x.ure_signals;
      proc.set_handlers(suspend ? async () => { handling++; try { return await f(); } finally { handling--; } } : () => { handling++; try { return f(); } finally { handling--; } });
    }
    const entry = thread ? x.wasi_thread_start : x._start;
    if (!entry) throw new Error(`this module has no ${thread ? 'wasi_thread_start' : '_start'} function, so it is a library, not a program`);
    if (image) unpack(image, stack);
    for (const run = own(entry);;) {
      await run(...(thread ?? []));
      if (!forking) break;
      x.asyncify_stop_unwind();
      const sp = x.__stack_pointer.value;
      forked = await proc.fork(sp, pack(forking, sp));
      x.asyncify_start_rewind(forking);
      forking = 0;
    }
    proc.finished();
  } catch (err) { proc.crashed(String(err?.message ?? err)); }
 // Reaches the kernel as an error event: this worker could not even start its own code, or is stopping.
 } catch (err) { if (err?.message !== 'process ended') setTimeout(() => { throw err; }); }
};
