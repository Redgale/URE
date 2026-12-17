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
    // The C compiler and the other packages inside this page. They are unpacked only for a folder that does not have them yet,
    // and in a worker of their own, because WebAssembly never gives memory back.
    const webJs = text('web-js'), payload = document.getElementById('packages'), b64 = payload.textContent;
    const place = `const bytes = ${bytes}; onmessage = async e => { try { wasm_bindgen.initSync({ module: e.data.web }); await wasm_bindgen.place_packages(e.data.folder, bytes(e.data.b64), (done, total) => postMessage(done / total)); postMessage('done'); } catch (x) { postMessage({ error: String(x?.message ?? x) }); } };`;
    const packages = { id: payload.dataset.id, bytes: () => bytes(b64), place: (folder, say) => {
      // Firefox ends a worker that only waits for storage, if nothing refers to it.
      const w = window.setupWorker = new Worker(script(webJs, place), { name: 'URE setup' });
      return new Promise((ok, fail) => {
        w.onmessage = ({ data }) => typeof data === 'number' ? say(data) : data.error ? fail(new Error(data.error)) : ok();
        w.onerror = e => fail(new Error(e.message || 'the worker could not start'));
        w.postMessage({ web, folder, b64 });
      }).finally(() => { w.terminate(); delete window.setupWorker; });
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
