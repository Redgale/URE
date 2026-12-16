// Unpacks the WASM modules embedded in this page, then starts the kernel worker and the desktop.
(async () => {
  const text = id => document.getElementById(id).textContent;
  const unpack = async id => {
    const b64 = text(id), raw = Uint8Array.fromBase64 ? Uint8Array.fromBase64(b64) : Uint8Array.from(atob(b64), c => c.charCodeAt(0));
    return new Uint8Array(await new Response(new Blob([raw]).stream().pipeThrough(new DecompressionStream('gzip'))).arrayBuffer());
  };
  try {
    const [web, runtime, image] = await Promise.all([unpack('web-wasm').then(b => WebAssembly.compile(b)), unpack('runtime-wasm').then(b => WebAssembly.compile(b)), unpack('system-image')]);
    const boot = `onmessage = e => { onmessage = null; wasm_bindgen.initSync({ module: e.data.web }); wasm_bindgen.start_kernel(e.data.runtime, URL.createObjectURL(new Blob([e.data.process], { type: 'text/javascript' }))); postMessage(null); };`;
    const worker = new Worker(URL.createObjectURL(new Blob([text('web-js'), boot], { type: 'text/javascript' })), { name: 'URE kernel' });
    await new Promise((ok, fail) => { worker.onmessage = ok; worker.onerror = e => fail(new Error(e.message || 'the kernel worker could not start')); worker.postMessage({ web, runtime, process: text('process-js') }); });
    worker.onerror = null;
    wasm_bindgen.initSync({ module: web });
    for (const s of document.querySelectorAll('script')) s.remove();
    wasm_bindgen.start_desktop(worker, image);
  } catch (e) {
    const p = document.getElementById('starting');
    p.textContent = `URE could not start in this browser: ${e?.message ?? e}`;
    p.setAttribute('role', 'alert');
  }
})();
