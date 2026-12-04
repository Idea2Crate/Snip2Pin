import assert from 'node:assert/strict';
import {assertClipboardIsolated, click, control, demoUrl, drag, inspect, launchBrowser, openVirtualDesktopPage, resetDemo, settle, startCapture, waitForDemo, waitForControl, waitForPin} from './helpers.mjs';
import {translations} from './i18n.mjs';

const bundle = process.env.SNIP2PIN_BUNDLE;
assert.ok(bundle, 'Set SNIP2PIN_BUNDLE to an installable Snip2Pin package');
const browser = await launchBrowser();
try {
  const page = await browser.newPage({viewport: {width: 1440, height: 900}, locale: 'en-US', colorScheme: 'light'});
  page.setDefaultTimeout(15000);
  await openVirtualDesktopPage(page, demoUrl());
  const dock = page.getByRole('navigation', {name: 'Dock'});
  await dock.getByRole('button', {name: 'Notes in Dock'}).waitFor();

  async function open(name) {
    await dock.getByRole('button', {name: `${name} in Dock`}).click();
    const iframe = page.locator(`iframe[title="${name}"]`);
    const frame = await (await iframe.elementHandle()).contentFrame();
    await waitForDemo(page, frame);
    await page.waitForFunction(name =>
      document.querySelector(`iframe[title="${name}"]`).style.clipPath.startsWith('path'), name);
    return {page, frame};
  }

  const notes = await open('Notes');
  const noteState = await inspect(notes.frame);
  const note = noteState.windows.find(window => window.title === 'Notes');
  assert.ok(note);
  const canvas = await notes.frame.locator('canvas').boundingBox();
  const [left, top] = note.bounds;
  const start = [canvas.x + left + 80, canvas.y + top + 11];
  await drag(page, start, [start[0] - 335, start[1]]);
  await settle(notes.frame);
  const moved = (await inspect(notes.frame)).windows.find(window => window.title === 'Notes');
  assert.ok(moved.bounds[0] < left - 100, 'Notes moves independently on the desktop');

  await page.locator('#package').setInputFiles(bundle);
  await page.getByRole('dialog', {name: 'Install application'}).getByRole('button', {name: 'Install', exact: true}).click();
  const snip = await open('Snip2Pin');
  assert.notEqual(new URL(notes.frame.url()).origin, new URL(snip.frame.url()).origin);
  const en = translations('en-US');
  const dockIcon = dock.getByRole('button', {name: 'Snip2Pin in Dock'}).locator('img[src^="data:"]');
  await dockIcon.waitFor();
  const runtimeIcon = await dockIcon.getAttribute('src');
  await click(snip, en.Icon, 'ComboBox');
  await click(snip, en.LineIcon);
  await click(snip, en.Icon, 'ComboBox');
  await click(snip, en.MetalIcon);
  await page.waitForFunction(previous => {
    const icon = document.querySelector('#dock button[aria-label="Snip2Pin in Dock"] img')?.src;
    return icon?.startsWith('data:') && icon !== previous;
  }, runtimeIcon);
  assert.equal(await page.locator('#icons').getByRole('button', {name: 'Snip2Pin', exact: true})
    .locator('img').getAttribute('src'), await dockIcon.getAttribute('src'));
  await startCapture(snip, en.Capture, {grantDesktop: true});
  const [noteLeft, noteTop, noteRight, noteBottom] = moved.bounds;
  await page.mouse.click(canvas.x + (noteLeft + noteRight) / 2, canvas.y + (noteTop + noteBottom) / 2);
  await waitForPin(snip.frame, 1);
  const captured = await inspect(snip.frame);
  const [width, height] = captured.clipboard_image_size;
  const noteSize = [Math.round(noteRight) - Math.round(noteLeft), Math.round(noteBottom) - Math.round(noteTop)];
  assert.deepEqual([width, height], noteSize, 'The capture uses the Notes window bounds.');
  assert.ok(captured.windows.some(window => window.title === 'Snip2Pin'));
  const pin = captured.windows.find(window => window.title === 'pin-1');
  const activeName = page.locator('#active-name');
  const windowMenu = page.locator('#active-menu');
  await activeName.click();
  await windowMenu.getByRole('button', {name: 'pin-1', exact: true}).click();
  await snip.frame.waitForFunction(id =>
    window.idea2crateVirtualDesktop.snapshot().focused_window === id, pin.id);
  await activeName.click();
  await windowMenu.getByRole('button', {name: 'Snip2Pin', exact: true}).click();
  await snip.frame.waitForFunction(id =>
    window.idea2crateVirtualDesktop.snapshot().focused_window !== id, pin.id);
  const [x0, y0, x1, y1] = pin.bounds;
  await page.mouse.click(canvas.x + (x0 + x1) / 2, canvas.y + (y0 + y1) / 2, {button: 'right'});
  await click(snip, en.MoreActions);
  await waitForControl(snip.frame, en.CopyImageText, {enabled: true});
  await click(snip, en.CopyImageText);
  assert.ok((await inspect(snip.frame)).clipboard_has_text);
  await click(snip, en.ChangeShortcut, 'Link');
  await waitForControl(snip.frame, en.RecordShortcut);
  await control(snip.frame, 'Button', 'Close window', {window: 'Snip2Pin'}).click();
  await snip.frame.waitForFunction(() => !window.idea2crateVirtualDesktop.snapshot().windows.some(window => window.title === 'Snip2Pin'));
  assert.deepEqual((await inspect(snip.frame)).windows.find(window => window.title === 'pin-1'), pin);
  await dock.getByRole('button', {name: 'Snip2Pin in Dock'}).click();
  await waitForControl(snip.frame, en.Capture, {enabled: true});

  await resetDemo(snip);
  const reset = await inspect(snip.frame);
  assert.ok(!reset.windows.some(window => window.title.startsWith('pin-')));
  assert.equal(reset.clipboard_image_size, null);
  assert.equal(reset.clipboard_has_text, false);

  const desktop = await page.locator('#desktop').boundingBox();
  const corner = [desktop.x + 24, desktop.y + desktop.height - 120];
  const clip = {x: corner[0] + 16, y: corner[1] + 16, width: 48, height: 24};
  const visible = await page.screenshot({clip});
  await startCapture(snip, en.Capture);
  await drag(page, corner, [corner[0] + 100, corner[1] + 72]);
  await waitForPin(snip.frame, 1);
  await settle(snip.frame);
  assert.deepEqual((await inspect(snip.frame)).clipboard_image_size, [100, 72]);
  assert.ok((await page.screenshot({clip})).equals(visible), 'The captured wallpaper matches the visible desktop.');
  await assertClipboardIsolated(snip.frame);
  await activeName.click();
  await windowMenu.getByRole('button', {name: 'Close application', exact: true}).click();
  await page.locator('iframe[title="Snip2Pin"]').waitFor({state: 'detached'});
  await dock.getByRole('button', {name: 'Snip2Pin in Dock'}).locator('img[src^="blob:"]').waitFor();
  console.log('PASS: Snip2Pin updates its icon, captures Notes and the desktop wallpaper, and restores its package icon on close.');
} finally {
  await browser.close();
}
