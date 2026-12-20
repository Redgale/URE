// JavaFX (ADR 0022): the javafx package, built for URE by JavaFX's own Gradle build.
import assert from 'node:assert/strict';
import { after, before, describe, test } from 'node:test';
import fs from 'node:fs';
import path from 'node:path';
import { BUILDS, ROOT, boot, screen, sh, tempFolder, terminal, until, win } from './helpers.mjs';

const have = ['java', 'javafx'].every(p => fs.existsSync(path.join(ROOT, `dist/${p}.urepkg`)));
const LIB = '/usr/share/openjfx/lib';
// JavaFX's version, then each native library, loaded as JavaFX loads them: found next to the jars of the module path.
const LIBRARIES = ['prism_common', 'prism_sw', 'decora_sse', 'javafx_font', 'javafx_font_freetype', 'javafx_iio'];
const LOADS = `public class Loads {
  public static void main(String[] args) {
    System.out.println(com.sun.javafx.runtime.VersionInfo.getRuntimeVersion().split("[-+]")[0]);
    for (String l : new String[] {${LIBRARIES.map(l => `"${l}"`).join(', ')}}) { com.sun.glass.utils.NativeLibLoader.loadLibrary(l); System.out.println("loaded " + l); }
  }
}
`;
// A stage with a label, a button that changes it, a text field and the wheel; what happens goes to standard output.
const HELLO = `import javafx.application.*;
import javafx.scene.*;
import javafx.scene.control.*;
import javafx.scene.layout.*;
import javafx.stage.*;

public class Hello extends Application {
  public void start(Stage stage) {
    Label label = new Label("not yet");
    Button button = new Button("Press");
    TextField field = new TextField();
    button.setOnAction(e -> { label.setText("pressed"); System.out.println("pressed"); });
    field.setOnAction(e -> System.out.println("typed: " + field.getText()));
    VBox box = new VBox(8, button, field, label);
    box.setStyle("-fx-background-color: #3366cc; -fx-padding: 10;");
    box.setOnMouseClicked(e -> { if (e.getClickCount() == 2) System.out.println("clicks 2 at " + (int) e.getX() + "," + (int) e.getY()); });
    box.setOnScroll(e -> System.out.println(e.getDeltaY() < 0 ? "wheel down" : "wheel up"));
    Scene scene = new Scene(box, 320, 200);
    stage.setTitle("Hello");
    stage.setScene(scene);
    stage.setOnShown(e -> {
      System.out.println("shown " + (int) scene.getWidth() + "x" + (int) scene.getHeight());
      javafx.beans.InvalidationListener size = o -> System.out.println("Hello " + (int) scene.getWidth() + "x" + (int) scene.getHeight());
      scene.widthProperty().addListener(size);
      scene.heightProperty().addListener(size);
    });
    stage.setOnCloseRequest(e -> System.out.println("closing"));
    stage.show();
  }
  public static void main(String[] args) { launch(args); }
}
`;
const FX = `java --module-path ${LIB} --add-modules javafx.controls --enable-native-access=javafx.graphics`;

