// A web page in a WebView, as its snapshot gives it: java Web.java font.ttf picture.png out.png
// The page is written next to a copy of the font and the image, and loaded from there: CSS (a gradient, borders, rounded corners,
// a web font), an image and a script that writes into it. The same picture comes from JavaFX on Linux (reference.mjs) and in URE
// (javafx.test.mjs).
import java.awt.image.BufferedImage;
import java.io.File;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.concurrent.CountDownLatch;
import javafx.animation.PauseTransition;
import javafx.application.Platform;
import javafx.concurrent.Worker;
import javafx.scene.Scene;
import javafx.scene.image.PixelReader;
import javafx.scene.image.WritableImage;
import javafx.scene.web.WebView;
import javafx.stage.Stage;
import javafx.util.Duration;
import javax.imageio.ImageIO;

public class Web {
    static final String PAGE = """
        <!DOCTYPE html>
        <html><head><meta charset="utf-8"><title>Web test</title><style>
        @font-face { font-family: Test; src: url(font.ttf); }
        html, body { margin: 0; height: 100%; font: 14px Test; color: #1d2b3a; }
        body { background: linear-gradient(to bottom right, #f4f1e8, #c9d8e6); }
        h1 { margin: 0; padding: 12px 16px 4px; font-size: 24px; font-weight: normal; color: #d2452f; }
        .card { margin: 6px 16px; padding: 8px 10px; width: 150px; background: #fdfdfd; border: 2px solid #2f7d4f; border-radius: 10px; }
        img { position: absolute; left: 210px; top: 60px; width: 96px; height: 64px; }
        ul { margin: 4px 0 0 34px; padding: 0; }
        #js { position: absolute; left: 16px; top: 200px; padding: 3px 8px; background: #335; color: white; border-radius: 6px; }
        </style></head><body>
        <h1>Ångström 42</h1>
        <div class="card">A card with <b>bold</b> and <i>slanted</i> text that wraps.</div>
        <ul><li>one</li><li>two</li></ul>
        <img src="picture.png">
        <div id="js">not yet</div>
        <script>document.getElementById('js').textContent = 'script ' + (6 * 7) + ' ' + [3, 1, 2].sort().join('');</script>
        </body></html>
        """;

    public static void main(String[] args) throws Exception {
        // A failure on JavaFX's thread ends the program rather than leaving it waiting.
        Thread.setDefaultUncaughtExceptionHandler((t, e) -> { e.printStackTrace(); System.exit(1); });
        Path dir = Files.createTempDirectory("web");
        Files.copy(Path.of(args[0]), dir.resolve("font.ttf"), StandardCopyOption.REPLACE_EXISTING);
        Files.copy(Path.of(args[1]), dir.resolve("picture.png"), StandardCopyOption.REPLACE_EXISTING);
        Files.writeString(dir.resolve("page.html"), PAGE);
        CountDownLatch started = new CountDownLatch(1), done = new CountDownLatch(1);
        Platform.startup(started::countDown);
        started.await();
        WritableImage[] shot = new WritableImage[1];
        String[] title = new String[2];
        Platform.runLater(() -> {
            WebView view = new WebView();
            Stage stage = new Stage();
            stage.setScene(new Scene(view, 320, 240));
            stage.show();
            view.getEngine().getLoadWorker().stateProperty().addListener((o, was, state) -> {
                if (state == Worker.State.FAILED) { System.out.println("failed: " + view.getEngine().getLoadWorker().getException()); System.exit(1); }
                if (state != Worker.State.SUCCEEDED) return;
                title[0] = view.getEngine().getTitle();
                title[1] = (String) view.getEngine().executeScript("document.getElementById('js').textContent");
                // Long enough for the image and the font, which load after the page, to be drawn.
                PauseTransition wait = new PauseTransition(Duration.seconds(2));
                wait.setOnFinished(e -> { shot[0] = view.snapshot(null, null); done.countDown(); });
                wait.play();
            });
            view.getEngine().load(dir.resolve("page.html").toUri().toString());
        });
        done.await();
        PixelReader r = shot[0].getPixelReader();
        int w = (int) shot[0].getWidth(), h = (int) shot[0].getHeight();
        BufferedImage out = new BufferedImage(w, h, BufferedImage.TYPE_INT_ARGB);
        for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) out.setRGB(x, y, r.getArgb(x, y));
        ImageIO.write(out, "png", new File(args[2]));
        System.out.println(title[0] + "\n" + title[1] + "\nweb " + w + "x" + h);
        Platform.exit();
    }
}
