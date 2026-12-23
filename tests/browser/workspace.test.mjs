// The desktop, Files, dragging, shortcuts and properties, as a user meets them.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, afterEach, before, describe, test } from 'node:test';
import { app, boot, choose, dropFiles, file, files, icon, middle, screen, tempFolder, until, win } from './helpers.mjs';

const PNG = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAIAAABLbSncAAAAEklEQVR4nGP4z8CAFWEXHbQSACj/P8Fu7N9hAAAAAElFTkSuQmCC', 'base64');
describe('workspace', { timeout: 240000 }, () => {
  let b, folder, outside;
  const disk = (...p) => path.join(folder, 'home/user', ...p), read = (...p) => fs.readFileSync(disk(...p), 'utf8'), has = (...p) => fs.existsSync(disk(...p));
  const dialog = () => b.page.locator('dialog'), EMPTY = [700, 560];
  const shut = async (...apps) => { for (const a of apps) while (await win(b.page, a).count()) { const n = await b.page.locator(`.window[data-app=${a}]`).count(); await win(b.page, a).locator('.close').click(); await until(async () => await b.page.locator(`.window[data-app=${a}]`).count() < n, 'the window to close'); } };
  const wrote = (file, re) => until(() => has(file) && re.test(read(file)), () => `${re} in ${file}: ${has(file) ? read(file) : 'missing'}`);
  before(async () => { folder = tempFolder(); outside = tempFolder(); b = await boot({ build: 'st', folder }); b.page.setDefaultTimeout(6000); });
  after(async () => { await b?.close(); for (const d of [folder, outside]) fs.rmSync(d, { recursive: true, force: true }); });
  afterEach(() => assert.deepEqual(b.errors.splice(0), [], 'the page reported no errors'));

  test('a new desktop has shortcuts, which are files, and opens them on double-click only', async () => {
    const { page } = b; await icon(page, 'Terminal.desktop').waitFor(); await wrote('Desktop/Terminal.desktop', /^\[Desktop Entry\]\nType=Application\nName=Terminal\n/);
    assert.equal(await icon(page, 'Terminal.desktop').innerText(), 'Terminal');
    await icon(page, 'Terminal.desktop').click(); await page.waitForTimeout(400); assert.equal(await win(page, 'terminal').count(), 0); assert.equal(await icon(page, 'Terminal.desktop').getAttribute('aria-selected'), 'true');
    await icon(page, 'Terminal.desktop').dblclick(); await win(page, 'terminal').waitFor(); await shut('terminal');
    await page.mouse.click(...EMPTY); assert.equal(await page.locator('.desk .item[aria-selected=true]').count(), 0);
  });
  test('the menu of the desktop makes folders and files, and renaming happens in place', async () => {
    const { page } = b; await choose(page, EMPTY, 'Create new', 'Folder…'); await dialog().locator('input').fill('Stuff'); await dialog().locator('.primary').click(); await icon(page, 'Stuff').waitFor(); assert.ok(fs.statSync(disk('Desktop/Stuff')).isDirectory());
    await choose(page, EMPTY, 'Create new', 'Text file…'); await dialog().locator('input').fill('a.txt'); await dialog().locator('.primary').click(); await icon(page, 'a.txt').click();
    await page.keyboard.press('F2'); await page.keyboard.type('plan'); await page.keyboard.press('Enter'); await icon(page, 'plan.txt').waitFor(); await until(() => has('Desktop/plan.txt') && !has('Desktop/a.txt'), 'the new name on disk');
    await choose(page, icon(page, 'plan.txt'), 'Rename'); await page.keyboard.press('Control+a'); await page.keyboard.type('no/good'); await page.keyboard.press('Enter'); await page.locator('.toast:has-text("cannot contain")').waitFor(); assert.ok(has('Desktop/plan.txt')); await page.locator('.toast .control').first().click();
  });
  test('icons stay where they are put, also after a reload', async () => {
    const { page } = b, i = icon(page, 'plan.txt'); await i.dragTo(page.locator('.desk'), { targetPosition: { x: 610, y: 330 } });
    await until(async () => { const p = await middle(i); return Math.abs(p[0] - 610) < 60 && Math.abs(p[1] - 330) < 60; }, 'the icon to move'); const at = await middle(i);
    await page.waitForTimeout(700); await page.reload(); await i.waitFor(); assert.deepEqual(await middle(i), at); assert.ok(has('Desktop/plan.txt'));
    await i.dragTo(icon(page, 'Stuff')); await until(() => has('Desktop/Stuff/plan.txt') && !has('Desktop/plan.txt'), 'the file in the folder');
  });
  test('files and folders dropped from the computer land where they were dropped', async () => {
    const { page } = b; fs.writeFileSync(path.join(outside, 'letter.txt'), 'dear'); fs.mkdirSync(path.join(outside, 'photos/deep'), { recursive: true }); fs.writeFileSync(path.join(outside, 'photos/deep/p.png'), PNG); fs.writeFileSync(path.join(outside, 'photos/big.bin'), Buffer.alloc(3 << 20, 7));
    await dropFiles(page, ['letter.txt', 'photos'].map(n => path.join(outside, n)), 800, 400);
    await until(() => has('Desktop/photos/deep/p.png') && has('Desktop/photos/big.bin') && has('Desktop/letter.txt'), 'the files on disk'); await until(() => fs.statSync(disk('Desktop/photos/big.bin')).size === 3 << 20, 'all of the large file'); assert.ok(fs.readFileSync(disk('Desktop/photos/deep/p.png')).equals(PNG));
    const p = await middle(icon(page, 'letter.txt')); assert.ok(Math.abs(p[0] - 800) < 60 && Math.abs(p[1] - 400) < 60, `${p}`);
    await dropFiles(page, [path.join(outside, 'letter.txt')], ...await middle(icon(page, 'Stuff'))); await until(() => has('Desktop/Stuff/letter.txt'), 'the file in the folder it was dropped on');
    const w = await files(page, '/home/user/Documents'); await dropFiles(page, [path.join(outside, 'letter.txt')], ...await middle(w.locator('.view'))); await until(() => has('Documents/letter.txt'), 'the file in the open folder');
    await dropFiles(page, [path.join(outside, 'letter.txt')], ...await middle(w.locator('.view'))); await dialog().locator('button:has-text("Keep both")').click(); await until(() => has('Documents/letter (copy).txt'), 'both files');
    await dropFiles(page, [path.join(outside, 'letter.txt')], ...await middle(w.locator('.place:has-text("Downloads")'))); await until(() => has('Downloads/letter.txt'), 'the file in the place'); await shut('files');
  });
  test('dragging between a window and the desktop moves, and copies with Ctrl', async () => {
    const { page } = b, w = await files(page, '/home/user/Documents');
    await file(page, 'letter (copy).txt').dragTo(page.locator('.desk'), { targetPosition: { x: 260, y: 600 } }); await until(() => has('Desktop/letter (copy).txt') && !has('Documents/letter (copy).txt'), 'the move');
    await page.keyboard.down('Control'); await icon(page, 'letter (copy).txt').dragTo(w.locator('.view')); await page.keyboard.up('Control'); await until(() => has('Desktop/letter (copy).txt') && has('Documents/letter (copy).txt'), 'the copy'); await shut('files');
  });
  test('Files: places, path, history, filter, hidden files, views and sorting', async () => {
    const { page } = b; for (let i = 1; i <= 12; i++) fs.writeFileSync(disk(`Documents/part ${i}.txt`), 'x'.repeat(i)); fs.mkdirSync(disk('Documents/Sub/Inner'), { recursive: true }); fs.writeFileSync(disk('Documents/.secret'), '');
    const w = await files(page, '/home/user/Documents'), names = () => w.locator('.view .item').evaluateAll(l => l.map(e => e.dataset.name)), at = () => w.locator('.view').getAttribute('data-path'); await file(page, 'part 12.txt').waitFor();
    assert.deepEqual((await names()).filter(n => /^(Sub|part)/.test(n)), ['Sub', ...Array.from({ length: 12 }, (_, i) => `part ${i + 1}.txt`)]);
    await file(page, 'Sub').dblclick(); await file(page, 'Inner').dblclick(); await w.locator('.view[data-path$=Inner]').waitFor(); assert.deepEqual(await w.locator('.crumb').allInnerTexts(), ['Home', 'Documents', 'Sub', 'Inner']);
    await w.locator('.crumb:has-text("Documents")').click(); await w.locator('.view[data-path$=Documents]').waitFor(); await w.locator('[aria-label=Back]').click(); await w.locator('.view[data-path$=Inner]').waitFor(); await w.locator('[aria-label=Forward]').click(); await w.locator('.view[data-path$=Documents]').waitFor(); await page.keyboard.press('Alt+ArrowUp'); await w.locator('.view[data-path="/home/user"]').waitFor();
    await w.locator('.place:has-text("Documents")').click(); await file(page, 'Sub').waitFor(); assert.equal(await at(), '/home/user/Documents'); assert.equal(await file(page, '.secret').count(), 0); await page.keyboard.press('Control+h'); await file(page, '.secret').waitFor(); await page.keyboard.press('Control+h');
    await page.keyboard.press('Control+f'); await page.keyboard.type('T 1'); await until(async () => (await names()).length === 4, names); await page.keyboard.press('Escape'); await until(async () => (await names()).length > 12, 'all files again');
    await w.locator('[aria-label=Details]').click(); assert.match(await file(page, 'part 3.txt').innerText(), /part 3\.txt\s+3 B\s+.*\s+Text/); await w.locator('.column:has-text("Size")').click(); await w.locator('.column:has-text("Size")').click(); assert.ok((await names()).indexOf('part 12.txt') < (await names()).indexOf('part 2.txt')); await w.locator('.column:has-text("Name")').click();
    await w.locator('[aria-label=Icons]').click(); await file(page, 'part 1.txt').click(); await file(page, 'part 4.txt').click({ modifiers: ['Shift'] }); await file(page, 'part 2.txt').click({ modifiers: ['Control'] }); assert.match(await w.locator('.status').innerText(), /^3 selected, 8 B/);
    await page.keyboard.press('Control+a'); assert.equal(await w.locator('.item[aria-selected=true]').count(), (await names()).length); await page.keyboard.press('Escape'); await page.keyboard.type('part 11'); assert.equal(await w.locator('.item[aria-selected=true]').getAttribute('data-name'), 'part 11.txt'); await shut('files');
  });
  test('a rectangle drawn with the mouse selects', async () => {
    const { page } = b, w = await files(page, '/home/user/Documents'); await file(page, 'part 1.txt').waitFor(); const v = await w.locator('.view').boundingBox(), i = await file(page, 'Sub').boundingBox();
    await page.mouse.move(v.x + v.width - 8, v.y + v.height - 8); await page.mouse.down(); await page.mouse.move(i.x + i.width / 2, i.y + i.height / 2, { steps: 5 }); assert.ok(await page.locator('.band').isVisible()); await page.mouse.up(); assert.ok(await w.locator('.item[aria-selected=true]').count() > 5); await shut('files');
  });
  test('copy, cut and paste, with a question when a name is taken', async () => {
    const { page } = b, w = await files(page, '/home/user/Documents'); await file(page, 'part 1.txt').click(); await page.keyboard.press('Control+c'); await page.keyboard.press('Control+v'); await until(() => has('Documents/part 1 (copy).txt'), 'a copy beside it');
    await file(page, 'Sub').click(); await page.keyboard.press('Control+c'); await choose(page, EMPTY, 'Paste'); await until(() => has('Desktop/Sub/Inner'), 'the folder on the desktop');
    fs.writeFileSync(disk('Desktop/part 2.txt'), 'other'); await file(page, 'part 2.txt').click(); await page.keyboard.press('Control+x'); await choose(page, EMPTY, 'Paste'); await dialog().locator('button:has-text("Replace")').click(); await until(() => read('Desktop/part 2.txt') === 'xx' && !has('Documents/part 2.txt'), 'the replaced file'); await shut('files');
  });
  test('deleting moves to the trash, from where things can come back', async () => {
    const { page } = b; await icon(page, 'part 2.txt').click(); await page.keyboard.press('Delete'); await icon(page, 'part 2.txt').waitFor({ state: 'detached' }); assert.ok(has('.local/share/Trash/files/part 2.txt')); await wrote('.local/share/Trash/info/part 2.txt.trashinfo', /Path=\/home\/user\/Desktop\/part%202\.txt/);
    await choose(page, icon(page, 'Sub'), 'Move to trash'); await until(() => !has('Desktop/Sub') && has('.local/share/Trash/files/Sub/Inner'), 'the folder in the trash');
    await app(page, 'Files'); const w = win(page, 'files'); await w.locator('.place:has-text("Trash")').click(); await choose(page, file(page, 'part 2.txt'), 'Restore'); await until(() => has('Desktop/part 2.txt'), 'the restored file');
    await choose(page, w.locator('.place:has-text("Trash")'), 'Empty trash'); await dialog().locator('.primary').click(); await until(() => fs.readdirSync(disk('.local/share/Trash/files')).length + fs.readdirSync(disk('.local/share/Trash/info')).length === 0, 'an empty trash');
    await shut('files'); await icon(page, 'part 2.txt').click(); await page.keyboard.press('Shift+Delete'); await dialog().locator('.primary').click(); await until(() => !has('Desktop/part 2.txt') && !has('.local/share/Trash/files/part 2.txt'), 'the file to be gone');
  });
  test('properties show and change a file', async () => {
    const { page } = b; await choose(page, icon(page, 'letter.txt'), 'Properties'); const p = win(page, 'properties'); await p.waitFor(); assert.match(await p.innerText(), /Text[\s\S]*\/home\/user\/Desktop[\s\S]*4 B \(4 bytes\)/);
    await p.getByLabel('Name').fill('brief'); await p.getByLabel('Ending').fill('md'); await p.getByRole('button', { name: 'OK' }).click(); await until(() => has('Desktop/brief.md') && !has('Desktop/letter.txt'), 'the new name'); await p.waitFor({ state: 'detached' });
    await choose(page, icon(page, 'photos'), 'Properties'); await until(async () => /2 files, 1 folder/.test(await win(page, 'properties').innerText()), () => win(page, 'properties').innerText()); assert.match(await win(page, 'properties').innerText(), /3\.1 MB/); await shut('properties');
  });
  test('a shortcut for a program of one’s own: made, given an icon, started, and edited', async () => {
    const { page } = b; fs.mkdirSync(disk('Projects/my tool'), { recursive: true }); fs.writeFileSync(disk('Projects/my tool/hello'), '#!/bin/sh\necho "in $(pwd) with $1 $2"\nsleep 30\n'); await files(page, '/home/user/Projects/my tool');
    await choose(page, file(page, 'hello'), 'Create shortcut on desktop'); await shut('files'); await icon(page, 'hello.desktop').waitFor(); await wrote('Desktop/hello.desktop', /Exec="\/home\/user\/Projects\/my tool\/hello"[\s\S]*Terminal=true/);
    await choose(page, icon(page, 'hello.desktop'), 'Properties'); const p = win(page, 'properties'); assert.equal(await p.getByLabel('Name').inputValue(), 'hello'); await p.getByLabel('Name').fill('Say hello'); await p.getByLabel('Command').fill('"/home/user/Projects/my tool/hello" one two'); await p.getByLabel('Start in').fill('/home/user/Documents');
    await p.getByRole('button', { name: 'Change icon' }).click(); await dialog().locator('[aria-label=star]').click(); await p.getByRole('button', { name: 'OK' }).click(); await until(async () => (await page.locator('.desk .item:has-text("Say hello") .i-star').count()) === 1, 'the new icon'); await wrote('Desktop/hello.desktop', /Name=Say hello[\s\S]*Icon=star/);
    await page.locator('.desk .item:has-text("Say hello")').dblclick(); await win(page, 'terminal').waitFor(); await until(async () => (await screen(page)).includes('in /home/user/Documents with one two'), () => screen(page)); await shut('terminal');
    await icon(page, 'brief.md').dragTo(icon(page, 'hello.desktop')); await until(async () => /with one two/.test(await screen(page)), 'the program to start with a file dropped on it'); await shut('terminal'); assert.ok(has('Desktop/brief.md'));
  });
  test('a shortcut made from nothing', async () => {
    const { page } = b; await choose(page, EMPTY, 'Create new', 'Shortcut…'); const p = win(page, 'properties'); await p.getByLabel('Name').fill('Docs'); await p.getByLabel('Command').fill('ure-app:files /home/user/Documents'); await p.getByRole('button', { name: 'OK' }).click();
    await icon(page, 'Docs.desktop').dblclick(); await win(page, 'files').locator('.view[data-path="/home/user/Documents"]').waitFor(); await shut('files');
  });
  test('a shortcut runs commands without a terminal, with what a shell understands', async () => {
    const { page } = b; fs.writeFileSync(disk('Desktop/quiet.desktop'), `[Desktop Entry]\nType=Application\nName=Quiet\nExec=cd ~/Projects && MODE=fast sh -c 'echo "$MODE in $(pwd)"; echo "%c"' > made\nTerminal=false\n`);
    await icon(page, 'quiet.desktop').waitFor(); await icon(page, 'quiet.desktop').dblclick(); await until(() => has('Projects/made') && fs.readFileSync(disk('Projects/made'), 'utf8') === 'fast in /home/user/Projects\nQuiet\n', () => has('Projects/made') ? fs.readFileSync(disk('Projects/made'), 'utf8') : 'nothing');
    assert.equal(await win(page, 'terminal').count(), 0);
    // What goes wrong is told, as nothing else shows it.
    fs.writeFileSync(disk('Desktop/wrong.desktop'), '[Desktop Entry]\nType=Application\nName=Wrong\nExec=sh -c "echo no luck >&2; exit 3"\n'); await icon(page, 'wrong.desktop').waitFor(); await icon(page, 'wrong.desktop').dblclick();
    await page.locator('.toast:has-text("Wrong ended with code 3: no luck")').waitFor(); assert.equal(await win(page, 'terminal').count(), 0);
    // New ones start without a terminal too.
    await choose(page, EMPTY, 'Create new', 'Shortcut…'); assert.equal(await win(page, 'properties').getByLabel('Run in a terminal').isChecked(), false); await shut('properties');
  });
  test('a jar is a program: without Java that is said, and it can still be unpacked', async () => {
    const { page } = b; fs.writeFileSync(disk('Desktop/app.jar'), 'PK\x03\x04'); await icon(page, 'app.jar').waitFor(); await icon(page, 'app.jar').dblclick();
    await page.locator('.toast:has-text("“app.jar” needs java, which is not installed. Install the package java.urepkg first.")').waitFor(); assert.equal(await dialog().count(), 0);
    await icon(page, 'app.jar').click({ button: 'right' }); await page.locator('[role=menuitem]:has-text("Extract here")').waitFor(); await page.keyboard.press('Escape');
  });
  test('the programs menu searches, and puts programs on the desktop', async () => {
    const { page } = b; await page.click('.launcher'); await page.keyboard.type('monit'); assert.deepEqual(await page.locator('.menu [role=menuitem]').allInnerTexts(), ['System Monitor']); await page.keyboard.press('Enter'); await win(page, 'monitor').waitFor(); await shut('monitor');
    await icon(page, 'Settings.desktop').count().then(async n => { if (n) { await icon(page, 'Settings.desktop').click(); await page.keyboard.press('Delete'); await icon(page, 'Settings.desktop').waitFor({ state: 'detached' }); } });
    await page.click('.launcher'); await choose(page, page.locator('.menu [role=menuitem]:has-text("Settings")'), 'Add to desktop'); await icon(page, 'Settings.desktop').waitFor(); await page.keyboard.press('Escape'); await icon(page, 'Settings.desktop').dblclick(); await win(page, 'settings').waitFor(); await shut('settings');
    fs.mkdirSync(disk('.local/share/applications'), { recursive: true }); fs.copyFileSync(disk('Desktop/hello.desktop'), disk('.local/share/applications/hello.desktop')); await page.click('.launcher'); await page.locator('.menu [role=menuitem]:has-text("Say hello")').waitFor(); await page.keyboard.press('Escape');
  });
  test('pictures open in the viewer, and what opens a type can be changed', async () => {
    const { page } = b; await files(page, '/home/user/Desktop/photos/deep'); await file(page, 'p.png').dblclick(); const v = win(page, 'viewer'); await until(() => v.locator('img').evaluate(i => i.naturalWidth === 8), 'the picture'); await shut('viewer', 'files');
    await icon(page, 'brief.md').dblclick(); await win(page, 'editor').waitFor(); await shut('editor'); await choose(page, icon(page, 'brief.md'), 'Properties'); await win(page, 'properties').getByLabel('Opens with').selectOption({ label: 'Say hello' }); await win(page, 'properties').getByRole('button', { name: 'OK' }).click();
    await icon(page, 'brief.md').dblclick(); await win(page, 'terminal').waitFor(); await shut('terminal'); await choose(page, icon(page, 'brief.md'), 'Open with', 'Text Editor'); await win(page, 'editor').waitFor(); await shut('editor');
  });
  test('ZIP archives can be made and unpacked from the menu', async () => {
    const { page } = b; await choose(page, icon(page, 'photos'), 'Compress to ZIP'); await icon(page, 'photos.zip').waitFor(); await choose(page, icon(page, 'photos.zip'), 'Extract here'); await until(() => has('Desktop/photos (copy)/deep/p.png') || has('Desktop/photos 2/deep/p.png'), 'the unpacked folder'); await until(() => has('Desktop/photos 2/big.bin') && fs.statSync(disk('Desktop/photos 2/big.bin')).size === 3 << 20, 'all of it');
  });
  test('the keyboard is enough for the menu', async () => {
    const { page } = b; await icon(page, 'brief.md').click(); await page.keyboard.press('Shift+F10'); await page.locator('.context').waitFor(); await page.keyboard.press('End'); assert.equal(await page.evaluate(() => document.activeElement.querySelector('.label').textContent), 'Properties'); await page.keyboard.press('Escape'); await page.locator('.context').waitFor({ state: 'detached' }); assert.equal(await icon(page, 'brief.md').getAttribute('aria-selected'), 'true');
  });
});
