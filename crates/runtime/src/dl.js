// Shared libraries, as WebAssembly's tool conventions describe them ("dylink.0"). sdk/libc/dl.c finds, reads and initialises them.
// They work on the program's memory and table. `x` is the program, `host(module, name)` makes the imports that URE provides.
// `tls` lists the libraries whose thread-local variables each thread has its own copy of (sdk/libc/threads.c), for threads.js.
const libraries = (x, host, tls = []) => {
  const libs = [{ symbols: x, base: 0, global: true, needs: [] }], places = new Map(), tags = {}, text = new TextDecoder();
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
  return {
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
      return libs.push({ module, ...d, needs: [], global: false }) - 1;
    }),
    dl_needed: (lib, i, at, size) => put(libs[lib].needed[i], at, size),
    dl_needs: (lib, other) => { libs[lib].needs.push(libs[other]); },
    // Links a library whose variables go to `base`. out: addresses of two functions to call, or 0: one that fills in addresses, then its
    // constructors; then where its thread-local variables are, and their size. They lie at the end of the data segment where they start.
    dl_link: (id, base, global, out) => attempt(() => {
      const lib = libs[id], imports = {}, later = [], missing = new Set(), weak = name => { if (!lib.weak.has(name)) missing.add(name); };
      if (places.size === 0) scan(0, table.length);
      const first = lib.table ? table.grow(lib.table) : 0, constant = value => new WebAssembly.Global({ value: 'i32' }, value);
      lib.base = base;
      // The linker makes a library ask for its own weak functions, such as C++'s inline ones, in case something earlier has them.
      const own = new Set(WebAssembly.Module.exports(lib.module).filter(e => e.kind === 'function').map(e => e.name)), selves = [];
      for (const { module, name, kind } of WebAssembly.Module.imports(lib.module)) {
        const into = imports[module] ??= {};
        if (module.startsWith('GOT.')) { into[name] = new WebAssembly.Global({ value: 'i32', mutable: true }, 0); later.push([name, into[name], module]); }
        else if (module !== 'env') { const f = kind === 'function' && host(module, name); if (f) into[name] = f; else missing.add(`${module}.${name}`); }
        else if (name === 'memory') into[name] = x.memory;
        else if (name === '__indirect_function_table') into[name] = table;
        else if (name === '__stack_pointer') into[name] = x.__stack_pointer;
        else if (name === '__memory_base') into[name] = constant(base);
        else if (name === '__table_base') into[name] = constant(first);
        else if (kind === 'tag') into[name] = find(lib, name)?.symbols[name] ?? (tags[name] ??= new WebAssembly.Tag({ parameters: ['i32'] }));
        else {
          const l = find(lib, name);
          if (l) into[name] = l.symbols[name]; else if (own.has(name)) selves.push(name);
          // Built with GL headers other than URE's, a library asks for OpenGL ES and EGL by name alone (ADR 0025).
          else if (kind === 'function' && /^e?gl[A-Z]/.test(name)) into[name] = host('ure_gl', name);
          else { weak(name); into[name] = () => { throw new Error(`${name} is not there`); }; }
        }
      }
      const fail = () => { if (missing.size) { libs[id] = { needs: [] }; throw new Error(`undefined symbol: ${[...missing].join(', ')}`); } };
      fail();
      const slots = selves.length ? table.grow(selves.length) : 0, calls = selves.length ? through(selves.map((n, k) => [lib.types.get(n), slots + k])) : {};
      selves.forEach((n, k) => { imports.env[n] = calls[k]; });
      lib.symbols = new WebAssembly.Instance(lib.module, imports).exports;
      selves.forEach((n, k) => table.set(slots + k, lib.symbols[n]));
      lib.module = null;
      let tlsAt = 0, tlsSize = 0;
      const tb = tlsBase(lib);
      if (tb) {
        const at = tb.value, s = x.ure_thread_library && lib.segments.find(([start, length]) => at >= start && at < start + length);
        if (s) { tlsAt = base + at; tlsSize = s[0] + s[1] - at; }
        tb.value += base;
      }
      scan(first, first + lib.table);
      for (const [name, g, module] of later) { const l = find(lib, name); if (l) g.value = address(l, name); else if (module === 'GOT.func' && GL_TYPES[name]) g.value = glAddress(name); else weak(name); }
      fail();
      lib.global = !!global;
      words(out, [...['__wasm_apply_data_relocs', '__wasm_call_ctors'].map(n => has(lib, n) ? place(lib.symbols[n]) : 0), tlsAt, tlsSize]);
      lib.segments = lib.types = null;
      return 0;
    }),
    // The library's thread-local variables are now each thread's own, number `n` in threads.c.
    dl_tls: (id, n) => { const g = tlsBase(libs[id]); tls.push([g, n]); g.value = x.ure_thread_library(n); },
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
