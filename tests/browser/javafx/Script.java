// JavaScript and the DOM in a WebView, from Java and back: java Script.java
// What it prints is what it prints with JavaFX 27 on Linux (javafx.test.mjs).
import java.util.concurrent.CountDownLatch;
import javafx.application.Platform;
import javafx.concurrent.Worker;
import javafx.scene.Scene;
import javafx.scene.web.WebEngine;
import javafx.scene.web.WebView;
import javafx.stage.Stage;
import netscape.javascript.JSException;
import netscape.javascript.JSObject;
import org.w3c.dom.Document;
import org.w3c.dom.Element;

@SuppressWarnings("removal") // netscape.javascript, which is how Java and a WebView's scripts reach each other in JavaFX 27.
public class Script {
    // Called by the page's scripts.
    public static class Bridge {
        public void say(String s) { System.out.println("page says " + s); }
        public int twice(int n) { return 2 * n; }
    }

    static final String PAGE = """
        <!DOCTYPE html>
        <html><head><meta charset="utf-8"><title>Script test</title></head><body>
        <p id="p">from HTML</p>
        <button id="b" onclick="app.say('clicked ' + this.id)">press</button>
        <script>
        function add(a, b) { return a + b; }
        var kept = new Map();
        for (let i = 0; i < 10000; i++) kept.set('k' + i, { n: i, s: 'v' + i });
        </script>
        </body></html>
        """;

    public static void main(String[] args) throws Exception {
        Thread.setDefaultUncaughtExceptionHandler((t, e) -> { e.printStackTrace(); System.exit(1); });
        CountDownLatch started = new CountDownLatch(1), loaded = new CountDownLatch(1);
        Platform.startup(started::countDown);
        started.await();
        Bridge bridge = new Bridge();
        WebEngine[] engine = new WebEngine[1];
        Platform.runLater(() -> {
            WebView view = new WebView();
            Stage stage = new Stage();
            stage.setScene(new Scene(view, 320, 240));
            stage.show();
            WebEngine e = engine[0] = view.getEngine();
            e.setOnAlert(a -> System.out.println("alert " + a.getData()));
            e.getLoadWorker().stateProperty().addListener((o, was, state) -> {
                if (state == Worker.State.SUCCEEDED) loaded.countDown();
                if (state == Worker.State.FAILED) { System.out.println("failed"); System.exit(1); }
            });
            e.loadContent(PAGE);
        });
        loaded.await();
        CountDownLatch done = new CountDownLatch(1);
        Platform.runLater(() -> {
            WebEngine e = engine[0];
            // Values from JavaScript.
            // (WebEngine's title comes later than the load's end, as on Linux.)
            System.out.println("title " + e.executeScript("document.title"));
            System.out.println("number " + e.executeScript("6 * 7"));
            System.out.println("double " + e.executeScript("1 / 4"));
            System.out.println("string " + e.executeScript("'a' + 'b'.repeat(3)"));
            System.out.println("boolean " + e.executeScript("1 < 2"));
            System.out.println("undefined " + e.executeScript("undefined"));
            JSObject array = (JSObject) e.executeScript("[3, 1, 2].sort()");
            System.out.println("array " + array.getMember("length") + " " + array.getSlot(0) + array.getSlot(1) + array.getSlot(2));
            JSObject window = (JSObject) e.executeScript("window");
            System.out.println("call " + window.call("add", 40, 2));
            try {
                e.executeScript("nothing.here");
            } catch (JSException x) {
                System.out.println("exception " + x.getMessage());
            }
            // Java objects in JavaScript.
            window.setMember("app", bridge);
            System.out.println("twice " + e.executeScript("app.twice(21)"));
            e.executeScript("app.say('hello')");
            e.executeScript("document.getElementById('b').click()");
            e.executeScript("alert('from the page')");
            // The DOM from Java, and from JavaScript.
            Document d = e.getDocument();
            Element p = d.getElementById("p");
            p.setTextContent("from Java");
            Element q = d.createElement("p");
            q.setAttribute("id", "q");
            q.setTextContent("new");
            d.getElementsByTagName("body").item(0).appendChild(q);
            System.out.println("dom " + e.executeScript("document.getElementById('p').textContent + ', ' + document.getElementById('q').textContent + ', ' + document.querySelectorAll('p').length"));
            e.executeScript("document.getElementById('q').textContent = 'changed'");
            System.out.println("from js " + q.getTextContent());
            // Garbage, in turns of the event loop: 5,000 MB of it, more than WebAssembly's 4 GB can hold, so it has to be collected,
            // while the page keeps what it holds.
            e.executeScript("""
                var turns = 0;
                function churn() {
                    let junk = new Uint8Array(new ArrayBuffer(10 * 1024 * 1024));
                    for (let i = 0; i < junk.length; i += 4096) junk[i] = i & 255;
                    if (++turns < 500) setTimeout(churn, 0); else app.say('churned ' + turns);
                }
                churn();
                """);
            done.countDown();
        });
        done.await();
        CountDownLatch checked = new CountDownLatch(1);
        // Once the churning is over, what the page holds is still there.
        Platform.runLater(() -> new Thread(() -> {
            for (;;) {
                Object[] r = new Object[1];
                CountDownLatch l = new CountDownLatch(1);
                Platform.runLater(() -> { r[0] = engine[0].executeScript("turns"); l.countDown(); });
                try { l.await(); Thread.sleep(200); } catch (InterruptedException x) { return; }
                if (((Number) r[0]).intValue() >= 500) break;
            }
            Platform.runLater(() -> {
                System.out.println("kept " + engine[0].executeScript("let s = 0; for (const [k, v] of kept) if (k === 'k' + v.n && v.s === 'v' + v.n) s += v.n; s"));
                checked.countDown();
            });
        }).start());
        checked.await();
        Platform.exit();
    }
}
