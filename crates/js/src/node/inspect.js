// util.inspect and util.format. The layout follows the rules of Node's lib/internal/util/inspect.js (MIT licence, see THIRD_PARTY_NOTICES.md).
(ure => {
  const custom = Symbol.for('nodejs.util.inspect.custom'), { sys } = ure;
  const COLORS = { number: [33, 39], bigint: [33, 39], boolean: [33, 39], string: [32, 39], symbol: [32, 39], undefined: [90, 39], null: [1, 22], special: [36, 39], date: [35, 39], regexp: [31, 39] };
  const defaults = { depth: 2, colors: false, compact: 3, breakLength: 80, maxArrayLength: 100, maxStringLength: 10000, showHidden: false, sorted: false, customInspect: true };
  const plain = s => s.replace(/\x1b\[\d+m/g, ''), width = s => { const p = plain(s); return /^[\x20-\x7e]*$/.test(p) ? p.length : [...p].reduce((n, c) => n + (/\p{Mn}/u.test(c) ? 0 : /[ᄀ-ᅟ⺀-꓏가-힣豈-﫿︰-﹯＀-｠￠-￦]|\p{Emoji_Presentation}/u.test(c) ? 2 : 1), 0); };
  const quote = s => { const q = !s.includes("'") ? "'" : !s.includes('"') ? '"' : !s.includes('`') && !s.includes('${') ? '`' : "'"; return q + s.replace(/[\\\x00-\x1f\x7f-\x9f]|[\ud800-\udfff]/gu, c => ({ '\\': '\\\\', '\n': '\\n', '\t': '\\t', '\r': '\\r', '\b': '\\b', '\f': '\\f', '\v': '\\v' })[c] ?? (c > '\xff' ? '\\u' + c.charCodeAt(0).toString(16).toUpperCase() : '\\x' + c.charCodeAt(0).toString(16).toUpperCase().padStart(2, '0'))).replaceAll(q === "'" ? "'" : '\0', "\\'") + q; };
  const tagOf = v => Object.prototype.toString.call(v).slice(8, -1), typedArray = Object.getPrototypeOf(Uint8Array);
  const isProto = (v, C) => { try { return v instanceof C; } catch { return false; } };
  const constructorName = v => { for (let o = v; o; o = Object.getPrototypeOf(o)) { const d = Object.getOwnPropertyDescriptor(o, 'constructor'); if (d && typeof d.value === 'function' && d.value.name && isProto(v, d.value)) return d.value.name; } return null; };

  function inspect(value, options, ...old) {
    if (typeof options === 'boolean') options = { showHidden: options, depth: old[0], colors: old[1] };
    const ctx = { ...defaults, ...options, seen: [], indentation: 0, current: 0, circular: undefined, stylize: null };
    if (ctx.compact === true) ctx.compact = 3;
    ctx.maxArrayLength ??= Infinity; ctx.maxStringLength ??= Infinity;
    ctx.stylize = ctx.colors ? (s, k) => COLORS[k] ? `\x1b[${COLORS[k][0]}m${s}\x1b[${COLORS[k][1]}m` : s : s => s;
    return format(ctx, value, 0);
  }
  function primitive(ctx, v) {
    switch (typeof v) {
      case 'string': {
        let rest = ''; if (v.length > ctx.maxStringLength) { const n = v.length - ctx.maxStringLength; v = v.slice(0, ctx.maxStringLength); rest = `... ${n} more character${n > 1 ? 's' : ''}`; }
        if (v.length > 16 && v.length > ctx.breakLength - ctx.indentation - 4) return v.split(/(?<=\n)/).map(l => ctx.stylize(quote(l), 'string')).join(` +\n${' '.repeat(ctx.indentation + 2)}`) + rest;
        return ctx.stylize(quote(v), 'string') + rest;
      }
      case 'number': return ctx.stylize(Object.is(v, -0) ? '-0' : `${v}`, 'number');
      case 'bigint': return ctx.stylize(`${v}n`, 'bigint');
      case 'symbol': return ctx.stylize(v.toString(), 'symbol');
      default: return ctx.stylize(`${v}`, v === null ? 'null' : typeof v);
    }
  }
  function format(ctx, v, depth, typed) {
    if (v === null || (typeof v !== 'object' && typeof v !== 'function')) return primitive(ctx, v);
    if (ctx.customInspect && typeof v[custom] === 'function' && v[custom] !== inspect) {
      const left = ctx.depth === null ? null : ctx.depth - depth, r = v[custom](left, { ...ctx, depth: left, seen: undefined }, inspect);
      if (r !== v) return typeof r === 'object' && r !== null ? format(ctx, r, depth) : `${r}`.replaceAll('\n', `\n${' '.repeat(ctx.indentation)}`);
    }
    if (ctx.seen.includes(v)) { ctx.circular ??= new Map(); if (!ctx.circular.has(v)) ctx.circular.set(v, ctx.circular.size + 1); return ctx.stylize(`[Circular *${ctx.circular.get(v)}]`, 'special'); }
    return raw(ctx, v, depth, typed);
  }
  const key = (ctx, k) => typeof k === 'symbol' ? ctx.stylize(k.toString(), 'symbol') : /^[a-zA-Z_][a-zA-Z_0-9]*$/.test(k) ? k : ctx.stylize(quote(k), 'string');
  function property(ctx, v, depth, k, inArray) {
    const d = Object.getOwnPropertyDescriptor(v, k) ?? { value: v[k], enumerable: true }; let s;
    if ('value' in d) { ctx.indentation += inArray ? 2 : 2; s = format(ctx, d.value, depth); ctx.indentation -= 2; }
    else s = ctx.stylize(d.get ? d.set ? '[Getter/Setter]' : '[Getter]' : d.set ? '[Setter]' : 'undefined', d.get || d.set ? 'special' : 'undefined');
    return inArray ? s : `${d.enumerable ? key(ctx, k) : `[${String(k)}]`}: ${s}`;
  }
  const functionBase = (v, name, tag) => {
    const source = Function.prototype.toString.call(v);
    if (source.startsWith('class') && source.endsWith('}')) { const parent = Object.getPrototypeOf(v).name; return `[class ${v.name || '(anonymous)'}${name !== 'Function' && name !== null ? ` [${name}]` : ''}${parent ? ` extends ${parent}` : name === null ? ' extends [null prototype]' : ''}]`; }
    return `[${/^(Async|Generator|AsyncGenerator)Function$/.test(tag) ? tag : 'Function'}${v.name === '' ? ' (anonymous)' : `: ${v.name}`}]${name === null ? ' [null prototype]' : ''}`;
  };
  function errorBase(ctx, e, keys) {
    let s = typeof e.stack === 'string' && e.stack ? e.stack : Error.prototype.toString.call(e);
    for (const k of ['name', 'message', 'stack']) { const i = keys.indexOf(k); if (i >= 0 && (k === 'stack' || s.includes(e[k]))) keys.splice(i, 1); }
    if ('cause' in e && !keys.includes('cause')) keys.push('cause');
    if (Array.isArray(e.errors) && !keys.includes('errors')) keys.push('errors');
    if (!/\n\s+at /.test(s)) s = `[${s}]`;
    return ctx.indentation ? s.replaceAll('\n', `\n${' '.repeat(ctx.indentation)}`) : s;
  }
  function raw(ctx, v, depth, typed) {
    const name = constructorName(v), tag = tagOf(v); let keys = Object.keys(v), base = '', braces, entries = () => [], isArray = false;
    if (ctx.showHidden) keys = Object.getOwnPropertyNames(v).filter(k => !(Array.isArray(v) && k === 'length'));
    keys = keys.concat(Object.getOwnPropertySymbols(v).filter(s => ctx.showHidden || Object.prototype.propertyIsEnumerable.call(v, s)));
    const prefix = (fallback, size) => { const own = v[Symbol.toStringTag], t = typeof own === 'string' && own !== '' && own !== name ? ` [${own}]` : ''; const n = size === undefined ? '' : `(${size})`; return name === null ? `[${fallback}${n}: null prototype] ` : `${name}${n}${t && !(fallback === own && name !== own) ? t : fallback !== name && fallback !== 'Object' && !t ? ` [${fallback}]` : t ? ` [${own}]` : ''} `; };
    const list = (n, f) => { const out = []; const m = Math.min(ctx.maxArrayLength, n); for (let i = 0; i < m; i++) out.push(f(i)); if (n > m) out.push(`... ${n - m} more item${n - m > 1 ? 's' : ''}`); return out; };
    const inner = x => { ctx.indentation += 2; const s = format(ctx, x, depth1); ctx.indentation -= 2; return s; }, depth1 = depth + 1;
    if (Array.isArray(v)) {
      isArray = true; keys = keys.filter(k => typeof k === 'symbol' || !/^(0|[1-9]\d*)$/.test(k)); braces = [`${name !== 'Array' ? prefix('Array', v.length) : ''}[`, ']'];
      if (v.length === 0 && !keys.length) return `${braces[0]}]`;
      entries = () => { const out = []; let i = 0; for (; i < v.length && out.length < ctx.maxArrayLength; i++) { if (Object.hasOwn(v, i)) out.push(property(ctx, v, depth1, i, true)); else { let n = 0; while (i < v.length && !Object.hasOwn(v, i)) { n++; i++; } i--; out.push(ctx.stylize(`<${n} empty item${n > 1 ? 's' : ''}>`, 'undefined')); } } if (i < v.length) out.push(`... ${v.length - i} more item${v.length - i > 1 ? 's' : ''}`); return out; };
    } else if (isProto(v, typedArray)) { isArray = true; keys = keys.filter(k => !/^\d+$/.test(String(k))); braces = [`${prefix(tag, v.length)}[`, ']']; if (!v.length && !keys.length) return `${braces[0]}]`; entries = () => list(v.length, i => primitive(ctx, v[i])); }
    else if (tag === 'Set' || isProto(v, Set)) { braces = [`${prefix('Set', v.size)}{`, '}']; if (!v.size && !keys.length) return `${braces[0]}}`; entries = () => { const a = [...Set.prototype.values.call(v)]; return list(a.length, i => inner(a[i])); }; }
    else if (tag === 'Map' || isProto(v, Map)) { braces = [`${prefix('Map', v.size)}{`, '}']; if (!v.size && !keys.length) return `${braces[0]}}`; entries = () => { const a = [...Map.prototype.entries.call(v)]; return list(a.length, i => `${inner(a[i][0])} => ${inner(a[i][1])}`); }; }
    else if (/^(Map|Set|Array|String|RegExp String) Iterator$/.test(tag)) { braces = [`[${tag}] {`, '}']; }
    else {
      braces = [name === 'Object' && tag === 'Object' ? '{' : `${prefix('Object')}{`, '}'];
      if (tag === 'Arguments') { braces = ['[Arguments] [', ']']; isArray = true; keys = []; entries = () => list(v.length, i => inner(v[i])); }
      else if (typeof v === 'function') { base = functionBase(v, name, tag); if (!keys.length) return ctx.stylize(base, 'special'); braces[0] = '{'; base = ctx.stylize(base, 'special'); }
      else if (tag === 'RegExp' || isProto(v, RegExp)) { base = ctx.stylize(RegExp.prototype.toString.call(v), 'regexp'); if (!keys.length) return base; braces[0] = '{'; }
      else if (tag === 'Date' || isProto(v, Date)) { base = ctx.stylize(Number.isNaN(Date.prototype.getTime.call(v)) ? 'Invalid Date' : Date.prototype.toISOString.call(v), 'date'); if (!keys.length) return base; braces[0] = '{'; }
      else if (tag === 'Error' || isProto(v, Error)) { base = errorBase(ctx, v, keys); if (!keys.length) return base; braces[0] = '{'; }
      else if (/^(Number|String|Boolean|BigInt|Symbol)$/.test(tag) && typeof v.valueOf() !== 'object') { const p = v.valueOf(); if (tag === 'String') keys = keys.filter(k => !/^\d+$/.test(String(k))); base = ctx.stylize(`[${tag}: ${inspect(p)}]`, typeof p); if (!keys.length) return base; braces[0] = '{'; }
      else if (tag === 'Promise') { braces[0] = `${prefix('Promise')}{`; const [state, r] = sys.promise(v); entries = () => state === 'pending' ? [ctx.stylize('<pending>', 'special')] : [state === 'rejected' ? `${ctx.stylize('<rejected>', 'special')} ${inner(r)}` : inner(r)]; }
      else if (tag === 'WeakMap' || tag === 'WeakSet') { braces[0] = `${prefix(tag)}{`; entries = () => [ctx.stylize('<items unknown>', 'special')]; }
      else if (tag === 'WeakRef') { braces[0] = `${prefix(tag)}{`; entries = () => [inner(v.deref())]; }
      else if (tag === 'ArrayBuffer' || tag === 'SharedArrayBuffer') { const b = new Uint8Array(v); braces[0] = `${prefix(tag)}{`; entries = () => [`[Uint8Contents]: <${[...b.subarray(0, 50)].map(x => x.toString(16).padStart(2, '0')).join(' ')}${b.length > 50 ? ` ... ${b.length - 50} more bytes` : ''}>`, `byteLength: ${ctx.stylize(`${b.length}`, 'number')}`]; }
      else if (tag === 'DataView') { braces[0] = `${prefix(tag)}{`; entries = () => ['byteLength', 'byteOffset', 'buffer'].map(k => `${k}: ${inner(v[k])}`); }
      else if (!keys.length) return `${braces[0]}}`;
    }
    if (ctx.depth !== null && depth > ctx.depth) { const n = (Array.isArray(v) ? 'Array' : name === null ? 'Object: null prototype' : prefix('Object').trim()); return ctx.stylize(`[${n}]`, 'special'); }
    ctx.seen.push(v); ctx.current = depth;
    const out = [...entries(), ...keys.map(k => property(ctx, v, depth1, k, false))]; ctx.seen.pop();
    if (ctx.circular?.has(v)) { const ref = ctx.stylize(`<ref *${ctx.circular.get(v)}>`, 'special'); if (base) base = `${ref} ${base}`; else braces[0] = `${ref} ${braces[0]}`; }
    if (ctx.sorted && !isArray) out.sort(typeof ctx.sorted === 'function' ? ctx.sorted : undefined);
    return single(ctx, out, base, braces, isArray, depth, v);
  }
  function single(ctx, out, base, braces, isArray, depth, v) {
    if (ctx.compact >= 1) {
      const before = out.length; if (isArray && before > 6) out = group(ctx, out, v);
      if (ctx.current - depth < ctx.compact && before === out.length) {
        const start = out.length + ctx.indentation + braces[0].length + base.length + 10, total = out.reduce((n, s) => n + (ctx.colors ? plain(s) : s).length, out.length + start);
        if (total <= ctx.breakLength && !base.includes('\n')) { const joined = out.join(', '); if (!joined.includes('\n')) return `${base ? `${base} ` : ''}${braces[0]} ${joined} ${braces[1]}`; }
      }
    }
    const nl = `\n${' '.repeat(ctx.indentation)}`; return `${base ? `${base} ` : ''}${braces[0]}${nl}  ${out.join(`,${nl}  `)}${nl}${braces[1]}`;
  }
  // Long arrays in columns.
  function group(ctx, out, v) {
    const more = ctx.maxArrayLength < out.length, n = out.length - (more ? 1 : 0), lens = out.slice(0, n).map(width), total = lens.reduce((a, b) => a + b + 2, 0), max = Math.max(...lens), actual = max + 2;
    if (!(actual * 3 + ctx.indentation < ctx.breakLength && (total / actual > 5 || max <= 6))) return out;
    const bias = Math.sqrt(actual - total / out.length), biased = Math.max(actual - 3 - bias, 1), columns = Math.min(Math.round(Math.sqrt(2.5 * biased * n) / biased), Math.floor((ctx.breakLength - ctx.indentation) / actual), ctx.compact * 4, 15);
    if (columns <= 1) return out;
    const widths = Array.from({ length: columns }, (_, i) => { let m = 0; for (let j = i; j < n; j += columns) m = Math.max(m, lens[j]); return m + 2; }), numbers = v !== undefined && Array.prototype.every.call(v, x => typeof x === 'number' || typeof x === 'bigint'), rows = [];
    for (let i = 0; i < n; i += columns) { const end = Math.min(i + columns, n); let s = '', j = i; for (; j < end - 1; j++) { const cell = `${out[j]}, `, pad = ' '.repeat(Math.max(0, widths[j - i] - lens[j] - 2)); s += numbers ? pad + cell : cell + pad; } s += numbers ? ' '.repeat(Math.max(0, widths[j - i] - 2 - lens[j])) + out[j] : out[j]; rows.push(s); }
    if (more) rows.push(out[n]); return rows;
  }
  function formatWith(options, ...args) {
    let i = 0, s = '', join = '';
    if (typeof args[0] === 'string') {
      i = 1;
      s = args.length === 1 ? args[0] : args[0].replace(/%([sdifjoOc%])/g, (m, k) => {
        if (k === '%') return '%'; if (i >= args.length) return m; const a = args[i++];
        switch (k) {
          case 's': return typeof a === 'string' ? a : typeof a === 'bigint' ? `${a}n` : Object.is(a, -0) ? '-0' : typeof a === 'object' && a !== null && !(Object.hasOwn(a, 'toString') || (isProto(a, Error) || !/^(Object|Array)$/.test(constructorName(a) ?? 'Object')) && a.toString !== Object.prototype.toString) ? inspect(a, { ...options, depth: 0, colors: false, compact: 3 }) : String(a);
          case 'd': return typeof a === 'bigint' ? `${a}n` : typeof a === 'symbol' ? 'NaN' : `${Object.is(Number(a), -0) ? '-0' : Number(a)}`;
          case 'i': return typeof a === 'bigint' ? `${a}n` : typeof a === 'symbol' ? 'NaN' : `${parseInt(a)}`;
          case 'f': return typeof a === 'symbol' ? 'NaN' : `${parseFloat(a)}`;
          case 'j': try { return JSON.stringify(a); } catch { return '[Circular]'; }
          case 'o': return inspect(a, { ...options, showHidden: true, depth: 4 });
          case 'O': return inspect(a, options);
          default: return '';
        }
      }); join = ' ';
    }
    for (; i < args.length; i++) { s += join + (typeof args[i] === 'string' ? args[i] : inspect(args[i], options)); join = ' '; }
    return s;
  }
  inspect.custom = custom; inspect.defaultOptions = defaults; inspect.colors = COLORS;
  Object.assign(ure, { inspect, formatWith, width, constructorName });
})
