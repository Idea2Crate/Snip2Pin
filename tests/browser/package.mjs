import assert from 'node:assert/strict';
import {assertClipboardIsolated, click, demoUrl, drag, inspect, launchBrowser, openVirtualDesktopPage, settle, startCapture, waitForControl, waitForDemo, waitForPin} from './helpers.mjs';
import {translations} from './i18n.mjs';

const url = demoUrl();
const locale = 'en-US';
const text = translations(locale);
const browser = await launchBrowser();
try {
  const page = await browser.newPage({viewport: {width: 1400, height: 900}, locale});
  let wasmRequests = 0;
  page.on('request', request => {
    if (new URL(request.url()).pathname.endsWith('.wasm')) wasmRequests++;
  });
  await openVirtualDesktopPage(page, url);
  await page.getByRole('navigation', {name: 'Dock'}).getByRole('button', {name: 'Snip2Pin in Dock'}).click();
  const guest = await page.locator('iframe[title="Snip2Pin"]').elementHandle();
  const frame = await waitForDemo(page, await guest.contentFrame());
  await page.waitForFunction(() => document.querySelector('iframe[title="Snip2Pin"]').style.clipPath.startsWith('path'));
  const demo = {page, frame};
  const desktop = await inspect(frame);
  const heading = desktop.controls.find(control => control.label === text.Heading);
  assert.ok(heading, 'the application heading is available to capture');
  await startCapture(demo, text.Capture, {grantDesktop: true});
  const canvas = await frame.locator('canvas').boundingBox();
  const [left, top] = heading.bounds;
  const x = Math.round(canvas.x + left * desktop.zoom_factor) - 12;
  const y = Math.round(canvas.y + top * desktop.zoom_factor) - 8;
  await drag(page, [x, y], [x + 220, y + 110]);
  await waitForPin(frame, 1);
  assert.deepEqual((await inspect(frame)).clipboard_image_size, [220, 110]);
  await page.mouse.click(x + 110, y + 55, {button: 'right'});
  await settle(frame);
  await click(demo, text.MoreActions);
  await waitForControl(frame, text.CopyImageText, {enabled: true});
  await click(demo, text.CopyImageText);
  assert.ok((await inspect(frame)).clipboard_has_text);
  assert.equal(wasmRequests, 1, 'the OCR Worker reuses the compiled app module');
  await assertClipboardIsolated(frame);
  console.log('PASS: the Snip2Pin package pins a screenshot and recognizes text using its bundled OCR model');
} finally {
  await browser.close();
}
