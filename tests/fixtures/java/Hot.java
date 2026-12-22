// Runs each kind of bytecode often enough that URE's JVM compiles it to WebAssembly. Every line it prints has to be the same as
// on any other JVM: nothing here depends on time, addresses or hash codes of objects.
import java.util.*;
import java.util.function.*;

public class Hot {
    static final int N = 6000;
    static long mix(long h, long v) { return (h ^ v) * 0x100000001b3L + (h >>> 29); }
    static long mix(long h, double v) { return mix(h, Double.doubleToLongBits(v == 0 ? 0 : v)); }
    static final int[] INTS = {0, 1, -1, 2, 7, 31, 32, 33, 63, 64, 255, 256, 65535, 65536, -128, 127, 128, 32768, Integer.MAX_VALUE, Integer.MIN_VALUE, 123456789, -987654321};
    static final long[] LONGS = {0, 1, -1, 63, 64, 1L << 31, 1L << 32, 1L << 53, Long.MAX_VALUE, Long.MIN_VALUE, 0x123456789abcdefL, -77777777777L};
    static final double[] DOUBLES = {0.0, -0.0, 1, -1, 0.1, 1e10, -1e10, 1e300, -1e300, 1e-320, Double.NaN, Double.POSITIVE_INFINITY, Double.NEGATIVE_INFINITY, 3.99999, 2147483648.0, 9.3e18};

    static int ints(int a, int b) { int r = a + b; r ^= a - b; r += a * b; r ^= a & b; r += a | b; r ^= a << b; r += a >> b; r ^= a >>> b; r += -a; r ^= (byte) a; r += (short) b; r ^= (char) a; if (b != 0) { r += a / b; r ^= a % b; } r += a / 7 + a % 10 - b / 16; return ~r; }
    static long longs(long a, long b) { long r = a + b; r ^= a - b; r += a * b; r ^= a & b; r += a | b; r ^= a << b; r += a >> (int) b; r ^= a >>> b; r += -a; if (b != 0) { r += a / b; r ^= a % b; } r ^= (int) a; r += a < b ? 1 : a == b ? 2 : 3; return r ^ (a / 1000); }
    static double doubles(double a, double b) { return (a + b) * 0.5 - a * b + (b == 0 ? 1 : a / b) - a % (b == 0 ? 3 : b); }
    static float floats(float a, float b) { return (a + b) * 0.5f - a * b + (b == 0 ? 1 : a / b) - a % (b == 0 ? 3 : b) - -a; }
    static int compare(double a, double b) { int r = 0; if (a < b) r |= 1; if (a <= b) r |= 2; if (a > b) r |= 4; if (a >= b) r |= 8; if (a == b) r |= 16; if (a != b) r |= 32; if (!(a < b)) r |= 64; if (!(a > b)) r |= 128; return r; }
    static int compare(float a, float b) { int r = 0; if (a < b) r |= 1; if (a <= b) r |= 2; if (a > b) r |= 4; if (a >= b) r |= 8; if (a == b) r |= 16; if (a != b) r |= 32; if (!(a < b)) r |= 64; if (!(a > b)) r |= 128; return r; }
    static void numbers() {
        long h = 1;
        for (int k = 0; k < 40; k++) for (int a : INTS) for (int b : INTS) h = mix(h, ints(a + k, b));
        System.out.println("ints " + h);
        for (int k = 0; k < 60; k++) for (long a : LONGS) for (long b : LONGS) h = mix(h, longs(a + k, b));
        System.out.println("longs " + h);
        for (int k = 0; k < 60; k++) for (double a : DOUBLES) for (double b : DOUBLES) {
            h = mix(h, doubles(a, b)); h = mix(h, (double) floats((float) a, (float) b)); h = mix(h, compare(a, b)); h = mix(h, compare((float) a, (float) b));
            h = mix(h, (int) a); h = mix(h, (long) a); h = mix(h, (int) (float) b); h = mix(h, (long) (float) b); h = mix(h, (double) (long) b); h = mix(h, (double) (float) (int) a); h = mix(h, (double) (float) (long) a);
        }
        System.out.println("doubles " + h);
    }

