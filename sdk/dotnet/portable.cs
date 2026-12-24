// portable <from> <to>: copies a folder. Of libraries that contain machine code beside the portable code (ReadyToRun) it keeps the portable
// code: metadata, method bodies, resources and the data of static fields, put into a new file. Mono interprets, and would ignore the rest.
using System; using System.Buffers.Binary; using System.IO; using System.Linq; using System.Reflection.Metadata; using System.Reflection.Metadata.Ecma335; using System.Reflection.PortableExecutable; using System.Threading; using System.Threading.Tasks;
long before = 0, after = 0; int made = 0; string from = Path.GetFullPath(args[0]), to = Path.GetFullPath(args[1]);
Parallel.ForEach(Directory.GetFiles(from, "*", SearchOption.AllDirectories), f => {
  var o = Path.Combine(to, Path.GetRelativePath(from, f)); Directory.CreateDirectory(Path.GetDirectoryName(o)!);
  var b = File.ReadAllBytes(f); var r = f.EndsWith(".dll") ? Portable(b) : null; if (r != null) Interlocked.Increment(ref made);
  Interlocked.Add(ref before, b.Length); Interlocked.Add(ref after, (r ?? b).Length); File.WriteAllBytes(o, r ?? b); File.SetUnixFileMode(o, File.GetUnixFileMode(f));
});
Console.WriteLine($"{made} libraries without machine code; {before >> 20} MB became {after >> 20} MB");

