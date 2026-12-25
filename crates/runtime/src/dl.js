// Shared libraries, as WebAssembly's tool conventions describe them ("dylink.0"). sdk/libc/dl.c finds, reads and initialises them.
// They work on the program's memory and table. `x` is the program, `host(module, name)` makes the imports that URE provides.
// `tls` lists the libraries whose thread-local variables each thread has its own copy of (sdk/libc/threads.c), for threads.js.
// `named` is what a program has that names libraries itself (below).
const libraries = (x, host, tls = [], named = null) => {
  const libs = [{ symbols: x, base: 0, global: true, needs: [], needed: named?.needed ?? [], folders: named?.folders ?? [] }], places = new Map(), tags = {}, text = new TextDecoder();
  const table = x.__indirect_function_table;
  let error = '';
  const bytes = (at, n) => new Uint8Array(x.memory.buffer, at >>> 0, n), words = (at, list) => new Int32Array(x.memory.buffer, at >>> 0, list.length).set(list);
  const attempt = f => { try { return f(); } catch (e) { error = String(e?.message ?? e); return -1; } };
  const put = (s, at, size) => { const b = new TextEncoder().encode(s).subarray(0, size - 1); bytes(at, b.length).set(b); bytes(at + b.length, 1)[0] = 0; return b.length; };
  // A function has one address everywhere, so that comparing addresses works.
  const scan = (from, to) => { for (let i = from; i < to; i++) { const f = table.get(i); if (f && !places.has(f)) places.set(f, i); } };
  const place = f => { let at = places.get(f); if (at === undefined) { at = table.grow(1); table.set(at, f); places.set(f, at); } return at; };
  const has = (lib, name) => Object.hasOwn(lib.symbols, name);
  // Where a library's thread-local variables start: __tls_ours since URE's cc renames it (usi::module::LIBRARY_TLS), __tls_base before.
  const tlsBase = lib => has(lib, '__tls_ours') ? lib.symbols.__tls_ours : has(lib, '__tls_base') ? lib.symbols.__tls_base : null;
  // One of gl.js's functions where a function's address goes: a module that imports it and exports it again turns it into a
  // WebAssembly function, which the table can hold. GL_TYPES (gl-types.js) has its type (ADR 0025).
  const graphics = new Map(), leb = n => { const b = []; do { let v = n & 127; n >>>= 7; if (n) v |= 128; b.push(v); } while (n); return b; };
  const glAddress = name => {
    let at = graphics.get(name);
    if (at === undefined) {
      const [params, result] = GL_TYPES[name].split(':'), code = { i: 0x7f, j: 0x7e, f: 0x7d }, types = s => [s.length, ...[...s].map(c => code[c])];
      const section = (id, body) => [id, ...leb(body.length), ...body];
      const bytes = [0, 0x61, 0x73, 0x6d, 1, 0, 0, 0, ...section(1, [1, 0x60, ...types(params), ...types(result)]), ...section(2, [1, 1, 0x65, 1, 0x66, 0, 0]), ...section(7, [1, 1, 0x66, 0, 0])];
      const f = new WebAssembly.Instance(new WebAssembly.Module(new Uint8Array(bytes)), { e: { f: host('ure_gl', name) } }).exports.f;
      graphics.set(name, at = place(f));
    }
    return at;
  };
  const address = (lib, name) => { const s = lib.symbols[name]; return typeof s === 'function' ? place(s) : s.value + lib.base; };
  // Where a library looks: in itself, the program, libraries loaded for everyone, and those it names.
  const scope = lib => { const all = new Set([...(lib.symbols ? [lib] : []), ...libs.filter(l => l.global && l.symbols)]), add = l => l.needs.forEach(n => { if (!all.has(n)) { all.add(n); add(n); } }); add(lib); return all; };
  // A program that names libraries has its own copies of their variables, which everyone uses from then on (crates/cc/src/shared.rs).
  const copies = new Map(named ? Object.keys(x).filter(n => n.startsWith('__ure_copy.')).map(n => { const [, size, ...name] = n.split('.'); return [name.join('.'), +size]; }) : []);
  // Its calls go through a table. Where it has such a call's address, the library's function goes too: a function has one address.
  const open = new Map(named ? Object.keys(named.calls).filter(n => n !== 'table').map((n, i) => [n, i]) : []);
  const bind = lib => { for (const [name, i] of open) if (has(lib, name) && typeof lib.symbols[name] === 'function') {
    const f = lib.symbols[name], at = places.get(named.calls[name]);
    named.calls.table.set(i, f); open.delete(name);
    if (at !== undefined) { table.set(at, f); places.set(f, at); }
  } };
  const find = (lib, name) => { if (copies.has(name)) return libs[0]; for (const l of scope(lib)) if (has(l, name)) return l; };
  const describe = module => {
    const d = { size: 0, align: 0, table: 0, needed: [], folders: [], weak: new Set() }, [section] = WebAssembly.Module.customSections(module, 'dylink.0');
    if (!section) throw new Error('this is a program, not a library');
    const b = new Uint8Array(section); let i = 0;
    const leb = () => { let v = 0, s = 0, c; do { c = b[i++]; v |= (c & 127) << s; s += 7; } while (c & 128); return v >>> 0; }, name = () => { const n = leb(); return text.decode(b.subarray(i, i += n)); };
    while (i < b.length) {
      const kind = b[i++], end = leb() + i;
      if (kind === 1) { d.size = leb(); d.align = leb(); d.table = leb(); }
      else if (kind === 2) for (let n = leb(); n--;) d.needed.push(name());
      else if (kind === 5) for (let n = leb(); n--;) d.folders.push(name());
      else if (kind === 4) for (let n = leb(); n--;) { name(); const symbol = name(); if (leb() & 1) d.weak.add(symbol); }
      i = end;
    }
    return d;
  };
  // The type of each function that a module imports, by name, as the bytes that encode it: 0x60, parameters, results.
  const importTypes = b => {
    const types = [], out = new Map(); let i = 8;
    const leb = () => { let v = 0, s = 0, c; do { c = b[i++]; v |= (c & 127) << s; s += 7; } while (c & 128); return v >>> 0; };
    const name = () => { const n = leb(); return text.decode(b.subarray(i, i += n)); }, limits = () => { const f = b[i++]; leb(); if (f & 1) leb(); };
    // A value type: one byte, or a reference type with a heap type after it.
    const value = () => { const t = b[i++]; if (t === 0x63 || t === 0x64) leb(); };
    while (i < b.length) {
      const id = b[i++], end = leb() + i;
      if (id === 1) for (let n = leb(); n--;) { const from = i++; for (let k = 2; k--;) for (let m = leb(); m--;) value(); types.push(b.subarray(from, i)); }
      else if (id === 2) for (let n = leb(); n--;) {
        const module = name(), field = name(), kind = b[i++];
        if (kind === 0) { const t = leb(); if (module === 'env') out.set(field, types[t]); } else if (kind === 1) { value(); limits(); } else if (kind === 2) limits(); else if (kind === 3) { value(); i++; } else if (kind === 4) { i++; leb(); }
      }
      else if (id > 2) break;
      i = end;
    }
    return out;
  };
  // Functions that call, through the table, the functions that will be at these places in it: all in WebAssembly, as a call through
  // JavaScript could not wait (JSPI). `list` is [type, place] for each.
  const through = list => {
    const bytes = [], uleb = v => { do { let c = v & 127; v >>>= 7; if (v) c |= 128; bytes.push(c); } while (v); };
    const sleb = v => { for (;;) { const c = v & 127; v >>= 7; if ((v === 0 && !(c & 64)) || (v === -1 && c & 64)) { bytes.push(c); return; } bytes.push(c | 128); } };
    const section = (id, fill) => { const at = bytes.length; fill(); const body = bytes.splice(at); bytes.push(id); uleb(body.length); bytes.push(...body); };
    const params = t => { let i = 1, n = 0, s = 0, c; do { c = t[i++]; n |= (c & 127) << s; s += 7; } while (c & 128); return n; };
    bytes.push(0, 0x61, 0x73, 0x6d, 1, 0, 0, 0);
    section(1, () => { uleb(list.length); for (const [t] of list) bytes.push(...t); });
    section(2, () => { uleb(1); for (const s of ['e', 't']) { uleb(1); bytes.push(s.charCodeAt(0)); } bytes.push(1, 0x70, 0, 0); });
    section(3, () => { uleb(list.length); list.forEach((_, k) => uleb(k)); });
    section(7, () => { uleb(list.length); list.forEach((_, k) => { const n = String(k); uleb(n.length); bytes.push(...[...n].map(c => c.charCodeAt(0))); bytes.push(0); uleb(k); }); });
    section(10, () => { uleb(list.length); list.forEach(([t, place], k) => {
      const at = bytes.length; uleb(0); for (let p = 0, n = params(t); p < n; p++) { bytes.push(0x20); uleb(p); } bytes.push(0x41); sleb(place); bytes.push(0x11); uleb(k); uleb(0); bytes.push(0x0b);
      const body = bytes.splice(at); uleb(body.length); bytes.push(...body);
    }); });
    return new WebAssembly.Instance(new WebAssembly.Module(new Uint8Array(bytes)), { e: { t: table } }).exports;
  };
  // Where the module's data segments go, relative to the library's place in memory: [start, length].
  const segments = b => {
    const out = []; let i = 8;
    const leb = () => { let v = 0, s = 0, c; do { c = b[i++]; v |= (c & 127) << s; s += 7; } while (c & 128); return v >>> 0; };
    const sleb = () => { let v = 0, s = 0, c; do { c = b[i++]; v |= (c & 127) << s; s += 7; } while (c & 128); return s < 32 && c & 64 ? v | -1 << s : v; };
    // global.get of the library's base, an i32.const, or both added.
    const offset = () => { let at = 0; for (let op; (op = b[i++]) !== 0x0b;) if (op === 0x41) at += sleb(); else if (op === 0x23) leb(); else if (op !== 0x6a) return null; return at; };
    while (i < b.length) {
      const id = b[i++], end = leb() + i;
      if (id === 11) for (let n = leb(); n--;) { const flags = leb(); if (flags === 2) leb(); const at = flags === 1 ? null : offset(), length = leb(); if (at !== null) out.push([at, length]); i += length; }
      i = end;
    }
    return out;
  };
  // What a library gets for a name is decided when it is linked (`from`); its child processes do the same again.
  const PLACES = new Set(['memory', '__indirect_function_table', '__stack_pointer', '__memory_base', '__table_base']);
  const instantiate = lib => {
    const imports = {}, constant = value => new WebAssembly.Global({ value: 'i32' }, value);
    const places = { memory: x.memory, __indirect_function_table: table, __stack_pointer: x.__stack_pointer, __memory_base: constant(lib.base), __table_base: constant(lib.first) };
    const calls = lib.selves.length ? through(lib.selves.map((n, k) => [lib.types.get(n), lib.slots + k])) : {};
    for (const { module, name } of WebAssembly.Module.imports(lib.module)) {
      const into = imports[module] ??= {}, from = lib.from[name];
      if (module.startsWith('GOT.')) lib.later.push([name, into[name] = new WebAssembly.Global({ value: 'i32', mutable: true }, 0), module]);
      else if (module !== 'env') into[name] = host(module, name);
      else if (PLACES.has(name)) into[name] = places[name];
      else if (from === 'own') into[name] = calls[lib.selves.indexOf(name)];
      else if (from === 'gl') into[name] = host('ure_gl', name);
      else if (from === 'tag') into[name] = tags[name] ??= new WebAssembly.Tag({ parameters: ['i32'] });
      else if (from === 'nothing') into[name] = () => { throw new Error(`${name} is not there`); };
      else into[name] = libs[from].symbols[name];
    }
    lib.symbols = new WebAssembly.Instance(lib.module, imports).exports;
    lib.selves.forEach((n, k) => table.set(lib.slots + k, lib.symbols[n]));
    lib.module = null;
  };
  return {
    // For the child of a fork (prelude.js): what was added to the program outside its memory. Libraries as bytes, because on a page from a
    // file Chrome does not deliver compiled modules through a MessagePort. `size` is how long its table was when it began.
    keep: size => {
      // Without a table: a program that asked for a library in vain, or only for an error.
      if (libs.length === 1 && (table?.length ?? 0) === size) return null;
      const names = new Map(), added = [];
      libs.forEach((l, i) => { for (const [n, f] of Object.entries(l.symbols ?? {})) if (typeof f === 'function' && !names.has(f)) names.set(f, [i, n]); });
      for (const [name, at] of graphics) names.set(table.get(at), ['gl', name]);
      for (let i = size; i < table.length; i++) { const f = table.get(i), of = f && names.get(f); if (of) added.push([i, ...of]); }
      return { length: table.length, added, libs: libs.slice(1).map(l => l.symbols && { bytes: l.bytes, base: l.base, first: l.first, slots: l.slots, selves: l.selves, from: l.from, types: l.selves.length ? l.types : null, global: l.global, needs: l.needs.map(n => libs.indexOf(n)), got: l.later.map(([, g]) => g.value), number: l.number }) };
    },
    // Before the memory is copied: a library that is linked writes the first values of its variables. Returns what is left to do after that.
    again: ({ length, added, libs: old }) => {
      table.grow(length - table.length);
      for (const l of old) {
        if (!l) { libs.push({ needs: [] }); continue; }
        const lib = { ...l, module: new WebAssembly.Module(l.bytes), later: [], needs: [] }; libs.push(lib);
        instantiate(lib); lib.later.forEach(([, g], i) => { g.value = l.got[i]; });
      }
      old.forEach((l, i) => { if (l) libs[i + 1].needs = l.needs.map(n => libs[n]); });
      for (const [at, lib, name] of added) if (lib === 'gl') { graphics.delete(name); table.set(at, table.get(glAddress(name))); graphics.set(name, at); } else table.set(at, libs[lib].symbols[name]);
      scan(0, table.length); libs.slice(1).forEach(l => { if (l.symbols) bind(l); });
      return () => { for (const l of libs) { const g = l.symbols && l !== libs[0] && tlsBase(l); if (!g) continue; if (l.number === undefined) g.value += l.base; else { tls.push([g, l.number]); g.value = x.ure_thread_library(l.number); } } };
    },
    dl_error: (at, size) => put(error, at, size),
    // Returns the library's number. out: the size and alignment of its variables, and how many other libraries it names.
    dl_open: (at, n, out) => attempt(() => {
      if (!table || !x.__stack_pointer || !has(libs[0], 'malloc')) throw new Error('the program was built without -rdynamic, which loading libraries needs');
      if (x.memory.buffer instanceof (globalThis.SharedArrayBuffer ?? class {})) throw new Error('programs with threads cannot load libraries');
      const b = bytes(at, n).slice();
      if (n < 8 || new DataView(b.buffer).getUint32(0) !== 0x0061736d) throw new Error(n > 4 && b[0] === 0x7f && b[1] === 0x45 ? 'this is native machine code for Linux, which URE never emulates; it must be rebuilt for WebAssembly' : 'not a WebAssembly library');
      const module = new WebAssembly.Module(b), d = describe(module);
      d.segments = segments(b); d.types = importTypes(b);
      words(out, [d.size, d.align, d.needed.length]);
      return libs.push({ module, bytes: b, ...d, needs: [], global: false, from: {}, selves: [], later: [] }) - 1;
    }),
    // The name of a library that this one names, or, for -1 and below, a folder where it says they are. -1: there are no more.
    dl_needed: (lib, i, at, size) => { const s = i < 0 ? libs[lib].folders[-1 - i] : libs[lib].needed[i]; return s === undefined ? -1 : put(s, at, size); },
    // The program's copies of a library's variables get their first values.
    dl_copy: lib => { for (const [name, size] of copies) if (has(libs[lib], name) && !copies.done?.has(name)) { bytes(x[name].value, size).set(bytes(libs[lib].symbols[name].value + libs[lib].base, size)); (copies.done ??= new Set()).add(name); } },
    // Whether everything that the program calls is there.
    dl_ready: () => attempt(() => { if (open.size) throw new Error(`undefined symbol: ${[...open.keys()][0]}`); return 0; }),
    dl_needs: (lib, other) => { libs[lib].needs.push(libs[other]); },
    // Links a library whose variables go to `base`. out: addresses of two functions to call, or 0: one that fills in addresses, then its
    // constructors; then where its thread-local variables are, and their size. They lie at the end of the data segment where they start.
    dl_link: (id, base, global, out) => attempt(() => {
      const lib = libs[id], missing = new Set(), weak = name => { if (!lib.weak.has(name)) missing.add(name); };
      if (places.size === 0) scan(0, table.length);
      lib.base = base; lib.first = lib.table ? table.grow(lib.table) : 0;
      // The linker makes a library ask for its own weak functions, such as C++'s inline ones, in case something earlier has them.
      const own = new Set(WebAssembly.Module.exports(lib.module).filter(e => e.kind === 'function').map(e => e.name));
      for (const { module, name, kind } of WebAssembly.Module.imports(lib.module)) {
        if (module.startsWith('GOT.')) continue;
        if (module !== 'env') { if (kind !== 'function' || !host(module, name)) missing.add(`${module}.${name}`); }
        else if (kind === 'function' || kind === 'tag' || kind === 'global' && !PLACES.has(name)) {
          const l = find(lib, name);
          if (l) lib.from[name] = libs.indexOf(l);
          else if (kind === 'tag') lib.from[name] = 'tag';
          else if (own.has(name)) { lib.from[name] = 'own'; lib.selves.push(name); }
          // Built with GL headers other than URE's, a library asks for OpenGL ES and EGL by name alone (ADR 0025).
          else if (kind === 'function' && /^e?gl[A-Z]/.test(name)) lib.from[name] = 'gl';
          else { weak(name); lib.from[name] = 'nothing'; }
        }
      }
      const fail = () => { if (missing.size) { libs[id] = { needs: [] }; throw new Error(`undefined symbol: ${[...missing].join(', ')}`); } };
      fail();
      lib.slots = lib.selves.length ? table.grow(lib.selves.length) : 0;
      instantiate(lib); bind(lib);
      let tlsAt = 0, tlsSize = 0;
      const tb = tlsBase(lib);
      if (tb) {
        const at = tb.value, s = x.ure_thread_library && lib.segments.find(([start, length]) => at >= start && at < start + length);
        if (s) { tlsAt = base + at; tlsSize = s[0] + s[1] - at; }
        tb.value += base;
      }
      scan(lib.first, lib.first + lib.table);
      for (const [name, g, module] of lib.later) { const l = find(lib, name); if (l) g.value = address(l, name); else if (module === 'GOT.func' && GL_TYPES[name]) g.value = glAddress(name); else weak(name); }
      fail();
      lib.global = !!global;
      words(out, [...['__wasm_apply_data_relocs', '__wasm_call_ctors'].map(n => has(lib, n) ? place(lib.symbols[n]) : 0), tlsAt, tlsSize]);
      lib.segments = null; if (!lib.selves.length) lib.types = null;
      return 0;
    }),
    // The library's thread-local variables are now each thread's own, number `n` in threads.c.
    dl_tls: (id, n) => { const g = tlsBase(libs[id]); libs[id].number = n; tls.push([g, n]); g.value = x.ure_thread_library(n); },
    dl_global: lib => { libs[lib].global = true; },
    // lib -1: everything that is loaded for everyone.
    dl_sym: (id, at, n) => attempt(() => {
      const name = text.decode(bytes(at, n).slice());
      if (places.size === 0 && table) scan(0, table.length);
      const l = copies.has(name) ? libs[0] : id <= 0 ? libs.find(l => l.global && l.symbols && has(l, name)) : [libs[id], ...libs[id].needs].find(l => l.symbols && has(l, name));
      if (!l || !table) throw new Error(`undefined symbol: ${name}`);
      return address(l, name);
    }),
  };
};
// What crates/cc adds to a program that names shared libraries: their names, folders to look in, and the module of its calls.
const named = program => {
  const [list] = WebAssembly.Module.customSections(program, 'ure.needed'), [calls] = WebAssembly.Module.customSections(program, 'ure.calls');
  if (!list || !calls) return null;
  const b = new Uint8Array(list), text = new TextDecoder(); let i = 0;
  const leb = () => { let v = 0, s = 0, c; do { c = b[i++]; v |= (c & 127) << s; s += 7; } while (c & 128); return v >>> 0; };
  const strings = () => Array.from({ length: leb() }, () => { const n = leb(); return text.decode(b.subarray(i, i += n)); });
  return { needed: strings(), folders: strings(), calls: new WebAssembly.Instance(new WebAssembly.Module(calls)).exports };
};
