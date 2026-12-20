// OpenGL ES 3.0 and EGL 1.4 for a program, over WebGL2 on OffscreenCanvas in its worker (docs: ADR 0025).
// The program imports these from `ure_gl` (sdk/c/khronos). `memory()` is its memory, `thread()` the thread calling.
// GL's names are numbers that index tables of WebGL objects; data the program passes is copied out of its memory.
const graphics = (memory, proc, thread) => {
  const text = new TextDecoder(), bytes = new TextEncoder();
  const buf = () => memory().buffer, dv = () => new DataView(buf());
  const u8 = (p, n) => new Uint8Array(buf(), p >>> 0, n);
  const copy = (p, n) => u8(p, n).slice();
  const geti = p => dv().getInt32(p >>> 0, true), seti = (p, v) => { if (p) dv().setInt32(p >>> 0, v, true); };
  const setu = (p, v) => { if (p) dv().setUint32(p >>> 0, v >>> 0, true); }, setf = (p, v) => { if (p) dv().setFloat32(p >>> 0, v, true); };
  const set64 = (p, v) => { if (p) dv().setBigInt64(p >>> 0, BigInt(Math.trunc(Number(v))), true); };
  const strlen = p => { const m = new Uint8Array(buf()); let e = p >>> 0; while (m[e]) e++; return e - (p >>> 0); };
  const cstr = (p, n = -1) => p ? text.decode(copy(p, n >= 0 ? n : strlen(p))) : '';
  // Writes a text as GL's getters do: at most `max` bytes with the zero, and its length without it.
  const out = (s, max, lengthAt, at) => { const b = bytes.encode(s), n = Math.max(0, Math.min(b.length, max - 1)); if (at && max > 0) { u8(at, n).set(b.subarray(0, n)); u8(at + n, 1)[0] = 0; } seti(lengthAt, n); };
  // Texts GL returns pointers to live in pages of memory of their own, which the program's malloc never gets: sbrk only grows.
  let page = 0, used = 0; const kept = new Map();
  const cstring = s => {
    let p = kept.get(s); if (p) return p;
    const b = bytes.encode(s + '\0');
    if (!page || used + b.length > 65536) { const pages = Math.ceil(b.length / 65536); page = memory().grow(pages) * 65536; used = 0; }
    p = page + used; u8(p, b.length).set(b); used += b.length; kept.set(s, p); return p;
  };

  // ---- EGL ----
  const E = { SUCCESS: 0x3000, NOT_INITIALIZED: 0x3001, BAD_ACCESS: 0x3002, BAD_ALLOC: 0x3003, BAD_ATTRIBUTE: 0x3004, BAD_CONFIG: 0x3005, BAD_CONTEXT: 0x3006, BAD_DISPLAY: 0x3008, BAD_MATCH: 0x3009, BAD_NATIVE_PIXMAP: 0x300A, BAD_NATIVE_WINDOW: 0x300B, BAD_PARAMETER: 0x300C, BAD_SURFACE: 0x300D, NONE: 0x3038 };
  let eglError = E.SUCCESS, initialized = false, available, renderer = '';
  const fail = (e, r = 0) => { eglError = e; return r; }, ok = (r = 1) => { eglError = E.SUCCESS; return r; };
  const webgl2 = () => {
    if (available === undefined) { try { const g = typeof OffscreenCanvas === 'function' && new OffscreenCanvas(1, 1).getContext('webgl2'); available = !!g; if (g) { const d = g.getExtension('WEBGL_debug_renderer_info'); renderer = d ? g.getParameter(d.UNMASKED_RENDERER_WEBGL) : g.getParameter(g.RENDERER); g.getExtension('WEBGL_lose_context')?.loseContext(); } } catch { available = false; } }
    return available;
  };
  const configs = [{ id: 1, alpha: 8, depth: 0, stencil: 0 }, { id: 2, alpha: 8, depth: 24, stencil: 8 }, { id: 3, alpha: 0, depth: 0, stencil: 0 }, { id: 4, alpha: 0, depth: 24, stencil: 8 }];
  const config = id => configs.find(c => c.id === id);
  const attribute = (c, a) => ({ 0x3020: 24 + c.alpha, 0x3021: c.alpha, 0x3022: 8, 0x3023: 8, 0x3024: 8, 0x3025: c.depth, 0x3026: c.stencil, 0x3027: E.NONE, 0x3028: c.id, 0x3029: 0, 0x302A: 4096, 0x302B: 4096 * 4096, 0x302C: 4096, 0x302D: 0, 0x302E: 0, 0x302F: E.NONE,
    0x3031: 0, 0x3032: 0, 0x3033: 0x5, 0x3034: E.NONE, 0x3035: 0, 0x3036: 0, 0x3037: 0, 0x3039: 0, 0x303A: 0, 0x303B: 0, 0x303C: 1, 0x303D: 0, 0x303E: 0, 0x303F: 0x308E, 0x3040: 0x45, 0x3042: 0x45 })[a];
  const pairs = p => { const r = []; if (p) for (let i = 0; geti(p + i * 8) !== E.NONE && i < 256; i++) r.push([geti(p + i * 8), geti(p + i * 8 + 4)]); return r; };
  const surfaces = new Map(), contexts = new Map(), current = new Map();
  let nextSurface = 1, nextContext = 1;
  const size = s => (s.window >= 0 && proc.window_size(s.window)) || [s.width, s.height];
  // A window surface is as big as the window when a frame starts: at the first drawing after eglMakeCurrent or a swap.
  // Resizing the canvas clears it, so it happens only then.
  // A pbuffer leaves a canvas that has drawn windows as it is: Prism, for one, makes one current between frames.
  const fit = c => { const s = c.draw; c.fresh = false; if (!s || (s.window < 0 && c.windowed)) return; if (s.window >= 0) c.windowed = true; const [w, h] = size(s); if (c.canvas.width !== w) c.canvas.width = w; if (c.canvas.height !== h) c.canvas.height = h; };
  const display = d => d === 1 || fail(E.BAD_DISPLAY, false);
  const ready = d => display(d) && (initialized || fail(E.NOT_INITIALIZED, false));
  const surfaceFor = (d, cfg, window, attribs) => {
    if (!ready(d)) return 0; const c = config(cfg); if (!c) return fail(E.BAD_CONFIG);
    const s = { id: nextSurface++, window, config: c, width: 0, height: 0 };
    for (const [a, v] of pairs(attribs)) { if (a === 0x3057) s.width = v; else if (a === 0x3056) s.height = v; }
    surfaces.set(s.id, s); return ok(s.id);
  };
  const egl = {
    eglGetError: () => { const e = eglError; eglError = E.SUCCESS; return e; },
    eglGetDisplay: () => ok(1),
    eglGetPlatformDisplay: () => ok(1),
    eglInitialize: (d, major, minor) => { if (!display(d)) return 0; if (!webgl2()) return fail(E.NOT_INITIALIZED); initialized = true; seti(major, 1); seti(minor, 4); return ok(); },
    eglTerminate: d => { if (!display(d)) return 0; initialized = false; return ok(); },
    eglQueryString: (d, name) => { if (!ready(d)) return 0; const s = { 0x3053: 'URE', 0x3054: '1.4 URE (WebGL2)', 0x3055: '', 0x308D: 'OpenGL_ES' }[name]; return s === undefined ? fail(E.BAD_PARAMETER) : ok(cstring(s)); },
    eglGetConfigs: (d, at, room, count) => { if (!ready(d)) return 0; const n = at ? Math.min(room, configs.length) : configs.length; for (let i = 0; at && i < n; i++) seti(at + i * 4, configs[i].id); seti(count, n); return ok(); },
    eglChooseConfig: (d, attribs, at, room, count) => {
      if (!ready(d)) return 0;
      const want = pairs(attribs), found = configs.filter(c => want.every(([a, v]) => {
        if (v === -1) return true; // EGL_DONT_CARE
        if (a === 0x3033) return (v & ~0x5) === 0; if (a === 0x3040 || a === 0x3042) return (v & ~0x45) === 0;
        if (a === 0x3028) return c.id === v; if (a === 0x3031 || a === 0x3032) return v === 0;
        if (a >= 0x3020 && a <= 0x3026) return attribute(c, a) >= v; if (a === 0x303F) return v === 0x308E;
        if (a === 0x3034) return v === E.NONE;
        return true;
      }));
      const alpha = want.some(([a, v]) => a === 0x3021 && v > 0);
      found.sort((p, q) => (alpha ? q.alpha - p.alpha : 0) || p.depth - q.depth || p.stencil - q.stencil);
      const n = at ? Math.min(room, found.length) : found.length;
      for (let i = 0; at && i < n; i++) seti(at + i * 4, found[i].id);
      seti(count, n); return ok();
    },
    eglGetConfigAttrib: (d, cfg, a, at) => { if (!ready(d)) return 0; const c = config(cfg); if (!c) return fail(E.BAD_CONFIG); const v = attribute(c, a); if (v === undefined) return fail(E.BAD_ATTRIBUTE); seti(at, v); return ok(); },
    eglCreateWindowSurface: (d, cfg, window, attribs) => window < 0 ? fail(E.BAD_NATIVE_WINDOW) : surfaceFor(d, cfg, window, attribs),
    eglCreatePlatformWindowSurface: (d, cfg, windowAt, attribs) => windowAt ? egl.eglCreateWindowSurface(d, cfg, geti(windowAt), attribs) : fail(E.BAD_NATIVE_WINDOW),
    eglCreatePbufferSurface: (d, cfg, attribs) => surfaceFor(d, cfg, -1, attribs),
    eglCreatePixmapSurface: () => fail(E.BAD_NATIVE_PIXMAP),
    eglCreatePlatformPixmapSurface: () => fail(E.BAD_NATIVE_PIXMAP),
    eglCreatePbufferFromClientBuffer: () => fail(E.BAD_PARAMETER),
    eglDestroySurface: (d, s) => { if (!ready(d)) return 0; return surfaces.delete(s) ? ok() : fail(E.BAD_SURFACE); },
    eglQuerySurface: (d, id, a, at) => {
      if (!ready(d)) return 0; const s = surfaces.get(id); if (!s) return fail(E.BAD_SURFACE);
      const [w, h] = size(s), v = { 0x3057: w, 0x3056: h, 0x3028: s.config.id, 0x3093: 0x3095, 0x3086: s.window >= 0 ? 0x3084 : 0x3085, 0x3058: 0, 0x3090: 0, 0x3091: 0, 0x3092: -1, 0x3098: 0 }[a];
      if (v === undefined) return fail(E.BAD_ATTRIBUTE); seti(at, v); return ok();
    },
    eglSurfaceAttrib: d => ready(d) ? ok() : 0,
    eglBindTexImage: () => fail(E.BAD_MATCH), eglReleaseTexImage: () => fail(E.BAD_MATCH),
    eglSwapInterval: d => ready(d) ? ok() : 0,
    eglBindAPI: api => api === 0x30A0 ? ok() : fail(E.BAD_PARAMETER),
    eglQueryAPI: () => 0x30A0,
    eglCreateContext: (d, cfg, share, attribs) => {
      if (!ready(d)) return 0; const c = config(cfg); if (!c) return fail(E.BAD_CONFIG);
      if (share) return fail(E.BAD_MATCH); // WebGL contexts cannot share objects.
      let version = 1; for (const [a, v] of pairs(attribs)) if (a === 0x3098) version = v;
      if (version > 3) return fail(E.BAD_MATCH);
      const canvas = new OffscreenCanvas(1, 1), gl = canvas.getContext('webgl2', { alpha: c.alpha > 0, depth: c.depth > 0, stencil: c.stencil > 0, antialias: false, preserveDrawingBuffer: false, powerPreference: 'high-performance' });
      if (!gl) return fail(E.BAD_ALLOC);
      const k = { id: nextContext++, gl, canvas, config: c, version, draw: null, read: null, error: 0, names: {}, next: {}, program: null, unpack: { 0x0CF5: 4, 0x0CF2: 0, 0x806E: 0, 0x0CF3: 0, 0x0CF4: 0, 0x806D: 0 }, pack: { 0x0D05: 4, 0x0D02: 0, 0x0D03: 0, 0x0D04: 0 }, arrays: [], scratch: [], indices: null, bound: { 0x8892: null, 0x8893: null, 0x88EB: null, 0x88EC: null }, vao: null };
      contexts.set(k.id, k); return ok(k.id);
    },
    eglDestroyContext: (d, id) => { if (!ready(d)) return 0; const k = contexts.get(id); if (!k) return fail(E.BAD_CONTEXT); contexts.delete(id); k.gl.getExtension('WEBGL_lose_context')?.loseContext(); return ok(); },
    eglMakeCurrent: (d, draw, read, id) => {
      if (!ready(d)) return 0;
      if (!id) { current.delete(thread()); return ok(); }
      const k = contexts.get(id); if (!k) return fail(E.BAD_CONTEXT);
      const s = surfaces.get(draw); if (draw && !s) return fail(E.BAD_SURFACE);
      k.draw = s ?? null; k.read = surfaces.get(read) ?? k.draw; fit(k); current.set(thread(), k);
      // As in GLES, the viewport and scissor start as big as the first surface.
      if (!k.placed && k.draw) { k.placed = true; k.gl.viewport(0, 0, k.canvas.width, k.canvas.height); k.gl.scissor(0, 0, k.canvas.width, k.canvas.height); }
      k.fresh = true; return ok();
    },
    eglGetCurrentContext: () => current.get(thread())?.id ?? 0,
    eglGetCurrentSurface: which => { const k = current.get(thread()); return (which === 0x305A ? k?.read : k?.draw)?.id ?? 0; },
    eglGetCurrentDisplay: () => current.has(thread()) ? 1 : 0,
    eglQueryContext: (d, id, a, at) => { if (!ready(d)) return 0; const k = contexts.get(id); if (!k) return fail(E.BAD_CONTEXT); const v = { 0x3028: k.config.id, 0x3097: 0x30A0, 0x3098: k.version, 0x3086: 0x3084 }[a]; if (v === undefined) return fail(E.BAD_ATTRIBUTE); seti(at, v); return ok(); },
    eglWaitClient: () => { current.get(thread())?.gl.finish(); return ok(); }, eglWaitGL: () => egl.eglWaitClient(), eglWaitNative: () => ok(), eglReleaseThread: () => { current.delete(thread()); return ok(); },
    eglCopyBuffers: () => fail(E.BAD_NATIVE_PIXMAP),
    // Shows what was drawn in the window, which takes it without a copy, and waits until the screen is ready for more.
    eglSwapBuffers: (d, id) => {
      if (!ready(d)) return 0; const s = surfaces.get(id); if (!s) return fail(E.BAD_SURFACE);
      const k = current.get(thread()); if (!k || k.draw !== s) return fail(E.BAD_SURFACE);
      if (s.window < 0) return ok();
      if (k.fresh) fit(k);
      const [w, h] = [k.canvas.width, k.canvas.height], picture = k.canvas.transferToImageBitmap();
      k.fresh = true;
      const r = proc.present_bitmap(thread(), s.window, w, h, picture), done = v => v < 0 ? fail(E.BAD_NATIVE_WINDOW) : ok();
      return r instanceof Promise ? r.then(done) : done(r);
    },
    eglCreateSync: () => fail(E.BAD_PARAMETER), eglDestroySync: () => fail(E.BAD_PARAMETER), eglClientWaitSync: () => fail(E.BAD_PARAMETER), eglWaitSync: () => fail(E.BAD_PARAMETER), eglGetSyncAttrib: () => fail(E.BAD_PARAMETER),
    eglCreateImage: () => fail(E.BAD_PARAMETER), eglDestroyImage: () => fail(E.BAD_PARAMETER),
  };

  // ---- GL ----
  const ctx = () => current.get(thread());
  // The context, if it is about to draw: the frame starts here.
  const drawing = () => { const k = ctx(); if (k?.fresh) fit(k); return k; };
  const error = (k, e) => { if (k && !k.error) k.error = e; };
  // Object names, a table for each kind. A name the program never asked for becomes an object when bound, as in GLES.
  const MAKE = { buffer: 'createBuffer', texture: 'createTexture', framebuffer: 'createFramebuffer', renderbuffer: 'createRenderbuffer', vao: 'createVertexArray', query: 'createQuery', sampler: 'createSampler', feedback: 'createTransformFeedback' };
  const table = (k, kind) => k.names[kind] ??= new Map();
  const remember = (k, kind, o, n) => { if (!o) return 0; n ??= (k.next[kind] = Math.max(k.next[kind] ?? 0, table(k, kind).size) + 1); while (table(k, kind).has(n)) n = k.next[kind] = n + 1; o.ure = n; table(k, kind).set(n, o); return n; };
  const find = (k, kind, n) => n ? table(k, kind).get(n) ?? null : null;
  const bindable = (k, kind, n) => { if (!n) return null; let o = table(k, kind).get(n); if (!o && MAKE[kind]) { o = k.gl[MAKE[kind]](); remember(k, kind, o, n); } return o; };
  const gen = kind => (n, at) => { const k = ctx(); if (!k) return; for (let i = 0; i < n; i++) seti(at + i * 4, remember(k, kind, k.gl[MAKE[kind]]())); };
  const del = (kind, f) => (n, at) => { const k = ctx(); if (!k) return; for (let i = 0; i < n; i++) { const id = geti(at + i * 4), o = find(k, kind, id); if (o) { k.gl[f](o); table(k, kind).delete(id); } } };
  const is = (kind, f) => n => { const k = ctx(); const o = k && find(k, kind, n); return o && k.gl[f](o) ? 1 : 0; };
  const nameOf = o => o?.ure ?? 0;
  const shader = n => { const k = ctx(); return k ? find(k, 'program', n) : null; };
  // Uniform locations are numbers for each program; WebGL's are objects.
  const location = l => { const p = ctx()?.program; return l >= 0 && p?.locations ? p.locations[l] ?? null : null; };
  // Pixels: how many bytes an image of these takes, with the alignment and row length set by glPixelStorei.
  const PACKED2 = [0x8363, 0x8033, 0x8034, 0x140B], PACKED4 = [0x8368, 0x8C3B, 0x8C3E, 0x84FA], COMPONENTS = { 0x1903: 1, 0x8D94: 1, 0x8227: 2, 0x8228: 2, 0x1907: 3, 0x8D98: 3, 0x1908: 4, 0x8D99: 4, 0x1909: 1, 0x1906: 1, 0x190A: 2, 0x1902: 1, 0x84F9: 1 };
  const typeBytes = t => ({ 0x1400: 1, 0x1401: 1, 0x1402: 2, 0x1403: 2, 0x1404: 4, 0x1405: 4, 0x1406: 4, 0x140B: 2, 0x8D61: 2 })[t] ?? 1;
  const pixelBytes = (format, type) => PACKED2.includes(type) ? 2 : PACKED4.includes(type) ? 4 : type === 0x8DAD ? 8 : (COMPONENTS[format] ?? 4) * typeBytes(type);
  const imageBytes = (w, h, d, format, type, align, rowLength, imageHeight) => {
    if (!w || !h || !d) return 0;
    const px = pixelBytes(format, type), row = Math.ceil((rowLength || w) * px / align) * align;
    return row * ((imageHeight || h) * (d - 1) + h - 1) + w * px;
  };
  const View = t => ({ 0x1400: Int8Array, 0x1401: Uint8Array, 0x1402: Int16Array, 0x1403: Uint16Array, 0x1404: Int32Array, 0x1405: Uint32Array, 0x1406: Float32Array, 0x140B: Uint16Array, 0x8D61: Uint16Array })[t] ?? (PACKED2.includes(t) ? Uint16Array : PACKED4.includes(t) || t === 0x8DAD ? Uint32Array : Uint8Array);
  // Where the first pixel used is, past those glPixelStorei says to skip. URE skips them itself: WebGL is given only what is used.
  const skipped = (w, h, format, type, align, rowLength, imageHeight, rows, columns, images) => {
    const px = pixelBytes(format, type), row = Math.ceil((rowLength || w) * px / align) * align;
    return images * row * (imageHeight || h) + rows * row + columns * px;
  };
  const SKIPS = [0x0CF3, 0x0CF4, 0x806D, 0x0D03, 0x0D04];
  // BGRA (GL_EXT_texture_format_BGRA8888), which WebGL does not have, becomes RGBA on its way out of the program's memory.
  const BGRA = 0x80E1, rgba = format => format === BGRA ? 0x1908 : format, inner = f => f === BGRA ? 0x1908 : f === 0x93A1 ? 0x8058 : f;
  const swap = b => { for (let i = 0; i + 3 < b.length; i += 4) { const t = b[i]; b[i] = b[i + 2]; b[i + 2] = t; } return b; };
  const pixels = (k, w, h, d, format, type, at) => {
    const u = k.unpack, n = imageBytes(w, h, d, format, type, u[0x0CF5], u[0x0CF2], u[0x806E]), V = View(type), e = V.BYTES_PER_ELEMENT;
    const b = copy(at + skipped(w, h, format, type, u[0x0CF5], u[0x0CF2], u[0x806E], u[0x0CF3], u[0x0CF4], u[0x806D]), Math.ceil(n / e) * e);
    return new V((format === BGRA && type === 0x1401 ? swap(b) : b).buffer);
  };
  const values = (V, at, n) => new V(copy(at, n * V.BYTES_PER_ELEMENT).buffer);
  // Client-side vertex arrays, which WebGL does not have: what a draw needs is copied into buffers of URE's first.
  const clientDraw = (k, vertices, draw) => {
    if (k.fresh) fit(k);
    const gl = k.gl, client = k.vao ? [] : k.arrays.map((a, i) => [a, i]).filter(([a]) => a?.enabled && a.client);
    if (!client.length) return draw();
    for (const [a, i] of client) {
      const each = a.size * typeBytes(a.type), stride = a.stride || each, n = vertices > 0 ? (vertices - 1) * stride + each : 0;
      const b = k.scratch[i] ??= gl.createBuffer();
      gl.bindBuffer(gl.ARRAY_BUFFER, b); gl.bufferData(gl.ARRAY_BUFFER, n ? copy(a.at, n) : 0, gl.STREAM_DRAW);
      if (a.integer) gl.vertexAttribIPointer(i, a.size, a.type, a.stride, 0); else gl.vertexAttribPointer(i, a.size, a.type, a.normalized, a.stride, 0);
    }
    gl.bindBuffer(gl.ARRAY_BUFFER, k.bound[0x8892]);
    draw();
  };
  const indexBytes = t => t === 0x1405 ? 4 : t === 0x1403 ? 2 : 1;
  const drawElements = (mode, count, type, at, instances) => {
    const k = drawing(); if (!k) return; const gl = k.gl, inBuffer = k.vao || k.elements;
    const go = offset => instances === undefined ? gl.drawElements(mode, count, type, offset) : gl.drawElementsInstanced(mode, count, type, offset, instances);
    const clientArrays = !k.vao && k.arrays.some(a => a?.enabled && a.client);
    if (inBuffer && !clientArrays) return go(at);
    let list;
    if (inBuffer) { const n = count * indexBytes(type); list = new (type === 0x1405 ? Uint32Array : type === 0x1403 ? Uint16Array : Uint8Array)(count); gl.getBufferSubData(gl.ELEMENT_ARRAY_BUFFER, at, new Uint8Array(list.buffer, 0, n)); }
    else list = values(type === 0x1405 ? Uint32Array : type === 0x1403 ? Uint16Array : Uint8Array, at, count);
    let most = -1; for (const v of list) if (v > most) most = v;
    clientDraw(k, most + 1, () => {
      if (inBuffer) return go(at);
      k.indices ??= gl.createBuffer(); gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, k.indices); gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, list, gl.STREAM_DRAW);
      go(0); gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, null);
    });
  };
  // glGet*: what WebGL answers, written as the program asked for it.
  const parameter = (k, p) => {
    const gl = k.gl;
    switch (p) {
      case 0x821D: return extensions(k).length; // GL_NUM_EXTENSIONS
      case 0x86A2: case 0x8DF9: case 0x87FE: return 0; // compressed, shader binary and program binary formats
      case 0x86A3: case 0x8DF8: case 0x87FF: return [];
      case 0x8DFA: return true; // GL_SHADER_COMPILER
      case 0x821B: return 3; case 0x821C: return 0; // GL_MAJOR_VERSION, GL_MINOR_VERSION
    }
    try { return gl.getParameter(p); } catch { error(k, 0x0500); return null; }
  };
  const write = (setter, size) => (p, at) => {
    const k = ctx(); if (!k) return; const v = parameter(k, p);
    if (v === null || v === undefined) { if (k.gl.getError() || v === undefined) error(k, 0x0500); setter(at, 0); return; }
    if (typeof v === 'object' && !ArrayBuffer.isView(v) && !Array.isArray(v)) return setter(at, nameOf(v));
    const list = ArrayBuffer.isView(v) || Array.isArray(v) ? [...v] : [v];
    list.forEach((x, i) => setter(at + i * size, typeof x === 'boolean' ? +x : x));
  };
  const extensions = k => k.extensions ??= ['GL_EXT_texture_format_BGRA8888', 'GL_OES_texture_npot', 'GL_OES_element_index_uint', 'GL_OES_depth24', 'GL_OES_rgb8_rgba8', 'GL_OES_packed_depth_stencil', 'GL_OES_standard_derivatives', 'GL_OES_depth_texture', ...(k.gl.getExtension('EXT_color_buffer_float') ? ['GL_EXT_color_buffer_float'] : [])];
  const program = n => shader(n);
  const uniform = (f, n, V) => (l, count, at) => { const k = ctx(), loc = location(l); if (k && loc) k.gl[f](loc, values(V, at, count * n)); };
  const matrix = (f, n) => (l, count, transpose, at) => { const k = ctx(), loc = location(l); if (k && loc) k.gl[f](loc, !!transpose, values(Float32Array, at, count * n)); };
  const call = (f, ...map) => (...a) => { const k = ctx(); if (k) return k.gl[f](...a.map((v, i) => map[i] ? map[i](k, v) : v)); };
  const obj = kind => (k, n) => find(k, kind, n), bind = kind => (k, n) => bindable(k, kind, n), prog = (k, n) => find(k, 'program', n), big = (k, v) => Number(v);
  const counted = (n, at) => [...values(Int32Array, at, n)];

  const gl = {
    glGetError: () => { const k = ctx(); if (!k) return 0; const e = k.error; if (e) { k.error = 0; return e; } return k.gl.getError(); },
    glGetString: name => {
      const k = ctx(); if (!k) return 0;
      const s = { 0x1F00: 'URE', 0x1F01: `WebGL2: ${renderer}`, 0x1F02: 'OpenGL ES 3.0 URE (WebGL 2.0)', 0x8B8C: 'OpenGL ES GLSL ES 3.00', 0x1F03: extensions(k).join(' ') }[name];
      if (s === undefined) { error(k, 0x0500); return 0; } return cstring(s);
    },
    glGetStringi: (name, i) => { const k = ctx(); if (!k) return 0; const l = extensions(k); if (name !== 0x1F03 || i >= l.length) { error(k, name !== 0x1F03 ? 0x0500 : 0x0501); return 0; } return cstring(l[i]); },
    glGetIntegerv: write(seti, 4), glGetFloatv: write(setf, 4), glGetBooleanv: write((p, v) => { if (p) u8(p, 1)[0] = v ? 1 : 0; }, 1), glGetInteger64v: write(set64, 8),
    glGetIntegeri_v: (p, i, at) => { const k = ctx(); if (!k) return; const v = k.gl.getIndexedParameter(p, i); seti(at, typeof v === 'object' ? nameOf(v) : Number(v)); },
    glGetInteger64i_v: (p, i, at) => { const k = ctx(); if (!k) return; const v = k.gl.getIndexedParameter(p, i); set64(at, typeof v === 'object' ? nameOf(v) : Number(v)); },
    glEnable: call('enable'), glDisable: call('disable'), glIsEnabled: c => ctx()?.gl.isEnabled(c) ? 1 : 0,
    glFinish: call('finish'), glFlush: call('flush'), glHint: call('hint'),
    glClear: m => drawing()?.gl.clear(m), glClearColor: call('clearColor'), glClearDepthf: call('clearDepth'), glClearStencil: call('clearStencil'),
    glColorMask: (r, g, b, a) => ctx()?.gl.colorMask(!!r, !!g, !!b, !!a), glDepthMask: f => ctx()?.gl.depthMask(!!f),
    glDepthFunc: call('depthFunc'), glDepthRangef: call('depthRange'), glCullFace: call('cullFace'), glFrontFace: call('frontFace'),
    glLineWidth: call('lineWidth'), glPolygonOffset: call('polygonOffset'), glSampleCoverage: (v, i) => ctx()?.gl.sampleCoverage(v, !!i),
    glScissor: call('scissor'), glViewport: call('viewport'),
    glBlendFunc: call('blendFunc'), glBlendFuncSeparate: call('blendFuncSeparate'), glBlendEquation: call('blendEquation'), glBlendEquationSeparate: call('blendEquationSeparate'), glBlendColor: call('blendColor'),
    glStencilFunc: call('stencilFunc'), glStencilFuncSeparate: call('stencilFuncSeparate'), glStencilMask: call('stencilMask'), glStencilMaskSeparate: call('stencilMaskSeparate'), glStencilOp: call('stencilOp'), glStencilOpSeparate: call('stencilOpSeparate'),
    glPixelStorei: (p, v) => { const k = ctx(); if (!k) return; if (p in k.unpack) k.unpack[p] = v; if (p in k.pack) k.pack[p] = v; if (!SKIPS.includes(p)) k.gl.pixelStorei(p, v); },
    glReadPixels: (x, y, w, h, format, type, at) => {
      const k = ctx(); if (!k) return;
      if (k.bound[0x88EB]) return k.gl.readPixels(x, y, w, h, format, type, at);
      const p = k.pack, n = imageBytes(w, h, 1, format, type, p[0x0D05], p[0x0D02], 0), V = View(type), e = V.BYTES_PER_ELEMENT, into = new V(Math.ceil(n / e));
      k.gl.readPixels(x, y, w, h, format, type, into); u8(at + skipped(w, h, format, type, p[0x0D05], p[0x0D02], 0, p[0x0D03], p[0x0D04], 0), n).set(new Uint8Array(into.buffer, 0, n));
    },
    glReadBuffer: call('readBuffer'),
    glDrawBuffers: (n, at) => ctx()?.gl.drawBuffers(counted(n, at)),
    // Buffers.
    glGenBuffers: gen('buffer'), glDeleteBuffers: del('buffer', 'deleteBuffer'), glIsBuffer: is('buffer', 'isBuffer'),
    glBindBuffer: (t, n) => { const k = ctx(); if (!k) return; const o = bindable(k, 'buffer', n); if (t === 0x8893 && !k.vao) k.elements = o; if (t in k.bound) k.bound[t] = o; k.gl.bindBuffer(t, o); },
    glBindBufferBase: (t, i, n) => { const k = ctx(); if (k) k.gl.bindBufferBase(t, i, bindable(k, 'buffer', n)); },
    glBindBufferRange: (t, i, n, off, size) => { const k = ctx(); if (k) k.gl.bindBufferRange(t, i, bindable(k, 'buffer', n), off, size); },
    glBufferData: (t, n, at, usage) => { const k = ctx(); if (k) { if (at) k.gl.bufferData(t, copy(at, n), usage); else k.gl.bufferData(t, n, usage); } },
    glBufferSubData: (t, off, n, at) => ctx()?.gl.bufferSubData(t, off, copy(at, n)),
    glCopyBufferSubData: call('copyBufferSubData'),
    glGetBufferParameteriv: (t, p, at) => seti(at, Number(ctx()?.gl.getBufferParameter(t, p) ?? 0)),
    glGetBufferParameteri64v: (t, p, at) => set64(at, Number(ctx()?.gl.getBufferParameter(t, p) ?? 0)),
    glMapBufferRange: () => { error(ctx(), 0x0502); return 0; }, glUnmapBuffer: () => { error(ctx(), 0x0502); return 0; }, glFlushMappedBufferRange: () => error(ctx(), 0x0502), glGetBufferPointerv: (t, p, at) => seti(at, 0),
    // Vertices.
    glGenVertexArrays: gen('vao'), glDeleteVertexArrays: del('vao', 'deleteVertexArray'), glIsVertexArray: is('vao', 'isVertexArray'),
    glBindVertexArray: n => { const k = ctx(); if (!k) return; k.vao = bindable(k, 'vao', n); k.gl.bindVertexArray(k.vao); },
    glEnableVertexAttribArray: i => { const k = ctx(); if (!k) return; if (!k.vao) (k.arrays[i] ??= {}).enabled = true; k.gl.enableVertexAttribArray(i); },
    glDisableVertexAttribArray: i => { const k = ctx(); if (!k) return; if (!k.vao) (k.arrays[i] ??= {}).enabled = false; k.gl.disableVertexAttribArray(i); },
    glVertexAttribPointer: (i, size, type, normalized, stride, at) => {
      const k = ctx(); if (!k) return; const a = k.vao ? {} : (k.arrays[i] ??= {});
      Object.assign(a, { client: !k.vao && !k.bound[0x8892], size, type, normalized: !!normalized, stride, at, integer: false });
      if (!a.client) k.gl.vertexAttribPointer(i, size, type, !!normalized, stride, at);
    },
    glVertexAttribIPointer: (i, size, type, stride, at) => {
      const k = ctx(); if (!k) return; const a = k.vao ? {} : (k.arrays[i] ??= {});
      Object.assign(a, { client: !k.vao && !k.bound[0x8892], size, type, stride, at, integer: true });
      if (!a.client) k.gl.vertexAttribIPointer(i, size, type, stride, at);
    },
    glVertexAttribDivisor: call('vertexAttribDivisor'),
    glVertexAttrib1f: call('vertexAttrib1f'), glVertexAttrib2f: call('vertexAttrib2f'), glVertexAttrib3f: call('vertexAttrib3f'), glVertexAttrib4f: call('vertexAttrib4f'),
    glVertexAttrib1fv: (i, at) => ctx()?.gl.vertexAttrib1fv(i, values(Float32Array, at, 1)), glVertexAttrib2fv: (i, at) => ctx()?.gl.vertexAttrib2fv(i, values(Float32Array, at, 2)),
    glVertexAttrib3fv: (i, at) => ctx()?.gl.vertexAttrib3fv(i, values(Float32Array, at, 3)), glVertexAttrib4fv: (i, at) => ctx()?.gl.vertexAttrib4fv(i, values(Float32Array, at, 4)),
    glVertexAttribI4i: call('vertexAttribI4i'), glVertexAttribI4ui: call('vertexAttribI4ui'),
    glVertexAttribI4iv: (i, at) => ctx()?.gl.vertexAttribI4iv(i, values(Int32Array, at, 4)), glVertexAttribI4uiv: (i, at) => ctx()?.gl.vertexAttribI4uiv(i, values(Uint32Array, at, 4)),
    glGetVertexAttribfv: (i, p, at) => { const v = ctx()?.gl.getVertexAttrib(i, p); (ArrayBuffer.isView(v) ? [...v] : [typeof v === 'object' ? nameOf(v) : Number(v)]).forEach((x, j) => setf(at + j * 4, x)); },
    glGetVertexAttribiv: (i, p, at) => { const v = ctx()?.gl.getVertexAttrib(i, p); (ArrayBuffer.isView(v) ? [...v] : [typeof v === 'object' ? nameOf(v) : Number(v)]).forEach((x, j) => seti(at + j * 4, x)); },
    glGetVertexAttribIiv: (i, p, at) => gl.glGetVertexAttribiv(i, p, at), glGetVertexAttribIuiv: (i, p, at) => gl.glGetVertexAttribiv(i, p, at),
    glGetVertexAttribPointerv: (i, p, at) => { const k = ctx(); if (!k) return; const a = k.arrays[i]; seti(at, a?.client ? a.at : k.gl.getVertexAttribOffset(i, p)); },
    glDrawArrays: (mode, first, count) => { const k = ctx(); if (k) clientDraw(k, first + count, () => k.gl.drawArrays(mode, first, count)); },
    glDrawArraysInstanced: (mode, first, count, n) => { const k = ctx(); if (k) clientDraw(k, first + count, () => k.gl.drawArraysInstanced(mode, first, count, n)); },
    glDrawElements: (mode, count, type, at) => drawElements(mode, count, type, at),
    glDrawElementsInstanced: (mode, count, type, at, n) => drawElements(mode, count, type, at, n),
    glDrawRangeElements: (mode, start, end, count, type, at) => drawElements(mode, count, type, at),
    // Textures.
    glGenTextures: gen('texture'), glDeleteTextures: del('texture', 'deleteTexture'), glIsTexture: is('texture', 'isTexture'),
    glBindTexture: call('bindTexture', null, bind('texture')), glActiveTexture: call('activeTexture'), glGenerateMipmap: call('generateMipmap'),
    glTexParameteri: call('texParameteri'), glTexParameterf: call('texParameterf'),
    glTexParameteriv: (t, p, at) => ctx()?.gl.texParameteri(t, p, geti(at)), glTexParameterfv: (t, p, at) => ctx()?.gl.texParameterf(t, p, dv().getFloat32(at >>> 0, true)),
    glGetTexParameteriv: (t, p, at) => seti(at, Number(ctx()?.gl.getTexParameter(t, p) ?? 0)), glGetTexParameterfv: (t, p, at) => setf(at, Number(ctx()?.gl.getTexParameter(t, p) ?? 0)),
    glTexImage2D: (t, level, i, w, h, border, format, type, at) => {
      const k = ctx(); if (!k) return;
      if (k.bound[0x88EC]) k.gl.texImage2D(t, level, inner(i), w, h, border, rgba(format), type, at);
      else k.gl.texImage2D(t, level, inner(i), w, h, border, rgba(format), type, at ? pixels(k, w, h, 1, format, type, at) : null);
    },
    glTexSubImage2D: (t, level, x, y, w, h, format, type, at) => {
      const k = ctx(); if (!k) return;
      if (k.bound[0x88EC]) k.gl.texSubImage2D(t, level, x, y, w, h, rgba(format), type, at); else k.gl.texSubImage2D(t, level, x, y, w, h, rgba(format), type, pixels(k, w, h, 1, format, type, at));
    },
    glTexImage3D: (t, level, inner, w, h, d, border, format, type, at) => {
      const k = ctx(); if (!k) return;
      if (k.bound[0x88EC]) k.gl.texImage3D(t, level, inner, w, h, d, border, format, type, at);
      else k.gl.texImage3D(t, level, inner, w, h, d, border, format, type, at ? pixels(k, w, h, d, format, type, at) : null);
    },
    glTexSubImage3D: (t, level, x, y, z, w, h, d, format, type, at) => {
      const k = ctx(); if (!k) return;
      if (k.bound[0x88EC]) k.gl.texSubImage3D(t, level, x, y, z, w, h, d, format, type, at); else k.gl.texSubImage3D(t, level, x, y, z, w, h, d, format, type, pixels(k, w, h, d, format, type, at));
    },
    glTexStorage2D: (t, levels, f, w, h) => ctx()?.gl.texStorage2D(t, levels, inner(f), w, h), glTexStorage3D: call('texStorage3D'),
    glCopyTexImage2D: call('copyTexImage2D'), glCopyTexSubImage2D: call('copyTexSubImage2D'), glCopyTexSubImage3D: call('copyTexSubImage3D'),
    glCompressedTexImage2D: (t, level, inner, w, h, border, n, at) => ctx()?.gl.compressedTexImage2D(t, level, inner, w, h, border, copy(at, n)),
    glCompressedTexSubImage2D: (t, level, x, y, w, h, format, n, at) => ctx()?.gl.compressedTexSubImage2D(t, level, x, y, w, h, format, copy(at, n)),
    glCompressedTexImage3D: (t, level, inner, w, h, d, border, n, at) => ctx()?.gl.compressedTexImage3D(t, level, inner, w, h, d, border, copy(at, n)),
    glCompressedTexSubImage3D: (t, level, x, y, z, w, h, d, format, n, at) => ctx()?.gl.compressedTexSubImage3D(t, level, x, y, z, w, h, d, format, copy(at, n)),
    // Samplers.
    glGenSamplers: gen('sampler'), glDeleteSamplers: del('sampler', 'deleteSampler'), glIsSampler: is('sampler', 'isSampler'),
    glBindSampler: call('bindSampler', null, bind('sampler')),
    glSamplerParameteri: call('samplerParameteri', obj('sampler')), glSamplerParameterf: call('samplerParameterf', obj('sampler')),
    glSamplerParameteriv: (s, p, at) => { const k = ctx(); if (k) k.gl.samplerParameteri(find(k, 'sampler', s), p, geti(at)); },
    glSamplerParameterfv: (s, p, at) => { const k = ctx(); if (k) k.gl.samplerParameterf(find(k, 'sampler', s), p, dv().getFloat32(at >>> 0, true)); },
    glGetSamplerParameteriv: (s, p, at) => { const k = ctx(); if (k) seti(at, Number(k.gl.getSamplerParameter(find(k, 'sampler', s), p))); },
    glGetSamplerParameterfv: (s, p, at) => { const k = ctx(); if (k) setf(at, Number(k.gl.getSamplerParameter(find(k, 'sampler', s), p))); },
    // Framebuffers and renderbuffers.
    glGenFramebuffers: gen('framebuffer'), glDeleteFramebuffers: del('framebuffer', 'deleteFramebuffer'), glIsFramebuffer: is('framebuffer', 'isFramebuffer'),
    glBindFramebuffer: call('bindFramebuffer', null, bind('framebuffer')),
    glFramebufferTexture2D: call('framebufferTexture2D', null, null, null, obj('texture')),
    glFramebufferTextureLayer: call('framebufferTextureLayer', null, null, obj('texture')),
    glFramebufferRenderbuffer: call('framebufferRenderbuffer', null, null, null, obj('renderbuffer')),
    glCheckFramebufferStatus: t => ctx()?.gl.checkFramebufferStatus(t) ?? 0,
    glGetFramebufferAttachmentParameteriv: (t, a, p, at) => { const v = ctx()?.gl.getFramebufferAttachmentParameter(t, a, p); seti(at, v && typeof v === 'object' ? nameOf(v) : Number(v ?? 0)); },
    glBlitFramebuffer: (...a) => drawing()?.gl.blitFramebuffer(...a),
    glInvalidateFramebuffer: (t, n, at) => ctx()?.gl.invalidateFramebuffer(t, counted(n, at)),
    glInvalidateSubFramebuffer: (t, n, at, x, y, w, h) => ctx()?.gl.invalidateSubFramebuffer(t, counted(n, at), x, y, w, h),
    glGenRenderbuffers: gen('renderbuffer'), glDeleteRenderbuffers: del('renderbuffer', 'deleteRenderbuffer'), glIsRenderbuffer: is('renderbuffer', 'isRenderbuffer'),
    glBindRenderbuffer: call('bindRenderbuffer', null, bind('renderbuffer')),
    glRenderbufferStorage: call('renderbufferStorage'), glRenderbufferStorageMultisample: call('renderbufferStorageMultisample'),
    glGetRenderbufferParameteriv: (t, p, at) => seti(at, Number(ctx()?.gl.getRenderbufferParameter(t, p) ?? 0)),
    glGetInternalformativ: (t, f, p, n, at) => { const v = ctx()?.gl.getInternalformatParameter(t, f, p); const l = v ? [...v] : []; if (p === 0x9380) seti(at, l.length); else l.slice(0, n).forEach((x, i) => seti(at + i * 4, x)); },
    glClearBufferiv: (b, i, at) => drawing()?.gl.clearBufferiv(b, i, values(Int32Array, at, b === 0x1800 ? 4 : 1)),
    glClearBufferuiv: (b, i, at) => drawing()?.gl.clearBufferuiv(b, i, values(Uint32Array, at, 4)),
    glClearBufferfv: (b, i, at) => drawing()?.gl.clearBufferfv(b, i, values(Float32Array, at, b === 0x1800 ? 4 : 1)),
    glClearBufferfi: (b, i, d, s) => drawing()?.gl.clearBufferfi(b, i, d, s),
    // Shaders and programs, which share their names.
    glCreateShader: t => { const k = ctx(); return k ? remember(k, 'program', k.gl.createShader(t)) : 0; },
    glCreateProgram: () => { const k = ctx(); return k ? remember(k, 'program', k.gl.createProgram()) : 0; },
    glDeleteShader: n => { const k = ctx(), o = k && find(k, 'program', n); if (o) { k.gl.deleteShader(o); table(k, 'program').delete(n); } },
    glDeleteProgram: n => { const k = ctx(), o = k && find(k, 'program', n); if (o) { k.gl.deleteProgram(o); table(k, 'program').delete(n); } },
    glIsShader: n => { const k = ctx(), o = k && find(k, 'program', n); return o && k.gl.isShader(o) ? 1 : 0; },
    glIsProgram: n => { const k = ctx(), o = k && find(k, 'program', n); return o && k.gl.isProgram(o) ? 1 : 0; },
    glShaderSource: (n, count, at, lengths) => { const k = ctx(); if (!k) return; let s = ''; for (let i = 0; i < count; i++) { const p = geti(at + i * 4), l = lengths ? geti(lengths + i * 4) : -1; s += cstr(p, l); } k.gl.shaderSource(shader(n), s); },
    glCompileShader: n => ctx()?.gl.compileShader(shader(n)),
    glGetShaderiv: (n, p, at) => {
      const k = ctx(); if (!k) return; const s = shader(n);
      if (p === 0x8B84) { const l = k.gl.getShaderInfoLog(s) ?? ''; seti(at, l ? bytes.encode(l).length + 1 : 0); }
      else if (p === 0x8B88) { const l = k.gl.getShaderSource(s) ?? ''; seti(at, l ? bytes.encode(l).length + 1 : 0); }
      else seti(at, Number(k.gl.getShaderParameter(s, p)));
    },
    glGetShaderInfoLog: (n, max, length, at) => out(ctx()?.gl.getShaderInfoLog(shader(n)) ?? '', max, length, at),
    glGetShaderSource: (n, max, length, at) => out(ctx()?.gl.getShaderSource(shader(n)) ?? '', max, length, at),
    glGetShaderPrecisionFormat: (st, pt, range, precision) => { const f = ctx()?.gl.getShaderPrecisionFormat(st, pt); if (!f) return; seti(range, f.rangeMin); seti(range + 4, f.rangeMax); seti(precision, f.precision); },
    glReleaseShaderCompiler: () => {}, glShaderBinary: () => error(ctx(), 0x0500),
    glAttachShader: call('attachShader', prog, prog), glDetachShader: call('detachShader', prog, prog),
    glGetAttachedShaders: (n, max, count, at) => { const k = ctx(); if (!k) return; const l = k.gl.getAttachedShaders(program(n)) ?? []; const m = Math.min(max, l.length); for (let i = 0; i < m; i++) seti(at + i * 4, nameOf(l[i])); seti(count, m); },
    glBindAttribLocation: (n, i, name) => ctx()?.gl.bindAttribLocation(program(n), i, cstr(name)),
    glLinkProgram: n => { const k = ctx(); if (!k) return; const p = program(n); k.gl.linkProgram(p); if (p) { p.locations = []; p.named = new Map(); } },
    glValidateProgram: n => ctx()?.gl.validateProgram(program(n)),
    glUseProgram: n => { const k = ctx(); if (!k) return; k.program = program(n); k.gl.useProgram(k.program); },
    glGetProgramiv: (n, p, at) => {
      const k = ctx(); if (!k) return; const g = k.gl, o = program(n);
      const longest = (count, info) => { let m = 0; for (let i = 0; i < g.getProgramParameter(o, count); i++) m = Math.max(m, bytes.encode(info(i)?.name ?? '').length + 1); return m; };
      switch (p) {
        case 0x8B84: { const l = g.getProgramInfoLog(o) ?? ''; return seti(at, l ? bytes.encode(l).length + 1 : 0); }
        case 0x8B87: return seti(at, longest(g.ACTIVE_UNIFORMS, i => g.getActiveUniform(o, i)));
        case 0x8B8A: return seti(at, longest(g.ACTIVE_ATTRIBUTES, i => g.getActiveAttrib(o, i)));
        case 0x8C76: return seti(at, longest(g.TRANSFORM_FEEDBACK_VARYINGS, i => g.getTransformFeedbackVarying(o, i)));
        case 0x8A35: { let m = 0; for (let i = 0; i < g.getProgramParameter(o, g.ACTIVE_UNIFORM_BLOCKS); i++) m = Math.max(m, bytes.encode(g.getActiveUniformBlockName(o, i) ?? '').length + 1); return seti(at, m); }
        case 0x8741: case 0x8257: return seti(at, 0);
      }
      seti(at, Number(g.getProgramParameter(o, p)));
    },
    glGetProgramInfoLog: (n, max, length, at) => out(ctx()?.gl.getProgramInfoLog(program(n)) ?? '', max, length, at),
    glGetActiveAttrib: (n, i, max, length, sizeAt, typeAt, at) => { const a = ctx()?.gl.getActiveAttrib(program(n), i); if (!a) return; out(a.name, max, length, at); seti(sizeAt, a.size); seti(typeAt, a.type); },
    glGetActiveUniform: (n, i, max, length, sizeAt, typeAt, at) => { const a = ctx()?.gl.getActiveUniform(program(n), i); if (!a) return; out(a.name, max, length, at); seti(sizeAt, a.size); seti(typeAt, a.type); },
    glGetAttribLocation: (n, name) => ctx()?.gl.getAttribLocation(program(n), cstr(name)) ?? -1,
    glGetFragDataLocation: (n, name) => ctx()?.gl.getFragDataLocation(program(n), cstr(name)) ?? -1,
    glGetUniformLocation: (n, at) => {
      const k = ctx(), p = k && program(n); if (!p) return -1; const name = cstr(at);
      p.named ??= new Map(); p.locations ??= [];
      if (p.named.has(name)) return p.named.get(name);
      const l = k.gl.getUniformLocation(p, name); if (!l) return -1;
      p.locations.push(l); p.named.set(name, p.locations.length - 1); return p.locations.length - 1;
    },
    glGetUniformfv: (n, l, at) => { const k = ctx(), p = k && program(n), loc = p?.locations?.[l]; if (!loc) return; const v = k.gl.getUniform(p, loc); (ArrayBuffer.isView(v) || Array.isArray(v) ? [...v] : [v]).forEach((x, i) => setf(at + i * 4, Number(x))); },
    glGetUniformiv: (n, l, at) => { const k = ctx(), p = k && program(n), loc = p?.locations?.[l]; if (!loc) return; const v = k.gl.getUniform(p, loc); (ArrayBuffer.isView(v) || Array.isArray(v) ? [...v] : [v]).forEach((x, i) => seti(at + i * 4, Number(x))); },
    glGetUniformuiv: (n, l, at) => gl.glGetUniformiv(n, l, at),
    glUniform1f: (l, a) => ctx()?.gl.uniform1f(location(l), a), glUniform2f: (l, a, b) => ctx()?.gl.uniform2f(location(l), a, b), glUniform3f: (l, a, b, c) => ctx()?.gl.uniform3f(location(l), a, b, c), glUniform4f: (l, a, b, c, d) => ctx()?.gl.uniform4f(location(l), a, b, c, d),
    glUniform1i: (l, a) => ctx()?.gl.uniform1i(location(l), a), glUniform2i: (l, a, b) => ctx()?.gl.uniform2i(location(l), a, b), glUniform3i: (l, a, b, c) => ctx()?.gl.uniform3i(location(l), a, b, c), glUniform4i: (l, a, b, c, d) => ctx()?.gl.uniform4i(location(l), a, b, c, d),
    glUniform1ui: (l, a) => ctx()?.gl.uniform1ui(location(l), a), glUniform2ui: (l, a, b) => ctx()?.gl.uniform2ui(location(l), a, b), glUniform3ui: (l, a, b, c) => ctx()?.gl.uniform3ui(location(l), a, b, c), glUniform4ui: (l, a, b, c, d) => ctx()?.gl.uniform4ui(location(l), a, b, c, d),
    glUniform1fv: uniform('uniform1fv', 1, Float32Array), glUniform2fv: uniform('uniform2fv', 2, Float32Array), glUniform3fv: uniform('uniform3fv', 3, Float32Array), glUniform4fv: uniform('uniform4fv', 4, Float32Array),
    glUniform1iv: uniform('uniform1iv', 1, Int32Array), glUniform2iv: uniform('uniform2iv', 2, Int32Array), glUniform3iv: uniform('uniform3iv', 3, Int32Array), glUniform4iv: uniform('uniform4iv', 4, Int32Array),
    glUniform1uiv: uniform('uniform1uiv', 1, Uint32Array), glUniform2uiv: uniform('uniform2uiv', 2, Uint32Array), glUniform3uiv: uniform('uniform3uiv', 3, Uint32Array), glUniform4uiv: uniform('uniform4uiv', 4, Uint32Array),
    glUniformMatrix2fv: matrix('uniformMatrix2fv', 4), glUniformMatrix3fv: matrix('uniformMatrix3fv', 9), glUniformMatrix4fv: matrix('uniformMatrix4fv', 16),
    glUniformMatrix2x3fv: matrix('uniformMatrix2x3fv', 6), glUniformMatrix3x2fv: matrix('uniformMatrix3x2fv', 6), glUniformMatrix2x4fv: matrix('uniformMatrix2x4fv', 8),
    glUniformMatrix4x2fv: matrix('uniformMatrix4x2fv', 8), glUniformMatrix3x4fv: matrix('uniformMatrix3x4fv', 12), glUniformMatrix4x3fv: matrix('uniformMatrix4x3fv', 12),
    glGetUniformBlockIndex: (n, name) => ctx()?.gl.getUniformBlockIndex(program(n), cstr(name)) ?? 0xFFFFFFFF,
    glUniformBlockBinding: call('uniformBlockBinding', prog),
    glGetActiveUniformBlockiv: (n, i, p, at) => { const v = ctx()?.gl.getActiveUniformBlockParameter(program(n), i, p); (ArrayBuffer.isView(v) ? [...v] : [Number(v)]).forEach((x, j) => seti(at + j * 4, x)); },
    glGetActiveUniformBlockName: (n, i, max, length, at) => out(ctx()?.gl.getActiveUniformBlockName(program(n), i) ?? '', max, length, at),
    glGetUniformIndices: (n, count, names, at) => { const k = ctx(); if (!k) return; const l = k.gl.getUniformIndices(program(n), [...Array(count)].map((_, i) => cstr(geti(names + i * 4)))) ?? []; l.forEach((x, i) => setu(at + i * 4, x)); },
    glGetActiveUniformsiv: (n, count, indices, p, at) => { const v = ctx()?.gl.getActiveUniforms(program(n), counted(count, indices), p) ?? []; v.forEach((x, i) => seti(at + i * 4, Number(x))); },
    glProgramBinary: () => error(ctx(), 0x0500), glGetProgramBinary: (n, max, length) => { seti(length, 0); error(ctx(), 0x0502); }, glProgramParameteri: () => {},
    // Queries, syncs and transform feedback.
    glGenQueries: gen('query'), glDeleteQueries: del('query', 'deleteQuery'), glIsQuery: is('query', 'isQuery'),
    glBeginQuery: call('beginQuery', null, bind('query')), glEndQuery: call('endQuery'),
    glGetQueryiv: (t, p, at) => { const v = ctx()?.gl.getQuery(t, p); seti(at, v && typeof v === 'object' ? nameOf(v) : Number(v ?? 0)); },
    glGetQueryObjectuiv: (n, p, at) => { const k = ctx(); if (k) setu(at, Number(k.gl.getQueryParameter(find(k, 'query', n), p))); },
    glFenceSync: (c, f) => { const k = ctx(); return k ? remember(k, 'sync', k.gl.fenceSync(c, f)) : 0; },
    glDeleteSync: n => { const k = ctx(), o = k && find(k, 'sync', n); if (o) { k.gl.deleteSync(o); table(k, 'sync').delete(n); } },
    glIsSync: n => { const k = ctx(), o = k && find(k, 'sync', n); return o && k.gl.isSync(o) ? 1 : 0; },
    glClientWaitSync: (n, f) => { const k = ctx(); return k ? k.gl.clientWaitSync(find(k, 'sync', n), f, 0) : 0x911D; },
    glWaitSync: (n, f, t) => { const k = ctx(); if (k) k.gl.waitSync(find(k, 'sync', n), f, -1); },
    glGetSynciv: (n, p, max, length, at) => { const k = ctx(); if (!k || max < 1) return; seti(at, Number(k.gl.getSyncParameter(find(k, 'sync', n), p))); seti(length, 1); },
    glGenTransformFeedbacks: gen('feedback'), glDeleteTransformFeedbacks: del('feedback', 'deleteTransformFeedback'), glIsTransformFeedback: is('feedback', 'isTransformFeedback'),
    glBindTransformFeedback: call('bindTransformFeedback', null, bind('feedback')),
    glBeginTransformFeedback: call('beginTransformFeedback'), glEndTransformFeedback: call('endTransformFeedback'), glPauseTransformFeedback: call('pauseTransformFeedback'), glResumeTransformFeedback: call('resumeTransformFeedback'),
    glTransformFeedbackVaryings: (n, count, at, mode) => ctx()?.gl.transformFeedbackVaryings(program(n), [...Array(count)].map((_, i) => cstr(geti(at + i * 4))), mode),
    glGetTransformFeedbackVarying: (n, i, max, length, sizeAt, typeAt, at) => { const a = ctx()?.gl.getTransformFeedbackVarying(program(n), i); if (!a) return; out(a.name, max, length, at); seti(sizeAt, a.size); seti(typeAt, a.type); },
  };
  void big;
  const warned = new Set();
  return {
    ...egl, ...gl,
    // A call of GLES 3.0 that WebGL has no way to make.
    missing: name => { if (!warned.has(name)) { warned.add(name); console.warn(`URE: ${name} is not available over WebGL2`); } error(ctx(), 0x0502); return 0; },
  };
};
