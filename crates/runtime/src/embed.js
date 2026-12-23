// WebAssembly modules that a Linux program loads while it runs (ADR 0043). crates/embed has rewritten them so that their memory is a part of
// the program's. The program knows modules, instances, functions, tables, globals, tags and exceptions by numbers. A value that goes from one
// to the other lies in the program's memory, 8 bytes each: numbers as they are, functions and outer references as numbers, 0 for null.
// `x` gives the program's exports. Places above 2 GiB come as negative numbers, which only `>>> 0` makes right.
const embedded = (x, suspend) => {
  const things = [null], free = [], functions = new WeakMap(), later = [], dead = [], text = new TextEncoder();
  const keep = o => { const n = free.pop() ?? things.length; things[n] = o; return n; };
  const view = () => new DataView(x().memory.buffer);
  const put = (s, at, size) => { at >>>= 0; const b = text.encode(s).subarray(0, size - 1); new Uint8Array(x().memory.buffer, at, b.length + 1).set([...b, 0]); };
  // A value of the program's that a module holds. The program lets go of it when nothing here does any more.
  class Outer { constructor(n) { this.n = n; } }
  const gone = new FinalizationRegistry(n => dead.push(n));
  const outer = n => { if (!n) return null; const o = new Outer(n); gone.register(o, n); return o; };
  // Functions, too, have one number each, however they were come by: those that a module lets out are known by their module.
  const known = f => {
    let k = functions.get(f);
    while (!k && later.length) { const [me, all] = later.pop(); for (const [name, g] of Object.entries(all)) if (name[0] === 'f' && !functions.has(g)) functions.set(g, { me, index: +name.slice(1), thing: 0 }); k = functions.get(f); }
    return k;
  };
  const number = f => { if (!f) return 0; const k = known(f); return k.thing ||= keep(f); };
  const get = (type, at) => {
    at >>>= 0;
    const v = view();
    switch (type) { case 0x69: return v.getInt32(at, true); case 0x6a: return v.getBigInt64(at, true); case 0x66: return v.getFloat32(at, true); case 0x64: return v.getFloat64(at, true); case 0x65: return outer(v.getInt32(at, true)); default: return things[v.getInt32(at, true)]; }
  };
  const set = (type, at, value) => {
    at >>>= 0;
    const v = view();
    switch (type) { case 0x69: v.setInt32(at, value, true); break; case 0x6a: v.setBigInt64(at, value, true); break; case 0x66: v.setFloat32(at, value, true); break; case 0x64: v.setFloat64(at, value, true); break; case 0x65: v.setInt32(at, value === null ? 0 : value.n, true); break; default: v.setInt32(at, number(value), true); }
  };
  const TYPES = { i: 'i32', j: 'i64', f: 'f32', d: 'f64', e: 'externref', a: 'anyfunc' }, type = t => TYPES[String.fromCharCode(t)];
  const string = (at, n) => String.fromCharCode(...new Uint8Array(x().memory.buffer, at >>> 0, n));
  let thrown = null;
  // What a function of a module ended with: 0 a result, 1 a trap, 2 something the program threw, 3 an exception of WebAssembly's, 4 too deep
  // a recursion. Everything else, such as the end of the process, goes on.
  const ended = (e, out) => {
    const v = view(); out >>>= 0;
    if (e instanceof Outer) { v.setInt32(out, e.n, true); return 2; }
    if (e instanceof WebAssembly.Exception) { v.setInt32(out, keep(e), true); return 3; }
    if (e instanceof RangeError) return 4;
    if (!(e instanceof WebAssembly.RuntimeError)) throw e;
    put(e.message, out, 256); return 1;
  };
  const attempt = (out, size, f) => { try { return f(); } catch (e) { put(String(e?.message ?? e), out, size); return e instanceof WebAssembly.RuntimeError ? -2 : e instanceof RangeError ? -3 : -1; } };
  const env = {
    fail: () => { const e = thrown; thrown = null; throw e; },
    ref: outer, unref: o => o === null ? 0 : o.n, func: n => things[n], unfunc: number,
  };
  const called = (instance, f) => things[instance].exports[f < 0 ? 'init' : `c${f}`];
  const quick = (instance, f, at, out) => { const sp = x().__stack_pointer.value; try { called(instance, f)(at); return 0; } catch (e) { x().__stack_pointer.value = sp; return ended(e, out); } };
  return {
    // The rewritten module. Nothing of it runs yet.
    embed_compile: (at, n, out, size) => attempt(out, size, () => keep(new WebAssembly.Module(new Uint8Array(x().memory.buffer, at >>> 0, n).slice()))),
    embed_free: n => { const o = things[n]; things[n] = undefined; free.push(n); if (typeof o === 'function') functions.get(o).thing = 0; },
    // `with`: the numbers of what it imports, by their kind and place in the module: [kind, place, number] each.
    embed_start: (module, me, memory, base, bytes, list, count, out, size) => attempt(out, size, () => {
      const constant = v => new WebAssembly.Global({ value: 'i32' }, v), given = { g: {}, t: {}, e: {} }, v = view(); list >>>= 0;
      for (let i = 0; i < count; i++) given[String.fromCharCode(v.getInt32(list + i * 12, true))][v.getInt32(list + i * 12 + 4, true)] = things[v.getInt32(list + i * 12 + 8, true)];
      const i = new WebAssembly.Instance(things[module], { ...given, env: { ...env, call: x().__ure_embed_call, grow: x().__ure_embed_grow, wait: x().__ure_embed_wait, notify: x().__ure_embed_notify, memory: x().memory, base: constant(base), size: constant(bytes), id: constant(memory), me: constant(me), sp: x().__stack_pointer } });
      later.push([me, i.exports]);
      return keep(i);
    }),
    embed_moved: (instance, base, bytes) => things[instance].exports.set(base, bytes),
    embed_take: (instance, kind, n) => { const o = things[instance].exports[String.fromCharCode(kind) + n]; return kind === 0x66 ? number(o) : keep(o); },
    // Whose function it is: what `embed_start` was told as `me` is at out, its place in the module is the result.
    embed_whose: (f, out) => { const k = known(things[f]); view().setInt32(out >>> 0, k.me, true); return k.index; },
    // A module that calls nothing outside needs no stack of its own.
    embed_quick: quick,
    // Otherwise what it calls may wait, which it cannot do above a function of JavaScript: so it gets a stack of its own (as `deeper`).
    embed_call: !suspend ? quick : new WebAssembly.Suspending(async (instance, f, at, out) => {
      const sp = x().__stack_pointer.value;
      try { await WebAssembly.promising(called(instance, f))(at); return 0; } catch (e) { const r = ended(e, out); x().__stack_pointer.value = sp; return r; }
    }),
    // What `fail` throws next: the program's own value, or an exception of WebAssembly's.
    embed_throwing: (own, n) => { thrown = own ? outer(n) : things[n]; },
    // The number of a value that no module holds any more, or 0.
    embed_dead: () => dead.pop() ?? 0,
    embed_global: (t, mutable, at, out, size) => attempt(out, size, () => keep(new WebAssembly.Global({ value: type(t), mutable: !!mutable }, get(t, at)))),
    embed_global_get: (g, t, at) => set(t, at, things[g].value),
    embed_global_set: (g, t, at) => { things[g].value = get(t, at); },
    embed_table: (t, least, most, at, out, size) => attempt(out, size, () => keep(new WebAssembly.Table({ element: type(t), initial: least >>> 0, ...(most === -1 ? {} : { maximum: most >>> 0 }) }, get(t, at)))),
    embed_table_size: t => things[t].length,
    embed_table_grow: (t, n, kind, at) => { try { return things[t].grow(n >>> 0, get(kind, at)); } catch { return -1; } },
    embed_table_get: (t, n, kind, at) => { if (n >>> 0 >= things[t].length) return -1; set(kind, at, things[t].get(n >>> 0)); return 0; },
    embed_table_set: (t, n, kind, at) => { if (n >>> 0 >= things[t].length) return -1; things[t].set(n >>> 0, get(kind, at)); return 0; },
    embed_tag: (types, n) => keep(new WebAssembly.Tag({ parameters: [...string(types, n)].map(c => TYPES[c]) })),
    embed_exception: (tag, types, n, at) => keep(new WebAssembly.Exception(things[tag], [...string(types, n)].map((c, i) => get(c.charCodeAt(0), (at >>> 0) + i * 8)))),
    embed_exception_get: (e, tag, types, n, at) => { if (!things[e].is(things[tag])) return 0; [...string(types, n)].forEach((c, i) => set(c.charCodeAt(0), (at >>> 0) + i * 8, things[e].getArg(things[tag], i))); return 1; },
  };
};