    static int dense(int i) { switch (i) { case 3: return 30; case 4: return 41; case 5: i++; case 6: return i * 7; case 8: return 88; default: return -i; } }
    static int sparse(int i) { switch (i) { case -1000: return 1; case 0: return 2; case 5: return 3; case 77: return 4; case 1000: return 5; case 99999: return 6; case Integer.MAX_VALUE: return 7; default: return 8; } }
    static int one(int i) { switch (i) { case 9: return 1; default: return 0; } }
    static int none(int i) { switch (i) { default: return i; } }
    static String words(String s) { return switch (s) { case "alpha" -> "a"; case "beta" -> "b"; case "Aa", "BB" -> "same hash"; default -> "?"; }; }
    static void switches() {
        long h = 2; String[] w = {"alpha", "beta", "Aa", "BB", "gamma"};
        for (int i = 0; i < N; i++) { h = mix(h, dense(i % 12)); h = mix(h, sparse(INTS[i % INTS.length])); h = mix(h, sparse(i % 7 * 1000 - 1000)); h = mix(h, one(i % 11) + none(i)); h = mix(h, words(w[i % 5]).length()); }
        System.out.println("switches " + h);
    }

    static void arrays() {
        long h = 3;
        byte[] b = new byte[64]; short[] s = new short[64]; char[] c = new char[64]; int[] n = new int[64]; long[] l = new long[64]; float[] f = new float[64]; double[] d = new double[64]; boolean[] z = new boolean[64]; Object[] o = new Object[64];
        for (int i = 0; i < N; i++) {
            int k = i & 63; b[k] += i; s[k] -= i * 3; c[k] += i * 5; n[k] ^= i * 7; l[k] += (long) i << 33; f[k] += i * 0.5f; d[k] = d[63 - k] + i; z[k] ^= (i & 3) == 0; o[k] = (i & 1) == 0 ? Integer.valueOf(i & 127) : "s" + (i & 7);
            h = mix(h, b[k]); h = mix(h, s[k]); h = mix(h, c[k]); h = mix(h, n[k]++); h = mix(h, l[k]--); h = mix(h, (double) f[k]); h = mix(h, d[k]); h = mix(h, z[k] ? 1 : 0); h = mix(h, o[k].hashCode());
        }
        int[][] grid = new int[20][30]; long[][][] deep = new long[3][4][];
        for (int r = 0; r < 30; r++) for (int i = 0; i < 20; i++) for (int j = 0; j < 30; j++) grid[i][j] += i * j - r;
        for (int[] row : grid) h = mix(h, Arrays.stream(row).sum());
        for (int i = 0; i < N; i++) { int[][] fresh = new int[2][i % 5]; h = mix(h, fresh[1].length + deep[i % 3].length); }
        System.out.println("arrays " + h);
    }

    interface Shape { double area(); default String name() { return "shape"; } }
    static abstract class Base implements Shape { int calls; protected int hidden = 5; int next() { return ++calls; } int get() { return hidden; } final int fixed() { return hidden * 2; } }
    static class Square extends Base { final double s; Square(double s) { this.s = s; } public double area() { next(); return s * s; } public String name() { return "square"; } }
    static class Circle extends Base { final double r; Circle(double r) { this.r = r; hidden = 9; } public double area() { next(); return r * r * 3; } int next() { return super.next() + 1; } }
    record Point(double x, double y) implements Shape { public double area() { return x * y; } }
    enum Mode { ONE { int f(int x) { return x + 1; } }, TWO { int f(int x) { return x * 2; } }; abstract int f(int x); }
    static class Fields { byte b; short s; char c; int i; long l; float f; double d; boolean z; Object o; volatile int v; static long total; static Object last; }
    static void objects() {
        long h = 4; Shape[] all = {new Square(2), new Circle(3), new Point(4, 5), () -> 7.5}; Object[] things = {"text", 5, new int[3], new Square(1), new Object[]{1}, null, new String[]{"a"}, Mode.ONE};
        for (int i = 0; i < N; i++) {
            Shape s = all[i % 4]; h = mix(h, s.area()); h = mix(h, s.name().length()); if (s instanceof Base x) h = mix(h, x.next() + x.get() + x.fixed());
            Object t = things[i % 8]; h = mix(h, (t instanceof String ? 1 : 0) + (t instanceof Number ? 2 : 0) + (t instanceof int[] ? 4 : 0) + (t instanceof Object[] ? 8 : 0) + (t instanceof Comparable ? 16 : 0) + (t instanceof Shape ? 32 : 0) + (t instanceof String[] ? 64 : 0));
            h = mix(h, Mode.values()[i & 1].f(i));
            Fields f = new Fields(); f.b = (byte) i; f.s = (short) (i * 9); f.c = (char) (i * 11); f.i = i * 13; f.l = (long) i * i * i; f.f = i / 3f; f.d = i / 7.0; f.z = (i & 4) != 0; f.o = s; f.v = i; f.v++; Fields.total += f.l; Fields.last = f;
            h = mix(h, f.b + f.s + f.c + f.i + f.l + f.v + (f.z ? 1 : 0)); h = mix(h, (double) f.f); h = mix(h, f.d); h = mix(h, ((Shape) f.o).name().length());
        }
        System.out.println("objects " + h + " " + Fields.total + " " + (Fields.last instanceof Fields));
    }

