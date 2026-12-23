// The JavaScript interface of WebAssembly (https://webassembly.github.io/spec/js-api/), on what wasm.cc offers as `n`. Run once for each
// context, when a program first asks for `WebAssembly`. Kinds of values are single letters there: i32 i, i64 j, f32 f, f64 d, externref e,
// anyfunc a, v128 v, others o.
(n, stream) => {
  'use strict';
  const LETTER = { __proto__: null, i32: 'i', i64: 'j', f32: 'f', f64: 'd', externref: 'e', anyfunc: 'a', funcref: 'a', v128: 'v', other: 'o' };
  const { defineProperty, defineProperties, create, freeze } = Object, { apply, construct } = Reflect;
  const TAG = Symbol.toStringTag, P = Promise, then = P.prototype.then, isView = ArrayBuffer.isView;
  const error = name => {
    const C = { [name]: function (message, options) {
      const e = construct(Error, options === undefined ? [message] : [message, options], new.target ?? C);
      if (message === undefined) delete e.message;
      return e;
    } }[name];
    defineProperty(C, 'length', { value: 1, configurable: true });
    Object.setPrototypeOf(C, Error);
    C.prototype = create(Error.prototype, { constructor: { value: C, writable: true, configurable: true }, name: { value: name, writable: true, configurable: true }, message: { value: '', writable: true, configurable: true } });
    defineProperty(C, 'prototype', { writable: false });
    return C;
  };
  const CompileError = error('CompileError'), LinkError = error('LinkError'), RuntimeError = error('RuntimeError');
  n.errors(RuntimeError, v => { const a = [...v]; return a; }, h => thrown(h, Exception.prototype));

  // What an object of one of the classes below holds. No program can get at it or make one itself.
  const inside = new WeakMap(), get = WeakMap.prototype.get, set = WeakMap.prototype.set;
  const own = (o, kind) => { const v = typeof o === 'object' && o !== null ? apply(get, inside, [o]) : undefined; if (!v || v.kind !== kind) throw new TypeError(`Receiver is not a WebAssembly.${kind}`); return v; };
  const is = (o, kind) => typeof o === 'object' && o !== null && apply(get, inside, [o])?.kind === kind;
  const make = (C, kind, v, to = C.prototype) => { const o = create(to); v.kind = kind; apply(set, inside, [o, v]); n.brand(o, kind); return o; };
  const proto = (target, C) => { const p = target.prototype; return typeof p === 'object' && p !== null || typeof p === 'function' ? p : C.prototype; };
  const object = (v, what) => { if (typeof v !== 'object' && typeof v !== 'function' || v === null) throw new TypeError(`WebAssembly.${what}`); return v; };
  // [EnforceRange] unsigned long
  const index = (v, what) => { const d = Math.trunc(+v); if (!(d >= 0 && d <= 0xffffffff)) throw new TypeError(`WebAssembly.${what} must be convertible to a valid number`); return d; };
  const limits = (d, what) => {
    const initial = d.initial;
    if (initial === undefined) throw new TypeError(`WebAssembly.${what}: Property 'initial' is required`);
    const least = index(initial, `${what}: Property 'initial'`), maximum = d.maximum, most = maximum === undefined ? undefined : index(maximum, `${what}: Property 'maximum'`);
    if (most !== undefined && most < least) throw new RangeError(`WebAssembly.${what}: Property 'maximum': value ${most} is below the lower bound`);
    return [least, most];
  };
  const letter = (t, what) => { const l = LETTER[`${t}`]; if (l === undefined || l === 'o') throw new TypeError(`WebAssembly.${what}`); return l; };
  const zero = l => l === 'j' ? 0n : l === 'e' ? undefined : l === 'a' ? null : 0;
  const bytes = (v, what) => { const b = n.bytes(v); if (!b) throw new TypeError(`WebAssembly.${what}: Argument 0 must be a buffer source`); if (!b.byteLength) throw new CompileError(`WebAssembly.${what}: BufferSource argument is empty`); return b; };

  const compile = (b, what) => {
    n.allowed(what, CompileError);
    const [handle, info] = n.embed(b, m => { throw new CompileError(`WebAssembly.${what}: ${m}`); });
    const d = JSON.parse(info);
    for (const list of [d.imports, d.exports]) for (const i of list) if (i.parameters) { i.takes = i.parameters.map(t => LETTER[t]).join(''); i.gives = i.results?.map(t => LETTER[t]).join(''); }
    // Whether its functions can come to others, who may keep them longer than it.
    d.shares = [...d.imports, ...d.exports].some(i => i.kind === 'table' || i.value === 'funcref' || i.takes?.includes('a') || i.gives?.includes('a'));
    // One that calls nobody and never asks for memory cannot come to wait for anything.
    d.quick = !d.grows && !d.shares && !d.imports.some(i => i.kind === 'function');
    return { handle, bytes: b, d };
  };

  // An exception that has a number: n.thrown marks it as one that modules can catch.
  const thrown = (handle, p) => { const e = make(Exception, 'Exception', { handle }, p); n.thrown(e, handle); return e; };
  // Memory: one that several modules may use. When it grows, its last buffer is detached and there is a new one.
  const buffer = m => { const b = n.buffer(m.native); return m.shared ? freeze(b) : b; };
  const memory = (least, most, shared) => ({ native: n.memory(least, most ?? -1, shared), most, shared });

  const link = (m, imports) => {
    const { d } = m, wants = d.imports, given = [], objects = { __proto__: null };
    if (wants.length && (typeof imports !== 'object' && typeof imports !== 'function' || imports === null)) throw new TypeError('WebAssembly.Instance(): Imports argument must be present and must be an object');
    const values = [];
    for (let i = 0; i < wants.length; i++) {
      const w = wants[i], at = `WebAssembly.Instance(): Import #${i} "${w.module}"`, from = imports[w.module];
      if (typeof from !== 'object' && typeof from !== 'function' || from === null) throw new TypeError(`${at}: module is not an object or function`);
      values.push(from[w.name]);
    }
    const functions = [];
    let mem = null;
    for (let i = 0; i < wants.length; i++) {
      const w = wants[i], v = values[i], at = `WebAssembly.Instance(): Import #${i} "${w.module}" "${w.name}"`, fail = why => { throw new LinkError(`${at}: ${why}`); };
      if (w.kind === 'function') {
        if (typeof v !== 'function') fail('function import requires a callable');
        const s = n.signature(v);
        if (s !== undefined && s !== `${w.takes}:${w.gives}`) fail('imported function does not match the expected type');
        if (s !== undefined) objects['f' + w.index] = v;
        functions.push(v, w.takes, w.gives);
      } else if (w.kind === 'global') {
        const l = LETTER[w.value];
        let g = v;
        if (is(v, 'Global')) { const o = own(v, 'Global'); if (o.mutable !== w.mutable) fail('imported global does not match the expected mutability'); if (o.type !== l) fail('imported global does not match the expected type'); }
        else {
          if (w.mutable) fail('imported mutable global must be a WebAssembly.Global object');
          if (l === 'j' ? typeof v !== 'bigint' : 'ifd'.includes(l) ? typeof v !== 'number' : false) fail(l === 'j' ? 'global import must be a BigInt' : 'global import must be a number, valid Wasm reference, or WebAssembly.Global object');
          if (l === 'v' || l === 'o') fail('global import must be a WebAssembly.Global object');
          if (l === 'a' && v !== null && n.signature(v) === undefined) fail('imported funcref global must be null or WebAssembly function (type \'funcref\') object');
          g = make(Global, 'Global', { handle: n.global(l, false, v), type: l, mutable: false });
        }
        objects['g' + w.index] = g; given.push('g', w.index, own(g, 'Global').handle);
      } else if (w.kind === 'table') {
        if (!is(v, 'Table')) fail('table import requires a WebAssembly.Table');
        const t = own(v, 'Table'), size = n.tableSize(t.handle);
        if (t.type !== LETTER[w.element]) fail('imported table does not match the expected type');
        if (size < w.minimum) fail(`table import has ${size} elements, which is less than the required minimum ${w.minimum}`);
        if (w.maximum !== undefined && (t.most === undefined || t.most > w.maximum)) fail(t.most === undefined ? 'table import has no maximum or a larger maximum size than the module\'s declared maximum' : `table import has a larger maximum size ${t.most} than the module's declared maximum ${w.maximum}`);
        objects['t' + w.index] = v; given.push('t', w.index, t.handle);
      } else if (w.kind === 'tag') {
        if (!is(v, 'Tag')) fail('tag import requires a WebAssembly.Tag');
        if (own(v, 'Tag').types !== w.takes) fail('imported tag does not match the expected type');
        objects['e' + w.index] = v; given.push('e', w.index, own(v, 'Tag').handle);
      } else {
        if (!is(v, 'Memory')) fail('memory import must be a WebAssembly.Memory object');
        const o = own(v, 'Memory'), size = n.pages(o.native);
        if (size < w.minimum) fail(`memory import has ${size} pages which is smaller than the declared initial of ${w.minimum}`);
        if (w.maximum !== undefined && (o.most === undefined || o.most > w.maximum)) fail(o.most === undefined ? 'memory import has no maximum limit, expected at most ' + w.maximum : `memory import has a larger maximum size ${o.most} than the module's declared maximum ${w.maximum}`);
        if (w.shared !== o.shared) fail(`mismatch in shared state of memory, declared = ${+w.shared}, imported = ${+o.shared}`);
        mem = o; objects.m0 = v;
      }
    }
    if (d.memory && !mem) mem = memory(d.memory.minimum, d.memory.maximum, !!d.exports.find(e => e.kind === 'memory')?.shared);
    const native = n.start(m.handle, mem?.native ?? null, functions, given, d.functions, d.shares, d.quick, why => { throw new LinkError(`WebAssembly.Instance(): ${why}`); });
    const exports = create(null);
    for (const e of d.exports) {
      const letterOf = { function: 'f', global: 'g', table: 't', tag: 'e', memory: 'm' }[e.kind];
      defineProperty(exports, e.name, { value: objects[letterOf + e.index] ??= {
        function: () => n.function(native, e.index),
        global: () => make(Global, 'Global', { handle: n.take(native, 'g', e.index), type: LETTER[e.value], mutable: e.mutable }),
        table: () => make(Table, 'Table', { handle: n.take(native, 't', e.index), type: LETTER[e.element], most: e.maximum }),
        tag: () => make(Tag, 'Tag', { handle: n.take(native, 'e', e.index), types: e.takes }),
        memory: () => make(Memory, 'Memory', mem),
      }[e.kind](), enumerable: true });
    }
    n.init(native);
    return freeze(exports);
  };

  function Module(source) {
    if (!new.target) throw new TypeError('WebAssembly.Module(): WebAssembly.Module must be invoked with \'new\'');
    const b = bytes(source, 'Module()'), p = proto(new.target, Module);
    return make(Module, 'Module', compile(b, 'Module()'), p);
  }
  const moduleOf = (v, what) => { if (!is(v, 'Module')) throw new TypeError(`WebAssembly.${what}: Argument 0 must be a WebAssembly.Module`); return own(v, 'Module'); };
  const statics = {
    exports(module) { return moduleOf(module, 'Module.exports()').d.exports.map(e => ({ name: e.name, kind: e.kind })); },
    imports(module) { return moduleOf(module, 'Module.imports()').d.imports.map(i => ({ module: i.module, name: i.name, kind: i.kind })); },
    customSections(module, name) { const m = moduleOf(module, 'Module.customSections()'); if (name === undefined) throw new TypeError('WebAssembly.Module.customSections(): Argument 1 is required'); return n.custom(m.bytes, `${name}`); },
  };
  function Instance(module, imports = undefined) {
    if (!new.target) throw new TypeError('WebAssembly.Instance(): WebAssembly.Instance must be invoked with \'new\'');
    const m = moduleOf(module, 'Instance()');
    if (imports !== undefined) object(imports, 'Instance(): Argument 1 must be an object');
    return instance(m, imports, proto(new.target, Instance));
  }
  const instance = (m, imports, p) => make(Instance, 'Instance', { exports: link(m, imports) }, p);
  function Memory(descriptor) {
    if (!new.target) throw new TypeError('WebAssembly.Memory(): WebAssembly.Memory must be invoked with \'new\'');
    object(descriptor, 'Memory(): Argument 0 must be a memory descriptor');
    const [least, most] = limits(descriptor, 'Memory()'), shared = !!descriptor.shared;
    if (least > 65536 || most > 65536) throw new TypeError(`WebAssembly.Memory(): Property '${least > 65536 ? 'initial' : 'maximum'}': value ${least > 65536 ? least : most} is above the upper bound 65536`);
    if (shared && most === undefined) throw new TypeError('WebAssembly.Memory(): If shared is true, maximum property should be specified.');
    return make(Memory, 'Memory', memory(least, most, shared), proto(new.target, Memory));
  }
  function Table(descriptor, init) {
    if (!new.target) throw new TypeError('WebAssembly.Table(): WebAssembly.Table must be invoked with \'new\'');
    object(descriptor, 'Table(): Argument 0 must be a table descriptor');
    const type = letter(descriptor.element, "Table(): Descriptor property 'element' must be a WebAssembly reference type"), [least, most] = limits(descriptor, 'Table()');
    if (type !== 'a' && type !== 'e') throw new TypeError("WebAssembly.Table(): Descriptor property 'element' must be a WebAssembly reference type");
    if (least > 1e7) throw new RangeError(`WebAssembly.Table(): Property 'initial': value ${least} is above the upper bound 10000000`);
    return make(Table, 'Table', { handle: n.table(type, least, most ?? -1, arguments.length < 2 || init === undefined && type === 'a' ? zero(type) : init), type, most }, proto(new.target, Table));
  }
  function Global(descriptor, value) {
    if (!new.target) throw new TypeError('WebAssembly.Global(): WebAssembly.Global must be invoked with \'new\'');
    object(descriptor, 'Global(): Argument 0 must be a global descriptor');
    const mutable = !!descriptor.mutable, type = letter(descriptor.value, "Global(): Descriptor property 'value' must be a WebAssembly type");
    if (type === 'v') throw new TypeError("WebAssembly.Global(): Descriptor property 'value' must not be 'v128'");
    return make(Global, 'Global', { handle: n.global(type, mutable, value === undefined && !(type === 'e' && arguments.length > 1) ? zero(type) : value), type, mutable }, proto(new.target, Global));
  }
  function Tag(descriptor) {
    if (!new.target) throw new TypeError('WebAssembly.Tag(): WebAssembly.Tag must be invoked with \'new\'');
    object(descriptor, 'Tag(): Argument 0 must be a tag type');
    object(descriptor.parameters, "Tag(): Argument 0 must be a tag type with 'parameters'");
    const types = [...descriptor.parameters].map((t, i) => letter(t, `Tag(): Argument 0 parameter type at index #${i} must be a value type`)).join('');
    return make(Tag, 'Tag', { handle: n.tag(types), types }, proto(new.target, Tag));
  }
  function Exception(tag, payload, options) {
    if (!new.target) throw new TypeError('WebAssembly.Exception(): WebAssembly.Exception must be invoked with \'new\'');
    if (!is(tag, 'Tag')) throw new TypeError('WebAssembly.Exception(): Argument 0 must be a WebAssembly tag');
    const t = own(tag, 'Tag'), values = [...object(payload, 'Exception(): Argument 1 must be iterable')];
    if (values.length !== t.types.length) throw new TypeError('WebAssembly.Exception(): Number of exception values does not match signature length');
    const e = thrown(n.exception(t.handle, t.types, values), proto(new.target, Exception));
    if (options?.traceStack) defineProperty(e, 'stack', { value: new Error().stack, writable: true, configurable: true });
    return e;
  }
  const checked = (t, at, what) => { const i = index(at, `Table.${what}: Argument 0`); if (i >= n.tableSize(t.handle)) throw new RangeError(`WebAssembly.Table.${what}: invalid address ${i} in ${t.type === 'a' ? 'funcref' : 'externref'} table of size ${n.tableSize(t.handle)}`); return i; };
  const element = (t, args, k, what) => {
    if (args.length <= k) return zero(t.type);
    if (t.type === 'a' && args[k] !== null && n.signature(args[k]) === undefined) throw new TypeError(`WebAssembly.Table.${what}: Argument ${k} is invalid${what === 'set()' ? ' for table' : ''}: function-typed object must be null (if nullable) or a Wasm function object`);
    return args[k];
  };
  const payload = (e, tag, what) => {
    const x = own(e, 'Exception');
    if (!is(tag, 'Tag')) throw new TypeError(`WebAssembly.Exception.${what}: Argument 0 must be a WebAssembly tag`);
    const t = own(tag, 'Tag'); return n.payload(x.handle, t.handle, t.types);
  };
  const methods = [
    [Module, 'Module', {}],
    [Instance, 'Instance', { get exports() { return own(this, 'Instance').exports; } }],
    [Memory, 'Memory', {
      grow(delta) { const m = own(this, 'Memory'), by = index(delta, 'Memory.grow(): Argument 0'), size = n.pages(m.native); if (size + by > (m.most ?? 65536)) throw new RangeError('WebAssembly.Memory.grow(): Maximum memory size exceeded'); const r = n.grow(m.native, by); if (r < 0) throw new RangeError('WebAssembly.Memory.grow(): Unable to grow instance memory'); return r; },
      get buffer() { return buffer(own(this, 'Memory')); },
    }],
    [Table, 'Table', {
      get length() { return n.tableSize(own(this, 'Table').handle); },
      grow(delta, value) { const t = own(this, 'Table'), by = index(delta, 'Table.grow(): Argument 0'), r = n.tableSize(t.handle) + by > Math.min(t.most ?? 1e7, 1e7) ? -1 : n.tableGrow(t.handle, by, t.type, element(t, arguments, 1, 'grow()')); if (r < 0) throw new RangeError(`WebAssembly.Table.grow(): failed to grow table by ${by}`); return r; },
      set(at, value) { const t = own(this, 'Table'), i = checked(t, at, 'set()'); n.tableSet(t.handle, i, t.type, element(t, arguments, 1, 'set()')); },
      get(at) { const t = own(this, 'Table'); return n.tableGet(t.handle, checked(t, at, 'get()'), t.type); },
    }],
    [Global, 'Global', {
      valueOf() { const g = own(this, 'Global'); return n.globalGet(g.handle, g.type); },
      get value() { const g = own(this, 'Global'); return n.globalGet(g.handle, g.type); },
      set value(v) { const g = own(this, 'Global'); if (!g.mutable) throw new TypeError('set WebAssembly.Global.value): Can\'t set the value of an immutable global.'); if (!arguments.length) throw new TypeError('set WebAssembly.Global.value: Argument 0 is required'); n.globalSet(g.handle, g.type, v); },
    }],
    [Tag, 'Tag', {}],
    [Exception, 'Exception', {
      is(tag) { return payload(this, tag, 'is()') !== undefined; },
      getArg(tag, i) { const p = payload(this, tag, 'getArg()'), at = index(i, 'Exception.getArg(): Index'); if (!p) throw new TypeError('WebAssembly.Exception.getArg(): First argument does not match the exception tag'); if (at >= p.length) throw new TypeError('WebAssembly.Exception.getArg(): Index must be convertible to a valid number'); return p[at]; },
    }],
  ];
  const lengths = { grow: 1, set: 1, get: 1, is: 1, getArg: 2 };
  const WebAssembly = create(Object.prototype, { [TAG]: { value: 'WebAssembly', configurable: true } });
  const visible = (to, from) => { for (const k of Object.keys(from)) defineProperty(to, k, { ...Object.getOwnPropertyDescriptor(from, k), enumerable: true, configurable: true }); };
  for (const [C, name, body] of methods) {
    visible(C.prototype, body);
    for (const k in lengths) if (typeof body[k] === 'function') defineProperty(C.prototype[k], 'length', { value: lengths[k], configurable: true });
    defineProperty(C.prototype, TAG, { value: `WebAssembly.${name}`, configurable: true });
    defineProperties(C, { prototype: { writable: false }, length: { value: name === 'Exception' ? 2 : 1, configurable: true } });
    defineProperty(WebAssembly, name, { value: C, writable: true, configurable: true });
  }
  visible(Module, statics);
  // What modules of other kinds would have in common with these.
  const AbstractModuleSource = function AbstractModuleSource() { throw new TypeError('Abstract class AbstractModuleSource not directly constructable'); };
  defineProperty(AbstractModuleSource.prototype, TAG, { get: Object.getOwnPropertyDescriptor({ get [TAG]() { return is(this, 'Module') ? 'WebAssembly.Module' : undefined; } }, TAG).get, configurable: true });
  defineProperty(AbstractModuleSource, 'prototype', { writable: false });
  Object.setPrototypeOf(Module, AbstractModuleSource); Object.setPrototypeOf(Module.prototype, AbstractModuleSource.prototype);
  for (const [name, C] of [['CompileError', CompileError], ['LinkError', LinkError], ['RuntimeError', RuntimeError]]) defineProperty(WebAssembly, name, { value: C, writable: true, configurable: true });

  // Everything is ready at once, but a program is told later, as promises are.
  const soon = f => new P((done, failed) => { apply(then, P.resolve(), [() => { try { done(f()); } catch (e) { failed(e); } }]); });
  const attempt = f => new P((done, failed) => { try { apply(then, f(), [done, failed]); } catch (e) { failed(e); } });
  const both = (m, imports) => { const module = make(Module, 'Module', m); return { module, instance: instance(m, imports, Instance.prototype) }; };
  const imported = (v, what) => { if (v !== undefined) object(v, `${what}: Argument 1 must be an object`); return v; };
  const functions = {
    validate(source) { const b = n.bytes(source); if (!b) throw new TypeError('WebAssembly.validate(): Argument 0 must be a buffer source'); return n.check(b); },
    compile(source) { return attempt(() => { const b = bytes(source, 'compile()'); return soon(() => make(Module, 'Module', compile(b, 'compile()'))); }); },
    instantiate(source, imports = undefined) {
      return attempt(() => {
        if (is(source, 'Module')) { imported(imports, 'instantiate()'); return soon(() => instance(own(source, 'Module'), imports, Instance.prototype)); }
        const b = bytes(source, 'instantiate()'); imported(imports, 'instantiate()');
        return soon(() => both(compile(b, 'instantiate()'), imports));
      });
    },
  };
  // What Node adds with `fetch`: it hands over the bytes of a Response as they come.
  if (stream) {
    const received = (source, what) => new P((done, failed) => stream(source, b => { try { done(compile(bytes(b, what), what)); } catch (e) { failed(e); } }, failed));
    functions.compileStreaming = function compileStreaming(source) { return attempt(() => apply(then, received(source, 'compileStreaming()'), [m => make(Module, 'Module', m)])); };
    functions.instantiateStreaming = function instantiateStreaming(source, imports = undefined) { return attempt(() => { imported(imports, 'instantiateStreaming()'); return apply(then, received(source, 'instantiateStreaming()'), [m => both(m, imports)]); }); };
  }
  visible(WebAssembly, functions);
  // For structured clones: a module's bytes, and a module of them.
  n.module(m => own(m, 'Module').bytes, b => make(Module, 'Module', compile(b, 'Module()')), m => buffer(own(m, 'Memory')), (native, most) => make(Memory, 'Memory', { native, most, shared: true }));
  return WebAssembly;
}
