import java.io.*;
import java.math.*;
import java.net.URI;
import java.net.http.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.security.MessageDigest;
import java.text.*;
import java.time.*;
import java.time.format.DateTimeFormatter;
import java.util.*;
import java.util.concurrent.*;
import java.util.function.*;
import java.util.regex.*;
import java.util.stream.*;
import java.util.zip.*;

/** Uses what programs often use, so that those classes are in the archive that Java starts from. */
public class Common {
    enum Colour { RED, GREEN }
    record Point(int x, int y) { }
    sealed interface Shape permits Circle, Square { }
    record Circle(double r) implements Shape { }
    record Square(double a) implements Shape { }
    static double area(Shape s) { return switch (s) { case Circle(double r) -> Math.PI * r * r; case Square q -> q.a() * q.a(); }; }

    public static void main(String[] args) throws Exception {
        System.out.println(Stream.of("b", "a", "c").sorted(Comparator.reverseOrder()).collect(Collectors.joining(",")) + IntStream.range(0, 9).boxed().collect(Collectors.groupingBy(i -> i % 3, TreeMap::new, Collectors.counting())));
        System.out.printf("%5.2f %s %x %,d%n", 1.5, Colour.RED, 255, 1234567);
        System.out.println(String.format("%s", new Point(1, 2)) + area(new Circle(1)) + area(new Square(2)) + new EnumMap<>(Map.of(Colour.GREEN, 1)));
        System.out.println(Pattern.compile("(\\w+)@(\\w+)").matcher("some@where").replaceAll("$2") + Arrays.toString("a, b".split(",\\s*")) + new StringBuilder("abc").reverse());
        System.out.println(new BigDecimal("1.10").add(BigDecimal.ONE).setScale(1, RoundingMode.HALF_UP) + " " + BigInteger.TWO.pow(100) + new DecimalFormat("#,##0.00").format(1234.5) + new SimpleDateFormat("yyyy-MM-dd").format(new Date(0)));
        System.out.println(LocalDate.of(2026, 1, 31).plusMonths(1).format(DateTimeFormatter.ISO_DATE) + ZonedDateTime.now().format(DateTimeFormatter.RFC_1123_DATE_TIME) + Duration.ofMinutes(61));
        Map<String, List<Integer>> map = new HashMap<>(); map.computeIfAbsent("k", k -> new ArrayList<>()).add(1); map.merge("k", List.of(2), (a, b) -> b);
        Deque<Integer> deque = new ArrayDeque<>(List.of(1, 2)); PriorityQueue<Integer> queue = new PriorityQueue<>(deque); new LinkedList<>(queue).iterator().next(); new TreeSet<>(queue).first(); new LinkedHashMap<>(map).entrySet().forEach(System.out::println);
        Supplier<Optional<String>> some = () -> Optional.of("x"); System.out.println(some.get().map(String::toUpperCase).orElse("") + UUID.nameUUIDFromBytes(new byte[1]) + new Random(1).nextInt(9) + new Scanner("12 ab").nextInt());
        try (ExecutorService pool = Executors.newFixedThreadPool(2)) { System.out.println(pool.submit(() -> 5).get() + CompletableFuture.supplyAsync(() -> 6, pool).thenApply(i -> i + 1).join()); }
        try (var pool = Executors.newVirtualThreadPerTaskExecutor()) { pool.submit(() -> 1).get(); } catch (UnsupportedOperationException e) { System.out.println("no virtual threads"); }
        Path dir = Files.createTempDirectory("training"), file = dir.resolve("a.txt"); Files.writeString(file, "one\ntwo\n"); try (Stream<String> lines = Files.lines(file)) { System.out.println(lines.count()); }
        try (BufferedReader r = new BufferedReader(new FileReader(file.toFile())); PrintWriter w = new PrintWriter(new FileWriter(dir.resolve("b.txt").toFile()))) { w.println(r.readLine()); }
        try (ZipOutputStream z = new ZipOutputStream(Files.newOutputStream(dir.resolve("a.zip")))) { z.putNextEntry(new ZipEntry("a")); z.write(1); } try (ZipFile z = new ZipFile(dir.resolve("a.zip").toFile())) { System.out.println(z.size()); }
        try (ObjectOutputStream o = new ObjectOutputStream(new ByteArrayOutputStream())) { o.writeObject(new ArrayList<>(List.of("x"))); }
        try (Stream<Path> all = Files.walk(dir)) { all.sorted(Comparator.reverseOrder()).forEach(p -> p.toFile().delete()); }
        Properties p = new Properties(); p.load(new StringReader("a=b")); System.out.println(Base64.getEncoder().encodeToString("x".getBytes(StandardCharsets.UTF_8)) + HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest()) + p);
        var xml = javax.xml.parsers.DocumentBuilderFactory.newInstance().newDocumentBuilder().parse(new ByteArrayInputStream("<a><b c='d'/></a>".getBytes())); javax.xml.parsers.SAXParserFactory.newInstance().newSAXParser(); System.out.println(xml.getDocumentElement().getTagName());
        java.util.logging.Logger.getLogger("training").info("logged");
        System.out.println(Common.class.getDeclaredMethod("area", Shape.class).invoke(null, new Square(3)) + java.lang.reflect.Proxy.newProxyInstance(Common.class.getClassLoader(), new Class<?>[] { Runnable.class }, (o, m, a) -> "proxy").toString());
        // Nobody listens there: the classes for TLS and HTTP are what counts.
        javax.net.ssl.SSLContext.getDefault().createSSLEngine().getSupportedProtocols();
        try (HttpClient h = HttpClient.newHttpClient()) { h.send(HttpRequest.newBuilder(URI.create("https://127.0.0.1:9/")).build(), HttpResponse.BodyHandlers.ofString()); } catch (IOException e) { System.out.println("nobody"); }
        try { URI.create("https://127.0.0.1:9/").toURL().openStream(); } catch (IOException e) { System.out.println("nobody"); }
        try { throw new IllegalStateException("shown"); } catch (IllegalStateException e) { e.printStackTrace(); }
    }
}
