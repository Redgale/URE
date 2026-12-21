// Writes the Java SE API of a JDK as Java 6 class files with signatures only, for compilers and tools made before Java 9.
// They read the classes of the platform from $JAVA_HOME/lib/rt.jar, and cannot read the class files of newer JDKs.
// Usage: java OldApi.java <directory of the JDK's .jmod files> <rt.jar to write>
import java.lang.classfile.*;
import java.lang.classfile.attribute.*;
import java.lang.constant.ClassDesc;
import java.lang.reflect.AccessFlag;
import java.nio.file.*;
import java.util.*;
import java.util.jar.JarEntry;
import java.util.jar.JarOutputStream;

public class OldApi {
    static final int JAVA_6 = 50, SHOWN = 0x0001 | 0x0004; // public, protected
    // The flags that Java 6 knows. Others, such as that of a module, are left out.
    static final int CLASS_FLAGS = 0x7631, FIELD_FLAGS = 0x50df, METHOD_FLAGS = 0x1dff;

    public static void main(String[] a) throws Exception {
        Map<String, ClassModel> all = new TreeMap<>();
        Set<String> exported = new HashSet<>();
        try (var jmods = Files.list(Path.of(a[0]))) {
            for (Path m : jmods.filter(p -> p.toString().endsWith(".jmod")).sorted().toList()) {
                // A .jmod is a zip after a 4-byte header, with the classes under classes/.
                try (FileSystem z = FileSystems.newFileSystem(m); var files = Files.walk(z.getPath("/classes"))) {
                    for (Path f : files.filter(p -> p.toString().endsWith(".class")).toList()) {
                        ClassModel c = ClassFile.of().parse(Files.readAllBytes(f));
                        if (f.getFileName().toString().equals("module-info.class")) c.findAttribute(Attributes.module()).ifPresent(mod -> mod.exports().stream().filter(e -> e.exportsTo().isEmpty()).forEach(e -> exported.add(e.exportedPackage().name().stringValue())));
                        else all.put(c.thisClass().asInternalName(), c);
                    }
                }
            }
        }
        // The classes of exported packages, but for anonymous and local ones, and those that they extend wherever these are.
        Set<String> kept = new TreeSet<>();
        Deque<String> todo = new ArrayDeque<>();
        for (var e : all.entrySet()) {
            String n = e.getKey(); ClassModel c = e.getValue();
            if (exported.contains(packageOf(n)) && c.findAttribute(Attributes.enclosingMethod()).isEmpty() && !c.flags().has(AccessFlag.SYNTHETIC) && !anonymous(c)) todo.add(n);
        }
        while (!todo.isEmpty()) {
            String n = todo.pop();
            ClassModel c = all.get(n);
            if (c == null || !kept.add(n)) continue;
            c.superclass().ifPresent(s -> todo.add(s.asInternalName()));
            c.interfaces().forEach(i -> todo.add(i.asInternalName()));
        }
        try (var out = new JarOutputStream(Files.newOutputStream(Path.of(a[1])))) {
            put(out, "META-INF/MANIFEST.MF", "Manifest-Version: 1.0\r\n\r\n".getBytes());
            for (String n : kept) put(out, n + ".class", stub(all.get(n), kept));
        }
        System.out.println(kept.size() + " classes");
    }

    // The same each time it is made.
    static void put(JarOutputStream out, String name, byte[] b) throws java.io.IOException { JarEntry e = new JarEntry(name); e.setTime(946684800000L); out.putNextEntry(e); out.write(b); out.closeEntry(); }
    static String packageOf(String n) { int i = n.lastIndexOf('/'); return i < 0 ? "" : n.substring(0, i); }
    static boolean anonymous(ClassModel c) {
        String n = c.thisClass().asInternalName();
        return c.findAttribute(Attributes.innerClasses()).map(ic -> ic.classes().stream().anyMatch(i -> i.innerClass().asInternalName().equals(n) && i.innerName().isEmpty())).orElse(false);
    }

    static byte[] stub(ClassModel c, Set<String> kept) {
        boolean isInterface = c.flags().has(AccessFlag.INTERFACE);
        return ClassFile.of().build(c.thisClass().asSymbol(), b -> {
            b.withVersion(JAVA_6, 0);
            b.withFlags(c.flags().flagsMask() & CLASS_FLAGS);
            c.superclass().ifPresent(b::withSuperclass);
            b.withInterfaces(c.interfaces());
            for (ClassElement e : c) {
                switch (e) {
                    case FieldModel f when (f.flags().flagsMask() & SHOWN) != 0 -> b.withField(f.fieldName(), f.fieldType(), fb -> {
                        fb.withFlags(f.flags().flagsMask() & FIELD_FLAGS);
                        for (FieldElement fe : f) if (fe instanceof ConstantValueAttribute || fe instanceof SignatureAttribute || fe instanceof DeprecatedAttribute || fe instanceof RuntimeVisibleAnnotationsAttribute) fb.with(fe);
                    });
                    // Interfaces keep their abstract methods only: Java 6 knows no others there, and would ask for default methods to be written.
                    case MethodModel m when (m.flags().flagsMask() & SHOWN) != 0 && !m.methodName().equalsString("<clinit>") && (!isInterface || m.flags().has(AccessFlag.ABSTRACT)) -> b.withMethod(m.methodName(), m.methodType(), m.flags().flagsMask() & METHOD_FLAGS, mb -> {
                        for (MethodElement me : m) if (me instanceof ExceptionsAttribute || me instanceof SignatureAttribute || me instanceof DeprecatedAttribute || me instanceof RuntimeVisibleAnnotationsAttribute || me instanceof AnnotationDefaultAttribute) mb.with(me);
                    });
                    case SignatureAttribute s -> b.with(s);
                    case DeprecatedAttribute d -> b.with(d);
                    case RuntimeVisibleAnnotationsAttribute r -> b.with(r);
                    case InnerClassesAttribute ic -> {
                        var left = ic.classes().stream().filter(i -> kept.contains(i.innerClass().asInternalName()) && i.outerClass().isPresent() && i.innerName().isPresent()).toList();
                        if (!left.isEmpty()) b.with(InnerClassesAttribute.of(left));
                    }
                    default -> {}
                }
            }
        });
    }
}
