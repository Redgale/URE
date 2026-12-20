import java.nio.file.Path;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import javafx.animation.AnimationTimer;
import javafx.application.Platform;
import javafx.scene.Group;
import javafx.scene.Scene;
import javafx.scene.image.Image;
import javafx.scene.media.Media;
import javafx.scene.media.MediaPlayer;
import javafx.scene.media.MediaView;
import javafx.stage.Stage;

/**
 * Plays a video in a MediaView (URE's ADR 0027) and says what it showed: its size, and the colour in the middle of the view in the
 * first and the second half of the video, as a snapshot of the view gives it.
 */
public class Video {
  public static void main(String[] args) throws Exception {
    CountDownLatch up = new CountDownLatch(1);
    Platform.startup(up::countDown);
    up.await();
    String uri = Path.of(args[0]).toAbsolutePath().toUri().toString();
    CountDownLatch done = new CountDownLatch(1);
    String[] seen = new String[2], error = new String[1];
    int[] size = new int[2];
    Platform.runLater(() -> {
      Media media = new Media(uri);
      MediaPlayer player = new MediaPlayer(media);
      MediaView view = new MediaView(player);
      Stage stage = new Stage();
      stage.setScene(new Scene(new Group(view), 320, 240));
      stage.setTitle("Video");
      stage.show();
      AnimationTimer looking = new AnimationTimer() {
        @Override public void handle(long now) {
          double t = player.getCurrentTime().toMillis();
          int half = t >= 150 && t < 400 ? 0 : t >= 650 && t < 900 ? 1 : -1;
          if (half < 0 || seen[half] != null) return;
          Image shot = view.snapshot(null, null);
          if (shot.getWidth() < 2) return;
          int argb = shot.getPixelReader().getArgb((int) shot.getWidth() / 2, (int) shot.getHeight() / 2);
          int r = argb >> 16 & 255, g = argb >> 8 & 255, b = argb & 255;
          seen[half] = r > 200 && g < 60 && b < 60 ? "red" : b > 200 && r < 60 && g < 60 ? "blue" : String.format("rgb(%d, %d, %d)", r, g, b);
        }
      };
      player.setOnReady(() -> {
        size[0] = media.getWidth();
        size[1] = media.getHeight();
        looking.start();
        player.play();
      });
      player.setOnEndOfMedia(() -> { looking.stop(); player.dispose(); stage.close(); done.countDown(); });
      player.setOnError(() -> { error[0] = String.valueOf(player.getError()); done.countDown(); });
    });
    if (!done.await(120, TimeUnit.SECONDS)) error[0] = "no end in 120 s";
    if (error[0] != null) { System.out.println("error: " + error[0]); System.exit(1); }
    System.out.println("size " + size[0] + "x" + size[1]);
    System.out.println("first half " + seen[0]);
    System.out.println("second half " + seen[1]);
    Platform.exit();
  }
}
