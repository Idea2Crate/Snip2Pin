import assert from 'node:assert/strict';
import {translations} from './i18n.mjs';
import {assertClipboardIsolated, checkLicenseLinks, copyPinText, demoUrl, drag, inspect, launchBrowser, openVirtualDesktopPage, resetDemo, settle, waitForCapture, waitForDesktopApp, waitForKey, waitForPin} from './helpers.mjs';

const bundle = process.env.SNIP2PIN_BUNDLE;
const site = process.argv.includes('--site');
if (!site) assert.ok(bundle, 'Set SNIP2PIN_BUNDLE to an installable Snip2Pin package');
const browser = await launchBrowser();
const notesId = 'org.idea2crate.notes';
const snipId = 'io.github.snip2pin.snip2pin';
try {
  const page = await browser.newPage({
    viewport: {width: 1440, height: 900}, locale: 'en-US', colorScheme: 'light',
    userAgent: 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 Chrome/131.0.0.0 Safari/537.36',
  });
  page.setDefaultTimeout(15000);
  // A startup app can replace its package icon before the first user interaction.
  await page.addInitScript(id => {
    const observer = new MutationObserver(() => {
      const image = document.querySelector(`#dock button[data-app-id="${id}"] img`);
      if (!image) return;
      window.firstSnipIcon = image;
      observer.disconnect();
    });
    observer.observe(document, {childList: true, subtree: true});
  }, snipId);
  await openVirtualDesktopPage(page, demoUrl());
  const dockSnip = page.locator(`#dock button[data-app-id="${snipId}"]`);
  if (site) {
    await dockSnip.waitFor();
    await page.locator('#version').click();
    await page.locator('#about[open]').waitFor();
    await checkLicenseLinks(page);
    const releases = 'https://github.com/Idea2Crate/Snip2Pin/releases';
    assert.equal(await page.getByRole('link', {name: 'All releases and prereleases'}).getAttribute('href'), releases);
    assert.equal(await page.getByRole('link', {name: 'Download stable'}).getAttribute('href'), `${releases}/latest`);
    await page.keyboard.press('Escape');
  }

  await page.locator(`#dock button[data-app-id="${notesId}"]`).click();
  const notes = await waitForDesktopApp(page, notesId);
  const canvas = await notes.frame.surface().boundingBox();
  const [left, top] = notes.main.bounds;
  const start = [canvas.x + left + 80, canvas.y + top + 11];
  const dropX = start[0] - 335;
  // Wait for the worker to paint the drop before pointerleave.
  await drag(page, start, [dropX, start[1]], ([x], after = -1) =>
    notes.frame.waitForSnapshot(({frame, pointer, zoom_factor: zoom}) =>
      frame > after && pointer && Math.abs(canvas.x + pointer.position[0] * zoom - x) <= 1));
  const moved = (await notes.frame.snapshot()).windows.find(window => window.id === notes.main.id);
  assert.ok(moved && moved.bounds[0] < left - 100, 'Notes moves independently on the desktop');
  const editor = await waitForKey(notes.frame, 'NoteText');
  await editor.fill('HELLO NOTES');
  const [noteX, noteY] = (await editor.read()).bounds;

  if (!site) {
    await page.locator('#package').setInputFiles(bundle);
    await page.locator('#install-confirm').click();
  }
  await dockSnip.waitFor();
  const packageIcon = await page.evaluate(async () => {
    const image = window.firstSnipIcon;
    await image.decode();
    return image.getAttribute('src');
  });
  assert.match(packageIcon, site ? /\/icon\.png$/ : /^blob:/);
  await dockSnip.click();
  const snip = await waitForDesktopApp(page, snipId);
  const {main} = snip;
  assert.notEqual(await notes.frame.address(), await snip.frame.address());
  assert.equal(await page.locator('iframe').count(), 0);
  const dockIcon = dockSnip.locator('img[src^="data:"]');
  await dockIcon.waitFor();
  const runtimeIcon = await dockIcon.getAttribute('src');
  await (await waitForKey(snip.frame, 'Icon')).click();
  await (await waitForKey(snip.frame, 'LineIcon')).click();
  await (await waitForKey(snip.frame, 'Icon')).click();
  await (await waitForKey(snip.frame, 'MetalIcon')).click();
  await page.waitForFunction(([id, previous]) => {
    const icon = document.querySelector(`#dock button[data-app-id="${id}"] img`)?.src;
    return icon?.startsWith('data:') && icon !== previous;
  }, [snipId, runtimeIcon]);
  assert.equal(await page.locator(`#icons button[data-app-id="${snipId}"]`)
    .locator('img').getAttribute('src'), await dockIcon.getAttribute('src'));
  // Shift turns Digit2 into "@". The packaged Mac shortcut needs the physical key.
  await snip.frame.surface().focus();
  await page.keyboard.press('Meta+Shift+Digit2');
  const allow = page.locator(`#capture-permission[data-app-id="${snipId}"] button[value="allow"]`);
  await allow.waitFor();
  // Reading the prompt can take longer than a single canvas readback.
  await page.waitForTimeout(6000);
  await allow.click();
  await waitForCapture(snip);
  const [noteLeft, noteTop, noteRight, noteBottom] = moved.bounds;
  await page.mouse.click(canvas.x + (noteLeft + noteRight) / 2, canvas.y + (noteTop + noteBottom) / 2);
  const captured = await waitForPin(snip.frame, 1);
  const noteSize = [Math.round(noteRight) - Math.round(noteLeft), Math.round(noteBottom) - Math.round(noteTop)];
  assert.deepEqual(captured.clipboard_image_size, noteSize, 'The capture uses the Notes window bounds.');
  assert.ok(captured.windows.some(window => window.id === main.id));
  const pin = captured.windows.find(window => window.title === 'pin-1');
  const activeName = page.locator('#active-name');
  const windowMenu = page.locator('#active-menu');
  await activeName.click();
  await windowMenu.locator(`button[data-window-id="${pin.id}"]`).click();
  await snip.frame.waitForSnapshot((state, id) => state.focused_window === id, pin.id);
  await activeName.click();
  await windowMenu.locator(`button[data-window-id="${main.id}"]`).click();
  await snip.frame.waitForSnapshot((state, id) => state.focused_window !== id, pin.id);
  const [x0, y0, x1, y1] = pin.bounds;
  await page.mouse.click(canvas.x + (x0 + x1) / 2, canvas.y + (y0 + y1) / 2, {button: 'right'});
  await copyPinText(snip.frame);
  await (await waitForKey(snip.frame, 'ChangeShortcut')).click();
  await waitForKey(snip.frame, 'RecordShortcut');
  const {bounds: [, mainTop, mainRight]} = (await inspect(snip.frame)).windows.find(window => window.id === main.id);
  await page.mouse.click(canvas.x + mainRight - 13, canvas.y + mainTop + 13);
  const closed = await snip.frame.waitForSnapshot((state, id) => !state.windows.some(window => window.id === id), main.id);
  assert.deepEqual(closed.windows.find(window => window.id === pin.id), pin);
  await dockSnip.click();
  await waitForKey(snip.frame, 'Capture');

  await resetDemo(snip);
  const reset = await snip.frame.waitForSnapshot(state => state.windows.length > 0);
  assert.deepEqual(reset.windows.map(window => window.title), [main.title], 'Reset restores only the main window.');
  assert.equal(reset.clipboard_image_size, null);
  assert.equal(reset.clipboard_has_text, true, 'Resetting the app preserves the desktop clipboard.');

  const desktop = await page.locator('#desktop').boundingBox();
  const corner = [desktop.x + 24, desktop.y + desktop.height - 120];
  const clip = {x: corner[0] + 16, y: corner[1] + 16, width: 48, height: 24};
  const visible = await page.screenshot({clip});
  await (await waitForKey(snip.frame, 'Capture')).click();
  await waitForCapture(snip);
  await drag(page, corner, [corner[0] + 100, corner[1] + 72]);
  await waitForPin(snip.frame, 1);
  await settle(snip.frame);
  assert.deepEqual((await inspect(snip.frame)).clipboard_image_size, [100, 72]);
  assert.ok((await page.screenshot({clip})).equals(visible), 'The captured wallpaper matches the visible desktop.');

  // A small crop of the first line leaves the rest of Notes directly under the OCR hint.
  await (await waitForKey(snip.frame, 'Capture')).click();
  await waitForCapture(snip);
  const x = canvas.x + noteX;
  const y = canvas.y + noteY;
  await drag(page, [x - 4, y - 3], [x + 115, y + 30]);
  await waitForPin(snip.frame, 2);
  await settle(snip.frame);
  const outside = {x: x + 132, y: y + 19, width: 78, height: 17};
  const background = await page.screenshot({clip: outside});
  async function waitForHint(expected) {
    const deadline = performance.now() + 5000;
    do {
      const visible = !(await page.screenshot({clip: outside})).equals(background);
      if (visible === expected) return;
    } while (performance.now() < deadline);
    assert.fail(`OCR hint should ${expected ? 'appear outside the pin' : 'disappear on leave'}`);
  }
  await page.mouse.move(x + 25, y + 9);
  await waitForHint(true);
  const hovered = await inspect(snip.frame);
  const message = translations('en-US').SelectImageTextHint.replace('{value}', 'Option');
  const hint = hovered.controls.find(c => c.label === message);
  const smallPin = hovered.windows.find(w => w.title === 'pin-2');
  assert.ok(hint && hint.bounds[2] > smallPin.bounds[2], 'The full OCR label extends past the pin');
  assert.equal(hint.window, null, 'The hint belongs to the desktop overlay');
  await page.keyboard.press('Meta+Shift+Digit2');
  await waitForCapture(snip);
  await page.keyboard.press('Escape');
  await waitForKey(snip.frame, 'Capture');
  await settle(snip.frame);
  await waitForHint(false);

  await page.mouse.move(x + 21, y + 10);
  await waitForHint(true);
  await page.keyboard.press('Meta+Shift+Digit2');
  await waitForCapture(snip);
  assert.ok((await page.screenshot({clip: outside})).equals(background), 'The selection excludes the hint');
  await drag(page, [outside.x - 6, outside.y - 6],
    [outside.x + outside.width + 24, outside.y + outside.height + 24]);
  await waitForPin(snip.frame, 3);
  await settle(snip.frame);
  assert.ok((await page.screenshot({clip: outside})).equals(background),
    'The capture must reproduce the pixels under the hint, without the hint itself.');
  await page.mouse.click(outside.x + 32, outside.y + 8);
  await waitForPin(snip.frame, 3, {focused: true});
  await page.keyboard.press('Escape');
  await waitForPin(snip.frame, 3, {present: false});
  await page.mouse.move(x + 25, y + 9);
  await waitForHint(true);
  const point = [outside.x + 10, outside.y + 5];
  // Check before moving the cursor, which may itself dismiss the hint.
  assert.equal(await page.evaluate(([x, y]) => document.elementFromPoint(x, y)?.dataset.appId, point),
    notesId, 'A visible hint passes pointer input to Notes');
  await page.mouse.click(...point);
  await notes.frame.waitForSnapshot(state => state.controls.some(c => c.key === 'NoteText' && c.focused));
  await waitForHint(false);
  await page.keyboard.insertText('!');
  await notes.frame.waitForSnapshot(state => state.controls.some(c => c.key === 'NoteText' && c.value?.includes('!')));
  await dockSnip.click();
  await assertClipboardIsolated(snip.frame);
  await activeName.click();
  await windowMenu.locator('#close-app').click();
  await snip.frame.surface().waitFor({state: 'detached'});
  const restored = dockSnip.locator(`img[src="${packageIcon}"]`);
  await restored.waitFor();
  await restored.evaluate(image => image.decode());
  console.log('PASS: package icons, Mac screenshot shortcut, delayed permission, Notes and wallpaper captures, and OCR hints during cancellation, capture and click-through.');
} finally {
  await browser.close();
}
