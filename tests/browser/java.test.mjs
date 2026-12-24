// Java inside URE. Needs `cargo xtask packages java`; skipped without that optional package.
// What the programs print was taken from OpenJDK 25.0.5.1 (Temurin) on Linux.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { BUILDS, ROOT, boot, icon, screen, sh, tempFolder, terminal, until, win } from './helpers.mjs';

// What programs made before Java 9 expect: the platform's classes in lib/rt.jar, in class files that they can read (ADR 0031).
const OLD = `import java.io.*;
import java.util.jar.*;
public class Old {
  public static void main(String[] args) throws Exception {
    try (JarFile j = new JarFile(System.getProperty("java.home") + "/lib/rt.jar")) {
      for (String c : new String[] { "java/lang/Object", "java/util/List", "javax/swing/JFrame", "java/lang/AbstractStringBuilder", "jdk/internal/misc/Unsafe", "java/util/ArrayList$Itr" }) {
        JarEntry e = j.getJarEntry(c + ".class");
        if (e == null) { System.out.println(c + " none"); continue; }
        DataInputStream in = new DataInputStream(j.getInputStream(e)); in.readInt(); in.readUnsignedShort();
        System.out.println(c + " " + in.readUnsignedShort());
      }
    }
  }
}
`;
const SELECTING = `import java.net.*;
import java.nio.channels.*;
public class Ref {
  static void go(InetSocketAddress to) throws Exception {
    try (SocketChannel c = SocketChannel.open(); Selector s = Selector.open()) {
      c.configureBlocking(false); System.out.println(c.connect(to) ? "at once" : "pending"); SelectionKey k = c.register(s, SelectionKey.OP_CONNECT);
      System.out.println("selected " + s.select(5000) + (k.isConnectable() ? " connect" : "")); c.finishConnect(); System.out.println("connected"); s.selectedKeys().clear();
      k.interestOps(SelectionKey.OP_WRITE); System.out.println("selected " + s.select(5000) + (k.isWritable() ? " write" : ""));
    } catch (ConnectException e) { System.out.println(e.getMessage()); }
  }
  public static void main(String[] args) throws Exception {
    InetSocketAddress to; try (ServerSocket l = new ServerSocket(0, 5, InetAddress.getLoopbackAddress())) { to = (InetSocketAddress) l.getLocalSocketAddress(); go(to); }
    go(to);
    try (var h = java.net.http.HttpClient.newHttpClient()) { h.send(java.net.http.HttpRequest.newBuilder(URI.create("http://127.0.0.1:" + to.getPort())).build(), java.net.http.HttpResponse.BodyHandlers.ofString()); }
    catch (java.io.IOException e) { System.out.println("HttpClient: " + e.getClass().getSimpleName()); }
  }
}
`;
const UDP = `import java.net.*;
import java.nio.ByteBuffer;
import java.nio.channels.DatagramChannel;
public class Udp {
  public static void main(String[] args) throws Exception {
    InetAddress lo = InetAddress.getLoopbackAddress();
    try (DatagramSocket s = new DatagramSocket(4444, lo); DatagramSocket c = new DatagramSocket()) {
      c.setSoTimeout(300);
      try { c.receive(new DatagramPacket(new byte[10], 10)); } catch (SocketTimeoutException e) { System.out.println("nothing yet"); }
      // A thread waits for it without a time limit, as servers do, while the others go on.
      DatagramPacket p = new DatagramPacket(new byte[100], 100);
      Thread waiting = new Thread(() -> { try { s.receive(p); } catch (java.io.IOException e) { throw new RuntimeException(e); } }); waiting.start();
      Thread.sleep(500); c.send(new DatagramPacket("ping".getBytes(), 4, lo, 4444)); waiting.join();
      System.out.println(new String(p.getData(), 0, p.getLength()) + " from " + p.getAddress().getHostAddress() + (p.getPort() == c.getLocalPort() ? " and its port" : ""));
      s.send(new DatagramPacket("pong".getBytes(), 4, p.getSocketAddress()));
      DatagramPacket q = new DatagramPacket(new byte[100], 100); c.receive(q); System.out.println(new String(q.getData(), 0, q.getLength()));
      try (DatagramSocket t = new DatagramSocket(4444, lo)) { System.out.println("twice"); } catch (BindException e) { System.out.println("taken"); }
      try (DatagramChannel ch = DatagramChannel.open()) { ch.connect(new InetSocketAddress(lo, 4444)); ch.write(ByteBuffer.wrap("by channel".getBytes())); s.receive(p); System.out.println(new String(p.getData(), 0, p.getLength())); }
    }
  }
}
`;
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
const CLOCKS = `import java.lang.management.*;
public class Clocks {
  static volatile long sink; static final ThreadMXBean M = ManagementFactory.getThreadMXBean();
  static void compute() { long end = M.getCurrentThreadCpuTime() + 200_000_000L; while (M.getCurrentThreadCpuTime() < end) for (int i = 0; i < 1000; i++) sink += i; }
  public static void main(String[] a) throws Exception {
    System.out.println("supported: " + M.isThreadCpuTimeSupported() + " " + M.isCurrentThreadCpuTimeSupported()); M.setThreadCpuTimeEnabled(true);
    var done = new java.util.concurrent.CountDownLatch(2); var go = new java.util.concurrent.CountDownLatch(1);
    Thread busy = new Thread(() -> { compute(); done.countDown(); try { go.await(); } catch (InterruptedException e) {} });
    Thread idle = new Thread(() -> { try { Thread.sleep(300); done.countDown(); go.await(); } catch (InterruptedException e) {} });
    long before = M.getCurrentThreadCpuTime(); busy.start(); idle.start(); done.await(); long mine = M.getCurrentThreadCpuTime() - before, b = M.getThreadCpuTime(busy.threadId()), i = M.getThreadCpuTime(idle.threadId());
    System.out.println("busy: " + (b >= 200_000_000L && b < 5_000_000_000L) + ", idle: " + (i >= 0 && i < 100_000_000L) + ", waiting: " + (mine >= 0 && mine < 100_000_000L) + ", user: " + (M.getThreadUserTime(busy.threadId()) > 100_000_000L));
    go.countDown(); busy.join(); System.out.println("ended: " + M.getThreadCpuTime(busy.threadId()));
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
// What URE's desktop lacks, Java must answer "no" to, as the API says, so programs such as jEdit can check before they ask.
const FEATURES = `import java.awt.*;
public class Features {
  static String tried(Runnable r) { try { r.run(); return "worked"; } catch (Exception e) { return e.getClass().getSimpleName(); } }
  public static void main(String[] args) {
    System.out.println("tray " + SystemTray.isSupported() + ", desktop " + Desktop.isDesktopSupported() + ", taskbar " + Taskbar.isTaskbarSupported() + ", splash screen " + SplashScreen.getSplashScreen());
    System.out.println("getSystemTray " + tried(SystemTray::getSystemTray) + ", getDesktop " + tried(Desktop::getDesktop) + ", getTaskbar " + tried(Taskbar::getTaskbar));
  }
}
`;
// Text laid out as editors do it (jEdit does every line so): HarfBuzz shapes it. Arabic letters take the form of their place in a word.
const SHAPING = `import java.awt.*;
import java.awt.font.*;
public class Shaping {
  public static void main(String[] args) {
    FontRenderContext frc = new FontRenderContext(null, true, true);
    Font f = new Font(Font.SANS_SERIF, Font.PLAIN, 14);
    char[] latin = "Hello, world".toCharArray(), arabic = "\\u0627\\u0644\\u0639\\u0631\\u0628\\u064a\\u0629".toCharArray();
    GlyphVector laid = f.layoutGlyphVector(frc, latin, 0, latin.length, Font.LAYOUT_LEFT_TO_RIGHT), plain = f.createGlyphVector(frc, latin);
    System.out.println("latin " + laid.getNumGlyphs() + " glyphs, as wide as unshaped " + (laid.getGlyphPosition(laid.getNumGlyphs()).getX() == plain.getGlyphPosition(plain.getNumGlyphs()).getX()));
    GlyphVector shaped = f.layoutGlyphVector(frc, arabic, 0, arabic.length, Font.LAYOUT_RIGHT_TO_LEFT), letters = f.createGlyphVector(frc, arabic);
    java.util.Set<Integer> unshaped = new java.util.HashSet<>(); for (int i = 0; i < letters.getNumGlyphs(); i++) unshaped.add(letters.getGlyphCode(i));
    int forms = 0; for (int i = 0; i < shaped.getNumGlyphs(); i++) if (!unshaped.contains(shaped.getGlyphCode(i))) forms++;
    System.out.println("arabic contextual forms " + (forms > 0));
  }
}
`;
// Java's time zone comes from TZ, which URE sets from the browser's offset, so Java's clock reads like the desktop's.
const ZONE = `import java.time.*;
import java.util.TimeZone;
public class Zone {
  public static void main(String[] args) { System.out.println(TimeZone.getDefault().getID() + " " + OffsetDateTime.now().getOffset()); }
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
// A Swing window, which paints what can be checked pixel by pixel, and says when it closes.
const SHOWN = `import java.awt.*;
import java.awt.event.*;
import javax.swing.*;

public class Shown {
  public static void main(String[] args) throws Exception {
    SwingUtilities.invokeAndWait(() -> {
      JFrame f = new JFrame("Java window");
      f.setDefaultCloseOperation(WindowConstants.DISPOSE_ON_CLOSE);
      JComponent c = new JComponent() {
        boolean told;
        @Override protected void paintComponent(Graphics g) {
          g.setColor(new Color(0x3366cc)); g.fillRect(0, 0, getWidth(), getHeight());
          g.setColor(new Color(0xcc3333)); g.fillRect(20, 20, 100, 50);
          if (!told) { told = true; System.out.println("painted " + getWidth() + "x" + getHeight()); }
        }
      };
      c.setPreferredSize(new Dimension(320, 200));
      f.setContentPane(c);
      f.addWindowListener(new WindowAdapter() {
        @Override public void windowClosing(WindowEvent e) { System.out.println("closing"); }
        @Override public void windowClosed(WindowEvent e) { System.out.println("closed"); }
      });
      f.pack();
      f.setVisible(true);
    });
  }
}
`;
// Swing's text field, button and mouse events, from the page's pointer and keyboard.
const INPUT = `import java.awt.*;
import java.awt.event.*;
import javax.swing.*;

public class Input {
  public static void main(String[] args) throws Exception {
    SwingUtilities.invokeAndWait(() -> {
      JFrame f = new JFrame("Input");
      f.setDefaultCloseOperation(WindowConstants.DISPOSE_ON_CLOSE);
      JPanel p = new JPanel(null) {
        boolean told;
        @Override protected void paintComponent(Graphics g) {
          super.paintComponent(g);
          if (!told) { told = true; SwingUtilities.invokeLater(() -> System.out.println("ready")); }
        }
      };
      p.setPreferredSize(new Dimension(320, 200));
      JTextField field = new JTextField();
      field.setBounds(10, 10, 200, 28);
      field.addActionListener(e -> System.out.println("typed: " + field.getText()));
      JButton button = new JButton("Press");
      button.setBounds(10, 50, 120, 30);
      button.addActionListener(e -> System.out.println("clicked"));
      JPanel area = new JPanel();
      area.setBackground(Color.ORANGE);
      area.setBounds(10, 90, 300, 100);
      area.addMouseListener(new MouseAdapter() {
        // As a program that loads something at the first press: what counts is when the user clicked, not when the program looks.
        @Override public void mousePressed(MouseEvent e) { if (e.getClickCount() == 1) for (long until = System.nanoTime() + 900_000_000L; System.nanoTime() < until; ) { } }
        @Override public void mouseClicked(MouseEvent e) { if (e.getClickCount() == 2) System.out.println("clicks 2 at " + e.getX() + "," + e.getY()); }
      });
      area.addMouseWheelListener(e -> System.out.println("wheel " + (e.getWheelRotation() > 0 ? "down" : "up")));
      p.add(field); p.add(button); p.add(area);
      f.setContentPane(p);
      f.addWindowListener(new WindowAdapter() {
        @Override public void windowClosing(WindowEvent e) { System.out.println("closing"); }
      });
      f.pack();
      f.setVisible(true);
    });
  }
}
`;
// Two frames, a Canvas drawn by its own thread, a modal dialog and resizing.
const WINDOWS = `import java.awt.*;
import java.awt.event.*;
import javax.swing.*;

public class Windows {
  static JPanel panel(int w, int h) { JPanel p = new JPanel(null); p.setPreferredSize(new Dimension(w, h)); return p; }

  public static void main(String[] args) throws Exception {
    java.util.concurrent.CountDownLatch painted = new java.util.concurrent.CountDownLatch(1);
    Canvas canvas = new Canvas() {
      @Override public void paint(Graphics g) { painted.countDown(); }
    };
    SwingUtilities.invokeAndWait(() -> {
      JFrame first = new JFrame("First");
      first.setDefaultCloseOperation(WindowConstants.DISPOSE_ON_CLOSE);
      JPanel p = panel(300, 200);
      JButton ask = new JButton("Ask");
      ask.setBounds(10, 10, 100, 30);
      ask.addActionListener(e -> {
        System.out.println("asked");
        JDialog d = new JDialog(first, "Question", true);
        JPanel q = panel(200, 100);
        JButton yes = new JButton("Yes");
        yes.setBounds(10, 10, 100, 30);
        yes.addActionListener(y -> d.dispose());
        q.add(yes);
        d.setContentPane(q);
        d.pack();
        d.setVisible(true);
        System.out.println("answered");
      });
      p.add(ask);
      p.addComponentListener(new ComponentAdapter() {
        @Override public void componentResized(ComponentEvent e) { if (p.getWidth() != 300) System.out.println("First " + p.getWidth() + "x" + p.getHeight()); }
      });
      first.setContentPane(p);
      first.pack();
      first.setVisible(true);

      JFrame second = new JFrame("Second");
      second.setDefaultCloseOperation(WindowConstants.DISPOSE_ON_CLOSE);
      canvas.setPreferredSize(new Dimension(200, 100));
      second.add(canvas);
      second.pack();
      second.setVisible(true);
    });
    // A Canvas drawn by a thread of its own, once it is on the screen.
    painted.await();
    for (int i = 0; i < 20; i++) {
      Graphics g = canvas.getGraphics();
      g.setColor(i % 2 == 0 ? Color.RED : Color.GREEN);
      g.fillRect(0, 0, 200, 100);
      g.dispose();
      Thread.sleep(20);
    }
    System.out.println("drew");
  }
}
`;
// Swing's menus and lists that reach past their window are windows of their own (URE's ADR 0023): popups of the frame. Things
// say where they are on the screen, which is URE's desktop, as "at name x y".
// AWT's FileDialog (ADR 0024): opens one to load and then one to save, from ~/pickawt, and prints what came back.
const FILES = `import java.awt.*;
public class Choosing {
  public static void main(String[] a) throws Exception {
    Frame f = new Frame("Choosing"); f.setSize(240, 100); f.setVisible(true);
    String home = System.getProperty("user.home") + "/pickawt";
    FileDialog load = new FileDialog(f, "Load one", FileDialog.LOAD); load.setDirectory(home); load.setVisible(true);
    System.out.println("load " + load.getDirectory() + " " + load.getFile());
    FileDialog save = new FileDialog(f, "Save one", FileDialog.SAVE); save.setDirectory(home); save.setFile("new.txt"); save.setVisible(true);
    System.out.println("save " + save.getDirectory() + " " + save.getFile());
    FileDialog cancel = new FileDialog(f, "Cancel me", FileDialog.LOAD); cancel.setVisible(true);
    System.out.println("cancel " + cancel.getFile());
    f.dispose();
  }
}
`;
const POPUPS = `import java.awt.*;
import java.awt.event.*;
import javax.swing.*;
import javax.swing.event.*;

public class Popups {
  static void at(String name, Component c, Rectangle r) { Point p = c.getLocationOnScreen(); System.out.println("at " + name + " " + (p.x + r.x + r.width / 2) + " " + (p.y + r.y + r.height / 2)); }
  public static void main(String[] args) throws Exception {
    SwingUtilities.invokeAndWait(() -> {
      JFrame f = new JFrame("Popups");
      f.setDefaultCloseOperation(WindowConstants.DISPOSE_ON_CLOSE);
      JMenu menu = new JMenu("File");
      for (int i = 1; i <= 8; i++) { String n = "Item " + i; JMenuItem item = new JMenuItem(n); item.addActionListener(e -> System.out.println("menu " + n)); menu.add(item); }
      menu.getPopupMenu().addPopupMenuListener(new PopupMenuListener() {
        public void popupMenuWillBecomeVisible(PopupMenuEvent e) { SwingUtilities.invokeLater(() -> { Component six = menu.getMenuComponent(5); at("six", six, new Rectangle(six.getSize())); }); }
        public void popupMenuWillBecomeInvisible(PopupMenuEvent e) {}
        public void popupMenuCanceled(PopupMenuEvent e) {}
      });
      JMenuBar bar = new JMenuBar(); bar.add(menu); f.setJMenuBar(bar);
      JPanel p = new JPanel(null); p.setPreferredSize(new Dimension(240, 120));
      String[] names = new String[12]; for (int i = 0; i < 12; i++) names[i] = "choice " + (i + 1);
      JComboBox<String> combo = new JComboBox<>(names); combo.setMaximumRowCount(12); combo.setBounds(10, 80, 150, 26);
      combo.addActionListener(e -> System.out.println("combo " + combo.getSelectedItem()));
      combo.addPopupMenuListener(new PopupMenuListener() {
        public void popupMenuWillBecomeVisible(PopupMenuEvent e) { SwingUtilities.invokeLater(() -> { JList<?> l = ((javax.swing.plaf.basic.ComboPopup) combo.getUI().getAccessibleChild(combo, 0)).getList(); at("ten", l, l.getCellBounds(9, 9)); }); }
        public void popupMenuWillBecomeInvisible(PopupMenuEvent e) {}
        public void popupMenuCanceled(PopupMenuEvent e) {}
      });
      JLabel hand = new JLabel("hand"); hand.setBounds(10, 10, 100, 30); hand.setCursor(Cursor.getPredefinedCursor(Cursor.HAND_CURSOR));
      JButton tool = new JButton("Tools"); tool.setBounds(120, 10, 100, 30);
      tool.addActionListener(e -> { JDialog d = new JDialog(f, "Tool window"); d.setSize(180, 90); d.setLocationRelativeTo(f); d.setVisible(true); System.out.println("tool window"); });
      p.add(hand); p.add(tool); p.add(combo);
      f.setContentPane(p);
      f.addWindowListener(new WindowAdapter() {
        @Override public void windowOpened(WindowEvent e) { new javax.swing.Timer(2000, t -> { at("menu", menu, new Rectangle(menu.getSize())); at("combo", combo, new Rectangle(combo.getSize())); at("hand", hand, new Rectangle(hand.getSize())); at("tool", tool, new Rectangle(tool.getSize())); at("inside", p, new Rectangle(0, 0, 0, 0)); ((javax.swing.Timer) t.getSource()).stop(); }).start(); }
      });
      f.pack();
      f.setVisible(true);
    });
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

// A program to debug, and a debugger that works as BlueJ's does. What it prints is what it prints with Temurin 25 on Linux.
const TARGET = `public class Target {
  int count;
  int add(int n) { count += n; return count; }
  String describe() { return "count " + count; }
  public static void main(String[] args) {
    Target t = new Target();
    int total = 0;
    for (int i = 1; i <= 3; i++) {
      total += t.add(i);
    }
    System.out.println("total " + total);
  }
}
`;
const DEBUGGER = `import com.sun.jdi.*;
import com.sun.jdi.connect.*;
import com.sun.jdi.event.*;
import com.sun.jdi.request.*;
import java.util.*;

// As BlueJ debugs: it listens on a local socket, starts the program with JDWP, which connects to it, and drives it through JDI.
public class Debugger {
  static String where(Location l) { return l.declaringType().name() + "." + l.method().name() + ":" + l.lineNumber(); }
  static String locals(StackFrame f) throws Exception {
    StringBuilder b = new StringBuilder();
    for (LocalVariable v : f.visibleVariables()) { Value x = f.getValue(v); b.append(" ").append(v.name()).append("=").append(x instanceof StringReference || !(x instanceof ObjectReference o) ? x : "a " + o.referenceType().name()); }
    return b.toString();
  }
  public static void main(String[] args) throws Exception {
    ListeningConnector c = Bootstrap.virtualMachineManager().listeningConnectors().stream().filter(x -> x.transport().name().equals("dt_socket")).findFirst().orElseThrow();
    Map<String, Connector.Argument> a = c.defaultArguments();
    a.get("localAddress").setValue("127.0.0.1");
    String address = c.startListening(a);
    Process p = new ProcessBuilder("java", "-agentlib:jdwp=transport=dt_socket,address=" + address, "-cp", args[0], "Target").redirectErrorStream(true).start();
    VirtualMachine vm = c.accept(a);
    c.stopListening(a);
    System.out.println("attached");
    EventRequestManager m = vm.eventRequestManager();
    ClassPrepareRequest prepare = m.createClassPrepareRequest();
    prepare.addClassFilter("Target");
    prepare.enable();
    // The program waits to start until the first event set, VMStartEvent's, is resumed.
    int stops = 0;
    for (boolean on = true; on; ) {
      EventSet set = vm.eventQueue().remove();
      for (Event e : set) {
        if (e instanceof ClassPrepareEvent cp) {
          Location l = cp.referenceType().locationsOfLine(9).get(0);
          m.createBreakpointRequest(l).enable();
          System.out.println("breakpoint set at " + where(l));
        } else if (e instanceof BreakpointEvent bp) {
          ThreadReference t = bp.thread();
          StackFrame f = t.frame(0);
          System.out.println("stopped at " + where(bp.location()) + " in " + t.name() + ", frames " + t.frameCount() + "," + locals(f));
          if (++stops == 2) {
            ObjectReference target = (ObjectReference) f.getValue(f.visibleVariableByName("t"));
            Method d = target.referenceType().methodsByName("describe").get(0);
            System.out.println("invoked describe: " + target.invokeMethod(t, d, List.of(), ObjectReference.INVOKE_SINGLE_THREADED));
            m.deleteEventRequests(m.breakpointRequests());
            StepRequest s = m.createStepRequest(t, StepRequest.STEP_LINE, StepRequest.STEP_INTO);
            s.addCountFilter(1);
            s.enable();
          }
        } else if (e instanceof StepEvent st) {
          StackFrame f = st.thread().frame(0);
          System.out.println("stepped to " + where(st.location()) + ", frames " + st.thread().frameCount() + "," + locals(f));
          m.deleteEventRequest(st.request());
          if (st.location().method().name().equals("add")) {
            StepRequest s = m.createStepRequest(st.thread(), StepRequest.STEP_LINE, StepRequest.STEP_OUT);
            s.addCountFilter(1);
            s.enable();
          }
        } else if (e instanceof VMDeathEvent || e instanceof VMDisconnectEvent) {
          on = false;
        }
      }
      if (on) set.resume();
    }
    System.out.print("its output: " + new String(p.getInputStream().readAllBytes()));
    System.out.println("its exit " + p.waitFor());
  }
}
`;
const DEBUGGED = `attached
breakpoint set at Target.main:9
stopped at Target.main:9 in main, frames 1, args=a java.lang.String[] t=a Target total=0 i=1
stopped at Target.main:9 in main, frames 1, args=a java.lang.String[] t=a Target total=1 i=2
invoked describe: "count 1"
stepped to Target.add:3, frames 2, n=2
stepped to Target.main:9, frames 1, args=a java.lang.String[] t=a Target total=1 i=2
its output: total 10
its exit 0
`;

// JNI libraries of one's own, in C and C++, built in URE.
const JNI = {
  'Native.java': `public class Native {
  static native String greet(String who, int times);
  static native long sum(int[] numbers);
  static native int parse(String number);
  public static void main(String[] args) {
    System.loadLibrary("greet"); System.loadLibrary("parse");
    System.out.println(greet("URE", 2) + ", sum " + sum(new int[] {1, 2, 3, 40}) + ", parse " + parse("123"));
    try { parse("x"); } catch (IllegalArgumentException e) { System.out.println("thrown: " + e.getMessage()); }
  }
}
`,
  'greet.c': `#include <stdio.h>
#include <stdlib.h>
#include "Native.h"
JNIEXPORT jstring JNICALL Java_Native_greet(JNIEnv *env, jclass c, jstring who, jint times) {
  const char *w = (*env)->GetStringUTFChars(env, who, NULL);
  char *b = malloc(64);
  snprintf(b, 64, "hello %s x%d", w, (int)times);
  (*env)->ReleaseStringUTFChars(env, who, w);
  jstring s = (*env)->NewStringUTF(env, b);
  free(b);
  return s;
}
JNIEXPORT jlong JNICALL Java_Native_sum(JNIEnv *env, jclass c, jintArray numbers) {
  jsize n = (*env)->GetArrayLength(env, numbers); jint *p = (*env)->GetIntArrayElements(env, numbers, NULL); jlong s = 0;
  for (jsize i = 0; i < n; i++) s += p[i];
  (*env)->ReleaseIntArrayElements(env, numbers, p, JNI_ABORT);
  return s;
}
`,
  'parse.cc': `#include <stdexcept>
#include <string>
#include "Native.h"
static int parse(const std::string &s) { size_t end; int v = std::stoi(s, &end); if (end != s.size()) throw std::invalid_argument("trailing"); return v; }
extern "C" JNIEXPORT jint JNICALL Java_Native_parse(JNIEnv *env, jclass, jstring text) {
  const char *t = env->GetStringUTFChars(text, nullptr); std::string s(t); env->ReleaseStringUTFChars(text, t);
  try { return parse(s); }
  catch (const std::exception &e) { env->ThrowNew(env->FindClass("java/lang/IllegalArgumentException"), (std::string("not a number: ") + s).c_str()); return 0; }
}
`,
  'jni.sh': `set -e
J=/usr/lib/jvm/java-25-openjdk
javac -h . Native.java
cc -shared -fPIC -I$J/include -I$J/include/linux greet.c -o libgreet.so
c++ -shared -fPIC -I$J/include -I$J/include/linux parse.cc -o libparse.so
java --enable-native-access=ALL-UNNAMED -Djava.library.path=. Native
`,
};

const have = fs.existsSync(path.join(ROOT, 'dist/java.urepkg'));
for (const build of Object.keys(BUILDS)) describe(`Java, ${build}`, { timeout: 900000, skip: have ? false : 'dist/java.urepkg was not built' }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p);
  // Long output wraps on the screen, so it goes through files.
  const run = async (c, ms = 300000) => { fs.writeFileSync(user('run.sh'), `${c}\n`); const code = await sh(b.page, 'sh run.sh > out 2> err; echo $?; sync', ms); return { code: +code, out: fs.readFileSync(user('out'), 'utf8'), err: fs.readFileSync(user('err'), 'utf8') }; };
  before(async () => {
    folder = tempFolder(); b = await boot({ build, folder, packages: true, viewport: { width: 1200, height: 800 } }); await terminal(b.page);
    fs.copyFileSync(path.join(ROOT, 'dist/java.urepkg'), user('java.urepkg'));
    assert.match(await sh(b.page, 'pkg install java.urepkg', 300000), /^Installed java /m);
    for (const [n, t] of Object.entries({ 'Basics.java': BASICS, 'Spawn.java': SPAWN, 'Wait.java': WAIT, 'Deeper.java': DEEPER, 'Busy.java': BUSY, 'Clocks.java': CLOCKS, 'Pictures.java': PICTURES, 'Shown.java': SHOWN, 'Input.java': INPUT, 'Windows.java': WINDOWS, 'Popups.java': POPUPS, 'Choosing.java': FILES, 'Features.java': FEATURES, 'Zone.java': ZONE, 'Old.java': OLD, 'Udp.java': UDP, 'Shaping.java': SHAPING, 'Target.java': TARGET, 'Debugger.java': DEBUGGER, ...JNI })) fs.writeFileSync(user(n), t);
    for (const [n, t] of Object.entries(PROJECT)) { fs.mkdirSync(path.dirname(user('p', n)), { recursive: true }); fs.writeFileSync(user('p', n), t); }
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('java -version', async () => {
    const r = await run('java -version');
    assert.equal(r.code, 0); assert.equal(r.out, '');
    assert.match(r.err, /^openjdk version "25\.0\.5\.1" \d{4}-\d\d-\d\d\nOpenJDK Runtime Environment \(build 25\.0\.5\.1\+2-ure\)\nOpenJDK Zero VM \(build 25\.0\.5\.1\+2-ure, interpreted mode, static, sharing\)\n$/);
  });
  test('compiled methods do what interpreted ones do, whenever they are compiled', async () => {
    const want = fs.readFileSync(path.join(ROOT, 'tests/fixtures/java/Hot.txt'), 'utf8');
    fs.copyFileSync(path.join(ROOT, 'tests/fixtures/java/Hot.java'), user('Hot.java'));
    assert.equal((await run('javac -d hot Hot.java')).code, 0);
    for (const o of ['', '-XX:WasmJitThreshold=1', '-XX:-UseWasmJit']) { const t = Date.now(); assert.deepEqual(await run(`java ${o} -cp hot Hot`), { code: 0, out: want, err: '' }, o); console.log(`Hot ${o}: ${Date.now() - t} ms`); }
    const { out } = await run('java -XX:+TraceWasmJit -cp hot Hot');
    assert.match(out, /^compiled .* Hot\.numbers/m); assert.doesNotMatch(out, /^not compiled .* Hot\./m);
  });
  test('recursion without end is an exception, however large the stack that was asked for', async () => {
    fs.writeFileSync(user('Endless.java'), 'public class Endless { static int n; static void go() { n++; go(); }\n  static void main(String[] a) throws Exception { Runnable r = () -> { for (int i = 0; i < 3; i++) { n = 0; try { go(); } catch (StackOverflowError e) { IO.println(n > 1500); } } }; r.run(); var t = new Thread(null, r, "deep", 64 << 20); t.start(); t.join(); } }\n');
    for (const o of ['', '-XX:-UseWasmJit', '-Xss8m']) assert.deepEqual(await run(`java ${o} Endless.java`), { code: 0, out: 'true\n'.repeat(6), err: '' }, o);
  });
  test('what programs made before Java 9 expect: -Xnoagent, and the platform\'s classes as Java 6 class files in lib/rt.jar', async () => {
    assert.deepEqual(await run('java -Xnoagent Old.java'), { code: 0, out: 'java/lang/Object 50\njava/util/List 50\njavax/swing/JFrame 50\njava/lang/AbstractStringBuilder 50\njdk/internal/misc/Unsafe none\njava/util/ArrayList$Itr 50\n',
      err: 'OpenJDK Zero VM warning: Option -Xnoagent was deprecated in JDK 22 and will likely be removed in a future release.\n' });
  });
  test('selectors tell when a connection is made or refused, and when it can be written', async () => {
    fs.writeFileSync(user('Ref.java'), SELECTING);
    assert.equal(await sh(b.page, 'java Ref.java', 60000), 'pending\nselected 1 connect\nconnected\nselected 1 write\npending\nselected 1 connect\nConnection refused (connect failed)\nHttpClient: ConnectException');
  });
  test('Java starts from its archive of loaded classes, also for the compiler and windows', async () => {
    fs.writeFileSync(user('Little.java'), 'public class Little { public static void main(String[] a) throws Exception { System.out.println("little"); for (String s : a) Class.forName(s); } }');
    fs.writeFileSync(user('little.sh'), 'java -Xshare:on -version 2>&1 | head -1; javac -J-Xshare:on Little.java && java -Xshare:on -Xlog:class+load:file=loaded Little javax.swing.JTable com.sun.tools.javac.comp.Attr; echo "$? $(grep -c "shared objects file" loaded) $(grep -c "source:" loaded)"');
    const said = await sh(b.page, 'sh little.sh', 120000), [, shared, all] = said.match(/^openjdk version "25\.0\.5\.1" 2026-11-17\nlittle\n0 (\d+) (\d+)$/) ?? assert.fail(said);
    assert.ok(all > 400 && shared / all > 0.95, `${shared} of ${all} classes came from the archive`);
  });
  test('datagrams between programs: DatagramSocket with and without a time limit, a port that is taken, and DatagramChannel', async () => {
    assert.deepEqual(await run('java Udp.java'), { code: 0, out: 'nothing yet\nping from 127.0.0.1 and its port\npong\ntaken\nby channel\n', err: '' });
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
  test('a jar opens in a terminal when it is double-clicked, and a shortcut starts one without', async () => {
    const { page } = b, terminals = page.locator('.window[data-app=terminal]'), before = await terminals.count(); fs.mkdirSync(user('Desktop'), { recursive: true });
    fs.writeFileSync(user('p/Hi.java'), 'public class Hi { public static void main(String[] a) throws Exception { String t = "hi from " + System.getProperty("user.dir") + " " + a.length; System.out.println(t); java.nio.file.Files.writeString(java.nio.file.Path.of("/home/user/p/hi" + a.length), t); } }');
    assert.deepEqual(await run('cd p && mkdir hi && javac -d hi Hi.java && jar --create --file ../Desktop/hi.jar --main-class Hi -C hi .'), { code: 0, out: '', err: '' });
    await icon(page, 'hi.jar').waitFor(); await icon(page, 'hi.jar').dblclick(); await until(async () => await terminals.count() === before + 1 && (await screen(page)).includes('hi from /home/user/Desktop 0'), () => screen(page), 60000);
    assert.equal(await page.locator('dialog').count(), 0); await win(page, 'terminal').locator('.close').click(); await until(async () => await terminals.count() === before, 'the terminal to close');
    fs.writeFileSync(user('Desktop/hi.desktop'), '[Desktop Entry]\nType=Application\nName=Hi there\nExec=cd ~/p && java -jar ~/Desktop/hi.jar one\nTerminal=false\n');
    await icon(page, 'hi.desktop').waitFor(); await icon(page, 'hi.desktop').dblclick(); await until(() => fs.existsSync(user('p/hi1')) && fs.readFileSync(user('p/hi1'), 'utf8') === 'hi from /home/user/p 1', 'the shortcut to run', 60000); assert.equal(await terminals.count(), before); await win(page, 'terminal').locator('.term-screen').click();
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
  test('each thread has a clock of its computing', async () => {
    assert.deepEqual(await run('java Clocks.java'), { code: 0, out: 'supported: true true\nbusy: true, idle: true, waiting: true, user: true\nended: -1\n', err: '' });
  });
  test('no tray, no Desktop, no Taskbar and no splash screen: the checks say so, and asking anyway is refused', async () => {
    assert.deepEqual(await run('java Features.java'), { code: 0, out: 'tray false, desktop false, taskbar false, splash screen null\ngetSystemTray UnsupportedOperationException, getDesktop UnsupportedOperationException, getTaskbar UnsupportedOperationException\n', err: '' });
  });
  test('text is shaped by HarfBuzz, as Font.layoutGlyphVector asks', async () => {
    assert.deepEqual(await run('java Shaping.java'), { code: 0, out: 'latin 12 glyphs, as wide as unshaped true\narabic contextual forms true\n', err: '' });
  });
  test('the time zone is the browser\'s', async () => {
    const [ahead, name] = await b.page.evaluate(() => [-new Date().getTimezoneOffset(), Intl.DateTimeFormat().resolvedOptions().timeZone]), hm = `${ahead < 0 ? '-' : '+'}${String(Math.trunc(Math.abs(ahead) / 60)).padStart(2, '0')}:${String(Math.abs(ahead) % 60).padStart(2, '0')}`;
    assert.deepEqual(await run('java Zone.java'), { code: 0, out: `${name} ${ahead ? hm : 'Z'}\n`, err: '' });
  });
  test('JNI libraries of one\'s own: built with cc and c++ in URE, loaded by System.loadLibrary', async () => {
    assert.deepEqual(await run('sh jni.sh'), { code: 0, out: 'hello URE x2, sum 46, parse 123\nthrown: not a number: x\n', err: '' });
  });
  test('pictures: Java 2D, fonts and image files', async () => {
    assert.deepEqual(await run('java Pictures.java'), { code: 0, out: 'shapes cc6e0d55\ntext drawn true, as wide as true, sansserif is true\npng the same true, jpeg true, formats true\n', err: '' });
  });
  test('a Swing window is a URE window: it shows what Swing drew, and closing it ends the program', async () => {
    const { page } = b;
    await page.keyboard.type('clear; java Shown.java > shown.txt 2>&1; echo "[$?]"\n');
    const w = win(page, 'program'); await w.waitFor({ timeout: 300000 }); const c = w.locator('canvas');
    await until(async () => (await c.getAttribute('width')) === '320' && (await c.getAttribute('height')) === '200', async () => [await c.getAttribute('width'), await c.getAttribute('height')], 120000);
    const px = (x, y) => c.evaluate((c, [x, y]) => [...c.getContext('2d').getImageData(x, y, 1, 1).data].join(), [x, y]);
    await until(async () => (await px(50, 40)) === '204,51,51,255', () => px(50, 40), 120000);
    assert.equal(await px(5, 5), '51,102,204,255'); assert.equal(await px(200, 150), '51,102,204,255'); assert.match(await w.textContent(), /Java window/);
    await w.locator('.close').click(); await w.waitFor({ state: 'detached', timeout: 60000 });
    await until(async () => /^\[0\]$/m.test(await screen(page)), () => screen(page), 120000);
    // The folder on disk gets the file a little after the program ends.
    const shown = () => fs.existsSync(user('shown.txt')) ? fs.readFileSync(user('shown.txt'), 'utf8') : '';
    await until(() => shown().endsWith('closed\n'), shown, 30000);
    assert.equal(shown(), 'painted 320x200\nclosing\nclosed\n');
  });
  // The program's output goes to a file, which the steps wait on.
  const said = () => fs.existsSync(user('said.txt')) ? fs.readFileSync(user('said.txt'), 'utf8') : '';
  const named = t => b.page.locator('.window[data-app=program]', { hasText: t });
  const px = (w, x, y) => w.locator('canvas').evaluate((c, [x, y]) => [...c.getContext('2d').getImageData(x, y, 1, 1).data].join(), [x, y]);
  const drag = async (x1, y1, x2, y2) => { const m = b.page.mouse; await m.move(x1, y1); await m.down(); await m.move((x1 + x2) / 2, (y1 + y2) / 2); await m.move(x2, y2); await m.up(); };
  test('Swing gets the pointer, the keyboard and typed text: a text field, a button, a double click, the wheel, Ctrl+A', async () => {
    const { page } = b;
    fs.rmSync(user('said.txt'), { force: true });
    await page.keyboard.type('clear; java Input.java > said.txt 2>&1; echo "[$?]"\n');
    await until(() => /ready/.test(said()), said, 300000);
    const w = named('Input'), at = await w.locator('canvas').boundingBox();
    const step = async (act, want) => { await act(); await until(() => want.test(said()), said, 60000); };
    // A click gives the field the keyboard, once the program has handled it.
    await step(async () => { await page.mouse.click(at.x + 100, at.y + 24); await page.waitForTimeout(1500); await page.keyboard.type('héllo'); await page.keyboard.press('Enter'); }, /typed: héllo/);
    await step(() => page.mouse.click(at.x + 70, at.y + 65), /clicked/);
    await step(async () => { for (const pause of [200, 0]) { await page.mouse.click(at.x + 60, at.y + 140); await page.waitForTimeout(pause); } }, /clicks 2 at 50,50/);
    await step(async () => { await page.mouse.move(at.x + 100, at.y + 140); await page.mouse.wheel(0, 120); }, /wheel down/);
    await step(async () => { await page.mouse.click(at.x + 100, at.y + 24); await page.waitForTimeout(1500); await page.keyboard.press('Control+a'); await page.keyboard.type('x'); await page.keyboard.press('Enter'); }, /typed: x\n/);
    await step(() => w.locator('.close').click(), /closing/);
    await until(async () => /^\[0\]$/m.test(await screen(page)), () => screen(page), 120000);
    assert.equal(said(), 'ready\ntyped: héllo\nclicked\nclicks 2 at 50,50\nwheel down\ntyped: x\nclosing\n');
  });
  test('several Java windows: two frames, a Canvas drawn by a thread, a modal dialog, resizing', async () => {
    const { page } = b;
    fs.rmSync(user('said.txt'), { force: true });
    await page.keyboard.type('clear; java Windows.java > said.txt 2>&1; echo "[$?]"\n');
    await until(() => /drew/.test(said()), said, 300000);
    const first = named('First'), second = named('Second');
    await until(async () => (await px(second, 100, 50)) === '0,255,0,255', () => px(second, 100, 50), 30000);
    const at = await first.locator('canvas').boundingBox();
    await page.mouse.click(at.x + 60, at.y + 25); const q = named('Question'); await q.waitFor({ timeout: 60000 });
    await until(() => /asked/.test(said()), said, 30000);
    // The dialog is modal: its owner does not take this click.
    await page.mouse.click(at.x + 60, at.y + 25); await page.waitForTimeout(3000);
    const qa = await q.locator('canvas').boundingBox(); await page.mouse.click(qa.x + 60, qa.y + 25);
    await q.waitFor({ state: 'detached', timeout: 60000 }); await until(() => /answered/.test(said()), said, 30000);
    let box = await first.boundingBox(); await drag(box.x + 150, box.y + 15, 400, 200); box = await first.boundingBox();
    await drag(box.x + box.width - 6, box.y + box.height - 6, box.x + box.width + 44, box.y + box.height + 24);
    await until(() => /First 350x230/.test(said()), said, 60000);
    await until(async () => (await first.locator('canvas').getAttribute('width')) === '350', 'the picture to grow', 30000);
    await first.locator('.close').click(); await second.locator('.close').click();
    await until(async () => /^\[0\]$/m.test(await screen(page)), () => screen(page), 120000);
    assert.match(said(), /^drew\nasked\nanswered\n(First \d+x\d+\n)*First 350x230\n$/);
  });
  test('Swing places windows: menus and lists past the frame are popups, an owned window, a pointer shape, positions on the desktop', async () => {
    const { page } = b, m = page.mouse;
    fs.rmSync(user('said.txt'), { force: true });
    await page.keyboard.type('clear; java Popups.java > said.txt 2>&1; echo "[$?]"\n');
    await until(() => /^at inside/m.test(said()), said, 300000);
    const area = await page.locator('main.area').boundingBox(), f = named('Popups'), c = f.locator('canvas'), popup = page.locator('.popup');
    const where = name => { const r = [...said().matchAll(new RegExp(`^at ${name} (-?\\d+) (-?\\d+)$`, 'gm'))].at(-1); return r && [area.x + Number(r[1]), area.y + Number(r[2])]; };
    // Java's screen is URE's desktop: the frame's inside is where URE put it.
    const inside = await c.boundingBox(), [ix, iy] = where('inside'); assert.ok(ix >= inside.x && ix < inside.x + 5 && iy > inside.y && iy < inside.y + 40, JSON.stringify([ix, iy, inside]));
    // The menu reaches past the frame (above it, when the frame is low on the desktop, as Swing turns menus that do not fit
    // below), so it is a popup of the frame. Its items work, and the keyboard stays with the frame.
    await m.click(...where('menu')); await popup.first().waitFor({ timeout: 60000 }); await until(() => where('six'), said, 60000);
    assert.equal(await popup.locator('.titlebar').count(), 0); const p = await popup.first().boundingBox(); assert.ok(p.y < inside.y || p.y + p.height > inside.y + inside.height, 'past the frame ' + JSON.stringify([p, inside]));
    await until(async () => (await page.evaluate(() => document.activeElement?.getAttribute('aria-label'))) === 'Keyboard input for Popups', 'the frame keeps the keyboard');
    await m.click(...where('six')); await until(() => /^menu Item 6$/m.test(said()), said, 60000); await until(async () => await popup.count() === 0, 'the menu to close');
    await m.click(...where('combo')); await popup.first().waitFor({ timeout: 60000 }); await until(() => where('ten'), said, 60000);
    await m.click(...where('ten')); await until(() => /^combo choice 10$/m.test(said()), said, 60000); await until(async () => await popup.count() === 0, 'the list to close');
    // A press outside the program closes an open menu.
    await m.click(...where('menu')); await popup.first().waitFor({ timeout: 60000 }); await m.click(area.x + 60, area.y + area.height - 20); await until(async () => await popup.count() === 0, 'the menu to close', 60000);
    await m.move(...where('hand')); await until(async () => (await c.evaluate(e => getComputedStyle(e).cursor)) === 'pointer', 'the hand', 30000);
    // A window with an owner has no taskbar button and stays above its owner.
    await m.click(...where('tool')); const tool = named('Tool window'); await tool.waitFor({ timeout: 60000 }); await until(() => /^tool window$/m.test(said()), said, 30000);
    assert.equal(await page.locator('.taskbar .task').filter({ hasText: 'Tool window' }).count(), 0);
    await m.click(...where('hand')); const z = l => l.evaluate(e => Number(getComputedStyle(e).zIndex)); assert.ok(await z(tool) > await z(f));
    await tool.locator('.close').click(); await tool.waitFor({ state: 'detached', timeout: 60000 }); await f.locator('.close').click();
    await until(async () => /^\[0\]$/m.test(await screen(page)), () => screen(page), 120000);
  });
  test('AWT\'s FileDialog is the desktop\'s chooser, above its frame: loading, saving, cancelling', async () => {
    const { page } = b;
    fs.rmSync(user('said.txt'), { force: true }); fs.mkdirSync(user('pickawt'), { recursive: true }); fs.writeFileSync(user('pickawt/x.txt'), 'x');
    await page.keyboard.type('clear; java Choosing.java > said.txt 2>&1; echo "[$?]"\n');
    const chooser = async title => { const c = page.locator(`.window[data-app=files]:has-text("${title}")`); await c.locator('.item').first().waitFor({ timeout: 300000 }); return c; };
    let c = await chooser('Load one'); assert.equal(await page.locator('.taskbar .task').filter({ hasText: 'Load one' }).count(), 0, 'it belongs to the frame');
    await c.locator('.item[data-name="x.txt"]').dblclick(); await until(() => /^load \/home\/user\/pickawt\/ x\.txt$/m.test(said()), said, 60000);
    c = await chooser('Save one'); assert.equal(await c.locator('input.chosen-name').inputValue(), 'new.txt');
    await c.locator('button.choose').click(); await until(() => /^save \/home\/user\/pickawt\/ new\.txt$/m.test(said()), said, 60000);
    c = await chooser('Cancel me'); await c.locator('button.cancel').click(); await until(() => /^cancel null$/m.test(said()), said, 60000);
    await until(async () => /^\[0\]$/m.test(await screen(page)), () => screen(page), 120000);
  });
  test('a debugger as BlueJ\'s: JDI listens, the program connects with JDWP, stops at breakpoints, shows variables, calls a method and steps', async () => {
    const t = Date.now(), r = await run('javac -g -d target Target.java && java Debugger.java target', 600000);
    console.log(`debugging: ${Date.now() - t} ms`);
    assert.deepEqual(r, { code: 0, out: DEBUGGED, err: '' });
  });
  test('jdb stops at a breakpoint, shows the variables, calls a method, steps and goes on', async () => {
    const page = b.page, seen = (re, ms = 300000) => until(async () => re.test(await screen(page)), () => screen(page), ms);
    await run('javac -g -d target Target.java');
    await page.keyboard.type('clear; jdb -classpath target Target\n');
    await seen(/^Initializing jdb \.\.\.$/m);
    // What is typed shows on the screen too, after jdb's prompts: only what jdb says is looked for.
    for (const [command, shown] of [['stop at Target:9', /Deferring breakpoint Target:9\./], ['run', /Breakpoint hit: "thread=main", Target\.main\(\), line=9 bci=17/],
      ['locals', /^t = instance of Target\(id=\d+\)\ntotal = 0\ni = 1$/m], ['print t.describe()', /t\.describe\(\) = "count 0"/],
      ['step', /Step completed: "thread=main", Target\.add\(\), line=3 bci=0/], ['where', /\[1\] Target\.add \(Target\.java:3\)\n.*\[2\] Target\.main \(Target\.java:9\)/],
      ['clear Target:9', /Removed: breakpoint Target:9/], ['cont', /total 10\s+The application exited/]]) {
      await page.keyboard.type(`${command}\n`); await seen(shown);
    }
    // jdb would read a line typed before it ends.
    await seen(/The application exited\n~ \$ $/);
    await page.keyboard.type('echo "[$?]"\n');
    await seen(/^\[0\]$/m, 60000);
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
