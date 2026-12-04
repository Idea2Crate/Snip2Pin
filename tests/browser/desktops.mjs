import assert from 'node:assert/strict';
import {assertClipboardIsolated, demoUrl, drag, inspect, launchBrowser, openDemo, resetDemo, settle, startCapture, waitForPin} from './helpers.mjs';
import {translations} from './i18n.mjs';

const url = demoUrl();
const cases = [
  {size: [180, 120], scale: 1, locale: 'en-US'},
  {size: [190, 125], scale: 2, locale: 'zh-CN'},
];

async function captureLabelInk(app) {
  const state = await inspect(app.frame);
  const {bounds} = state.controls.find(control => control.role === 'Button' && control.label === app.text.Capture);
  const canvas = await app.frame.locator('canvas').boundingBox();
  const [left, top, right, bottom] = bounds.map(point => Math.round(point * state.zoom_factor));
  const png = await app.page.screenshot({clip: {
    x: Math.round(canvas.x) + left, y: Math.round(canvas.y) + top,
    width: right - left, height: bottom - top,
  }});
  return app.page.evaluate(async bytes => {
    const bitmap = await createImageBitmap(new Blob([new Uint8Array(bytes)]));
    const {width, height} = bitmap;
    const draw = new OffscreenCanvas(width, height).getContext('2d');
    draw.drawImage(bitmap, 0, 0);
    bitmap.close();
    const {data} = draw.getImageData(0, 0, width, height);
    const start = 4 * (Math.floor(height / 2) * width + 5);
    const background = data.slice(start, start + 3);
    let ink = 0;
    for (let y = 8; y < height - 8; y++) {
      for (let x = 8; x < width - 8; x++) {
        const pixel = 4 * (y * width + x);
        if (background.some((channel, index) => Math.abs(channel - data[pixel + index]) > 36)) ink++;
      }
    }
    return ink;
  }, Array.from(png));
}

async function readEdge(app, x, y, height) {
  const png = await app.page.screenshot({clip: {x: x - 2, y, width: 2, height}});
  return app.page.evaluate(async bytes => {
    const image = await createImageBitmap(new Blob([new Uint8Array(bytes)]));
    const canvas = new OffscreenCanvas(image.width, image.height);
    const ctx = canvas.getContext('2d');
    ctx.drawImage(image, 0, 0);
    image.close();
    return [
      Array.from(ctx.getImageData(canvas.width - 1, 0, 1, canvas.height).data),
      Array.from(ctx.getImageData(0, 0, canvas.width - 1, canvas.height).data),
    ];
  }, Array.from(png));
}

async function capturePin(app, id, [left, top]) {
  const {x, y} = await app.frame.locator('canvas').boundingBox();
  const [width, height] = app.size;
  const sample = () => readEdge(app, x + left, y + top + 12, height - 24);
  const borderBefore = id === 1 ? await sample() : null;
  await startCapture(app, app.text.Capture);
  await drag(app.page, [x + left, y + top], [x + left + width, y + top + height]);
  const title = `pin-${id}`;
  await waitForPin(app.frame, id);
  const state = await inspect(app.frame);
  assert.deepEqual(state.clipboard_image_size, app.pixelSize);
  assert.deepEqual(state.windows.find(window => window.title === title).bounds,
    [left, top, left + width, top + height]);
  if (borderBefore) {
    await app.page.mouse.move(x + left + width + 20, y + top + height + 20);
    const [edge, outside] = await sample();
    assert.notDeepEqual(edge, borderBefore[0], 'the pin border is outside its content');
    assert.deepEqual(outside, borderBefore[1], `border is one physical pixel wide at ${app.scale}x`);
  }
}

async function resizeDuringCapture(app) {
  const {page, frame, text} = app;
  const snapshot = await inspect(frame);
  const pin = snapshot.windows.find(window => window.title === 'pin-1');

  await startCapture(app, text.Capture);
  const viewport = page.viewportSize();
  await page.setViewportSize({width: viewport.width - 48, height: viewport.height - 32});
  await frame.waitForFunction(([width, height, capture]) => {
    const {bounds, controls} = window.idea2crateVirtualDesktop.snapshot();
    return bounds[2] - bounds[0] === width && bounds[3] - bounds[1] === height
      && controls.some(control => control.label === capture && !control.disabled);
  }, [snapshot.bounds[2] - snapshot.bounds[0] - 48, snapshot.bounds[3] - snapshot.bounds[1] - 32, text.Capture]);
  const after = await inspect(frame);
  assert.deepEqual(after.windows.find(window => window.title === 'pin-1'), pin);
  assert.deepEqual(after.clipboard_image_size, app.pixelSize);
}

const browsers = new Map();
try {
  for (const scale of new Set(cases.map(test => test.scale))) {
    // Keep the browser's physical canvas size in sync with its emulated DPR.
    browsers.set(scale, await launchBrowser([`--force-device-scale-factor=${scale}`]));
  }
  const apps = await Promise.all(cases.map(async test => {
    const text = translations(test.locale);
    const context = await browsers.get(test.scale).newContext({
      viewport: {width: 1540, height: 1040}, locale: test.locale, colorScheme: 'light', deviceScaleFactor: test.scale,
    });
    const app = await openDemo(await context.newPage(), url);
    const state = await inspect(app.frame);
    assert.equal(state.clipboard_image_size, null);
    const main = state.windows.find(window => window.title === 'Snip2Pin');
    assert.ok(main && state.controls.some(control => control.label === text.Capture && control.window === main.id),
      'Snip2Pin opens automatically with its controls in its own desktop window');
    return {...test, ...app, text, pixelSize: test.size.map(side => side * test.scale)};
  }));

  await Promise.all(apps.map(async app => {
    const ink = await captureLabelInk(app);
    assert.ok(ink > 25, 'the capture button starts with visible text');
    await capturePin(app, 1, [710, 220]);
    await settle(app.frame);
    assert.ok(await captureLabelInk(app) >= ink / 2, 'the capture button keeps its visible text while a pin is open');
    await resizeDuringCapture(app);
    await capturePin(app, 2, [900, 350]);
    await assertClipboardIsolated(app.frame);
  }));

  const [reset, untouched] = apps;
  await resetDemo(reset);
  const cleared = await inspect(reset.frame);
  assert.equal(cleared.clipboard_image_size, null);
  assert.ok(!cleared.windows.some(window => window.title.startsWith('pin-')));
  const state = await inspect(untouched.frame);
  assert.deepEqual(state.clipboard_image_size, untouched.pixelSize);
  assert.deepEqual(state.windows.map(window => window.title).filter(title => title.startsWith('pin-')).sort(),
    ['pin-1', 'pin-2']);
  console.log('PASS: automatic launch, physical pin borders, viewport resizing and isolation at 1x and 2x');
} finally {
  await Promise.all([...browsers.values()].map(browser => browser.close()));
}
