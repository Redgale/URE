// Threads that take turns (sdk/libc/threads.c). Each runs on a stack that JSPI can suspend. At most one runs: the one whose `turn` it is.
// It gives its turn away when it has to wait. What differs between threads in C is the stack
// pointer and the place of thread-local variables, set here, and what `ure_thread_enter` swaps.
// What `aside` below calls itself to URE (ASIDE in lib.rs).
const ASIDE = 0xffffffff;
const threads = (x, proc, tls = [], run = (f, ...args) => f(...args)) => {
  // `aside` runs the signal handlers that no call of the first thread's own brings: they come while it waits or is about to go on, and
  // run above what is on its stack. So the first thread has no turn from their beginning to their end.
  const main = { id: 0, stack: 0 }, aside = { id: ASIDE, stack: 0, begun: false, depth: 0 }, all = new Map([[0, main]]), ready = [], waiting = new Map();
  let turn = main, since = performance.now(), listening = false, outside = 0, resting = 0, idle = false;
  // The kernel counts a program as computing that has no call open. Threads that wait for each other or for time to pass have none.
  const rest = () => { if (!resting && !idle && !outside) resting = setTimeout(() => { resting = 0; if (!turn && !outside) { idle = true; proc.idle(true); } }, 5); };
  // How long each thread computed: its turns without its waits. `ran`: since when the one whose turn it is does so. `ended`: of those that are gone.
  let ran = since, ended = 0;
  const pause = () => { if (ran !== null) { turn.used = (turn.used ?? 0) + performance.now() - ran; ran = null; } }, resume = () => { ran = performance.now(); };
  const used = t => (t.used ?? 0) + (t === turn && ran !== null ? performance.now() - ran : 0);
  const enter = t => {
    turn = t; since = ran = performance.now();
    if (resting) { clearTimeout(resting); resting = 0; } else if (idle) { idle = false; proc.idle(false); }
    if (t === aside && !t.begun) { t.begun = true; t.stack = main.stack; }
    x().__stack_pointer.value = t.stack; const b = x().ure_thread_enter(t === aside ? 0 : t.id); if (x().__tls_base) x().__tls_base.value = b; for (const [g, n] of tls) g.value = x().ure_thread_library(n);
  };
  const may = t => t !== main || !aside.begun;
  const leave = () => { pause(); turn.stack = x().__stack_pointer.value; turn = null; const next = ready.splice(ready.findIndex(r => may(r.thread)) >>> 0, 1)[0]; if (next) { enter(next.thread); next.go(); } else rest(); };
  const take = t => { if (!turn && may(t)) { enter(t); return; } return new Promise(go => ready.push({ thread: t, go })); };
  // A call that may take long. Others have their turn after `patience` ms. `own`: it stays in the program.
  const during = async (call, patience, own) => {
    const me = turn; let gone = !patience, r, failed;
    pause(); if (!own) outside++;
    if (gone) leave(); else me.timer = setTimeout(() => { gone = true; leave(); }, patience);
    try { r = await call; } catch (e) { failed = [e]; }
    clearTimeout(me.timer);
    if (!own) outside--;
    if (gone) await take(me); else resume();
    if (failed) throw failed[0];
    return r;
  };
  const woken = (w, r) => { clearTimeout(w.timer); const list = waiting.get(w.at); list.splice(list.indexOf(w), 1); if (!list.length) waiting.delete(w.at); w.done(r); };
  const overdue = () => all.size > 1 && performance.now() - since > 5;
  // Nothing else tells a program that waits for its own threads about signals.
  const listen = async () => {
    if (listening) return;
    listening = true;
    try { await proc.call(proc.import_id('ure_v0', 'await_signal'), ASIDE, []); } catch (e) { main.thrown = [e]; }
    listening = false;
    // Other waits go on with the same deadline, as on Linux, unless a handler has been left by a jump.
    for (const w of [...waiting.values()].flat()) if (w.thread === main || !all.has(0)) { if (w.signals || main.thrown) woken(w, 2); else listen(); }
  };
  return {
    several: () => all.size > 1,
    // The same for the only thread.
    still: call => { pause(); return call.then(r => { resume(); return r; }, e => { resume(); throw e; }); },
    current: () => turn?.id ?? 0,
    // Where the used part of the first thread's stack begins.
    free: () => turn === main ? x().__stack_pointer.value : main.stack,
    during,
    // Runs a signal handler on the stack of the thread whose call has just returned.
    handle: async (id, f) => {
      const t = id === ASIDE ? aside : all.get(id) ?? main, has = turn === t;
      if (has) clearTimeout(t.timer); else await take(t);
      if (t === aside) t.depth++;
      try { return await f(); } finally { if (t === aside && !--t.depth) t.begun = false; if (!has) leave(); }
    },
    calls: {
      thread_start: (stack, id) => {
        const t = { id, stack }; all.set(id, t); proc.by_message();
        (async () => {
          await take(t);
          try { await run(WebAssembly.promising(x().ure_thread_run), id); } catch (e) { proc.crashed(String(e?.message ?? e)); return; }
          all.delete(id); leave(); ended += t.used;
        })();
        return 0;
      },
      // Its stack is never continued.
      thread_exit: () => { const t = turn; all.delete(t.id); leave(); ended += t.used; return new Promise(() => {}); },
      // 0: woken, 1: the time is up, 2: a signal came, if `signals`.
      thread_wait: async (at, ms, signals) => {
        const thread = turn; proc.by_message();
        const r = await during(new Promise(done => {
          const w = { at, thread, done, signals }, list = waiting.get(at);
          if (ms >= 0) w.timer = setTimeout(() => woken(w, 1), Math.ceil(ms));
          if (list) list.push(w); else waiting.set(at, [w]);
          if (thread === main || thread === aside || !all.has(0)) listen();
        }), 0, true);
        if (thread.thrown) { const [e] = thread.thrown; thread.thrown = null; throw e; }
        return r;
      },
      thread_wake: (at, n) => { const list = (waiting.get(at) ?? []).slice(0, n); for (const w of list) woken(w, 0); return overdue() ? 1 : 0; },
      // A signal for that thread of a Linux program, whatever it waits for.
      thread_interrupt: id => { for (const w of [...waiting.values()].flat()) if (w.thread === (id ? all.get(id) : main) && w.signals) { woken(w, 2); return; } proc.interrupt(id); },
      // What a thread computed, in ms; 0: all of them. Signal handlers that run beside the first thread are part of it.
      thread_ms: id => { const first = used(main) + used(aside), t = all.get(id); return !id ? [...all.values()].reduce((n, t) => t === main ? n : n + used(t), first + ended) : t && t !== main ? used(t) : first; },
      // Also lets the browser deliver messages and timers.
      thread_yield: () => all.size > 1 ? during(new Promise(r => { const c = new MessageChannel(); c.port1.onmessage = () => { c.port1.close(); r(); }; c.port2.postMessage(0); }), 0, true) : undefined,
    },
    overdue,
  };
};
// Without JSPI there is only one thread, which can wait for time to pass or for a signal.
const alone = proc => ({
  thread_start: () => -1,
  thread_wait: (at, ms) => { if (ms >= 0) { Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms); return 1; } proc.call(proc.import_id('ure_v0', 'pause'), 0, []); return 2; },
  thread_wake: () => 0,
  thread_interrupt: () => {},
  // Only the kernel knows.
  thread_ms: () => -1,
  thread_yield: () => {},
  thread_exit: () => {},
});
// Calls that wait for something outside the program, so that its other threads run meanwhile. What is written usually goes at once;
// until then nobody else may touch the buffers of the C library. All other calls are short.
const PATIENCE = { fd_write: 10, sock_send: 10, fd_read: 0, poll_oneoff: 0, sock_accept: 0, sock_recv: 0, receive_from: 0, call: 0, spawn: 0, spawn_with: 0, wait: 0, wait_for: 0, pause: 0, lock: 0, connect: 0, accept: 0, window_event: 0, choose: 0, sound_control: 0, sync: 0, fd_sync: 0 };
// The same for Linux's system calls, by number: those that read, wait for descriptors, time, locks, sockets or children.
const LINUX_WAITS = new Set([22, 441, 25, 32, 63, 65, 67, 71, 73, 95, 137, 202, 203, 207, 212, 242, 260, 407, 413, 414, 417, 421]);
