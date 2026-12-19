// Java inside URE. Needs `cargo xtask packages java`; skipped without that optional package.
// What the programs print was taken from OpenJDK 25.0.5.1 (Temurin) on Linux.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { BUILDS, ROOT, boot, screen, sh, tempFolder, terminal, until } from './helpers.mjs';

const BASICS = `import java.util.*;
import java.util.concurrent.*;
import java.util.stream.*;
public class Basics {
  sealed interface Shape permits Circle, Square {}
  record Circle(double r) implements Shape {}
  record Square(double side) implements Shape {}
  static double area(Shape s) { return switch (s) { case Circle c -> Math.PI * c.r() * c.r(); case Square q -> q.side() * q.side(); }; }
  public static void main(String[] args) throws Exception {
    System.out.println("args " + List.of(args));
    System.out.println(Stream.of(new Circle(1), new Square(2)).map(s -> String.format("%s %.4f", s, area(s))).collect(Collectors.joining("; ")));
    Map<String, Integer> counts = new TreeMap<>(); for (String w : "the cat and the hat and the bat".split(" ")) counts.merge(w, 1, Integer::sum);
    System.out.println(counts);
    try { Object[] a = new Integer[1]; a[0] = "x"; } catch (ArrayStoreException e) { System.out.println("caught " + e); }
    try { deep(0); } catch (StackOverflowError e) { System.out.println("stack overflow caught"); }
    ExecutorService pool = Executors.newFixedThreadPool(4);
    List<Future<Long>> parts = new ArrayList<>(); for (int i = 0; i < 8; i++) { final int k = i; parts.add(pool.submit(() -> LongStream.rangeClosed(k * 1000L + 1, (k + 1) * 1000L).sum())); }
    long total = 0; for (Future<Long> f : parts) total += f.get(); pool.shutdown();
    System.out.println("sum " + total + " " + pool.awaitTermination(10, TimeUnit.SECONDS));
    var latch = new CountDownLatch(3); var order = new ConcurrentLinkedQueue<String>();
    for (String n : List.of("a", "b", "c")) Thread.ofVirtual().start(() -> { order.add(n); latch.countDown(); });
    latch.await(); System.out.println("virtual " + order.stream().sorted().toList());
    StringBuilder sb = new StringBuilder(); for (int i = 0; i < 100000; i++) sb.append((char) ('a' + i % 26)); System.out.println("hash " + sb.toString().hashCode());
    System.out.println(new java.math.BigInteger("2").pow(200) + " " + java.time.LocalDate.of(2024, 2, 28).plusDays(2) + " " + "Grüße".getBytes("UTF-8").length);
    System.err.println("to stderr");
    Runtime.getRuntime().addShutdownHook(new Thread(() -> System.out.println("hook ran")));
    if (args.length > 0) System.exit(Integer.parseInt(args[0]));
    throw new IllegalStateException("boom");
  }
  static int deep(int n) { return deep(n + 1) + 1; }
}
`;
const BASICS_OUT = `args [7]
Circle[r=1.0] 3.1416; Square[side=2.0] 4.0000
{and=2, bat=1, cat=1, hat=1, the=3}
caught java.lang.ArrayStoreException: java.lang.String
stack overflow caught
sum 32004000 true
virtual [a, b, c]
hash -1247777648
1606938044258990275541962092341162602522202993782792835301376 2024-03-01 7
hook ran
`;
const SPAWN = `import java.io.*;
import java.nio.file.*;
import java.util.*;
public class Spawn {
  static String run(ProcessBuilder b, String input) throws Exception {
    Process p = b.start();
    if (input != null) { try (var o = p.getOutputStream()) { o.write(input.getBytes()); } }
    String out = new String(p.getInputStream().readAllBytes()).trim(), err = new String(p.getErrorStream().readAllBytes()).trim();
    return "out[" + out + "] err[" + err + "] exit " + p.waitFor();
  }
  public static void main(String[] args) throws Exception {
    Files.createDirectories(Path.of("sub"));
    System.out.println(run(new ProcessBuilder("echo", "hello", "two words"), null));
    System.out.println(run(new ProcessBuilder("cat"), "fed through stdin"));
    System.out.println(run(new ProcessBuilder("sh", "-c", "echo to out; echo to err >&2; exit 3"), null));
    System.out.println(run(new ProcessBuilder("sh", "-c", "echo to out; echo to err >&2").redirectErrorStream(true), null));
    System.out.println(run(new ProcessBuilder("pwd").directory(new File("sub")), null).replace(new File("sub").getCanonicalPath(), "<here>/sub"));
    ProcessBuilder e = new ProcessBuilder("sh", "-c", "echo $GREETING"); e.environment().put("GREETING", "from the environment");
    System.out.println(run(e, null));
    File f = new File("sub/written.txt");
    Process w = new ProcessBuilder("echo", "into a file").redirectOutput(f).start(); w.waitFor();
    System.out.println(Files.readString(f.toPath()).trim());
    try { new ProcessBuilder("no-such-program").start(); } catch (IOException x) { System.out.println("missing: " + x.getMessage().replaceAll("error: [0-9]+", "error: N").trim()); }
    System.out.println(Runtime.getRuntime().exec(new String[] {"true"}).waitFor() + " " + Runtime.getRuntime().exec(new String[] {"false"}).waitFor());
    ProcessHandle h = new ProcessBuilder("sleep", "5").start().toHandle(); System.out.println("alive " + h.isAlive() + ", destroyed " + h.destroy());
    System.out.println("exit by hand " + h.onExit().get().isAlive());
  }
}
`;
const SPAWN_OUT = `out[hello two words] err[] exit 0
out[fed through stdin] err[] exit 0
out[to out] err[to err] exit 3
out[to out
to err] err[] exit 0
out[<here>/sub] err[] exit 0
out[from the environment] err[] exit 0
into a file
missing: Cannot run program "no-such-program": Exec failed, error: N (No such file or directory)
0 1
alive true, destroyed true
exit by hand false
`;
const PROJECT = {
  'src/app/Main.java': `package app;
import app.util.Words;
import java.nio.file.*;
public class Main {
  public static void main(String[] args) throws Exception {
    var text = Files.readString(Path.of(args[0]));
    System.out.println(Words.count(text) + " words, longest " + Words.longest(text));
    System.out.println(new String(Main.class.getResourceAsStream("/app/greeting.txt").readAllBytes()).trim());
  }
}
`,
  'src/app/util/Words.java': `package app.util;
import java.util.Arrays;
import java.util.Comparator;
public final class Words {
  private Words() {}
  public static long count(String t) { return Arrays.stream(t.split("\\\\s+")).filter(w -> !w.isEmpty()).count(); }
  public static String longest(String t) { return Arrays.stream(t.split("\\\\s+")).max(Comparator.comparingInt(String::length)).orElse(""); }
}
`,
  'src/app/greeting.txt': 'a resource from the jar\n',
  'Broken.java': 'public class Broken {\n  void f() { int x = "text"; }\n}\n',
  'input.txt': 'one two three\nfour fives\n',
};
const DEEPER = `import java.lang.reflect.Method;
import java.util.function.IntUnaryOperator;
public class Deeper {
  static int depth;
  static Method self;
  static IntUnaryOperator op;
  static void reflective() throws Exception { depth++; try { self.invoke(null); } catch (java.lang.reflect.InvocationTargetException e) { throw (Error) e.getCause(); } }
  static int viaLambda(int n) { depth++; return op.applyAsInt(n + 1) + 1; }
  static int sync(int n) { synchronized (Deeper.class) { depth++; return sync(n + 1) + 1; } }
  public static void main(String[] args) throws Exception {
    self = Deeper.class.getDeclaredMethod("reflective"); op = Deeper::viaLambda;
    String which = args[0];
    try { if (which.equals("reflect")) reflective(); else if (which.equals("lambda")) viaLambda(0); else sync(0); } catch (StackOverflowError e) { System.out.println(which + ": StackOverflowError at depth " + depth); }
  }
}
`;
const BUSY = `public class Busy {
  static volatile boolean stop;
  static volatile long spins;
  public static void main(String[] args) throws Exception {
    Thread t = new Thread(() -> { while (!stop) spins++; });
    t.start();
    Thread.sleep(300);
    stop = true; t.join();
    System.out.println("the busy thread let main run: " + (spins > 0));
  }
}
`;
// Java 2D draws in software, the same on every system: so the same pixels as on Linux, except for text.
const PICTURES = `import java.awt.*;
import java.awt.geom.*;
import java.awt.image.*;
import java.io.File;
import java.util.zip.CRC32;
import javax.imageio.ImageIO;

public class Pictures {
  static long crc(BufferedImage b) {
    CRC32 c = new CRC32();
    for (int y = 0; y < b.getHeight(); y++) for (int x = 0; x < b.getWidth(); x++) { int p = b.getRGB(x, y); c.update(new byte[] {(byte) (p >> 16), (byte) (p >> 8), (byte) p}); }
    return c.getValue();
  }
  public static void main(String[] args) throws Exception {
    BufferedImage b = new BufferedImage(160, 120, BufferedImage.TYPE_INT_RGB);
    Graphics2D g = b.createGraphics();
    g.setColor(Color.WHITE); g.fillRect(0, 0, 160, 120);
    g.setColor(new Color(0x3366cc)); g.fillOval(10, 10, 60, 40); g.drawLine(0, 119, 159, 0);
    g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
    g.setColor(new Color(0xcc3333)); g.fill(new RoundRectangle2D.Double(80, 60, 70, 50, 12, 12));
    g.setStroke(new BasicStroke(3)); g.draw(new Ellipse2D.Double(20, 60, 50, 50));
    g.setPaint(new GradientPaint(90, 10, Color.YELLOW, 150, 50, Color.GREEN)); g.fillRect(90, 10, 60, 40);
    System.out.println("shapes " + Long.toHexString(crc(b)));
    // Text: the pixels depend on the fonts, which differ from one system to another.
    Font f = new Font(Font.SANS_SERIF, Font.BOLD, 14);
    BufferedImage t = new BufferedImage(100, 30, BufferedImage.TYPE_INT_RGB);
    Graphics2D tg = t.createGraphics();
    tg.setFont(f); tg.drawString("Hello", 5, 20);
    int lit = 0; for (int y = 0; y < 30; y++) for (int x = 0; x < 100; x++) if (t.getRGB(x, y) != 0xff000000) lit++;
    FontMetrics m = tg.getFontMetrics();
    System.out.println("text drawn " + (lit > 50) + ", as wide as " + (m.stringWidth("Hello") > 30) + ", sansserif is " + f.getFontName().startsWith("SansSerif"));
    File png = new File("pictures.png");
    ImageIO.write(b, "png", png);
    BufferedImage back = ImageIO.read(png);
    System.out.println("png the same " + (crc(back) == crc(b)) + ", jpeg " + ImageIO.write(b, "jpg", new File("pictures.jpg")) + ", formats " + String.join(" ", ImageIO.getWriterFormatNames()).contains("gif"));
  }
}
`;
const WAIT = `public class Wait {
  public static void main(String[] args) throws Exception {
    Runtime.getRuntime().addShutdownHook(new Thread(() -> System.out.println("interrupted, hook ran")));
    System.out.println("waiting"); Thread.sleep(600000);
  }
}
`;

