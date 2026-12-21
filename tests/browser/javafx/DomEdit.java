// A WebView as BlueJ's editor uses one for a class's documentation: JavaFX on the class path, a page like javadoc's, and links
// added to it from Java when its document arrives. Run with -Xcheck:jni, which stops at any JNI call whose arguments are wrong.
import javafx.application.Application;
import javafx.application.Platform;
import javafx.concurrent.Worker;
import javafx.scene.Scene;
import javafx.scene.web.WebView;
import javafx.stage.Stage;
import java.nio.file.Files;
import java.nio.file.Path;
import org.w3c.dom.Element;
import org.w3c.dom.Node;
import org.w3c.dom.NodeList;
import org.w3c.dom.events.EventTarget;

public class DomEdit extends Application {
    static final String PAGE = """
        <!DOCTYPE html><html><head><meta charset="utf-8"><title>Counter</title>
        <link rel="stylesheet" href="style.css"><script src="script.js"></script></head><body>
        <section class="description" id="class-description"><h1>Class Counter</h1></section>
        <section class="detail" id="&lt;init&gt;()"><h3>Counter</h3><div>A constructor.</div></section>
        <section class="detail" id="add(int)"><h3>add</h3><div>A method.</div></section>
        <section class="detail" id="field"><h3>count</h3></section>
        </body></html>
        """;

    public static void main(String[] args) {
        Thread.setDefaultUncaughtExceptionHandler((t, e) -> { e.printStackTrace(); System.exit(1); });
        launch(args);
    }

    @Override
    public void start(Stage stage) throws Exception {
        Path dir = Files.createTempDirectory("domedit");
        Files.writeString(dir.resolve("Counter.html"), PAGE);
        Files.writeString(dir.resolve("style.css"), "h3 { color: #336; }");
        Files.writeString(dir.resolve("script.js"), "var loaded = 'script';");
        WebView view = new WebView();
        stage.setScene(new Scene(view, 400, 300));
        stage.show();
        view.getEngine().documentProperty().addListener((o, old, doc) -> {
            if (doc == null) return;
            // As BlueJ's FlowEditor does: a link after the heading of each section that is a method or constructor.
            NodeList sections = doc.getElementsByTagName("section");
            int links = 0;
            for (int i = 0; i < sections.getLength(); i++) {
                Node section = sections.item(i), id = section.getAttributes().getNamedItem("id");
                if (id == null || !id.getNodeValue().endsWith(")")) continue;
                Node h = section.getFirstChild();
                while (h != null && !"h3".equals(h.getLocalName())) h = h.getNextSibling();
                if (h == null) continue;
                Element link = doc.createElement("a");
                link.insertBefore(doc.createTextNode("[source]"), null);
                h.insertBefore(link, null);
                ((EventTarget) link).addEventListener("click", e -> System.out.println("clicked " + id.getNodeValue()), false);
                links++;
            }
            System.out.println("document with " + sections.getLength() + " sections, " + links + " links added");
        });
        view.getEngine().getLoadWorker().stateProperty().addListener((o, old, state) -> {
            if (state != Worker.State.SUCCEEDED) return;
            System.out.println(view.getEngine().executeScript("loaded + ' ' + [...document.querySelectorAll('h3')].map(h => h.textContent).join(', ')"));
            view.getEngine().executeScript("document.querySelectorAll('h3 a')[1].click()");
            Platform.exit();
        });
        view.getEngine().load(dir.resolve("Counter.html").toUri().toString());
    }
}
