// Process worker. Appended to the wasm-bindgen output of crates/runtime.
// Only what Rust cannot express lives here: instantiating the program and JSPI wrapping.
onmessage = async e => {
 try {
  const { runtime, program, init, port, shared, memory } = e.data;
  onmessage = null;
  wasm_bindgen.initSync({ module: runtime });
  const proc = new wasm_bindgen.Process(init, port, shared), suspend = !shared, imports = {}, missing = [];
  for (const { module, name, kind } of WebAssembly.Module.imports(program)) {
    const into = imports[module] ??= {}, id = kind === 'function' ? proc.import_id(module, name) : -1;
    if (kind === 'memory' && memory) into[name] = memory;
    else if (id < 0) missing.push(`${module}.${name}`);
    else { const f = (...args) => proc.call(id, args); into[name] = suspend ? new WebAssembly.Suspending(f) : f; }
  }
  try {
    if (missing.length) throw new Error(`this program needs functions URE does not provide: ${missing.join(', ')}`);
    const { exports } = await WebAssembly.instantiate(program, imports), thread = proc.thread();
    proc.set_memory(memory ?? exports.memory);
    const entry = thread ? exports.wasi_thread_start : exports._start;
    if (!entry) throw new Error(`this module has no ${thread ? 'wasi_thread_start' : '_start'} function, so it is a library, not a program`);
    // Programs that block instead of being suspended get such a stack as well, because it is about twice as large as a worker's own.
    await (WebAssembly.promising ? WebAssembly.promising(entry) : entry)(...(thread ?? []));
    proc.finished();
  } catch (err) { proc.crashed(String(err?.message ?? err)); }
 // Reaches the kernel as an error event: this worker could not even start its own code, or is stopping.
 } catch (err) { if (err?.message !== 'process ended') setTimeout(() => { throw err; }); }
};
