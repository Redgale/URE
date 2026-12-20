// Plan step 5: FXML, Swing inside JavaFX (SwingNode), JavaFX inside Swing (JFXPanel) and the incubating rich text area.
// What happens goes to standard output; "at" lines say where things are, in screen coordinates of the window's inside.
import java.io.ByteArrayInputStream;
import java.nio.charset.StandardCharsets;
import javafx.application.*;
import javafx.embed.swing.*;
import javafx.fxml.*;
import javafx.geometry.*;
import javafx.scene.*;
import javafx.scene.control.*;
import javafx.scene.layout.*;
import javafx.stage.*;
import jfx.incubator.scene.control.richtext.RichTextArea;

public class Embedding extends Application {
  // The controller of the FXML below.
  public static class Controller {
    @FXML Button fxmlButton;
    @FXML Label fxmlLabel;
    @FXML void pressed() { fxmlLabel.setText("pressed"); System.out.println("fxml pressed"); }
  }
  static final String FXML = """
      <?xml version="1.0" encoding="UTF-8"?>
      <?import javafx.scene.control.*?>
      <?import javafx.scene.layout.*?>
      <HBox spacing="8" xmlns:fx="http://javafx.com/fxml" fx:controller="Embedding$Controller">
        <Button fx:id="fxmlButton" text="FXML" onAction="#pressed"/>
        <Label fx:id="fxmlLabel" text="not yet"/>
      </HBox>
      """;
  static void at(String name, Node n) { Bounds b = n.localToScene(n.getBoundsInLocal()); System.out.println("at " + name + " " + (int) b.getCenterX() + " " + (int) b.getCenterY()); }

  public void start(Stage stage) throws Exception {
    FXMLLoader loader = new FXMLLoader();
    Parent fxml = loader.load(new ByteArrayInputStream(FXML.getBytes(StandardCharsets.UTF_8)));
    Controller c = loader.getController();
    System.out.println("fxml loaded " + (c.fxmlButton != null) + " " + c.fxmlLabel.getText());
    // Swing in JavaFX.
    SwingNode swing = new SwingNode();
    javax.swing.SwingUtilities.invokeLater(() -> {
      javax.swing.JButton b = new javax.swing.JButton("Swing");
      b.addActionListener(e -> System.out.println("swing pressed on " + (javax.swing.SwingUtilities.isEventDispatchThread() ? "EDT" : "other")));
      swing.setContent(b);
    });
    StackPane holder = new StackPane(swing); holder.setPrefSize(120, 40); holder.setMaxSize(120, 40);
    RichTextArea rich = new RichTextArea(); rich.setPrefSize(300, 80);
    Button text = new Button("Text");
    text.setOnAction(e -> {
      StringBuilder all = new StringBuilder();
      for (int i = 0; i < rich.getParagraphCount(); i++) all.append(i == 0 ? "" : "|").append(rich.getPlainText(i));
      System.out.println("rich [" + all + "]");
    });
    Button panel = new Button("Panel");
    panel.setOnAction(e -> javax.swing.SwingUtilities.invokeLater(Embedding::frame));
    VBox box = new VBox(8, fxml, holder, rich, new HBox(8, text, panel)); box.setPadding(new Insets(10));
    stage.setTitle("Embedding"); stage.setScene(new Scene(box, 360, 300));
    stage.setOnShown(e -> new Thread(() -> {
      // SwingNode's content shows after a few pulses.
      try { Thread.sleep(3000); } catch (InterruptedException x) { return; }
      Platform.runLater(() -> { at("fxml", c.fxmlButton); at("swing", holder); at("rich", rich); at("text", text); at("panel", panel); });
    }).start());
    stage.show();
  }
  // JavaFX in Swing: a JFrame whose content is a JFXPanel with a JavaFX button.
  static void frame() {
    javax.swing.JFrame f = new javax.swing.JFrame("Panel frame");
    JFXPanel p = new JFXPanel();
    f.add(p); f.setSize(240, 100); f.setVisible(true);
    Platform.runLater(() -> {
      Button b = new Button("In Swing"); b.setOnAction(e -> System.out.println("jfxpanel pressed"));
      StackPane s = new StackPane(b); p.setScene(new Scene(s));
      System.out.println("jfxpanel shown");
      new Thread(() -> { try { Thread.sleep(2000); } catch (InterruptedException x) { return; } Platform.runLater(() -> at("inswing", b)); }).start();
    });
  }
  public static void main(String[] args) { launch(args); }
}
