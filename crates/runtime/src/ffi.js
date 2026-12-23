// libffi's calls and made functions (sdk/ffi/ffi.c). crates/runtime/src/ffi.rs makes a small module for each signature, whose one
// function goes into the program's table. A process made by fork has a table of its own, without them.
const foreign = (x, memory) => {
  const table = x.__indirect_function_table, modules = new Map(), through = new Map(), free = [], text = new TextDecoder();
  const signature = (at, n) => text.decode(new Uint8Array(memory.buffer, at >>> 0, n).slice());
  const module = (stub, s) => { const k = (stub ? 's' : 't') + s; let m = modules.get(k); if (!m) { const b = wasm_bindgen.ffi_module(stub, s); if (!b) throw new Error(`no such signature: ${s}`); modules.set(k, m = new WebAssembly.Module(b)); } return m; };
  const room = () => free.length ? free.pop() : table.grow(1);
  const attempt = f => { if (!table) return -1; try { return f(); } catch { return -1; } };
  const env = more => ({ env: { memory, table, ...more } });
  return {
    // The place in the table of a function that calls functions of this signature.
    ffi_through: (at, n) => attempt(() => { const s = signature(at, n); let i = through.get(s); if (i === undefined) { i = room(); table.set(i, new WebAssembly.Instance(module(false, s), env()).exports.f); through.set(s, i); } return i; }),
    // A place for a function that ffi_make makes later.
    ffi_reserve: () => attempt(room),
    ffi_make: (at, n, place, data, entry) => attempt(() => {
      if (!x.__stack_pointer) return -1;
      const i32 = v => new WebAssembly.Global({ value: 'i32' }, v);
      table.set(place, new WebAssembly.Instance(module(true, signature(at, n)), env({ sp: x.__stack_pointer, data: i32(data), entry: i32(entry) })).exports.f);
      return 0;
    }),
    // A function that the program wrote itself as WebAssembly, such as Java's compiler (sdk/java): the export `f` of a module.
    ffi_code: (at, n) => attempt(() => {
      let f;
      try { f = new WebAssembly.Instance(new WebAssembly.Module(new Uint8Array(memory.buffer, at >>> 0, n).slice()), env()).exports.f; } catch (e) { console.warn(`a program made code that does not work: ${e.message}`); throw e; }
      const i = room(); table.set(i, f); return i;
    }),
    ffi_release: place => { if (table && place > 0) { table.set(place, null); free.push(place); } },
  };
};
