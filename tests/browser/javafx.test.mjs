// JavaFX (ADR 0022): the javafx package, built for URE by JavaFX's own Gradle build.
import assert from 'node:assert/strict';
import { after, before, describe, test } from 'node:test';
import fs from 'node:fs';
import path from 'node:path';
import { BUILDS, ROOT, boot, screen, sh, tempFolder, terminal, until, win } from './helpers.mjs';

const have = ['java', 'javafx'].every(p => fs.existsSync(path.join(ROOT, `dist/${p}.urepkg`)));
const LIB = '/usr/share/openjfx/lib';
// JavaFX's version, then each native library, loaded as JavaFX loads them: found next to the jars of the module path.
const LIBRARIES = ['prism_common', 'prism_sw', 'prism_es2', 'decora_sse', 'javafx_font', 'javafx_font_freetype', 'javafx_iio', 'glib-lite', 'gstreamer-lite', 'fxplugins', 'jfxmedia', 'avplugin', 'jfxwebkit'];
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
    // As a program that loads something at the first press: what counts is when the user clicked, not when the program looks.
    box.setOnMousePressed(e -> { if (e.getClickCount() == 1) Platform.runLater(() -> { for (long until = System.nanoTime() + 900_000_000L; System.nanoTime() < until; ) { } }); });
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
// One second of a 440 Hz tone, 44,100 stereo frames a second in 16 bits, louder on the left: a WAV file.
const wav = () => {
  const rate = 44100, frames = rate, data = Buffer.alloc(frames * 4), head = Buffer.alloc(44);
  for (let i = 0; i < frames; i++) { const v = Math.sin(2 * Math.PI * 440 * i / rate); data.writeInt16LE(Math.round(v * 16384), i * 4); data.writeInt16LE(Math.round(v * 8192), i * 4 + 2); }
  head.write('RIFF', 0); head.writeUInt32LE(36 + data.length, 4); head.write('WAVEfmt ', 8); head.writeUInt32LE(16, 16); head.writeUInt16LE(1, 20); head.writeUInt16LE(2, 22);
  head.writeUInt32LE(rate, 24); head.writeUInt32LE(rate * 4, 28); head.writeUInt16LE(4, 32); head.writeUInt16LE(16, 34); head.write('data', 36); head.writeUInt32LE(data.length, 40);
  return Buffer.concat([head, data]);
};
// What the page gives the browser's sound, as in toolchain.test.mjs: every buffer started.
const HEAR = () => {
  const heard = window.heardByTest = [], start = AudioBufferSourceNode.prototype.start;
  AudioBufferSourceNode.prototype.start = function (...a) { const b = this.buffer; if (b) heard.push({ rate: b.sampleRate, channels: b.numberOfChannels, left: Array.from(b.getChannelData(0)), right: Array.from(b.getChannelData(b.numberOfChannels - 1)) }); return start.apply(this, a); };
};
// Its rates and channels, how much was not silence, the tone's frequency from the commonest distance between upward crossings of zero, and how loud each side was.
const heard = page => page.evaluate(() => {
  const h = window.heardByTest.splice(0), left = h.flatMap(b => b.left), right = h.flatMap(b => b.right), rate = h[0]?.rate ?? 0, periods = new Map();
  let last = -1; for (let i = 1; i < left.length; i++) if (left[i - 1] < 0 && left[i] >= 0) { if (last >= 0) periods.set(i - last, (periods.get(i - last) ?? 0) + 1); last = i; }
  const period = [...periods].sort((a, b) => b[1] - a[1])[0]?.[0] ?? 0, peak = a => Math.round(a.reduce((m, v) => Math.max(m, Math.abs(v)), 0) * 100) / 100;
  return { rates: [...new Set(h.map(b => b.rate))], channels: [...new Set(h.map(b => b.channels))], sounding: left.filter(v => v !== 0).length, hz: period && Math.round(rate / period / 10) * 10, left: peak(left), right: peak(right) };
});

