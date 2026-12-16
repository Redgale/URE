// require, and what import needs to know about files that are not ES modules.
(ure => {
  const { sys, fail, builtins: b } = ure, cache = { __proto__: null }, extensions = { '.js': undefined, '.json': undefined, '.node': undefined }; let main;
  // Parts of Node that a browser cannot offer, or that nobody has written yet.
  const MISSING = ['async_hooks', 'cluster', 'constants', 'dgram', 'diagnostics_channel', 'dns', 'dns/promises', 'domain', 'http', 'http2', 'https', 'inspector', 'net', 'punycode', 'repl', 'sea', 'sqlite', 'stream', 'stream/promises', 'stream/web', 'stream/consumers', 'string_decoder', 'test', 'tls', 'trace_events', 'tty', 'v8', 'vm', 'wasi', 'worker_threads', 'zlib'];
  const missing = n => { throw fail(Error, 'ERR_UNKNOWN_BUILTIN_MODULE', MISSING.includes(n) ? `node:${n} is part of Node, but not available in URE's js` : `No such built-in module: node:${n}`); };
  const builtin = spec => { const n = spec.replace(/^node:/, ''); if (Object.hasOwn(b, n) || n in b) return n; if (n !== spec || MISSING.includes(n)) { if (n !== spec) missing(n); return undefined; } return undefined; };
  // A package of the same name can stand in for a missing module, unless it was asked for with "node:".
  ure.builtinName = spec => builtin(spec);
  class Module {
    constructor(id, parent) { this.id = id; this.path = b.path.dirname(id); this.exports = {}; this.filename = id; this.loaded = false; this.children = []; this.paths = []; Object.defineProperty(this, 'parent', { value: parent, configurable: true }); parent?.children.push(this); } require(s) { return make(this)(s); }
    static _cache = cache; static _extensions = extensions; static builtinModules = Object.keys(b).sort(); static isBuiltin(s) { try { return builtin(s) !== undefined; } catch { return false; } } static createRequire(f) { const file = ure.pathOf(typeof f === 'string' && f.startsWith('file:') ? new URL(f) : f); return make(new Module(file)); }
  }
  const find = (spec, dir) => { try { return sys.resolve(spec, dir); } catch (e) { if (MISSING.includes(spec)) missing(spec); throw e; } };
  function make(m) {
    const require = spec => { if (typeof spec !== 'string') throw fail(TypeError, 'ERR_INVALID_ARG_TYPE', `The "id" argument must be of type string. Received ${ure.inspect(spec)}`); const n = builtin(spec); if (n !== undefined) return b[n]; try { return load(find(spec, m.path), m).exports; } catch (e) { if (e?.code === 'MODULE_NOT_FOUND' && !e.requireStack) { e.requireStack = [m.filename]; } throw e; } };
    require.resolve = spec => builtin(spec) ?? find(spec, m.path); require.cache = cache; require.extensions = extensions; require.main = main; return require;
  }
  function load(file, parent, first) {
    if (cache[file]) return cache[file]; const m = new Module(file, parent); if (first) { main = m; m.id = '.'; } cache[file] = m;
    try { if (file.endsWith('.json')) { const t = b.fs.readFileSync(file, 'utf8').replace(/^﻿/, ''); try { m.exports = JSON.parse(t); } catch (e) { e.message = `${file}: ${e.message}`; throw e; } } else sys.commonjs(file).call(m.exports, m.exports, make(m), m, file, m.path); m.loaded = true; } catch (e) { delete cache[file]; throw e; } return m;
  }
  Module.Module = Module; b.module = Module; Module.builtinModules = Object.keys(b).sort();
  ure.main = file => { load(file, undefined, true); };
  ure.wrapped = name => { const v = name.startsWith('node:') ? b[name.slice(5)] : load(name).exports, names = name.endsWith('.json') || v === null || (typeof v !== 'object' && typeof v !== 'function') ? [] : Object.keys(Object.getOwnPropertyDescriptors(v)).filter(k => /^[A-Za-z_$][\w$]*$/.test(k) && k !== 'default' && !(typeof v === 'function' && /^(length|name|prototype|arguments|caller)$/.test(k)) && (typeof v !== 'function' || Object.hasOwn(v, k))); return [v, names]; };
  ure.meta = (meta, file) => { const own = make(new Module(file)); Object.assign(meta, { dirname: b.path.dirname(file), filename: file, url: b.url.pathToFileURL(file).href, main: false, resolve: s => { const n = builtin(s); return n !== undefined ? `node:${n}` : b.url.pathToFileURL(own.resolve(s)).href; } }); };
  ure.globalRequire = file => { const m = new Module(file); ure.global({ require: make(m), module: m, exports: m.exports, __filename: b.path.basename(file), __dirname: ".", ...Object.fromEntries(Object.keys(b).filter(k => /^\w+$/.test(k) && !(k in globalThis)).map(k => [k, b[k]])) }); };
})