for (const build of Object.keys(BUILDS)) describe(`JavaFX, ${build}`, { timeout: 1800000, skip: have ? false : 'dist/java.urepkg or dist/javafx.urepkg was not built' }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p);
  before(async () => {
    folder = tempFolder(); b = await boot({ build, folder, packages: true }); await terminal(b.page);
    for (const p of ['java', 'javafx']) { fs.copyFileSync(path.join(ROOT, `dist/${p}.urepkg`), user(`${p}.urepkg`)); assert.match(await sh(b.page, `pkg install ${p}.urepkg`, 300000), new RegExp(`^Installed ${p} `, 'm')); }
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });

  test('the package: the jars of every module, and the native libraries, which JavaFX loads', async () => {
    const jars = ['javafx.base', 'javafx.controls', 'javafx.fxml', 'javafx.graphics', 'javafx.media', 'javafx.swing', 'javafx.web', 'jdk.jsobject', 'jfx.incubator.input', 'jfx.incubator.richtext'];
    assert.equal(await sh(b.page, `ls ${LIB} | grep -c '\\.jar$'`), String(jars.length));
    fs.writeFileSync(user('Loads.java'), LOADS);
    const exports = ['javafx.graphics/com.sun.glass.utils', 'javafx.base/com.sun.javafx.runtime'].map(e => `--add-exports ${e}=ALL-UNNAMED`).join(' ');
    fs.writeFileSync(user('loads.sh'), `java --module-path ${LIB} --add-modules javafx.graphics --enable-native-access=javafx.graphics ${exports} Loads.java 2>&1\n`);
    assert.equal(await sh(b.page, 'sh loads.sh', 300000), ['27', ...LIBRARIES.map(l => `loaded ${l}`)].join('\n'));
  });

  // The program's output goes to a file, which the steps wait on.
  const said = () => fs.existsSync(user('said.txt')) ? fs.readFileSync(user('said.txt'), 'utf8') : '';
  const px = (w, x, y) => w.locator('canvas').evaluate((c, [x, y]) => [...c.getContext('2d').getImageData(x, y, 1, 1).data].join(), [x, y]);
  test('a Stage is a URE window: what JavaFX drew, the pointer, the keyboard, typed text, the wheel, resizing and closing', async () => {
    const { page } = b;
    fs.writeFileSync(user('Hello.java'), HELLO); fs.rmSync(user('said.txt'), { force: true });
    await page.keyboard.type(`clear; ${FX} Hello.java > said.txt 2>&1; echo "[$?]"\n`);
    await until(() => /shown/.test(said()), said, 600000);
    const w = win(page, 'program'), c = w.locator('canvas');
    assert.match(await w.textContent(), /Hello/);
    await until(async () => (await px(w, 300, 190)) === '51,102,204,255', () => px(w, 300, 190), 120000);
    const at = await c.boundingBox(), step = async (act, want) => { await act(); await until(() => want.test(said()), said, 120000); };
    // The button is at the top left, the field under it, as VBox lays them out.
    await step(() => page.mouse.click(at.x + 30, at.y + 22), /pressed/);
    await step(async () => { await page.mouse.click(at.x + 100, at.y + 55); await page.waitForTimeout(1500); await page.keyboard.type('héllo'); await page.keyboard.press('Enter'); }, /typed: héllo/);
    await step(async () => { await page.keyboard.press('Control+a'); await page.keyboard.type('x'); await page.keyboard.press('Enter'); }, /typed: x\n/);
    await step(() => page.mouse.dblclick(at.x + 200, at.y + 150), /clicks 2 at 200,150/);
    await step(async () => { await page.mouse.move(at.x + 200, at.y + 150); await page.mouse.wheel(0, 120); }, /wheel down/);
    const box = await w.boundingBox(), m = page.mouse;
    await m.move(box.x + box.width - 6, box.y + box.height - 6); await m.down(); await m.move(box.x + box.width + 14, box.y + box.height + 4); await m.move(box.x + box.width + 24, box.y + box.height + 24); await m.up();
    await until(() => /Hello 350x230/.test(said()), said, 120000);
    await until(async () => (await c.getAttribute('width')) === '350', 'the picture to grow', 60000);
    await step(() => w.locator('.close').click(), /closing/);
    await until(async () => /^\[0\]$/m.test(await screen(page)), () => screen(page), 120000);
    assert.match(said(), /^shown 320x200\npressed\ntyped: héllo\ntyped: x\nclicks 2 at 200,150\nwheel down\n(Hello \d+x\d+\n)*Hello 350x230\nclosing\n$/);
  });

  // linux.png is the same scene drawn by JavaFX 27 on Linux (tests/browser/javafx/reference.mjs).
  test('pixels: shapes, text, an image, CSS and an effect are drawn as JavaFX draws them on Linux', async () => {
    for (const f of ['Picture.java', 'Compare.java', 'picture.png', 'linux.png']) fs.copyFileSync(path.join(ROOT, 'tests/browser/javafx', f), user(f));
    fs.writeFileSync(user('picture.sh'), `${FX} Picture.java /usr/lib/jvm/java-25-openjdk/lib/fonts/DejaVuSans.ttf picture.png ure.png 2>&1 && java Compare.java ure.png linux.png 2>&1\n`);
    assert.equal(await sh(b.page, 'sh picture.sh', 600000), 'picture 320x240\nsame 320x240');
  });
});
