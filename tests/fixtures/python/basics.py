"""Runs in Python on Linux and in URE, and has to print the same."""
import asyncio, bz2, collections, contextlib, dataclasses, datetime, decimal, fractions, functools, gzip, hashlib, io, itertools, json, locale, logging, lzma, math, mmap, os, pathlib, pickle, random, re, select, shutil, signal, socket, sqlite3, statistics, struct, subprocess, sys, tarfile, tempfile, textwrap, time, traceback, unicodedata, uuid, zipfile, zlib

print(sys.version_info[:3], sys.byteorder, sys.getfilesystemencoding(), os.name)
print(f"{math.pi:.15f} {2**200} {10 / 3!r} {1e300 * 1e10} {0.1 + 0.2}", decimal.Decimal(1) / 7, fractions.Fraction(3, 12))
print(hashlib.sha256(b"ure").hexdigest(), hashlib.blake2b(b"ure", digest_size=8).hexdigest(), zlib.crc32(b"ure"))
random.seed(5); print(random.random(), random.sample(range(100), 5), uuid.uuid5(uuid.NAMESPACE_DNS, "ure"))
print(re.sub(r"(?P<a>\w+) (\w+)", r"\2 \g<a>", "hello world"), unicodedata.name("ß"), "straße".upper(), "İ".lower().encode())
print(datetime.datetime(2026, 12, 17, 5, tzinfo=datetime.timezone.utc).isoformat(), datetime.date(2026, 12, 17).strftime("%A %d %B %Y"), statistics.stdev([1, 2, 4]))

with tempfile.TemporaryDirectory() as d:
    d = pathlib.Path(d)
    data = "Grüße ✓\n" * 1000
    for n in ("..x", "..\\y", "a:b?"): (d / n).touch()
    print(sorted(os.listdir(d))); [(d / n).unlink() for n in os.listdir(d)]
    for opener in (gzip.open, bz2.open, lzma.open):
        with opener(d / "x", "wt", encoding="utf-8") as f: f.write(data)
        with opener(d / "x", "rt", encoding="utf-8") as f: print(opener.__module__, f.read() == data)
    (d / "sub").mkdir(); (d / "sub/a.txt").write_text(data); (d / "sub/ü.txt").write_bytes(b"\0\1")
    with tarfile.open(d / "t.tar.gz", "w:gz") as t: t.add(d / "sub", "sub")
    with tarfile.open(d / "t.tar.gz") as t: print(sorted(t.getnames())); t.extractall(d / "out", filter="data")
    with zipfile.ZipFile(d / "z.zip", "w", zipfile.ZIP_DEFLATED) as z: z.write(d / "sub/a.txt", "a.txt")
    print(zipfile.ZipFile(d / "z.zip").testzip(), (d / "out/sub/a.txt").read_text() == data, sorted(p.name for p in d.rglob("*.txt")))
    os.utime(d / "x", (1e9, 1e9)); print(os.stat(d / "x").st_mtime, shutil.copy2(d / "x", d / "y").name, os.stat(d / "y").st_mtime, (d / "x").replace(d / "w").exists())
    with open(d / "m", "wb+") as f:
        f.write(b"0123456789"); f.flush()
        with mmap.mmap(f.fileno(), 0) as m: m[2:4] = b"ab"; print(m.find(b"b4"), bytes(m[:5]))
        f.seek(0); print(f.read())
    db = sqlite3.connect(d / "s.db"); db.execute("create virtual table t using fts5(a)"); db.executemany("insert into t values (?)", [("one two",), ("two three",)]); db.commit()
    print(db.execute("select count(*), max(sqrt(16)) from t where t match 'two'").fetchone(), list(db.iterdump())[0]); db.close()

run = functools.partial(subprocess.run, capture_output=True, text=True)
print(run([sys.executable, "-c", "import sys; print(sys.stdin.read()[::-1]); sys.exit(3)"], input="abc").stdout.strip(), run("echo $((6*7)) | tr 4 5; exit 2", shell=True))
with subprocess.Popen(["sort"], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as p: print(p.communicate(b"b\na\n"), p.returncode)
p = subprocess.Popen([sys.executable, "-c", "import time; print(1, flush=True); time.sleep(60)"], stdout=subprocess.PIPE); p.stdout.readline(); p.terminate(); print(p.wait(), p.stdout.read())
try: run(["sleep", "20"], timeout=0.3)
except subprocess.TimeoutExpired as e: print(e)
try: run(["/no/such/program"])
except FileNotFoundError as e: print(e.strerror, e.filename)

hits = []
signal.signal(signal.SIGALRM, lambda *a: hits.append(signal.Signals(a[0]).name)); signal.setitimer(signal.ITIMER_REAL, 0.05)
while not hits: pass
print(hits)
r, w = os.pipe2(os.O_NONBLOCK | os.O_CLOEXEC); print(os.write(w, b"x" * 1000000), len(os.read(r, 100000)), os.sysconf("SC_OPEN_MAX") > 255, run([sys.executable, "-c", "import os; print(os.environ.get('PWD'), os.getcwd())"], env={}, cwd="/").stdout)
a, b = socket.socketpair(); a.sendall(b"hi"); print(select.select([b], [], [], 1)[0] == [b], b.recv(9)); a.close(); print(b.recv(9)); b.close()


async def main():
    async def work(n): await asyncio.sleep(0.05 * n); return n * n
    started = time.monotonic(); r = await asyncio.gather(*map(work, range(5))); print(r, 0.15 < time.monotonic() - started < 0.6)

    async def echo(reader, writer): writer.write((await reader.readline()).upper()); await writer.drain(); writer.close()
    at = tempfile.mktemp()
    server = await asyncio.start_unix_server(echo, at); reader, writer = await asyncio.open_unix_connection(at); writer.write(b"line\n"); print(await reader.read()); writer.close(); server.close()
    async with asyncio.timeout(5), asyncio.TaskGroup() as g: g.create_task(work(1))
    with contextlib.suppress(TimeoutError): await asyncio.wait_for(work(50), 0.05); print("never")
asyncio.run(main())


def deep(n): return deep(n + 1)
for f in (lambda: deep(0), lambda: json.loads("[" * 100000), lambda: functools.reduce(lambda a, _: [a], range(100000), []) == functools.reduce(lambda a, _: [a], range(100000), [])):
    try: f(); print("no error")
    except RecursionError: print("RecursionError")
try: exec(compile("def f():\n    return 1 / 0\nf()", "<text>", "exec"))
except ZeroDivisionError: print(traceback.format_exc().splitlines()[-1])
print(pickle.loads(pickle.dumps(collections.Counter("abca"))), textwrap.shorten("a long line of text", 12), struct.pack("<hd", 1, 2.5), next(itertools.batched("abcde", 2)))
