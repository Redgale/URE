// A scene of shapes, text, an image, CSS and an effect, as Node.snapshot gives it: java Picture.java font.ttf picture.png out.png
// The same picture comes from JavaFX on Linux (reference.mjs) and in URE (javafx.test.mjs).
import java.awt.image.BufferedImage;
import java.io.File;
import java.io.FileInputStream;
import java.util.concurrent.CountDownLatch;
import javafx.application.Platform;
import javafx.scene.Group;
import javafx.scene.Scene;
import javafx.scene.SnapshotParameters;
import javafx.scene.control.Label;
import javafx.scene.effect.DropShadow;
import javafx.scene.image.Image;
import javafx.scene.image.ImageView;
import javafx.scene.image.PixelReader;
import javafx.scene.image.WritableImage;
import javafx.scene.paint.Color;
import javafx.scene.paint.CycleMethod;
import javafx.scene.paint.LinearGradient;
import javafx.scene.paint.RadialGradient;
import javafx.scene.paint.Stop;
import javafx.scene.shape.Circle;
import javafx.scene.shape.Line;
import javafx.scene.shape.Polygon;
import javafx.scene.shape.Rectangle;
import javafx.scene.text.Font;
import javafx.scene.text.Text;
import javax.imageio.ImageIO;

public class Picture {
    public static void main(String[] args) throws Exception {
        CountDownLatch started = new CountDownLatch(1), done = new CountDownLatch(1);
        Platform.startup(started::countDown);
        started.await();
        Font font, small;
        try (FileInputStream a = new FileInputStream(args[0]); FileInputStream b = new FileInputStream(args[0])) {
            font = Font.loadFont(a, 22);
            small = Font.loadFont(b, 13);
        }
        Image image = new Image(new File(args[1]).toURI().toString());
        WritableImage[] shot = new WritableImage[1];
        Platform.runLater(() -> {
            Rectangle back = new Rectangle(320, 240, new LinearGradient(0, 0, 1, 1, true, CycleMethod.NO_CYCLE, new Stop(0, Color.web("#f4f1e8")), new Stop(1, Color.web("#c9d8e6"))));
            Circle circle = new Circle(60, 60, 40, new RadialGradient(0, 0, 0.35, 0.35, 0.6, true, CycleMethod.NO_CYCLE, new Stop(0, Color.WHITE), new Stop(1, Color.web("#d2452f"))));
            Polygon star = new Polygon(170, 20, 182, 55, 218, 55, 189, 76, 200, 110, 170, 89, 140, 110, 151, 76, 122, 55, 158, 55);
            star.setFill(Color.web("#2f7d4f"));
            star.setStroke(Color.web("#123"));
            star.setStrokeWidth(2);
            Line line = new Line(240, 20, 300, 110);
            line.setStrokeWidth(3);
            line.getStrokeDashArray().addAll(8.0, 5.0);
            Rectangle card = new Rectangle(20, 125, 130, 60);
            card.setArcWidth(18);
            card.setArcHeight(18);
            card.setFill(Color.web("#fdfdfd"));
            card.setEffect(new DropShadow(8, 3, 3, Color.rgb(0, 0, 0, 0.45)));
            Text text = new Text(30, 162, "Ångström 42");
            text.setFont(font);
            text.setFill(Color.web("#1d2b3a"));
            ImageView view = new ImageView(image);
            view.setX(180);
            view.setY(130);
            view.setFitWidth(96);
            view.setFitHeight(64);
            view.setSmooth(true);
            Label label = new Label("CSS label");
            label.setFont(small);
            label.setLayoutX(20);
            label.setLayoutY(200);
            label.setStyle("-fx-background-color: linear-gradient(to right, #335, #6a8fd0); -fx-background-radius: 6; -fx-text-fill: white; -fx-padding: 4 10 4 10; -fx-border-color: #fc0; -fx-border-radius: 6; -fx-border-width: 2;");
            Group root = new Group(back, circle, star, line, card, text, view, label);
            new Scene(root, 320, 240);
            shot[0] = root.snapshot(new SnapshotParameters(), null);
            done.countDown();
        });
        done.await();
        PixelReader r = shot[0].getPixelReader();
        int w = (int) shot[0].getWidth(), h = (int) shot[0].getHeight();
        BufferedImage out = new BufferedImage(w, h, BufferedImage.TYPE_INT_ARGB);
        for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) out.setRGB(x, y, r.getArgb(x, y));
        ImageIO.write(out, "png", new File(args[2]));
        System.out.println("picture " + w + "x" + h);
        Platform.exit();
    }
}
