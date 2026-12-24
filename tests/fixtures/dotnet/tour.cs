using System; using System.Collections.Concurrent; using System.Collections.Generic; using System.Diagnostics; using System.IO; using System.IO.Compression; using System.Linq; using System.Net; using System.Net.Sockets; using System.Reflection; using System.Runtime.InteropServices; using System.Security.Cryptography; using System.Text; using System.Text.Json; using System.Text.RegularExpressions; using System.Threading; using System.Threading.Tasks;
static class Tour {
  static int failed;
  static void Test(string name, Func<object> f) { string r; try { r = f()?.ToString() ?? "null"; } catch (Exception e) { r = "FAILED " + e; failed++; } Console.WriteLine($"{name}: {r}"); }
  static T Wait<T>(Task<T> t) { if (!t.Wait(20000)) throw new TimeoutException(); return t.Result; }
  record Point(int X, double Y, string? Name = null);
  static int Depth(int n) => n == 0 ? 0 : 1 + Depth(n - 1);
  static IEnumerable<int> Fib() { int a = 0, b = 1; while (true) { yield return a; (a, b) = (b, a + b); } }
  static async Task<int> Sum(int n) { int s = 0; for (int i = 0; i < n; i++) { await Task.Delay(1); s += i; } return s; }
  [DllImport("libc")] static extern int getpid();
  static int Main(string[] args) {
    Test("linq", () => string.Join(",", Fib().Where(x => x % 2 == 0).Take(8)));
    Test("records", () => new Point(1, 2.5, "p") with { X = 7 });
    Test("strings", () => $"{1234567.891:N2} {DateTime.UnixEpoch:yyyy-MM-dd} {"straße".ToUpperInvariant()} {"añb".Length} {double.Pi:R} {long.MaxValue:X} {decimal.MaxValue}");
    Test("exceptions", () => { try { try { object o = "a"; return (int)o; } finally { Console.Write("[finally] "); } } catch (InvalidCastException e) when (e.Message.Length > 0) { return e.GetType().Name; } });
    Test("null", () => { string? s = null; try { return s!.Length; } catch (NullReferenceException) { return "caught"; } });
    Test("division", () => { int z = 0; try { return 1 / z; } catch (DivideByZeroException) { return "caught"; } });
    Test("recursion", () => Depth(8000));
    Test("generics", () => { var d = new SortedDictionary<string, List<(int, long)>>(); for (int i = 0; i < 1000; i++) { var k = (i % 7).ToString(); if (!d.TryGetValue(k, out var l)) d[k] = l = new(); l.Add((i, i * 3L)); } return d.Values.Sum(l => l.Sum(p => p.Item2)); });
    Test("collector", () => { var keep = new List<byte[]>(); long n = 0; for (int i = 0; i < 200000; i++) { var a = new byte[100 + i % 1000]; n += a.Length; if (i % 1000 == 0) keep.Add(a); } GC.Collect(); GC.WaitForPendingFinalizers(); return $"{n} {keep.Sum(k => k.Length)} {GC.CollectionCount(0) > 0}"; });
    Test("weak", () => { var w = Weak(); for (int i = 0; i < 5; i++) { GC.Collect(); GC.WaitForPendingFinalizers(); } return w.IsAlive; });
    Test("threads", () => { int n = 0; var l = new object(); var ts = Enumerable.Range(0, 8).Select(i => new Thread(() => { for (int j = 0; j < 1000; j++) lock (l) n++; })).ToList(); ts.ForEach(t => t.Start()); ts.ForEach(t => t.Join()); return n; });
    Test("thread pool", () => { var r = new ConcurrentBag<int>(); Parallel.For(0, 100, i => r.Add(i * i)); return r.Sum(); });
    Test("async", () => Wait(Sum(20)));
    Test("cancel", () => { var c = new CancellationTokenSource(50); try { Task.Delay(10000, c.Token).Wait(); return "no"; } catch (AggregateException e) { return e.InnerException!.GetType().Name; } });
    Test("files", () => { Directory.CreateDirectory("tour.d/a/b"); File.WriteAllText("tour.d/a/x.txt", "één\n"); File.AppendAllLines("tour.d/a/x.txt", new[] { "two" }); var r = string.Join("|", File.ReadAllLines("tour.d/a/x.txt")) + " " + string.Join(",", Directory.EnumerateFileSystemEntries("tour.d", "*", SearchOption.AllDirectories).Order()); Directory.Delete("tour.d", true); return r + " " + Directory.Exists("tour.d"); });
    Test("process", () => { var p = Process.Start(new ProcessStartInfo("sh", "-c \"read a; echo got $a; echo oops >&2; exit 3\"") { RedirectStandardInput = true, RedirectStandardOutput = true, RedirectStandardError = true })!; p.StandardInput.WriteLine("word"); p.StandardInput.Close(); var o = p.StandardOutput.ReadToEnd().Trim(); var e = p.StandardError.ReadToEnd().Trim(); p.WaitForExit(); return $"{o} {e} {p.ExitCode}"; });
    Test("sockets", () => Wait(Task.Run(async () => { var l = new TcpListener(IPAddress.Loopback, 0); l.Start(); var a = l.AcceptTcpClientAsync(); using var c = new TcpClient(); await c.ConnectAsync(IPAddress.Loopback, ((IPEndPoint)l.LocalEndpoint).Port); using var s = await a; await s.GetStream().WriteAsync(Encoding.UTF8.GetBytes("through")); var b = new byte[20]; var n = await c.GetStream().ReadAsync(b); return Encoding.UTF8.GetString(b, 0, n); })));
    Test("json", () => { var s = JsonSerializer.Serialize(new { a = 1, b = new[] { "x", "y" }, c = new Point(1, 2) }); return s + " " + JsonDocument.Parse(s).RootElement.GetProperty("b")[1]; });
    Test("json types", () => JsonSerializer.Deserialize<Point>("{\"X\":3,\"Y\":4.5,\"Name\":\"n\"}"));
    Test("regex", () => Regex.Replace("a1b22c333", @"(\d)(\d*)", m => $"<{m.Groups[2].Length}>") + new Regex("^(a|b)*c$", RegexOptions.Compiled).IsMatch("ababc"));
    Test("gzip", () => { var m = new MemoryStream(); using (var z = new GZipStream(m, CompressionLevel.Optimal, true)) z.Write(new byte[100000]); m.Position = 0; var o = new MemoryStream(); new GZipStream(m, CompressionMode.Decompress).CopyTo(o); return $"{m.Length < 500} {o.Length}"; });
    Test("sha256", () => Convert.ToHexString(SHA256.HashData("abc"u8))[..16]);
    Test("aes", () => { using var a = Aes.Create(); a.Key = new byte[32]; var e = a.EncryptCbc("secret"u8, new byte[16]); return Encoding.UTF8.GetString(a.DecryptCbc(e, new byte[16])) + e.Length; });
    Test("rsa", () => { using var r = RSA.Create(2048); var s = r.SignData("m"u8, HashAlgorithmName.SHA256, RSASignaturePadding.Pkcs1); return r.VerifyData("m"u8, s, HashAlgorithmName.SHA256, RSASignaturePadding.Pkcs1); });
    Test("reflection", () => typeof(Point).GetProperties().Select(p => p.Name).Aggregate((a, b) => a + b) + Activator.CreateInstance(typeof(List<>).MakeGenericType(typeof(int)))!.GetType());
    Test("emit", () => { var m = new System.Reflection.Emit.DynamicMethod("add", typeof(int), new[] { typeof(int), typeof(int) }); var g = m.GetILGenerator(); g.Emit(System.Reflection.Emit.OpCodes.Ldarg_0); g.Emit(System.Reflection.Emit.OpCodes.Ldarg_1); g.Emit(System.Reflection.Emit.OpCodes.Add); g.Emit(System.Reflection.Emit.OpCodes.Ret); return ((Func<int, int, int>)m.CreateDelegate(typeof(Func<int, int, int>)))(20, 22); });
    Test("expressions", () => { System.Linq.Expressions.Expression<Func<int, int>> e = x => x * 2 + 1; return e.Compile()(20); });
    Test("dynamic", () => { dynamic d = "text"; return d.Length + 1; });
    Test("stack trace", () => { try { Depth(-0 + 1); throw new InvalidOperationException("x"); } catch (Exception e) { return e.StackTrace!.Contains("Tour"); } });
    Test("vectors", () => System.Numerics.Vector.Sum(new System.Numerics.Vector<int>(3)) == 3 * System.Numerics.Vector<int>.Count);
    Test("loop", () => { long s = 0; for (int i = 0; i < 30000000; i++) s += i ^ (s >> 3); return s; });
    Console.WriteLine($"{failed} failed"); return failed;
  }
  static WeakReference Weak() => new(new object());
}
