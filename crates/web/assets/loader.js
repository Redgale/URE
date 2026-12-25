// Unpacks the WASM modules embedded in this page, then starts the kernel worker and the desktop.
(async () => {
  const text = id => document.getElementById(id).textContent;
  const bytes = b64 => Uint8Array.fromBase64 ? Uint8Array.fromBase64(b64) : Uint8Array.from(atob(b64), c => c.charCodeAt(0));
  const script = (...parts) => URL.createObjectURL(new Blob(parts, { type: 'text/javascript' }));
  const unpack = async id => {
    const raw = bytes(text(id));
    return new Uint8Array(await new Response(new Blob([raw]).stream().pipeThrough(new DecompressionStream('gzip'))).arrayBuffer());
  };
  try {
    const [web, runtime, image] = await Promise.all([unpack('web-wasm').then(b => WebAssembly.compile(b)), unpack('runtime-wasm').then(b => WebAssembly.compile(b)), unpack('system-image')]);
    const boot = `onmessage = e => { onmessage = null; wasm_bindgen.initSync({ module: e.data.web }); wasm_bindgen.start_kernel(e.data.runtime, URL.createObjectURL(new Blob([e.data.process], { type: 'text/javascript' }))); postMessage(null); };`;
    const worker = new Worker(script(text('web-js'), boot), { name: 'URE kernel' });
    await new Promise((ok, fail) => { worker.onmessage = ok; worker.onerror = e => fail(new Error(e.message || 'the kernel worker could not start')); worker.postMessage({ web, runtime, process: text('process-js') }); });
    worker.onerror = null;
    // The C compiler and the other programs inside this page: a line that says what there is, and then one for each piece of their contents.
    // They are unpacked only for a folder that does not have them yet, by as many workers as there are processors.
    const webJs = text('web-js'), payload = document.getElementById('packages'), lines = payload.textContent.split('\n');
    const answer = f => `const bytes = ${bytes}; let on = false; onmessage = async e => { if (!on) { wasm_bindgen.initSync({ module: e.data.web }); on = true; } try { await (${f})(e.data); } catch (x) { postMessage({ error: String(x?.message ?? x) }); } };`;
    const unpackOne = answer(`({ n, b64 }) => { if (b64) postMessage({ n, blob: wasm_bindgen.unpack_piece(bytes(b64)) }); }`);
    // The pieces come to it one after the other, before or after it asks for them.
    const setUp = `const pieces = [], wanted = [], piece = n => pieces[n] ? Promise.resolve(pieces[n]) : new Promise(ok => wanted[n] = ok);` + answer(`async ({ folder, head, n, blob }) => { if (blob) { pieces[n] = blob; wanted[n]?.(blob); } if (head) { await wasm_bindgen.set_up(folder, bytes(head), piece, told => postMessage(told)); postMessage('done'); } }`);
    const packages = { id: payload.dataset.id, place: async (folder, say) => {
      const [head, ...rest] = lines, all = [], count = rest.length;
      // Firefox ends a worker that only waits for storage, if nothing refers to it.
      const start = (code, name) => { const w = new Worker(script(webJs, code), { name }); all.push(w); return w; };
      window.setupWorkers = all;
      try {
        await new Promise((ok, fail) => {
          let known = false, left = count, set = false; const early = [];
          const over = () => { if (set && !left) ok(); }, failed = e => fail(new Error(e.message || 'a worker could not start'));
          const w = start(setUp, 'URE setup');
          w.onerror = failed;
          w.onmessage = ({ data }) => {
            if (data instanceof Uint8Array) { say(data); if (!known) { known = true; early.forEach(p => say(...p)); } } else if (data.error) fail(new Error(data.error)); else { set = true; over(); }
          };
          w.postMessage({ web, folder, head });
          let next = 0;
          for (let i = Math.min(count, Math.max(2, navigator.hardwareConcurrency || 2)); i > 0; i--) {
            const u = start(unpackOne, 'URE unpacking'), more = () => { if (next < count) u.postMessage({ web, n: next, b64: rest[next++] }); else u.terminate(); };
            u.onerror = failed;
            u.onmessage = ({ data }) => {
              if (data.error) return fail(new Error(data.error));
              if (known) say(data.n, data.blob); else early.push([data.n, data.blob]);
              if (folder) w.postMessage(data);
              left--; more(); over();
            };
            more();
          }
        });
      } finally { for (const w of all) w.terminate(); delete window.setupWorkers; }
    } };
    wasm_bindgen.initSync({ module: web });
    for (const s of document.querySelectorAll('script')) s.remove();
    wasm_bindgen.start_desktop(worker, image, packages);
  } catch (e) {
    const p = document.getElementById('starting');
    p.textContent = `URE could not start in this browser: ${e?.message ?? e}`;
    p.setAttribute('role', 'alert');
  }
})();
