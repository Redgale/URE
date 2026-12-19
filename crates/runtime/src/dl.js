// Shared libraries, as WebAssembly's tool conventions describe them ("dylink.0"). sdk/libc/dl.c finds, reads and initialises them.
// They work on the program's memory and table. `x` is the program, `host(module, name)` makes the imports that URE provides.
const libraries = (x, host) => {
  const libs = [{ symbols: x, base: 0, global: true, needs: [] }], places = new Map(), tags = {}, text = new TextDecoder();
  const table = x.__indirect_function_table;
  let error = '';
  const bytes = (at, n) => new Uint8Array(x.memory.buffer, at, n), words = (at, list) => new Int32Array(x.memory.buffer, at, list.length).set(list);
  const attempt = f => { try { return f(); } catch (e) { error = String(e?.message ?? e); return -1; } };
  const put = (s, at, size) => { const b = new TextEncoder().encode(s).subarray(0, size - 1); bytes(at, b.length).set(b); bytes(at + b.length, 1)[0] = 0; return b.length; };
  // A function has one address everywhere, so that comparing addresses works.
  const scan = (from, to) => { for (let i = from; i < to; i++) { const f = table.get(i); if (f && !places.has(f)) places.set(f, i); } };
  const place = f => { let at = places.get(f); if (at === undefined) { at = table.grow(1); table.set(at, f); places.set(f, at); } return at; };
  const has = (lib, name) => Object.hasOwn(lib.symbols, name);
  const address = (lib, name) => { const s = lib.symbols[name]; return typeof s === 'function' ? place(s) : s.value + lib.base; };
  // Where a library looks: in itself, the program, libraries loaded for everyone, and those it names.
  const scope = lib => { const all = new Set([...(lib.symbols ? [lib] : []), ...libs.filter(l => l.global && l.symbols)]), add = l => l.needs.forEach(n => { if (!all.has(n)) { all.add(n); add(n); } }); add(lib); return all; };
  const find = (lib, name) => { for (const l of scope(lib)) if (has(l, name)) return l; };
  const describe = module => {
    const d = { size: 0, align: 0, table: 0, needed: [], weak: new Set() }, [section] = WebAssembly.Module.customSections(module, 'dylink.0');
    if (!section) throw new Error('this is a program, not a library');
    const b = new Uint8Array(section); let i = 0;
    const leb = () => { let v = 0, s = 0, c; do { c = b[i++]; v |= (c & 127) << s; s += 7; } while (c & 128); return v >>> 0; }, name = () => { const n = leb(); return text.decode(b.subarray(i, i += n)); };
    while (i < b.length) {
      const kind = b[i++], end = leb() + i;
      if (kind === 1) { d.size = leb(); d.align = leb(); d.table = leb(); }
      else if (kind === 2) for (let n = leb(); n--;) d.needed.push(name());
      else if (kind === 4) for (let n = leb(); n--;) { name(); const symbol = name(); if (leb() & 1) d.weak.add(symbol); }
      i = end;
    }
    return d;
  };
  return {
    dl_error: (at, size) => put(error, at, size),
    // Returns the library's number. out: the size and alignment of its variables, and how many other libraries it names.
    dl_open: (at, n, out) => attempt(() => {
      if (!table || !x.__stack_pointer || !has(libs[0], 'malloc')) throw new Error('the program was built without -rdynamic, which loading libraries needs');
      if (x.memory.buffer instanceof (globalThis.SharedArrayBuffer ?? class {})) throw new Error('programs with threads cannot load libraries');
      const b = bytes(at, n).slice();
      if (n < 8 || new DataView(b.buffer).getUint32(0) !== 0x0061736d) throw new Error(n > 4 && b[0] === 0x7f && b[1] === 0x45 ? 'this is native machine code for Linux, which URE never emulates; it must be rebuilt for WebAssembly' : 'not a WebAssembly library');
      const module = new WebAssembly.Module(b), d = describe(module);
      words(out, [d.size, d.align, d.needed.length]);
      return libs.push({ module, ...d, needs: [], global: false }) - 1;
    }),
    dl_needed: (lib, i, at, size) => put(libs[lib].needed[i], at, size),
    dl_needs: (lib, other) => { libs[lib].needs.push(libs[other]); },
    // Links a library whose variables go to `base`. out: addresses of two functions to call, or 0: one that fills in addresses, then its constructors.
    dl_link: (id, base, global, out) => attempt(() => {
      const lib = libs[id], imports = {}, later = [], missing = new Set(), weak = name => { if (!lib.weak.has(name)) missing.add(name); };
      if (places.size === 0) scan(0, table.length);
      const first = lib.table ? table.grow(lib.table) : 0, constant = value => new WebAssembly.Global({ value: 'i32' }, value);
      lib.base = base;
      for (const { module, name, kind } of WebAssembly.Module.imports(lib.module)) {
        const into = imports[module] ??= {};
        if (module.startsWith('GOT.')) { into[name] = new WebAssembly.Global({ value: 'i32', mutable: true }, 0); later.push([name, into[name]]); }
        else if (module !== 'env') { const f = kind === 'function' && host(module, name); if (f) into[name] = f; else missing.add(`${module}.${name}`); }
        else if (name === 'memory') into[name] = x.memory;
        else if (name === '__indirect_function_table') into[name] = table;
        else if (name === '__stack_pointer') into[name] = x.__stack_pointer;
        else if (name === '__memory_base') into[name] = constant(base);
        else if (name === '__table_base') into[name] = constant(first);
        else if (kind === 'tag') into[name] = find(lib, name)?.symbols[name] ?? (tags[name] ??= new WebAssembly.Tag({ parameters: ['i32'] }));
        else { const l = find(lib, name); if (l) into[name] = l.symbols[name]; else { weak(name); into[name] = () => { throw new Error(`${name} is not there`); }; } }
      }
      const fail = () => { if (missing.size) { libs[id] = { needs: [] }; throw new Error(`undefined symbol: ${[...missing].join(', ')}`); } };
      fail();
      lib.symbols = new WebAssembly.Instance(lib.module, imports).exports;
      lib.module = null;
      if (has(lib, '__tls_base')) lib.symbols.__tls_base.value += base;
      scan(first, first + lib.table);
      for (const [name, g] of later) { const l = find(lib, name); if (l) g.value = address(l, name); else weak(name); }
      fail();
      lib.global = !!global;
      words(out, ['__wasm_apply_data_relocs', '__wasm_call_ctors'].map(n => has(lib, n) ? place(lib.symbols[n]) : 0));
      return 0;
    }),
    dl_global: lib => { libs[lib].global = true; },
    // lib -1: everything that is loaded for everyone.
    dl_sym: (id, at, n) => attempt(() => {
      const name = text.decode(bytes(at, n).slice());
      if (places.size === 0 && table) scan(0, table.length);
      const l = id <= 0 ? libs.find(l => l.global && l.symbols && has(l, name)) : [libs[id], ...libs[id].needs].find(l => l.symbols && has(l, name));
      if (!l || !table) throw new Error(`undefined symbol: ${name}`);
      return address(l, name);
    }),
  };
};
