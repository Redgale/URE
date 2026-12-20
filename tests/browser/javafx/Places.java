// Windows that JavaFX places (URE's ADR 0023): a menu, a combo box's list, a context menu, a tooltip, a modal dialog, a pointer
// shape, and a stage that the program moves and resizes. What happens goes to standard output; "at" lines say where things are.
import javafx.application.*;
import javafx.geometry.*;
import javafx.scene.*;
import javafx.scene.control.*;
import javafx.scene.layout.*;
import javafx.stage.*;

public class Places extends Application {
  static void at(String name, Node n) { Bounds b = n.localToScene(n.getBoundsInLocal()); System.out.println("at " + name + " " + (int) b.getCenterX() + " " + (int) b.getCenterY()); }
  public void start(Stage stage) {
    Menu file = new Menu("File"); MenuItem open = new MenuItem("Open"); file.getItems().add(open);
    open.setOnAction(e -> System.out.println("menu Open"));
    MenuBar bar = new MenuBar(file);
    ComboBox<String> combo = new ComboBox<>(); combo.getItems().addAll("red", "green", "blue");
    combo.setOnAction(e -> System.out.println("combo " + combo.getValue()));
    Button ask = new Button("Ask"), count = new Button("Count"), move = new Button("Move");
    ask.setOnAction(e -> { Alert a = new Alert(Alert.AlertType.CONFIRMATION, "Sure?"); a.initOwner(stage); a.setOnShown(s -> System.out.println("dialog shown")); System.out.println("answer " + a.showAndWait().map(ButtonType::getText).orElse("none")); });
    count.setOnAction(e -> System.out.println("count"));
    move.setOnAction(e -> { stage.setX(200); stage.setY(150); stage.setWidth(420); });
    Label label = new Label("Point at me, right-click me"); label.setCursor(Cursor.HAND); label.setPadding(new Insets(10));
    Tooltip tip = new Tooltip("Hint"); tip.setOnShown(e -> System.out.println("tooltip shown")); label.setTooltip(tip);
    MenuItem paste = new MenuItem("Paste"); paste.setOnAction(e -> System.out.println("context Paste"));
    ContextMenu menu = new ContextMenu(paste); menu.setOnHidden(e -> System.out.println("context hidden")); label.setContextMenu(menu);
    VBox box = new VBox(8, bar, new HBox(8, combo, ask, count, move), label);
    Scene scene = new Scene(box, 360, 220);
    stage.setTitle("Places"); stage.setScene(scene);
    stage.setOnShown(e -> Platform.runLater(() -> {
      System.out.println("shown");
      at("file", bar.lookup(".menu")); at("combo", combo); at("ask", ask); at("count", count); at("move", move); at("label", label);
      javafx.beans.InvalidationListener where = o -> System.out.println("stage " + (int) stage.getX() + "," + (int) stage.getY() + " " + (int) stage.getWidth() + " scene " + (int) scene.getWidth());
      stage.xProperty().addListener(where); stage.yProperty().addListener(where); scene.widthProperty().addListener(where); }));
    stage.show();
  }
  public static void main(String[] args) { launch(args); }
}
