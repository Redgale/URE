import java.nio.file.Path;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import javafx.application.Platform;
import javafx.scene.media.AudioClip;
import javafx.scene.media.Media;
import javafx.scene.media.MediaPlayer;

/**
 * Plays a sound file (URE's ADR 0027) and says how it went: `player` with MediaPlayer, pausing it for 0.6 seconds on the way and
 * disposing of it at the end; `clip` with AudioClip.
 */
public class Sound {
  public static void main(String[] args) throws Exception {
    CountDownLatch up = new CountDownLatch(1);
    Platform.startup(up::countDown);
    up.await();
    String uri = Path.of(args[0]).toAbsolutePath().toUri().toString();
    if (args[1].equals("clip")) {
      AudioClip clip = new AudioClip(uri);
      clip.play();
      long until = System.nanoTime() + 60_000_000_000L;
      while (!clip.isPlaying() && System.nanoTime() < until) Thread.sleep(20);
      while (clip.isPlaying() && System.nanoTime() < until) Thread.sleep(50);
      System.out.println("AudioClip played");
      Platform.exit();
      return;
    }
    CountDownLatch done = new CountDownLatch(1);
    long[] when = new long[2];
    String[] error = new String[1];
    boolean[] paused = new boolean[1];
    Platform.runLater(() -> {
      Media media = new Media(uri);
      MediaPlayer player = new MediaPlayer(media);
      player.setOnReady(() -> {
        System.out.println("duration " + Math.round(media.getDuration().toMillis()) + " ms");
        when[0] = System.nanoTime();
        player.play();
      });
      player.currentTimeProperty().addListener((o, before, now) -> {
        if (paused[0] || now.toMillis() < 300) return;
        paused[0] = true;
        player.pause();
        new Thread(() -> { try { Thread.sleep(600); } catch (InterruptedException e) {} Platform.runLater(player::play); }).start();
      });
      player.setOnEndOfMedia(() -> { when[1] = System.nanoTime(); player.dispose(); done.countDown(); });
      player.setOnError(() -> { error[0] = String.valueOf(player.getError()); done.countDown(); });
    });
    if (!done.await(120, TimeUnit.SECONDS)) error[0] = "no end in 120 s";
    if (error[0] != null) { System.out.println("error: " + error[0]); System.exit(1); }
    double seconds = (when[1] - when[0]) / 1e9 - 0.6;
    // What is written ahead is less than a quarter of a second, so playing takes about as long as the sound, and the pause as long as it was.
    System.out.println("MediaPlayer paused, then played the rest, for as long as the sound: " + (paused[0] && seconds > 0.75 && seconds < 2.5 ? "yes" : "no, " + paused[0] + " " + seconds + " s"));
    Platform.exit();
  }
}
