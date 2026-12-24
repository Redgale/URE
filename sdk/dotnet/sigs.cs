// Lists the native signatures that .NET's libraries call, as Mono's "cookies": sigs <directory of CoreLib first> <directories…>
using System; using System.Collections.Generic; using System.IO; using System.Linq; using System.Reflection;
var files = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
foreach (var a in args) foreach (var f in File.Exists(a) ? new[] { a } : Directory.GetFiles(a, "*.dll", SearchOption.AllDirectories)) files.TryAdd(Path.GetFileName(f), f);
using var all = new MetadataLoadContext(new PathAssemblyResolver(files.Values), "System.Private.CoreLib");
var found = new SortedDictionary<string, string>(StringComparer.Ordinal); int skipped = 0; string? entry = null;
char? Of(Type t, out bool memory, int depth = 0) {
  memory = false; if (depth > 8) return null;
  if (t.IsArray || t.IsByRef || t.IsPointer || t.IsFunctionPointer || !t.IsValueType && t.FullName != "System.Void") return 'I';
  if (t.IsEnum) return Of(t.GetEnumUnderlyingType(), out _, depth + 1);
  if (t.Namespace == "System") switch (t.Name) { case "Void": return 'V'; case "Int64": case "UInt64": return 'L'; case "Single": return 'F'; case "Double": return 'D';
    case "Boolean": case "Char": case "SByte": case "Byte": case "Int16": case "UInt16": case "Int32": case "UInt32": case "IntPtr": case "UIntPtr": return 'I'; }
  var fields = t.GetFields(BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance);
  if (fields.Length == 1) return Of(fields[0].FieldType, out memory, depth + 1);
  memory = true; return 'I';
}
void Add(Type result, IEnumerable<Type> parameters, bool self, string who) {
  var r = Of(result, out var memory); if (r == null) { skipped++; return; }
  var s = memory ? "VI" : r.ToString()!; if (self) s += 'I';
  foreach (var p in parameters) { var c = Of(p, out _); if (c == null) { skipped++; return; } s += c; }
  found.TryAdd(s, who);
  if (entry != null) Console.Error.WriteLine($"ENTRY {entry} {s} {who}");
}
foreach (var f in files.Values) {
  Type[] types; try { types = all.LoadFromAssemblyPath(f).GetTypes(); } catch (ReflectionTypeLoadException e) { types = e.Types.Where(t => t != null).ToArray()!; } catch { continue; }
  foreach (var t in types) {
    MethodInfo[] methods; try { methods = t.GetMethods(BindingFlags.DeclaredOnly | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Static | BindingFlags.Instance); } catch { skipped++; continue; }
    foreach (var m in methods) try {
      bool native = (m.Attributes & MethodAttributes.PinvokeImpl) != 0 || (m.GetMethodImplementationFlags() & MethodImplAttributes.InternalCall) != 0;
      bool called = !native && m.IsStatic && m.GetCustomAttributesData().Any(a => a.AttributeType.Name is "UnmanagedCallersOnlyAttribute");
      entry = null; if ((m.Attributes & MethodAttributes.PinvokeImpl) != 0) { var a = m.GetCustomAttributesData().First(a => a.AttributeType.Name == "DllImportAttribute"); entry = a.ConstructorArguments[0].Value + " " + (a.NamedArguments.FirstOrDefault(n => n.MemberName == "EntryPoint").TypedValue.Value ?? m.Name); }
      if (native || called) Add(m.ReturnType, m.GetParameters().Select(p => p.ParameterType), !m.IsStatic, $"{(called ? "callback " : "")}{t.FullName}.{m.Name}");
      // Calls through pointers to native functions are mostly to such.
      foreach (var p in m.GetParameters().Select(p => p.ParameterType).Append(m.ReturnType)) if (p.IsUnmanagedFunctionPointer) Add(p.GetFunctionPointerReturnType(), p.GetFunctionPointerParameterTypes(), false, "pointer " + m.Name);
    } catch { skipped++; }
    foreach (var c in t.GetConstructors(BindingFlags.DeclaredOnly | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance)) try { if ((c.GetMethodImplementationFlags() & MethodImplAttributes.InternalCall) != 0) Add(all.CoreAssembly!.GetType("System.Void")!, c.GetParameters().Select(p => p.ParameterType), true, t.FullName + ".ctor"); } catch { skipped++; }
  }
}
Console.Error.WriteLine($"{found.Count} signatures, {skipped} skipped");
foreach (var (s, who) in found) Console.WriteLine($"{s} {who}");
