// attaches to the kernel worker and profiles it while a command runs
export async function kernelProfile(page, run) {
  const cdp = await page.context().newCDPSession(page); let id = 0; const wait = new Map(); const ready = new Promise(ok => cdp.on('Target.attachedToTarget', e => { if (e.targetInfo.type === 'worker') ok(e.sessionId); }));
  cdp.on('Target.receivedMessageFromTarget', e => { const m = JSON.parse(e.message); wait.get(m.id)?.(m.result ?? m.error); });
  await cdp.send('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: false });
  const s = await ready; const send = (method, params = {}) => new Promise(ok => { wait.set(++id, ok); cdp.send('Target.sendMessageToTarget', { sessionId: s, message: JSON.stringify({ id, method, params }) }); });
  await send('Profiler.enable'); await send('Profiler.setSamplingInterval', { interval: 200 }); await send('Profiler.start'); await run(); const { profile } = await send('Profiler.stop');
  const self = {}; profile.nodes.forEach(n => { self[n.id] = n; n.t = 0; }); profile.samples.forEach((x, i) => { self[x].t += profile.timeDeltas[i] / 1000; });
  const by = {}; for (const n of profile.nodes) { const k = n.callFrame.functionName + ' ' + n.callFrame.url.slice(-20) + ':' + n.callFrame.lineNumber; by[k] = (by[k] ?? 0) + n.t; }
  console.log(Object.entries(by).sort((a, b) => b[1] - a[1]).slice(0, 25).map(([k, v]) => v.toFixed(0).padStart(6) + ' ' + k).join('\n'));
}