    static class Mine extends RuntimeException { final int n; Mine(int n) { super("mine " + n); this.n = n; } }
    static int risky(int i, int[] a, Object o) {
        switch (i % 8) { case 0: return a[i % 5]; case 1: return 10 / (i % 3); case 2: return ((String) o).length(); case 3: throw new Mine(i); case 4: return ((int[]) null).length; case 5: { Object[] s = new String[1]; s[0] = o; return 5; } case 6: return new int[(i % 16) - 8].length; default: return i; }
    }
    static int guarded(int i, int[] a, Object o) {
        int r = 1;
        try { r += risky(i, a, o); } catch (ArithmeticException e) { r = r * 31 + e.getMessage().hashCode(); } catch (Mine e) { r = r * 31 + e.n; } catch (RuntimeException e) { r = r * 31 + e.getClass().getName().hashCode(); } finally { r += 1000; }
        return r;
    }
    static void exceptions() {
        long h = 5; int[] a = {1, 2, 3}; int caught = 0;
        for (int i = 0; i < N; i++) { h = mix(h, guarded(i, a, (i & 16) == 0 ? "text" : (Object) i)); try { h = mix(h, a[i % 4]); long q = 100L / (i % 4 - 1); h = mix(h, q); } catch (ArrayIndexOutOfBoundsException e) { caught++; h = mix(h, e.getMessage().hashCode()); } catch (ArithmeticException e) { caught += 1000; } }
        System.out.println("exceptions " + h + " " + caught);
        try { hot(5000); } catch (Mine e) { StackTraceElement[] t = e.getStackTrace(); System.out.println("trace " + t[0] + " " + t[1] + " " + t[2].getMethodName()); }
        int depth = 0; for (int i = 0; i < 3; i++) try { forever(0); } catch (StackOverflowError e) { depth++; } System.out.println("overflows " + depth);
    }
    // Compiled code with many values at once uses much of the browser's own stack, which must not run out before Java's does.
    static long wide(long a, long b, double c, double d, int n) {
        long e = a * 3 + n, f = b ^ e, g = f + a, h = g * b, i = h - e, j = i ^ f, k = j + g, l = k * h; double m = c + n, o = d * m, p = o - c, q = p * d, r = q + m, s = r - o, t = s * p, u = t + q;
        long v = n < 0 ? 0 : wide(e + f, g ^ h, m + o, p - q, n - 1);
        return v + e + f + g + h + i + j + k + l + (long) (m + o + p + q + r + s + t + u);
    }
    interface Step { int go(int n); }
    static final Step STEP = n -> Hot.through(n + 1);
    static int through(int n) { return STEP.go(n) + 1; }
    static void deep() throws Exception {
        long h = 9; for (int i = 0; i < N; i++) h = mix(h, wide(i, 2, 3, 4, 5)); System.out.println("deep " + h + " " + wide(1, 2, 3, 4, 1000));
        for (long size : new long[]{0, 1 << 18, 1 << 20, 1 << 23}) { int[] caught = {0}; Thread t = new Thread(null, () -> { for (int i = 0; i < 3; i++) { try { wide(1, 2, 3, 4, Integer.MAX_VALUE); } catch (StackOverflowError e) { caught[0]++; } try { through(0); } catch (StackOverflowError e) { caught[0] += 10; } } }, "deep", size); t.start(); t.join(); System.out.println("caught " + caught[0]); }
    }
    static void hot(int n) { for (int i = 0; ; i++) { check(i, n); } }
    static void check(int i, int n) { if (i == n) throw new Mine(i); }
    static int forever(int n) { return forever(n + 1) + 1; }