static byte[]? Portable(byte[] file) {
  using var pe = new PEReader(new MemoryStream(file)); if (!pe.HasMetadata || pe.PEHeaders.CorHeader!.ManagedNativeHeaderDirectory.Size == 0) return null;
  var cor = pe.PEHeaders.CorHeader; var r = pe.GetMetadataReader(); int start = pe.PEHeaders.MetadataStartOffset; var meta = file.AsSpan(start, pe.PEHeaders.MetadataSize).ToArray();
  const int Base = 0x2000, Raw = 0x200; var text = new MemoryStream(); text.Write(new byte[72]);
  int Put(ReadOnlySpan<byte> data, int align) { while (text.Length % align != 0) text.WriteByte(0); int at = Base + (int)text.Length; text.Write(data); return at; }
  void Patch(TableIndex table, int row, int to) => BinaryPrimitives.WriteInt32LittleEndian(meta.AsSpan(r.GetTableMetadataOffset(table) + r.GetTableRowSize(table) * (row - 1)), to);
  foreach (var h in r.MethodDefinitions) {
    int rva = r.GetMethodDefinition(h).RelativeVirtualAddress; if (rva == 0) continue;
    var body = pe.GetSectionData(rva); unsafe { var at = body.GetReader(); var m = MethodBodyBlock.Create(at); Patch(TableIndex.MethodDef, MetadataTokens.GetRowNumber(h), Put(new ReadOnlySpan<byte>(body.Pointer, m.Size), 4)); }
  }
  for (int i = 1, n = r.GetTableRowCount(TableIndex.FieldRva); i <= n; i++) {
    int row = r.GetTableMetadataOffset(TableIndex.FieldRva) + r.GetTableRowSize(TableIndex.FieldRva) * (i - 1), rva = BinaryPrimitives.ReadInt32LittleEndian(meta.AsSpan(row));
    int field = r.GetTableRowSize(TableIndex.FieldRva) == 6 ? BinaryPrimitives.ReadUInt16LittleEndian(meta.AsSpan(row + 4)) : BinaryPrimitives.ReadInt32LittleEndian(meta.AsSpan(row + 4));
    var data = pe.GetSectionData(rva); int size = Size(r, r.GetFieldDefinition(MetadataTokens.FieldDefinitionHandle(field)));
    unsafe { Patch(TableIndex.FieldRva, i, Put(new ReadOnlySpan<byte>(data.Pointer, size), 16)); }
  }
  int resources = 0; if (cor.ResourcesDirectory.Size > 0) unsafe { resources = Put(new ReadOnlySpan<byte>(pe.GetSectionData(cor.ResourcesDirectory.RelativeVirtualAddress).Pointer, cor.ResourcesDirectory.Size), 16); }
  int metadata = Put(meta, 16); var t = text.ToArray(); int Up(int v, int a) => (v + a - 1) / a * a;
  void I(byte[] d, int at, int v) => BinaryPrimitives.WriteInt32LittleEndian(d.AsSpan(at), v); void H(byte[] d, int at, int v) => BinaryPrimitives.WriteUInt16LittleEndian(d.AsSpan(at), (ushort)v);
  // The CLI header, first in the section. IL only, and no strong name: whoever checks that would find it broken.
  I(t, 0, 72); H(t, 4, 2); H(t, 6, 5); I(t, 8, metadata); I(t, 12, meta.Length); I(t, 16, (int)(cor.Flags & ~(CorFlags.StrongNameSigned | (CorFlags)4)) | 1); I(t, 20, cor.EntryPointTokenOrRelativeVirtualAddress);
  if (resources != 0) { I(t, 24, resources); I(t, 28, cor.ResourcesDirectory.Size); }
  var o = new byte[Raw + Up(t.Length, 0x200)]; t.CopyTo(o, Raw); file.AsSpan(0, 0x40).CopyTo(o); I(o, 60, 0x80); "PE\0\0"u8.CopyTo(o.AsSpan(0x80));
  int c = 0x84, h2 = 0x98; H(o, c, 0x14c); H(o, c + 2, 1); I(o, c + 4, pe.PEHeaders.CoffHeader.TimeDateStamp); H(o, c + 16, 224); H(o, c + 18, (int)(pe.PEHeaders.CoffHeader.Characteristics & Characteristics.Dll) | 2 | 0x20);
  H(o, h2, 0x10b); o[h2 + 2] = 48; I(o, h2 + 4, Up(t.Length, 0x200)); I(o, h2 + 20, Base); I(o, h2 + 24, Up(Base + t.Length, 0x2000)); I(o, h2 + 28, 0x400000); I(o, h2 + 32, 0x2000); I(o, h2 + 36, 0x200); H(o, h2 + 40, 4); H(o, h2 + 48, 4);
  I(o, h2 + 56, Up(Base + t.Length, 0x2000)); I(o, h2 + 60, Raw); H(o, h2 + 68, 3); H(o, h2 + 70, 0x8540); I(o, h2 + 72, 0x100000); I(o, h2 + 76, 0x1000); I(o, h2 + 80, 0x100000); I(o, h2 + 84, 0x1000); I(o, h2 + 92, 16);
  I(o, h2 + 96 + 14 * 8, Base); I(o, h2 + 96 + 14 * 8 + 4, 72);
  int s = h2 + 224; ".text"u8.CopyTo(o.AsSpan(s)); I(o, s + 8, t.Length); I(o, s + 12, Base); I(o, s + 16, Up(t.Length, 0x200)); I(o, s + 20, Raw); I(o, s + 36, 0x60000020); return o;
}
static int Size(MetadataReader r, FieldDefinition f) {
  var b = r.GetBlobReader(f.Signature); b.ReadByte(); SignatureTypeCode c;
  while ((c = b.ReadSignatureTypeCode()) is SignatureTypeCode.RequiredModifier or SignatureTypeCode.OptionalModifier) b.ReadTypeHandle();
  switch (c) { case SignatureTypeCode.Boolean: case SignatureTypeCode.SByte: case SignatureTypeCode.Byte: return 1; case SignatureTypeCode.Char: case SignatureTypeCode.Int16: case SignatureTypeCode.UInt16: return 2;
    case SignatureTypeCode.Int32: case SignatureTypeCode.UInt32: case SignatureTypeCode.Single: return 4; case SignatureTypeCode.Int64: case SignatureTypeCode.UInt64: case SignatureTypeCode.Double: return 8; }
  if (c != SignatureTypeCode.TypeHandle) throw new BadImageFormatException("data of " + c);
  var t = b.ReadTypeHandle(); if (t.Kind != HandleKind.TypeDefinition) throw new BadImageFormatException("data of a type elsewhere");
  int size = r.GetTypeDefinition((TypeDefinitionHandle)t).GetLayout().Size; return size > 0 ? size : throw new BadImageFormatException("data without size");
}