for (const build of Object.keys(BUILDS)) describe(`JavaFX, ${build}`, { timeout: 1800000, skip: have ? false : 'dist/java.urepkg or dist/javafx.urepkg was not built' }, () => {
  let b, folder; const user = (...p) => path.join(folder, 'home/user', ...p);
  before(async () => {
    folder = tempFolder(); b = await boot({ build, folder, packages: true, init: HEAR }); await terminal(b.page);
    for (const p of ['java', 'javafx']) { fs.copyFileSync(path.join(ROOT, `dist/${p}.urepkg`), user(`${p}.urepkg`)); assert.match(await sh(b.page, `pkg install ${p}.urepkg`, 300000), new RegExp(`^Installed ${p} `, 'm')); }
  });
  after(async () => { await b?.close(); fs.rmSync(folder, { recursive: true, force: true }); });

  test('the package: the jars of every module, and the native libraries, which JavaFX loads', async () => {
    const jars = ['javafx.base', 'javafx.controls', 'javafx.fxml', 'javafx.graphics', 'javafx.media', 'javafx.swing', 'javafx.web', 'jdk.jsobject', 'jfx.incubator.input', 'jfx.incubator.richtext'];
    assert.equal(await sh(b.page, `ls ${LIB} | grep -c '\\.jar$'`), String(jars.length));
    fs.writeFileSync(user('Loads.java'), LOADS);
    const exports = ['javafx.graphics/com.sun.glass.utils', 'javafx.base/com.sun.javafx.runtime'].map(e => `--add-exports ${e}=ALL-UNNAMED`).join(' ');
    // javafx.web too: jfxwebkit's JNI_OnLoad looks up its classes.
    fs.writeFileSync(user('loads.sh'), `java --module-path ${LIB} --add-modules javafx.graphics,javafx.web --enable-native-access=javafx.graphics ${exports} Loads.java 2>&1\n`);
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
    await step(async () => { for (const pause of [200, 0]) { await page.mouse.click(at.x + 200, at.y + 150); await page.waitForTimeout(pause); } }, /clicks 2 at 200,150/);
    await step(async () => { await page.mouse.move(at.x + 200, at.y + 150); await page.mouse.wheel(0, 120); }, /wheel down/);
    const box = await w.boundingBox(), m = page.mouse;
    await m.move(box.x + box.width - 6, box.y + box.height - 6); await m.down(); await m.move(box.x + box.width + 14, box.y + box.height + 4); await m.move(box.x + box.width + 24, box.y + box.height + 24); await m.up();
    await until(() => /Hello 350x230/.test(said()), said, 120000);
    await until(async () => (await c.getAttribute('width')) === '350', 'the picture to grow', 60000);
    await step(() => w.locator('.close').click(), /closing/);
    await until(async () => /^\[0\]$/m.test(await screen(page)), () => screen(page), 120000);
    assert.match(said(), /^shown 320x200\npressed\ntyped: héllo\ntyped: x\nclicks 2 at 200,150\nwheel down\n(Hello \d+x\d+\n)*Hello 350x230\nclosing\n$/);
  });

  // ADR 0023. Places.java prints where its controls are, as "at name x y" in the scene, which is the window's inside.
  test('windows JavaFX places: a menu, a combo box list, a context menu, a tooltip, a modal dialog, a pointer shape, moving and resizing', async () => {
    const { page } = b, m = page.mouse;
    fs.copyFileSync(path.join(ROOT, 'tests/browser/javafx/Places.java'), user('Places.java')); fs.rmSync(user('said.txt'), { force: true });
    await page.keyboard.type(`clear; ${FX} Places.java > said.txt 2>&1; echo "[$?]"\n`);
    await until(() => /^at label/m.test(said()), said, 600000);
    const w = page.locator('.window[data-app=program]:has-text("Places")'), c = w.locator('canvas'), popup = page.locator('.popup'), box = l => l.boundingBox();
    const at = Object.fromEntries([...said().matchAll(/^at (\w+) (\d+) (\d+)$/gm)].map(r => [r[1], [Number(r[2]), Number(r[3])]]));
    const step = async (act, want) => { await act(); await until(() => want.test(said()), said, 120000); };
    let inside = await box(c); const click = (name, o = {}) => m.click(inside.x + at[name][0], inside.y + at[name][1], o);
    // Each popup opens next to what opened it, without a frame, and the item in its middle is chosen with the pointer.
    const opened = async () => { await popup.first().waitFor(); await page.waitForTimeout(1500); assert.equal(await popup.locator('.titlebar').count(), 0); return box(popup.first()); };
    const middle = async p => { await m.click(p.x + p.width / 2, p.y + p.height / 2); };
    await click('file'); let p = await opened(); assert.ok(Math.abs(p.y - (inside.y + at.file[1] + 12)) < 16 && Math.abs(p.x - (inside.x + at.file[0])) < 60, JSON.stringify([p, inside, at.file]));
    await step(() => middle(p), /^menu Open$/m); await until(async () => await popup.count() === 0, 'the menu to close');
    await click('combo'); p = await opened(); assert.ok(p.y > inside.y + at.combo[1] && p.y < inside.y + at.combo[1] + 30, JSON.stringify([p, at.combo]));
    await step(() => middle(p), /^combo green$/m);
    // A press outside the program closes a context menu; the keyboard reaches it through its owner.
    await until(async () => await popup.count() === 0, 'the list to close');
    await click('label', { button: 'right' }); p = await opened(); assert.ok(Math.abs(p.x - (inside.x + at.label[0])) < 20 && Math.abs(p.y - (inside.y + at.label[1])) < 20, JSON.stringify([p, at.label]));
    const area = await box(page.locator('main.area'));
    await step(() => m.click(area.x + area.width - 20, area.y + area.height - 20), /^context hidden$/m); await until(async () => await popup.count() === 0, 'the context menu to close');
    await click('label', { button: 'right' }); p = await opened(); await step(() => middle(p), /^context Paste$/m);
    // The label's tooltip, and its pointer shape.
    await until(async () => await popup.count() === 0, 'the context menu to close');
    await m.move(inside.x + at.label[0] - 5, inside.y + at.label[1]); await m.move(inside.x + at.label[0], inside.y + at.label[1]);
    await until(() => /^tooltip shown$/m.test(said()), said, 60000); await popup.first().waitFor();
    assert.equal(await c.evaluate(e => getComputedStyle(e).cursor), 'pointer');
    // A modal dialog stays above its stage, has no taskbar button, and the stage gets no input until it is answered.
    await click('ask'); const dialog = page.locator('.window[data-app=program]:has-text("Confirmation")'); await dialog.waitFor(); await until(() => /^dialog shown$/m.test(said()), said, 120000);
    assert.equal(await page.locator('.taskbar .task').filter({ hasText: 'Confirmation' }).count(), 0);
    await click('count'); await page.waitForTimeout(3000); assert.doesNotMatch(said(), /^count$/m);
    const z = l => l.evaluate(e => Number(getComputedStyle(e).zIndex)); assert.ok(await z(dialog) > await z(w), 'the dialog above its stage');
    await step(() => dialog.locator('canvas').click({ position: { x: 5, y: 5 } }).then(() => page.keyboard.press('Enter')), /^answer OK$/m);
    await dialog.waitFor({ state: 'detached' }); await step(() => click('count'), /^count$/m);
    // The program moves and resizes its stage: positions are the frame's, on URE's desktop.
    await step(() => click('move'), /^stage 200,150 420 scene 418$/m);
    await until(async () => { const i = await box(c); return [i.x - area.x, i.y - area.y, i.width].join() === '201,185,418'; }, async () => JSON.stringify([await box(c), area]));
    await w.locator('.close').click();
    await until(async () => /^\[0\]$/m.test(await screen(page)), () => screen(page), 120000);
  });

  // ADR 0024. Choosers.java prints what the user chose; ~/pickfx holds a.txt, b.java, c.java and sub/.
  test('JavaFX file and folder choosers are the desktop\'s: filters, several files, saving over a file, a folder, cancelling', async () => {
    const { page } = b, m = page.mouse;
    fs.copyFileSync(path.join(ROOT, 'tests/browser/javafx/Choosers.java'), user('Choosers.java')); fs.rmSync(user('said.txt'), { force: true });
    fs.mkdirSync(user('pickfx/sub'), { recursive: true }); for (const f of ['a.txt', 'b.java', 'c.java']) fs.writeFileSync(user(`pickfx/${f}`), f);
    await page.keyboard.type(`clear; ${FX} Choosers.java > said.txt 2>&1; echo "[$?]"\n`);
    await until(() => /^at folder/m.test(said()), said, 600000);
    const w = page.locator('.window[data-app=program]:has-text("Choosers")'), inside = await w.locator('canvas').boundingBox();
    const at = Object.fromEntries([...said().matchAll(/^at (\w+) (\d+) (\d+)$/gm)].map(r => [r[1], [Number(r[2]), Number(r[3])]]));
    const ticks = () => (said().match(/^tick/gm) || []).length;
    const ask = async (button, title) => { await m.click(inside.x + at[button][0], inside.y + at[button][1]); const c = page.locator(`.window[data-app=files]:has-text("${title}")`); await c.locator('.item').first().waitFor({ timeout: 120000 }); return c; };
    const names = async c => (await c.locator('.view .item').evaluateAll(e => e.map(i => i.dataset.name))).sort().join();
    const got = async want => { const n = said().length; await until(() => said().slice(Math.max(0, n - 200)).includes(want), said, 120000); };
    // The chooser belongs to the stage and starts with the filter JavaFX chose; the stage goes on meanwhile.
    let c = await ask('open', 'Open a Java file'); assert.equal(await page.locator('.taskbar .task').filter({ hasText: 'Open a Java file' }).count(), 0);
    assert.equal(await names(c), 'b.java,c.java,sub'); const t = ticks(); await until(() => ticks() >= t + 4, () => `the program goes on while the user chooses: ${t} ticks, then ${ticks()}`, 20000);
    await c.locator('.item[data-name="c.java"]').dblclick(); await got('chose /home/user/pickfx/c.java\nfilter Java');
    c = await ask('many', 'Open files'); await c.locator('.item[data-name="b.java"]').click(); await c.locator('.item[data-name="c.java"]').click({ modifiers: ['Control'] });
    await c.locator('button.choose').click(); await got('chose /home/user/pickfx/b.java\nchose /home/user/pickfx/c.java');
    c = await ask('save', 'Save it'); assert.equal(await c.locator('input.chosen-name').inputValue(), 'out.txt'); await c.locator('select.filters').selectOption('1');
    await c.locator('.item[data-name="a.txt"]').click(); await c.locator('button.choose').click(); await page.locator('dialog button:has-text("Replace")').click(); await got('chose /home/user/pickfx/a.txt');
    c = await ask('folder', 'Pick a folder'); assert.equal(await names(c), 'sub'); await c.locator('.item[data-name="sub"]').click(); await c.locator('button.choose').click(); await got('chose /home/user/pickfx/sub');
    c = await ask('open', 'Open a Java file'); await c.locator('button.cancel').click(); await got('nothing');
    await w.locator('.close').click();
    await until(async () => /^\[0\]$/m.test(await screen(page)), () => screen(page), 120000);
  });

  // Plan step 5. Embedding.java prints what happens; "at" lines say where its controls are in their window's inside.
  test('FXML, Swing in JavaFX (SwingNode), JavaFX in Swing (JFXPanel) and the rich text area', async () => {
    const { page } = b, m = page.mouse;
    fs.copyFileSync(path.join(ROOT, 'tests/browser/javafx/Embedding.java'), user('Embedding.java')); fs.rmSync(user('said.txt'), { force: true });
    await page.keyboard.type(`clear; java --module-path ${LIB} --add-modules javafx.controls,javafx.fxml,javafx.swing,jfx.incubator.richtext --enable-native-access=javafx.graphics Embedding.java > said.txt 2>&1; echo "[$?]"\n`);
    await until(() => /^at panel/m.test(said()), said, 600000);
    assert.match(said(), /^fxml loaded true not yet$/m);
    const where = name => { const r = [...said().matchAll(new RegExp(`^at ${name} (\\d+) (\\d+)$`, 'gm'))].at(-1); return r && [Number(r[1]), Number(r[2])]; };
    const w = page.locator('.window[data-app=program]:has-text("Embedding")'), inside = await w.locator('canvas').boundingBox();
    const click = async (name, want, box = inside) => { const [x, y] = where(name); await m.click(box.x + x, box.y + y); await until(() => want.test(said()), said, 120000); };
    await click('fxml', /^fxml pressed$/m);
    // Swing's button, drawn by Swing into JavaFX's scene, gets its events on Swing's thread.
    await click('swing', /^swing pressed on EDT$/m);
    assert.equal(await page.locator('.window[data-app=program]').count(), 1, 'SwingNode opens no window of its own');
    const [rx, ry] = where('rich'); await m.click(inside.x + rx, inside.y + ry); await page.keyboard.type('hello');
    await click('text', /^rich \[hello\]$/m);
    // A Swing frame holding JavaFX.
    await click('panel', /^jfxpanel shown$/m); await until(() => where('inswing'), said, 120000);
    const f = page.locator('.window[data-app=program]:has-text("Panel frame")'); await f.waitFor();
    await click('inswing', /^jfxpanel pressed$/m, await f.locator('canvas').boundingBox());
    await f.locator('.close').click(); await w.locator('.close').click();
    // Swing's frame was only hidden, so AWT keeps the program going.
    await win(page, 'terminal').locator('.term-screen').click(); await page.keyboard.press('Control+C');
    await until(async () => /^\[\d+\]$/m.test(await screen(page)), () => screen(page), 120000);
  });

  // linux.png is the same scene drawn by JavaFX 27 on Linux (tests/browser/javafx/reference.mjs).
  const PICTURE = 'Picture.java /usr/lib/jvm/java-25-openjdk/lib/fonts/DejaVuSans.ttf picture.png', PIPELINE = `java --module-path ${LIB} --add-modules javafx.graphics --enable-native-access=javafx.graphics --add-exports javafx.graphics/com.sun.prism=ALL-UNNAMED Pipeline.java 2>&1`;
  const copy = () => { for (const f of ['Picture.java', 'Compare.java', 'Pipeline.java', 'Web.java', 'Script.java', 'DomEdit.java', 'picture.png', 'linux.png', 'linux-web.png']) fs.copyFileSync(path.join(ROOT, 'tests/browser/javafx', f), user(f)); };
  test('pixels: shapes, text, an image, CSS and an effect are drawn by the software pipeline as JavaFX draws them on Linux', async () => {
    copy(); fs.writeFileSync(user('picture.sh'), `${FX} -Dprism.order=sw ${PICTURE} ure.png 2>&1 && java Compare.java ure.png linux.png 2>&1\n`);
    assert.equal(await sh(b.page, 'sh picture.sh', 600000), 'picture 320x240\nsame 320x240');
  });
  // ADR 0025. A GPU draws edges and gradients a little differently from software, as on Linux.
  test('Prism draws with OpenGL ES over WebGL2 by default, and its picture is close to the software one', async () => {
    copy(); fs.writeFileSync(user('es2.sh'), `${PIPELINE} && ${FX} ${PICTURE} es2.png 2>&1 && ${FX} -Dprism.order=sw ${PICTURE} sw.png 2>&1 && java Compare.java es2.png sw.png 32 2>&1\n`);
    assert.equal(await sh(b.page, 'sh es2.sh', 600000), 'ES2Pipeline\npicture 320x240\npicture 320x240\nclose 320x240');
  });
  // javafx.web (ADR 0029): JavaFX's WebKit. linux-web.png is the same page in a WebView on Linux (reference.mjs).
  test('a WebView shows a page with CSS, a web font, an image and a script, as JavaFX draws it on Linux', async () => {
    copy(); fs.writeFileSync(user('web.sh'), `java --module-path ${LIB} --add-modules javafx.web --enable-native-access=javafx.graphics,javafx.web -Dprism.order=sw Web.java /usr/lib/jvm/java-25-openjdk/lib/fonts/DejaVuSans.ttf picture.png web.png 2>&1 && java Compare.java web.png linux-web.png 2>&1\n`);
    assert.equal(await sh(b.page, 'sh web.sh', 900000), 'Web test\nscript 42 123\nweb 320x240\nsame 320x240');
  });
  // What Script.java prints with JavaFX 27 on Linux. Its garbage, 5,000 MB in buffers, is more than WebAssembly's memory holds.
  const SCRIPT = ['title Script test', 'number 42', 'double 0.25', 'string abbb', 'boolean true', 'undefined undefined', 'array 3 123', 'call 42', 'exception ReferenceError: Can\'t find variable: nothing', 'twice 42', 'page says hello', 'page says clicked b', 'alert from the page', 'dom from Java, new, 2', 'from js changed', 'page says churned 500', 'kept 49995000'];
  test('a WebView\'s scripts and DOM, from Java and back, and their garbage collected, as on Linux', async () => {
    copy(); fs.writeFileSync(user('script.sh'), `java --module-path ${LIB} --add-modules javafx.web --enable-native-access=javafx.graphics,javafx.web Script.java 2>&1\n`);
    assert.equal(await sh(b.page, 'sh script.sh', 900000), SCRIPT.join('\n'));
  });
  // BlueJ's documentation view: JavaFX on the class path, and links added to a javadoc page from Java. -Xcheck:jni stops at a JNI
  // call whose arguments are wrong, such as WebKit's 64-bit resource identifiers given where Java takes an int (ADR 0029).
  test('a WebView with JavaFX on the class path, its DOM changed from Java as BlueJ does, with JNI checked, as on Linux', async () => {
    copy(); fs.writeFileSync(user('domedit.sh'), `java -Xcheck:jni -cp $(ls ${LIB}/javafx.*.jar | tr '\\n' :) DomEdit.java 2>&1 | grep -E '^(document|script|clicked) '\n`);
    assert.equal(await sh(b.page, 'sh domedit.sh', 900000), 'document with 4 sections, 2 links added\nscript Counter[source], add[source], count\nclicked add(int)');
  });
  // javafx.media (ADR 0027): GStreamer, as on Linux, with URE's sound in place of ALSA.
  // The same tone in each file: tone.wav from wav(); tone.mp3 made from it by LAME 4.0 on Linux (`lame -b 128 --noreplaygain`), whose
  // header says how much of the start and end is the encoder's padding, and tone.m4a (AAC) by FFmpeg 9.1 (`-c:a aac -b:a 128k`).
  const sound = async (how, file = 'tone.wav') => {
    fs.copyFileSync(path.join(ROOT, 'tests/browser/javafx/Sound.java'), user('Sound.java')); fs.writeFileSync(user('tone.wav'), wav());
    for (const f of ['Video.java', 'tone.mp3', 'tone.m4a', 'tone.mp4', 'tone-hevc.mp4']) fs.copyFileSync(path.join(ROOT, 'tests/browser/javafx', f), user(f));
    fs.writeFileSync(user('sound.sh'), `java --module-path ${LIB} --add-modules javafx.media --enable-native-access=javafx.graphics,javafx.media $1 "$2" "$3" 2>&1\n`);
    await b.page.evaluate(() => window.heardByTest.splice(0));
    const program = { video: 'Video.java', 'video in software': '"-Dprism.order=sw Video.java"' }[how] ?? 'Sound.java';
    const said = await sh(b.page, `sh sound.sh ${program} ${file} '${how}'`, 600000), h = await heard(b.page);
    // Each side as loud as FFmpeg 9.1 on Linux decodes it (`-f f32le`): lossy formats change the peaks a little.
    const [left, right] = { 'tone.wav': [0.5, 0.25], 'tone.mp3': [0.48, 0.24], 'tone.m4a': [0.53, 0.26], 'tone.mp4': [0.52, 0.26], 'tone-hevc.mp4': [0.52, 0.26] }[file];
    assert.deepEqual({ ...h, sounding: undefined }, { rates: [44100], channels: [2], sounding: undefined, hz: 440, left, right });
    return [said, h.sounding];
  };
  test('media: AudioClip plays a WAV file, all of it, and the page plays what it decoded', async () => {
    const [said, sounding] = await sound('clip');
    assert.equal(said, 'AudioClip played');
    // The tone's 44,100 frames, perhaps with a frame of its edge more: GStreamer writes whole segments.
    assert.ok(sounding >= 44100 * 0.99 && sounding <= 44100 * 1.01, `${sounding} frames sounded`);
  });
  // MP3 and AAC through JavaFX's avplugin and FFmpeg's decoders, as on Linux.
  for (const [file, kind] of [['tone.mp3', 'an MP3'], ['tone.m4a', 'an AAC (MP4)']]) test(`media: AudioClip plays ${kind} file, all of it`, async () => {
    const [said, sounding] = await sound('clip', file);
    assert.equal(said, 'AudioClip played');
    // The decoder's start may add a little that is not quite silence.
    assert.ok(sounding >= 44100 * 0.99 && sounding <= 44100 * 1.05, `${sounding} frames sounded`);
  });
  test('media: MediaPlayer plays an MP3 file, knows its length, and ends', async () => {
    const [said] = await sound('player', 'tone.mp3');
    assert.equal(said, 'duration 1000 ms\nMediaPlayer paused, then played the rest, for as long as the sound: yes');
  });
  // tone.mp4: H.264 (Main profile, by x264 0.165 through FFmpeg 9.1: `-c:v libx264 -crf 30 -g 10`), 320x240 at 10 frames a second,
  // red for half a second and then blue, with the tone in AAC (64 kbit/s); tone-hevc.mp4 the same in H.265 (x265 4.3, `-tag:v hvc1`).
  // FFmpeg on Linux decodes the middle of their frames as (253, 0, 0) and (0, 0, 254).
  for (const [how, file, kind] of [['video', 'tone.mp4', 'an H.264'], ['video in software', 'tone.mp4', 'an H.264'], ['video', 'tone-hevc.mp4', 'an H.265']]) test(`media: a MediaView shows ${kind} video as it plays, and its sound is heard${how === 'video' ? '' : ', drawn in software'}`, async () => {
    const [said, sounding] = await sound(how, file);
    assert.equal(said, 'size 320x240\nfirst half red\nsecond half blue');
    assert.ok(sounding >= 44100 * 0.99 && sounding <= 44100 * 1.05, `${sounding} frames sounded`);
  });
  test('media: MediaPlayer plays a WAV file at its pace, pauses, goes on, and is disposed of', async () => {
    const [said, sounding] = await sound('player');
    assert.equal(said, 'duration 1000 ms\nMediaPlayer paused, then played the rest, for as long as the sound: yes');
    // When it goes on, JavaFX's GStreamer-lite clears what waits in its ring buffer (up to 200 ms, gstaudiobasesink.c): ADR 0027.
    assert.ok(sounding >= 44100 * 0.74 && sounding <= 44100 * 1.01, `${sounding} frames sounded`);
  });
  // Last: the same folder, in a browser without WebGL2.
  test('without WebGL2, JavaFX draws in software, as on Linux', async () => {
    await b.close(); b = await boot({ build, folder, packages: true, args: ['--disable-gpu', '--disable-software-rasterizer'] }); await terminal(b.page);
    copy(); fs.writeFileSync(user('nogpu.sh'), `${PIPELINE} && ${FX} ${PICTURE} nogpu.png 2>&1 && java Compare.java nogpu.png linux.png 2>&1\n`);
    assert.equal(await sh(b.page, 'sh nogpu.sh', 600000), 'SWPipeline\npicture 320x240\nsame 320x240');
  });
});