const have = fs.existsSync(path.join(ROOT, 'dist/java.urepkg'));
for (const build of Object.keys(BUILDS)) describe(`Java, ${build}`, { timeout: 900000, skip: have ? false : 'dist/java.urepkg was not built' }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p);
  // Long output wraps on the screen, so it goes through files.
  const run = async (c, ms = 300000) => { fs.writeFileSync(user('run.sh'), `${c}\n`); const code = await sh(b.page, 'sh run.sh > out 2> err; echo $?; sync', ms); return { code: +code, out: fs.readFileSync(user('out'), 'utf8'), err: fs.readFileSync(user('err'), 'utf8') }; };
  before(async () => {
    folder = tempFolder(); b = await boot({ build, folder, packages: true, viewport: { width: 1200, height: 800 } }); await terminal(b.page);
    fs.copyFileSync(path.join(ROOT, 'dist/java.urepkg'), user('java.urepkg'));
    assert.match(await sh(b.page, 'pkg install java.urepkg', 300000), /^Installed java /m);
    for (const [n, t] of Object.entries({ 'Basics.java': BASICS, 'Spawn.java': SPAWN, 'Wait.java': WAIT, 'Deeper.java': DEEPER, 'Busy.java': BUSY, 'Pictures.java': PICTURES })) fs.writeFileSync(user(n), t);
    for (const [n, t] of Object.entries(PROJECT)) { fs.mkdirSync(path.dirname(user('p', n)), { recursive: true }); fs.writeFileSync(user('p', n), t); }
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('java -version', async () => {
    const r = await run('java -version');
    assert.equal(r.code, 0); assert.equal(r.out, '');
    assert.match(r.err, /^openjdk version "25\.0\.5\.1" \d{4}-\d\d-\d\d\nOpenJDK Runtime Environment \(build 25\.0\.5\.1\+2-ure\)\nOpenJDK Zero VM \(build 25\.0\.5\.1\+2-ure, interpreted mode, static\)\n$/);
  });
  test('a program from its source: records, streams, exceptions, threads, System.exit and an uncaught exception', async () => {
    const t = Date.now(), r = await run('java Basics.java 7');
    console.log(`java Basics.java: ${Date.now() - t} ms`);
    assert.deepEqual(r, { code: 7, out: BASICS_OUT, err: 'to stderr\n' });
    const thrown = await run('java Basics.java');
    assert.equal(thrown.code, 1); assert.equal(thrown.out, BASICS_OUT.replace('args [7]', 'args []'));
    assert.equal(thrown.err, 'to stderr\nException in thread "main" java.lang.IllegalStateException: boom\n\tat Basics.main(Basics.java:28)\n');
  });
  test('javac, jar and java -jar on a project with packages and a resource', async () => {
    const t = Date.now(), c = await run('cd p && javac -d classes src/app/Main.java src/app/util/Words.java && cp src/app/greeting.txt classes/app/');
    console.log(`javac: ${Date.now() - t} ms`);
    assert.deepEqual(c, { code: 0, out: '', err: '' });
    assert.deepEqual(fs.readdirSync(user('p/classes/app')).sort(), ['Main.class', 'greeting.txt', 'util']);
    assert.deepEqual(await run('cd p && jar --create --file app.jar --main-class app.Main -C classes .'), { code: 0, out: '', err: '' });
    assert.deepEqual(await run('cd p && java -jar app.jar input.txt'), { code: 0, out: '5 words, longest three\na resource from the jar\n', err: '' });
    const list = await run('cd p && jar tf app.jar');
    assert.equal(list.out, 'META-INF/\nMETA-INF/MANIFEST.MF\napp/\napp/Main.class\napp/greeting.txt\napp/util/\napp/util/Words.class\n');
    assert.equal((await run('cd p && javap -cp app.jar app.util.Words')).out, 'Compiled from "Words.java"\npublic final class app.util.Words {\n  public static long count(java.lang.String);\n  public static java.lang.String longest(java.lang.String);\n}\n');
    const broken = await run('cd p && javac -d classes Broken.java');
    assert.equal(broken.code, 1);
    assert.equal(broken.err, 'Broken.java:2: error: incompatible types: String cannot be converted to int\n  void f() { int x = "text"; }\n                     ^\n1 error\n');
  });
  test('processes: pipes, directories, the environment, exit codes and a missing program', async () => {
    assert.deepEqual(await run('java Spawn.java'), { code: 0, out: SPAWN_OUT, err: '' });
  });
  // Each Java call also takes room on the browser's own stack: Zero must notice the end first.
  test('deep recursion through reflection, lambdas and locks ends in StackOverflowError', async () => {
    const r = await run('javac -d deeper Deeper.java && for w in reflect lambda sync; do java -cp deeper Deeper $w; done');
    assert.equal(r.err, ''); assert.equal(r.code, 0);
    assert.match(r.out, /^reflect: StackOverflowError at depth \d+\nlambda: StackOverflowError at depth \d+\nsync: StackOverflowError at depth \d+\n$/);
  });
  // Threads take turns in URE; one that never waits for anything must still give the others theirs, as Linux would.
  test('a thread that never blocks lets the others run', async () => {
    assert.deepEqual(await run('timeout 120 java Busy.java'), { code: 0, out: 'the busy thread let main run: true\n', err: '' });
  });
  test('pictures: Java 2D, fonts and image files', async () => {
    assert.deepEqual(await run('java Pictures.java'), { code: 0, out: 'shapes cc6e0d55\ntext drawn true, as wide as true, sansserif is true\npng the same true, jpeg true, formats true\n', err: '' });
  });
  test('Ctrl-C runs the shutdown hooks and ends it', async () => {
    await b.page.keyboard.type('clear; java Wait.java\n');
    await until(async () => /^waiting$/m.test(await screen(b.page)), () => screen(b.page), 300000);
    await b.page.keyboard.press('Control+c');
    await until(async () => /interrupted, hook ran/.test(await screen(b.page)), () => screen(b.page), 60000);
    // Typed straight away: the helper for commands would run one of its own first, whose status $? would be.
    await b.page.keyboard.type('echo "[$?]"\n');
    await until(async () => /^\[130\]$/m.test(await screen(b.page)), () => screen(b.page), 60000);
  });
});
