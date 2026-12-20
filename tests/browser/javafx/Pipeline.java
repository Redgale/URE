// Which of Prism's pipelines JavaFX draws with: ES2Pipeline (OpenGL ES over WebGL2, ADR 0025) or SWPipeline (software).
//   java --module-path ... --add-modules javafx.graphics --add-exports javafx.graphics/com.sun.prism=ALL-UNNAMED Pipeline.java
import java.util.concurrent.CountDownLatch;
import javafx.application.Platform;

public class Pipeline {
    public static void main(String[] args) throws Exception {
        CountDownLatch started = new CountDownLatch(1);
        Platform.startup(started::countDown);
        started.await();
        System.out.println(com.sun.prism.GraphicsPipeline.getPipeline().getClass().getSimpleName());
        Platform.exit();
    }
}