    static int counter; static final Object LOCK = new Object();
    static synchronized int bump() { return ++counter; }
    synchronized int mine(int i) { if (i % 1000 == 999) throw new Mine(i); return i; }
    static int block(int i) { synchronized (LOCK) { synchronized (Hot.class) { counter += i & 1; if (i % 500 == 0) return -1; } } return counter; }
    static void locks() throws Exception {
        long h = 6; Hot o = new Hot();
        for (int i = 0; i < N; i++) { h = mix(h, bump()); h = mix(h, block(i)); try { h = mix(h, o.mine(i)); } catch (Mine e) { h = mix(h, e.n); } }
        System.out.println("locks " + h + " " + Thread.holdsLock(LOCK) + Thread.holdsLock(o) + Thread.holdsLock(Hot.class));
        int[] sum = {0}; Thread[] all = new Thread[4];
        for (int t = 0; t < 4; t++) { all[t] = new Thread(() -> { for (int i = 0; i < N; i++) synchronized (sum) { sum[0] += 1; if (i % 100 == 0) Thread.yield(); } }); all[t].start(); } for (Thread t : all) t.join();
        System.out.println("threads " + sum[0]);
    }

    // The collector has to find and to move what only compiled code holds.
    static Object[] tree(int depth) { return depth == 0 ? new Object[]{new int[]{depth}} : new Object[]{tree(depth - 1), new int[]{depth}, tree(depth - 1)}; }
    static int count(Object[] t) { return t.length == 1 ? ((int[]) t[0])[0] + 1 : count((Object[]) t[0]) + ((int[]) t[1])[0] + count((Object[]) t[2]); }
    static String join(String a, int i, String b) { return a + i + b + (i % 3) + new StringBuilder().append(i).reverse(); }
    static void memory() {
        long h = 7; Object[] kept = tree(12); ArrayList<int[]> list = new ArrayList<>();
        for (int i = 0; i < 60; i++) { h = mix(h, count(tree(10))); list.add(new int[20000]); if (list.size() > 20) list.remove(0); }
        for (int i = 0; i < N; i++) h = mix(h, join("a", i, "b").hashCode());
        System.out.println("memory " + h + " " + count(kept));
    }

    static void library() {
        Map<String, Integer> m = new HashMap<>(); TreeMap<Integer, String> t = new TreeMap<>(); Random r = new Random(42); long h = 8;
        for (int i = 0; i < N; i++) { int k = r.nextInt(500); m.merge("k" + k, i, Integer::sum); t.put(k, "v" + i); if (i % 3 == 0) t.remove(r.nextInt(500)); h = mix(h, r.nextGaussian()); }
        for (var e : new TreeMap<>(m).entrySet()) h = mix(h, e.getKey().hashCode() * 31L + e.getValue()); for (var e : t.entrySet()) h = mix(h, e.getKey() + e.getValue().hashCode());
        IntBinaryOperator add = (x, y) -> x + y; Function<Integer, Integer> twice = x -> x * 2; Supplier<int[]> made = () -> new int[]{3};
        for (int i = 0; i < N; i++) { h = mix(h, add.applyAsInt(i, twice.apply(i)) + made.get()[0]); }
        h = mix(h, java.util.stream.IntStream.range(0, N).filter(x -> x % 7 == 0).mapToObj(Integer::toString).mapToInt(String::length).sum());
        Integer[] sorted = new Integer[2000]; for (int i = 0; i < sorted.length; i++) sorted[i] = r.nextInt(); Arrays.sort(sorted, Comparator.comparing((Integer x) -> x % 100).thenComparing(Comparator.reverseOrder())); for (Integer x : sorted) h = mix(h, x);
        System.out.println("library " + h + " " + String.format("%.4f %s %08x", Math.sin(1) + Math.pow(1.5, 2.5), new java.math.BigInteger("123456789012345678901234567890").pow(5).mod(java.math.BigInteger.valueOf(1000003)), 48879));
    }
    public static void main(String[] a) throws Exception { numbers(); switches(); arrays(); objects(); exceptions(); deep(); locks(); memory(); library(); System.out.println("done"); }
}
