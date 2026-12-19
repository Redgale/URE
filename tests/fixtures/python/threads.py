"""Threads: prints the same in URE as on Linux. Run by tests/browser/python.test.mjs."""
import asyncio, concurrent.futures, contextvars, os, queue, signal, socket, subprocess, sys, threading, time, traceback

# Two threads that compute take turns.
counts = {}
def count(name):
    end = time.monotonic() + 0.4; n = 0
    while time.monotonic() < end: n += 1
    counts[name] = n
ts = [threading.Thread(target=count, args=(n,)) for n in "ab"]; start = time.monotonic(); [t.start() for t in ts]; [t.join() for t in ts]
print(len(counts), min(counts.values()) * 10 > max(counts.values()), time.monotonic() - start < 2)

# One that never makes a system call does not keep the others out.
stop = False
def spin():
    n = 0
    while not stop: n += 1
t = threading.Thread(target=spin); t.start(); time.sleep(0.05); stop = True; t.join(5); print(t.is_alive(), threading.active_count())

q = queue.Queue(3); out = []
def work():
    while (x := q.get()) is not None: out.append(x * x); q.task_done()
    q.task_done()
ts = [threading.Thread(target=work, name=f"w{i}") for i in range(4)]; [t.start() for t in ts]; [q.put(i) for i in range(200)]; [q.put(None) for _ in ts]; q.join(); [t.join() for t in ts]; print(sum(out), sum(range(200)) and sum(i * i for i in range(200)))

own = threading.local(); own.x = "main"; var = contextvars.ContextVar("v", default=0)
def local(n): own.x = n; time.sleep(0.01); return own.x, var.get(), threading.current_thread().name
with concurrent.futures.ThreadPoolExecutor(5, "pool") as ex: print(sorted(ex.map(local, range(5)))[0][:2], own.x, sorted(n for n, *_ in ex.map(local, range(5))))

def fails(): raise ValueError("in a thread")
hook = threading.excepthook; threading.excepthook = lambda a: print(a.exc_type.__name__, a.exc_value); t = threading.Thread(target=fails); t.start(); t.join(); threading.excepthook = hook
def deep(n): return deep(n + 1)
def recursion():
    try: deep(0)
    except RecursionError as e: print(type(e).__name__)
t = threading.Thread(target=recursion); t.start(); t.join()
# Recursion in C stops before the end of a thread's own stack, also a small one.
def c_depth(size):
    n = 0
    class R:
        def __repr__(self):
            nonlocal n; n += 1; return repr(self)
    def run():
        try: repr(R())
        except RecursionError: pass
    old = sys.getrecursionlimit(); sys.setrecursionlimit(10**6); threading.stack_size(size)
    t = threading.Thread(target=run); t.start(); t.join(); threading.stack_size(0); sys.setrecursionlimit(old)
    return n
small, big = c_depth(256 * 1024), c_depth(0); print(0 < small * 2 < big)

c = threading.Condition(); e = threading.Event(); b = threading.Barrier(3); s = threading.Semaphore(2); r = threading.RLock()
with r, r: print(e.wait(0.02), c.acquire(), c.wait(0.02), c.release())
ts = [threading.Thread(target=b.wait) for _ in range(2)]; [t.start() for t in ts]; b.wait(5); [t.join() for t in ts]; print(b.n_waiting, b.broken)
fired = []; t = threading.Timer(0.02, fired.append, [1]); t.start(); t.join(); print(fired)

# The first thread hears about signals while it waits for another.
signal.signal(signal.SIGALRM, lambda *a: print("alarm")); signal.setitimer(signal.ITIMER_REAL, 0.03); t = threading.Thread(target=time.sleep, args=(0.1,)); t.start(); t.join(); print("joined")
signal.signal(signal.SIGALRM, signal.default_int_handler); signal.setitimer(signal.ITIMER_REAL, 0.03); ev = threading.Event()
try: ev.wait(10)
except KeyboardInterrupt: print("interrupted")

# Many signals from another thread do not keep the first one from its turn.
got = []; stop = False; signal.signal(signal.SIGUSR1, lambda *a: got.append(1))
def raises():
    while not stop: signal.raise_signal(signal.SIGUSR1)
t = threading.Thread(target=raises); t.start(); end = time.monotonic() + 0.1
while time.monotonic() < end: pass
stop = True; t.join(); print(len(got) > 0)
t = threading.Thread(target=lambda: print(len(threading.current_thread().name)), name="a long name for a thread"); t.start(); t.join()

async def main():
    p = await asyncio.create_subprocess_exec(sys.executable, "-c", "print(input()[::-1])", stdin=-1, stdout=-1); print((await p.communicate(b"olleh\n"))[0], p.returncode)
    print(await asyncio.to_thread(sum, range(10)), await asyncio.gather(*(asyncio.to_thread(time.sleep, 0.02) for _ in range(5))))
    async def echo(rd, wr): wr.write((await rd.readline()).upper()); await wr.drain(); wr.close()
    server = await asyncio.start_server(echo, "localhost", 0); port = server.sockets[0].getsockname()[1]
    rd, wr = await asyncio.open_connection("localhost", port); wr.write(b"hi\n"); print(await rd.read()); wr.close(); server.close()
asyncio.run(main())

# A thread that reads from a program while the first one writes to it.
p = subprocess.Popen(["cat"], stdin=-1, stdout=-1); got = []; t = threading.Thread(target=lambda: got.append(p.stdout.read())); t.start(); p.stdin.write(b"x" * 300000); p.stdin.close(); t.join(); print(len(got[0]), p.wait())
a, z = socket.socketpair(); t = threading.Thread(target=lambda: z.sendall(z.recv(5)[::-1])); t.start(); a.sendall(b"abcde"); print(a.recv(5)); t.join()
d = threading.Thread(target=time.sleep, args=(60,), daemon=True); d.start(); print("a daemon does not keep the program running")
