// JavaFX's FileChooser and DirectoryChooser on URE's desktop (ADR 0024). What the user chose goes to standard output, a line
// "chose PATH" each, "nothing" when cancelled, and "filter NAME" for the filter the result names. "at" lines say where the
// buttons are; a "tick" every half second shows that the program goes on while the user chooses.
import java.io.File;
import java.util.List;
import javafx.animation.*;
import javafx.application.*;
import javafx.geometry.*;
import javafx.scene.*;
import javafx.scene.control.*;
import javafx.scene.layout.*;
import javafx.stage.*;
import javafx.util.Duration;

public class Choosers extends Application {
  static void at(String name, Node n) { Bounds b = n.localToScene(n.getBoundsInLocal()); System.out.println("at " + name + " " + (int) b.getCenterX() + " " + (int) b.getCenterY()); }
  static void said(List<File> files) { if (files == null || files.isEmpty()) System.out.println("nothing"); else for (File f : files) System.out.println("chose " + f.getPath()); }
  public void start(Stage stage) {
    File home = new File(System.getProperty("user.home"), "pickfx");
    FileChooser files = new FileChooser(); files.setInitialDirectory(home);
    FileChooser.ExtensionFilter text = new FileChooser.ExtensionFilter("Text", "*.txt"), java = new FileChooser.ExtensionFilter("Java", "*.java");
    files.getExtensionFilters().addAll(text, java); files.setSelectedExtensionFilter(java);
    Button open = new Button("Open"), many = new Button("Many"), save = new Button("Save"), folder = new Button("Folder");
    open.setOnAction(e -> { files.setTitle("Open a Java file"); File f = files.showOpenDialog(stage); said(f == null ? null : List.of(f)); if (f != null) System.out.println("filter " + files.getSelectedExtensionFilter().getDescription()); });
    many.setOnAction(e -> { files.setTitle("Open files"); said(files.showOpenMultipleDialog(stage)); });
    save.setOnAction(e -> { files.setTitle("Save it"); files.setInitialFileName("out.txt"); File f = files.showSaveDialog(stage); said(f == null ? null : List.of(f)); });
    folder.setOnAction(e -> { DirectoryChooser d = new DirectoryChooser(); d.setTitle("Pick a folder"); d.setInitialDirectory(home); File f = d.showDialog(stage); said(f == null ? null : List.of(f)); });
    int[] ticks = { 0 };
    Timeline tick = new Timeline(new KeyFrame(Duration.millis(500), e -> System.out.println("tick " + ++ticks[0]))); tick.setCycleCount(Animation.INDEFINITE); tick.play();
    HBox box = new HBox(8, open, many, save, folder); box.setPadding(new Insets(12));
    stage.setTitle("Choosers"); stage.setScene(new Scene(box, 320, 80));
    stage.setOnShown(e -> Platform.runLater(() -> { at("open", open); at("many", many); at("save", save); at("folder", folder); }));
    stage.show();
  }
  public static void main(String[] args) { launch(args); }
}
