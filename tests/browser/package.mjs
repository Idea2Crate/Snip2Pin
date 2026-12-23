import assert from 'node:assert/strict';
import {assertClipboardIsolated, copyPinText, demoUrl, drag, inspect, launchBrowser, openVirtualDesktopPage, waitForCapture, waitForDesktopApp, waitForKey, waitForPin} from './helpers.mjs';

const url = demoUrl();
const locale = 'en-US';
const browser = await launchBrowser();
try {
  const page = await browser.newPage({viewport: {width: 1400, height: 900}, locale});
  let wasmRequests = 0;
  page.on('request', request => {
    if (new URL(request.url()).pathname.endsWith('.wasm')) wasmRequests++;
  });
  await openVirtualDesktopPage(page, url);
  const demo = await waitForDesktopApp(page, 'io.github.snip2pin.snip2pin');
  const {frame} = demo;
  const desktop = await inspect(frame);
  const heading = await (await waitForKey(frame, 'Heading')).read();
  const capture = await waitForKey(frame, 'Capture');
  const {bounds} = await capture.read();
  assert.equal(bounds[2] - bounds[0], 390 - 2 * 24, 'the native width leaves both 24-point margins');
  assert.ok(demo.main.bounds[3] - demo.main.bounds[1] > 640, 'the title bar sits above the 640-point home view');
  await capture.click();
  await page.locator('#capture-permission[data-app-id="io.github.snip2pin.snip2pin"] button[value="allow"]').click();
  await waitForCapture(demo);
  const canvas = await frame.surface().boundingBox();
  const [left, top] = heading.bounds;
  const x = Math.round(canvas.x + left * desktop.zoom_factor) - 12;
  const y = Math.round(canvas.y + top * desktop.zoom_factor) - 8;
  await drag(page, [x, y], [x + 220, y + 110]);
  await waitForPin(frame, 1);
  assert.deepEqual((await inspect(frame)).clipboard_image_size, [220, 110]);
  await page.mouse.click(x + 110, y + 55, {button: 'right'});
  await copyPinText(frame);
  assert.equal(wasmRequests, 1, 'the OCR Worker reuses the compiled app module');
  await assertClipboardIsolated(frame);
  console.log('PASS: Snip2Pin opens automatically, pins a screenshot and recognizes text using its bundled OCR model');
} finally {
  await browser.close();
}
