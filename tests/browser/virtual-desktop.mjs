import assert from 'node:assert/strict';
import {assertClipboardIsolated, click, control, demoUrl, drag, inspect, launchBrowser, openDemo, resetDemo, settle, startCapture, waitForDemo, waitForControl, waitForPin} from './helpers.mjs';
import {translations} from './i18n.mjs';

// The application owns integration checks; the reusable crate tests only its own demo.
const url = demoUrl();
const browser = await launchBrowser();
const errors = [];
const en = translations('en-US');
const zh = translations('zh-CN');
const withValue = (template, value) => template.replace('{value}', () => String(value));

function openObservedDemo(page) {
  page.on('pageerror', error => errors.push(String(error)));
  return openDemo(page, url);
}

async function pressAndRepeat({page, frame}, key) {
  await page.keyboard.down(key);
  await settle(frame);
  await page.keyboard.down(key);
  await settle(frame);
  await page.keyboard.up(key);
}

async function pinBounds(frame, id) {
  return (await inspect(frame)).windows.find(window => window.title === `pin-${id}`).bounds;
}

async function waitForPinBounds(frame, id, bounds) {
  const observed = await frame.waitForFunction(({title, bounds}) =>
    window.idea2crateVirtualDesktop.snapshot().windows.some(window =>
      window.title === title && bounds.every((edge, index) => window.bounds[index] === edge)),
  {title: `pin-${id}`, bounds}, {timeout: 5000});
  await observed.dispose();
}

async function waitForClipboardImage(frame, width, height) {
  const observed = await frame.waitForFunction(([width, height]) => {
    const size = window.idea2crateVirtualDesktop.snapshot().clipboard_image_size;
    return size?.[0] === width && size[1] === height;
  }, [width, height], {timeout: 5000});
  await observed.dispose();
}

async function annotation(frame) {
  return (await inspect(frame)).controls.find(control => control.role === 'MultilineTextInput');
}

function loseWebGl(canvas) {
  const gl = canvas.getContext('webgl2') ?? canvas.getContext('webgl');
  gl.getExtension('WEBGL_lose_context').loseContext();
}

async function openAnnotation({page, frame}, point) {
  await page.mouse.dblclick(...point);
  await settle(frame);
  return annotation(frame);
}

async function tabTo({page, frame}, label, role = 'Button') {
  const {controls} = await inspect(frame);
  for (let index = 0; index <= controls.length; index++) {
    const control = (await inspect(frame)).controls.find(control =>
      control.label === label && control.role === role && control.focused);
    if (control) return control;
    await page.keyboard.press('Tab');
    await settle(frame);
  }
  assert.fail(`Tab did not reach ${label}`);
}

async function verifyAbandonedRecognition(url, viewport) {
  const context = await browser.newContext({viewport, locale: 'en-US', colorScheme: 'light'});
  try {
    const page = await context.newPage();
    await page.addInitScript(() => {
      const key = 'snip2pin-test-delayed-recognition';
      if (sessionStorage.getItem(key)) return;
      window.Worker = class extends Worker {
        postMessage(...args) {
          if (sessionStorage.getItem(key)) {
            super.postMessage(...args);
          } else {
            sessionStorage.setItem(key, 'true');
            window.releaseRecognition = () => super.postMessage(...args);
          }
        }
      };
    });
    const demo = await openDemo(page, url);
    const {frame} = demo;
    const {x, y, width, height} = await frame.locator('canvas').boundingBox();
    const label = (await inspect(frame)).controls.find(control => control.label === en.Heading);
    assert.ok(label);
    const [left, top, right, bottom] = label.bounds;
    const capture = async id => {
      await startCapture(demo, en.Capture);
      await drag(page, [x + left - 14, y + top - 8], [x + right + 18, y + bottom + 36]);
      await waitForPin(frame, id);
    };

    await capture(1);
    await page.mouse.click(x + (left + right) / 2, y + (top + bottom) / 2, {button: 'right'});
    await click(demo, en.MoreActions);
    assert.ok((await inspect(frame)).controls.some(control =>
      control.label === en.RecognizingImageText && control.disabled));
    await page.keyboard.press('Escape');
    await settle(frame);
    await capture(2);
    await page.mouse.click(x + width - 24, y + height - 24);
    await settle(frame);
    await page.keyboard.press('Escape');
    await settle(frame);
    assert.equal((await inspect(frame)).windows.filter(window => window.title.startsWith('pin-')).length, 2,
      'Escape leaves both pins open with focus on the desktop');
    await click(demo, withValue(en.LocatePin, 1));
    await page.keyboard.press('Escape');
    await waitForPin(frame, 1, {present: false});
    await frame.evaluate(() => window.releaseRecognition());
    const copyRecognized = async () => {
      await page.mouse.click(x + (left + right) / 2, y + (top + bottom) / 2, {button: 'right'});
      await click(demo, en.MoreActions);
      await waitForControl(frame, en.CopyImageText, {enabled: true});
      await click(demo, en.CopyImageText);
      assert.ok((await inspect(frame)).clipboard_has_text, 'the new pin can copy its recognized text');
    };
    await copyRecognized();
    await click(demo, en.Close);
    assert.ok((await inspect(frame)).clipboard_has_text, 'closing the last pin preserves copied text');

    await capture(3);
    await copyRecognized();
    await click(demo, en.EditImage);
    await waitForControl(frame, en.DoneEditing);
    await resetDemo(demo);
    const reset = await inspect(frame);
    assert.ok(!reset.windows.some(window => window.title.startsWith('pin-')));
    assert.ok(!reset.controls.some(control => control.label === en.DoneEditing));
    assert.equal(reset.clipboard_has_text, false);
    await capture(1);
    await copyRecognized();
    await assertClipboardIsolated(frame);
  } finally {
    await context.close();
  }
}

async function verifyImageText(url, viewport) {
  const context = await browser.newContext({viewport, locale: 'en-US', colorScheme: 'light', hasTouch: true});
  try {
    const requests = [];
    await context.route('**/*', async route => {
      const target = new URL(route.request().url());
      if (route.request().method() === 'GET') requests.push(target);
      if (target.origin !== url.origin) return route.abort();
      return route.continue();
    });
    const page = await context.newPage();
    let recognitionWorkers = 0;
    page.on('worker', worker => {
      if (new URL(worker.url()).pathname.endsWith('/i2app-threads.mjs')) recognitionWorkers++;
    });
    await page.addInitScript(() => {
      let rejectNext = true;
      let holdNext = true;
      window.Worker = class extends Worker {
        constructor(...args) {
          if (rejectNext) {
            rejectNext = false;
            throw new Error('test: could not start the background thread');
          }
          super(...args);
        }

        postMessage(...args) {
          if (holdNext) {
            holdNext = false;
            window.resumeRecognition = () => super.postMessage(...args);
          } else {
            super.postMessage(...args);
          }
        }
      };
    });
    const demo = await openDemo(page, url);
    const {frame} = demo;
    const {x, y} = await frame.locator('canvas').boundingBox();
    const label = (await inspect(frame)).controls.find(control => control.label === en.Heading);
    assert.ok(label, 'the application heading is available to capture');
    assert.deepEqual(page.workers(), [], 'opening the demo does not start OCR');
    const [left, top, right, bottom] = label.bounds;
    await startCapture(demo, en.Capture);
    await drag(page, [x + left - 14, y + top - 8], [x + right + 18, y + bottom + 36]);
    await waitForPin(frame, 1);
    assert.ok((await inspect(frame)).clipboard_image_size, 'OCR failure preserves the captured image');
    const pin = await pinBounds(frame, 1);
    const line = y + (top + bottom) / 2;
    const from = [x + left + 1, line];
    const to = [x + right + 7, line];
    await page.mouse.click(...from, {button: 'right'});
    await settle(frame);
    await click(demo, en.MoreActions);
    await waitForControl(frame, en.RetryImageText, {enabled: true, timeout: 5000});
    await click(demo, en.RetryImageText);
    await page.mouse.move(...from);
    await frame.waitForFunction(() => getComputedStyle(document.querySelector('canvas')).cursor === 'progress');
    await frame.evaluate(() => window.resumeRecognition());
    await frame.waitForFunction(() => getComputedStyle(document.querySelector('canvas')).cursor === 'text',
      null, {timeout: 15000});
    await page.keyboard.down('Alt');
    await drag(page, from, to);
    await page.keyboard.up('Alt');
    await settle(frame);
    await page.keyboard.press('ControlOrMeta+c');
    await frame.waitForFunction(() => window.idea2crateVirtualDesktop.snapshot().clipboard_has_text, null, {timeout: 5000});
    assert.deepEqual(await pinBounds(frame, 1), pin, 'Alt selection preserves the unlocked pin position');

    // An ordinary drag on the same text still moves the unlocked image.
    await drag(page, from, [from[0] + 60, from[1]]);
    const moved = await pinBounds(frame, 1);
    assert.ok(moved[0] > pin[0], 'ordinary dragging moves an unlocked pin even on text');
    await click(demo, en.Lock);
    const offset = moved[0] - pin[0];
    await page.mouse.click(from[0] + offset, y + pin[3] - 4);
    await page.keyboard.press('ControlOrMeta+c');
    await frame.waitForFunction(() => window.idea2crateVirtualDesktop.snapshot().clipboard_image_size);
    const imageSize = (await inspect(frame)).clipboard_image_size;
    const touch = await context.newCDPSession(page);
    await touch.send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: [{x: from[0] + offset, y: from[1]}]});
    await settle(frame);
    await touch.send('Input.dispatchTouchEvent', {type: 'touchMove', touchPoints: [{x: to[0] + offset, y: to[1]}]});
    await settle(frame);
    await touch.send('Input.dispatchTouchEvent', {type: 'touchCancel', touchPoints: []});
    await page.keyboard.press('ControlOrMeta+c');
    await settle(frame);
    assert.deepEqual((await inspect(frame)).clipboard_image_size, imageSize,
      'cancelling touch selection leaves Ctrl/Cmd+C available for copying the image');

    await drag(page, [from[0] + offset, from[1]], [to[0] + offset, to[1]]);
    await settle(frame);
    await page.keyboard.press('ControlOrMeta+c');
    await frame.waitForFunction(() => window.idea2crateVirtualDesktop.snapshot().clipboard_has_text, null, {timeout: 5000});
    assert.deepEqual(await pinBounds(frame, 1), moved, 'locked text selection leaves the pin in place');
    const textPoint = [from[0] + offset, from[1]];
    for (const clicks of [2, 3]) {
      await page.mouse.click(textPoint[0], y + pin[3] - 4);
      await settle(frame);
      await page.keyboard.press('ControlOrMeta+c');
      await frame.waitForFunction(() => window.idea2crateVirtualDesktop.snapshot().clipboard_image_size);
      for (let index = 0; index < clicks; index++) await page.mouse.click(...textPoint);
      await settle(frame);
      await page.keyboard.press('ControlOrMeta+c');
      await frame.waitForFunction(() => window.idea2crateVirtualDesktop.snapshot().clipboard_has_text,
        null, {timeout: 5000});
    }
    await page.mouse.click(textPoint[0], y + pin[3] - 4);
    await settle(frame);
    await page.keyboard.press('ControlOrMeta+c');
    await frame.waitForFunction(() => window.idea2crateVirtualDesktop.snapshot().clipboard_image_size);
    await page.mouse.click(...textPoint, {button: 'right'});
    await settle(frame);
    await click(demo, en.MoreActions);
    await click(demo, en.CopyImageText);
    await frame.waitForFunction(() => window.idea2crateVirtualDesktop.snapshot().clipboard_has_text, null, {timeout: 5000});
    assert.equal((await inspect(frame)).clipboard_image_size, null, 'copying all text replaces the image clipboard');
    assert.deepEqual(await pinBounds(frame, 1), moved, 'copying all text preserves the locked pin');

    await click(demo, en.Unlock);
    const corner = [x + moved[2] - 1, y + moved[3] - 1];
    await page.mouse.move(...corner);
    await page.mouse.down();
    await settle(frame);
    await page.mouse.move(x + moved[0] - 8, corner[1]);
    await settle(frame);
    const narrow = await pinBounds(frame, 1);
    assert.deepEqual(narrow.slice(0, 2), moved.slice(0, 2), 'crossing the opposite edge keeps the window anchored');
    assert.ok(narrow[2] > narrow[0] && narrow[2] < moved[2], 'crossing the opposite edge keeps the image at a positive width');
    await page.mouse.move(corner[0] + 65, corner[1] + 18);
    await settle(frame);
    await page.mouse.up();
    await settle(frame);
    const resized = await pinBounds(frame, 1);
    assert.deepEqual(resized.slice(0, 2), moved.slice(0, 2));
    assert.ok(resized[2] > moved[2] && resized[3] > moved[3], 'the same resize gesture can return past its initial size');
    const center = [x + (resized[0] + resized[2]) / 2, y + (resized[1] + resized[3]) / 2];
    for (const label of [en.FlipHorizontal, en.FlipVertical]) {
      await page.mouse.click(...center, {button: 'right'});
      await settle(frame);
      await click(demo, en.MoreActions);
      await click(demo, label);
    }

    await page.mouse.click(...center);
    await page.keyboard.press('ControlOrMeta+c');
    await frame.waitForFunction(() => window.idea2crateVirtualDesktop.snapshot().clipboard_image_size);
    const reflected = ([px, py]) => [
      x + resized[2] - (px - x - pin[0]) * (resized[2] - resized[0]) / (pin[2] - pin[0]),
      y + resized[3] - (py - y - pin[1]) * (resized[3] - resized[1]) / (pin[3] - pin[1]),
    ];
    await page.mouse.move(...reflected(from));
    await frame.waitForFunction(() => getComputedStyle(document.querySelector('canvas')).cursor === 'text',
      null, {timeout: 5000});
    await page.keyboard.down('Alt');
    await drag(page, reflected(from), reflected(to));
    await page.keyboard.up('Alt');
    await page.keyboard.press('ControlOrMeta+c');
    await frame.waitForFunction(() => window.idea2crateVirtualDesktop.snapshot().clipboard_has_text, null, {timeout: 5000});
    assert.deepEqual(await pinBounds(frame, 1), resized, 'selection follows the flipped and resized image without moving it');

    const workersBeforeEdit = recognitionWorkers;
    await page.keyboard.press('e');
    await settle(frame);
    await click(demo, en.Crop);
    await drag(page, [x + resized[0] + 18, y + resized[1] + 16], [x + resized[2] - 18, center[1]]);
    await click(demo, en.DoneEditing);
    const croppedPin = await frame.waitForFunction(before =>
      window.idea2crateVirtualDesktop.snapshot().windows.some(window =>
        window.title === 'pin-1' && window.bounds[3] < before),
    resized[3], {timeout: 5000});
    await croppedPin.dispose();
    const cropped = await pinBounds(frame, 1);
    assert.ok(y + cropped[3] < reflected(from)[1],
      `the crop ${cropped} must exclude words at ${reflected(from)} in canvas at ${x},${y} (before: ${resized})`);
    const cropCenter = [x + (cropped[0] + cropped[2]) / 2, y + (cropped[1] + cropped[3]) / 2];
    await page.mouse.click(...cropCenter);
    await page.keyboard.press('ControlOrMeta+c');
    await frame.waitForFunction(() => window.idea2crateVirtualDesktop.snapshot().clipboard_image_size);
    await page.mouse.click(...cropCenter, {button: 'right'});
    await settle(frame);
    await click(demo, en.MoreActions);
    assert.ok((await inspect(frame)).controls.some(control =>
      (control.label === en.NoImageText && control.disabled) ||
      (control.label === en.CopyImageText && !control.disabled)),
    'the crop immediately reflects the already recognized visible text');
    assert.equal(recognitionWorkers, workersBeforeEdit, 'cropping does not dispatch a new OCR worker');
    await assertClipboardIsolated(frame);
    assert.ok(requests.every(request => request.origin === url.origin), 'OCR stays on the demo origin');
  } finally {
    await context.close();
  }
}

try {
  const viewport = {width: 1540, height: 1040};
  await verifyAbandonedRecognition(url, viewport);
  console.log('PASS: closed pins discard old OCR results, and new pins can recognize text after closing or resetting');
  await verifyImageText(url, viewport);
  console.log('PASS: a captured app heading supports OCR retry, selection, resize, flip and crop');
  const context = await browser.newContext({viewport,
    locale: 'zh-CN', timezoneId: 'UTC', colorScheme: 'light', hasTouch: true});
  const preview = await openObservedDemo(await context.newPage());
  const {page, frame} = preview;
  const {x, y} = await frame.locator('canvas').boundingBox();
  for (const [platform, key, label] of [
    ['Macintosh; Intel Mac OS X 10_15_7', 'Meta', 'Shift + Command + 2'],
    ['Windows NT 10.0; Win64; x64', 'Control', 'Shift + Ctrl + 2'],
  ]) {
    const keyboardPage = await browser.newPage({viewport, locale: 'en-US',
      userAgent: `Mozilla/5.0 (${platform}) AppleWebKit/537.36 Chrome/131.0.0.0 Safari/537.36`});
    const keyboardDemo = await openDemo(keyboardPage, url);
    const keyboardFrame = keyboardDemo.frame;
    assert.ok((await inspect(keyboardFrame)).controls.some(control => control.label === withValue(en.LocalShortcut, label)),
      `the app shows the browser's keyboard convention for ${platform}`);
    await keyboardFrame.locator('canvas').focus();
    await keyboardPage.keyboard.press(`${key}+Shift+2`);
    await keyboardFrame.waitForFunction(() => getComputedStyle(document.querySelector('canvas')).cursor === 'crosshair');
    const canvas = await keyboardFrame.locator('canvas').boundingBox();
    await drag(keyboardPage, [canvas.x + 700, canvas.y + 220], [canvas.x + 840, canvas.y + 320]);
    await waitForPin(keyboardFrame, 1);
    await click(keyboardDemo, en.Lock);
    assert.ok((await inspect(keyboardFrame)).controls.some(control => control.label === en.Unlock));
    await keyboardFrame.locator('canvas').focus();
    const lockedBounds = await pinBounds(keyboardFrame, 1);
    const focusedWindow = (await inspect(keyboardFrame)).focused_window;
    await keyboardPage.keyboard.press(`${key}+Alt+Shift+L`);
    await waitForControl(keyboardFrame, en.Lock);
    assert.deepEqual(await pinBounds(keyboardFrame, 1), lockedBounds);
    assert.equal((await inspect(keyboardFrame)).focused_window, focusedWindow);
    await click(keyboardDemo, en.ChangeShortcut, 'Link');
    await keyboardPage.keyboard.down(key);
    await settle(keyboardFrame);
    const recording = (await inspect(keyboardFrame)).controls;
    assert.ok(recording.some(control => control.label === en.RecordShortcut));
    assert.ok(!recording.some(control => control.label === en.ShortcutModifiers));
    await keyboardPage.keyboard.press('Shift+2');
    await keyboardPage.keyboard.up(key);
    await waitForControl(keyboardFrame, en.ShortcutConfirmed);
    await waitForControl(keyboardFrame, withValue(en.LocalShortcut, label));
    assert.notEqual(await keyboardFrame.locator('canvas').evaluate(canvas => getComputedStyle(canvas).cursor), 'crosshair');
    await click(keyboardDemo, en.Lock);
    await click(keyboardDemo, en.ChangeShortcut, 'Link');
    await waitForControl(keyboardFrame, en.RecordShortcut);
    await keyboardPage.keyboard.press(`${key}+Alt+Shift+L`);
    await waitForControl(keyboardFrame, en.ReservedUnlockShortcut);
    await waitForControl(keyboardFrame, en.Unlock);
    await keyboardPage.close();
  }
  console.log('PASS: screenshots and pin recovery use the host keyboard convention');

  await startCapture(preview, zh.Capture);
  await drag(page, [x + 700, y + 220], [x + 1150, y + 450]);
  await waitForPin(frame, 1);
  const original = await pinBounds(frame, 1);
  assert.deepEqual((await inspect(frame)).clipboard_image_size, [450, 230]);
  await frame.locator('#canvas').focus();
  const pageLink = await frame.locator('#app-links').getAttribute('data-keyboard-link');
  await tabTo(preview, pageLink, 'Link');
  await page.keyboard.press('Enter');
  await frame.waitForFunction(() => document.activeElement.id === 'download');
  await page.keyboard.press('Tab');
  await frame.waitForFunction(() => document.activeElement.textContent === 'MIT');
  await page.keyboard.press('Shift+Tab');
  await frame.waitForFunction(() => document.activeElement.id === 'download');
  await page.keyboard.press('Shift+Tab');
  await frame.waitForFunction(() => document.activeElement.id === 'canvas');
  assert.deepEqual(await pinBounds(frame, 1), original, 'Tab navigation preserves the open pin');
  console.log('PASS: keyboard navigation can leave the canvas for page links and return');

  const chineseLinks = frame.locator('#app-links');
  assert.equal(await frame.locator('html').getAttribute('lang'), 'zh-CN');
  assert.ok((await chineseLinks.getByRole('link').allTextContents()).includes(zh.DemoThirdPartyLicenses));
  for (const [href, heading] of [
    ['./LICENSE.txt', /^MIT License\b/],
    ['./THIRD_PARTY_NOTICES.txt', /^Snip2Pin third-party notices\b/],
  ]) {
    assert.equal(await chineseLinks.locator(`a[href="${href}"]`).count(), 1);
    const response = await page.request.get(new URL(href, frame.url()).href);
    assert.ok(response.ok(), `${href} returned HTTP ${response.status()}`);
    assert.match(response.headers()['content-type'], /^text\/plain\b/);
    assert.match(await response.text(), heading);
    await response.dispose();
  }
  await click(preview, zh.Language, 'ComboBox');
  await click(preview, 'English');
  await waitForControl(frame, en.Capture);
  assert.equal(await frame.locator('html').getAttribute('lang'), 'zh-CN');
  await click(preview, en.Theme, 'ComboBox');
  await click(preview, en.Dark);
  await click(preview, en.Icon, 'ComboBox');
  await click(preview, en.MetalIcon);
  await click(preview, en.Language, 'ComboBox');
  await click(preview, en.System);
  await waitForControl(frame, zh.Capture);
  const settings = (await inspect(frame)).controls.filter(control => control.role === 'ComboBox');
  assert.equal(settings.find(control => control.label === zh.Theme)?.value, zh.Dark);
  assert.equal(settings.find(control => control.label === zh.Icon)?.value, zh.MetalIcon);
  assert.deepEqual(await pinBounds(frame, 1), original, 'changing view settings preserves the open pin');
  await click(preview, zh.Theme, 'ComboBox');
  await click(preview, zh.System);
  await click(preview, zh.Icon, 'ComboBox');
  await click(preview, zh.AutoIcon);
  console.log('PASS: app language can change while retaining appearance and leaving page links in the browser language');

  await page.mouse.click(x + 900, y + 330);
  await settle(frame);
  await page.keyboard.press('ControlOrMeta+Shift+Digit2');
  await frame.waitForFunction(() => getComputedStyle(document.querySelector('canvas')).cursor === 'crosshair');
  await page.keyboard.down('Escape');
  await waitForControl(frame, zh.Capture, {enabled: true});
  const afterCancel = await inspect(frame);
  const retained = afterCancel.windows.find(window => window.title === 'pin-1');
  assert.deepEqual(retained?.bounds, original, 'cancelling region selection preserves the focused pin');
  assert.equal(afterCancel.focused_window, retained.id);
  assert.deepEqual(afterCancel.clipboard_image_size, [450, 230]);
  await settle(frame);
  await page.keyboard.down('Escape');
  await settle(frame);
  await page.keyboard.up('Escape');
  assert.deepEqual(await pinBounds(frame, 1), original, 'holding the same Escape key cannot close the pin');
  await page.keyboard.press('e');
  await waitForControl(frame, zh.DoneEditing, {timeout: 5000});
  const beforeDrag = await inspect(frame);
  const handle = control(frame, 'Button', zh.MoveToolbar);
  const [grabLeft, grabTop, grabRight, grabBottom] = (await handle.read()).bounds;
  const [, , viewportRight, viewportBottom] = beforeDrag.bounds;
  await handle.dragBy(
    (viewportRight - (grabLeft + grabRight) / 2) * beforeDrag.zoom_factor - 12,
    (viewportBottom - (grabTop + grabBottom) / 2) * beforeDrag.zoom_factor - 12,
  );
  const afterDrag = await inspect(frame);
  const movedHandle = afterDrag.controls.find(control => control.label === zh.MoveToolbar);
  const done = afterDrag.controls.find(control => control.label === zh.DoneEditing);
  assert.ok(movedHandle?.bounds[0] > grabLeft && movedHandle?.bounds[1] > grabTop);
  assert.ok(done && done.bounds[2] <= afterDrag.bounds[2] && done.bounds[3] <= afterDrag.bounds[3],
    'dragging keeps the whole toolbar inside the viewport');
  assert.deepEqual(await pinBounds(frame, 1), original, 'moving the toolbar preserves the image position');
  await tabTo(preview, zh.MarkStyle);
  await page.keyboard.down('Enter');
  await waitForControl(frame, zh.HexColor, {role: 'TextInput', timeout: 5000});
  await page.keyboard.down('Enter');
  await page.keyboard.up('Enter');
  await settle(frame);
  const hex = async () => (await inspect(frame)).controls.find(control =>
    control.role === 'TextInput' && control.label === zh.HexColor);
  await control(frame, 'TextInput', zh.HexColor).fill('#12AB34');
  assert.equal((await hex())?.value, '#12AB34');
  await page.keyboard.press('ControlOrMeta+a');
  await page.keyboard.insertText('#1');
  await settle(frame);
  assert.equal((await hex())?.value, '#1');
  await pressAndRepeat(preview, 'Escape');
  assert.equal(await hex(), undefined);
  assert.ok((await inspect(frame)).controls.some(control => control.label === zh.DoneEditing), 'holding Escape closes the style panel only');
  await click(preview, zh.MarkStyle);
  await waitForControl(frame, zh.HexColor, {role: 'TextInput'});
  assert.equal((await hex())?.value, '#12AB34', 'reopening styles restores the last applied color');
  const width = await tabTo(preview, zh.LineWidth, 'Slider');
  assert.equal(width.numeric_value, 2, 'new annotations default to a two-pixel line');
  await page.keyboard.press('ArrowRight');
  await settle(frame);
  assert.equal((await inspect(frame)).controls.find(control => control.id === width.id)?.numeric_value, width.numeric_value + 1);
  await page.keyboard.press('ArrowLeft');
  await settle(frame);
  await click(preview, zh.ShapeTool);
  await drag(page, [x + 770, y + 260], [x + 850, y + 315]);
  await settle(frame);
  await click(preview, zh.MarkStyle);
  const lineWidth = async () => {
    await waitForControl(frame, zh.LineWidth, {role: 'Slider'});
    const {controls, zoom_factor} = await inspect(frame);
    const slider = controls.find(control => control.role === 'Slider' && control.label === zh.LineWidth);
    assert.ok(slider, 'the selected shape has a width slider');
    return {slider, zoom_factor};
  };
  const {slider, zoom_factor} = await lineWidth();
  const [sliderLeft, sliderTop, sliderRight, sliderBottom] = slider.bounds;
  const sliderY = y + (sliderTop + sliderBottom) / 2 * zoom_factor;
  const sliderX = fraction => x + (sliderLeft + (sliderRight - sliderLeft) * fraction) * zoom_factor;
  await page.mouse.move(sliderX(0.1), sliderY);
  await page.mouse.down();
  await page.mouse.move(sliderX(0.45), sliderY);
  const widerThan = async value => {
    const result = await frame.waitForFunction(({id, value}) =>
      window.idea2crateVirtualDesktop.snapshot().controls.some(control =>
        control.id === id && control.numeric_value > value),
    {id: slider.id, value}, {timeout: 5000});
    await result.dispose();
    return (await lineWidth()).slider.numeric_value;
  };
  const middleWidth = await widerThan(slider.numeric_value);
  await page.mouse.move(sliderX(0.85), sliderY);
  const finalWidth = await widerThan(middleWidth);
  await page.mouse.up();
  await settle(frame);
  await click(preview, zh.Undo);
  const selectShapeStyle = async () => {
    await click(preview, zh.SelectObject);
    await page.mouse.click(x + 800, y + 260);
    await settle(frame);
    await click(preview, zh.MarkStyle);
  };
  await selectShapeStyle();
  assert.equal((await lineWidth()).slider.numeric_value, slider.numeric_value,
    'one undo restores the width before the entire pointer drag');
  await page.mouse.move(sliderX(0.1), sliderY);
  await page.mouse.down();
  await page.mouse.move(sliderX(0.45), sliderY);
  await settle(frame);
  assert.ok((await lineWidth()).slider.numeric_value > slider.numeric_value);
  await page.keyboard.press('Escape');
  await page.mouse.up();
  await settle(frame);
  await selectShapeStyle();
  assert.equal((await lineWidth()).slider.numeric_value, slider.numeric_value,
    'cancelling a width drag restores the original width');
  await click(preview, zh.Redo);
  await selectShapeStyle();
  assert.equal((await lineWidth()).slider.numeric_value, finalWidth,
    'cancelling a drag preserves the redo entry for the whole drag');
  await click(preview, zh.Crop);
  await drag(page, [x + 740, y + 245], [x + 960, y + 365]);
  const beforeCropCopy = (await inspect(frame)).clipboard_image_size;
  await page.keyboard.press('ControlOrMeta+c');
  await settle(frame);
  assert.deepEqual((await inspect(frame)).clipboard_image_size, beforeCropCopy,
    'copying with a crop draft leaves the image clipboard unchanged');
  assert.deepEqual(await pinBounds(frame, 1), original);
  await click(preview, zh.DoneEditing);
  await waitForPinBounds(frame, 1, [740, 245, 960, 365]);
  const cropped = await pinBounds(frame, 1);
  assert.deepEqual(cropped, [740, 245, 960, 365]);
  await page.mouse.click(x + 800, y + 280);
  await page.keyboard.press('e');
  await settle(frame);
  await page.mouse.click(x + 800, y + 280, {button: 'right'});
  const menuVisible = async () => (await inspect(frame)).controls.some(control => control.label === zh.MoreActions);
  await waitForControl(frame, zh.MoreActions);
  await tabTo(preview, zh.MoreActions);
  await page.keyboard.press('Enter');
  await settle(frame);
  const menuControls = (await inspect(frame)).controls;
  const parent = menuControls.find(control => control.label === zh.MoreActions);
  const child = menuControls.find(control => control.label === zh.FlipHorizontal);
  assert.ok(parent && child && menuControls.some(control => control.label === `${zh.Close} Esc`),
    'opening Other actions keeps the context menu visible');
  assert.ok(child.bounds[0] >= parent.bounds[2] || child.bounds[2] <= parent.bounds[0],
    'the submenu opens to either side of the context menu');
  await page.keyboard.press('ControlOrMeta+z');
  await settle(frame);
  assert.deepEqual(await pinBounds(frame, 1), cropped, 'the open menu blocks editor undo');
  assert.ok(await menuVisible(), 'an editor shortcut does not dismiss the menu');
  await page.keyboard.press('ControlOrMeta+Shift+2');
  await settle(frame);
  assert.ok(await menuVisible(), 'the capture shortcut does not pass through an open menu');
  await pressAndRepeat(preview, 'Escape');
  assert.ok(!(await menuVisible()), 'Escape dismisses the context menu');
  assert.ok((await inspect(frame)).controls.some(control => control.label === zh.DoneEditing),
    'holding Escape after dismissing the menu must keep the editor open');
  const toolbarPosition = top => frame.waitForFunction(({label, top}) =>
    window.idea2crateVirtualDesktop.snapshot().controls.some(control =>
      control.label === label && control.bounds[1] > top), {label: zh.MoveToolbar, top});
  const toolbarTop = (await control(frame, 'Button', zh.MoveToolbar).read()).bounds[1];
  await click(preview, zh.Undo);
  await waitForPinBounds(frame, 1, original);
  await (await toolbarPosition(original[3])).dispose();
  await click(preview, zh.Redo);
  await waitForPinBounds(frame, 1, cropped);
  await (await frame.waitForFunction(({label, top}) =>
    window.idea2crateVirtualDesktop.snapshot().controls.some(control =>
      control.label === label && control.bounds[1] === top),
  {label: zh.MoveToolbar, top: toolbarTop})).dispose();
  await click(preview, zh.Undo);
  await (await toolbarPosition(original[3])).dispose();
  const [originalLeft, originalTop, , originalBottom] = original;
  const cropEdge = [x + originalLeft + 3, y + (originalTop + originalBottom) / 2];
  await drag(page, cropEdge, [cropEdge[0] + 40, cropEdge[1]]);
  await (await frame.waitForFunction(label => window.idea2crateVirtualDesktop.snapshot().controls.some(control =>
    control.label === label && control.disabled), zh.Redo, {timeout: 5000})).dispose();
  assert.deepEqual(await pinBounds(frame, 1), original, 'adjusting the restored crop awaits confirmation');
  await tabTo(preview, zh.CancelEdit);
  await page.keyboard.press('Enter');
  await waitForPinBounds(frame, 1, cropped);
  console.log('PASS: keyboard editor controls and one undo for a width drag');

  const ink = {x: 800, y: 264};
  const reflected = {
    x: cropped[0] + cropped[2] - ink.x - 1,
    y: cropped[1] + cropped[3] - ink.y - 1,
  };
  const sample = (point, offsetX = 0, offsetY = 0) => page.screenshot({clip: {
    x: x + point.x + offsetX, y: y + point.y + offsetY, width: 1, height: 1,
  }});
  const inkBeforeFlip = await sample(ink);
  assert.ok(!(await sample(reflected)).equals(inkBeforeFlip),
    'the source has different pixels at opposite locations');
  for (const label of [zh.FlipHorizontal, zh.FlipVertical]) {
    await page.mouse.click(x + 800, y + 280, {button: 'right'});
    await settle(frame);
    await click(preview, zh.MoreActions);
    await click(preview, label);
  }
  assert.deepEqual(await pinBounds(frame, 1), cropped, 'flipping cannot resize or move the cropped pin');
  assert.ok((await sample(reflected)).equals(inkBeforeFlip),
    'flipping both axes reflects the source pixels and the mark');

  await page.mouse.click(x + 800, y + 280);
  await page.keyboard.press('ControlOrMeta+c');
  await waitForClipboardImage(frame, 220, 120);
  await page.keyboard.press('ControlOrMeta+v');
  await waitForPin(frame, 2);
  await settle(frame);
  const [pastedLeft, pastedTop, pastedRight, pastedBottom] = await pinBounds(frame, 2);
  assert.deepEqual([pastedRight - pastedLeft, pastedBottom - pastedTop], [220, 120]);
  assert.ok(pastedLeft > cropped[0] && pastedLeft < cropped[2]);
  assert.ok(pastedTop > cropped[1] && pastedTop < cropped[3]);
  await click(preview, withValue(zh.LocatePin, 2));
  assert.ok((await sample(reflected, pastedLeft - cropped[0], pastedTop - cropped[1])).equals(inkBeforeFlip),
    'pasting preserves the copied pixels in their reflected position');

  // Keep the original in front, then open the pasted pin from its Home row.
  await click(preview, withValue(zh.LocatePin, 1));
  const row = (await inspect(frame)).controls.find(control => control.label === withValue(zh.LocatePin, 2));
  await click(preview, zh.EditImage, 'Button', row.bounds);
  await waitForControl(frame, zh.DoneEditing, {timeout: 5000});
  assert.ok((await inspect(frame)).controls.some(control => control.label === zh.Undo && control.disabled));
  await click(preview, zh.SelectObject);
  await page.mouse.click(x + pastedLeft + reflected.x - cropped[0], y + pastedTop + reflected.y - cropped[1]);
  await page.keyboard.press('ControlOrMeta+x');
  await waitForControl(frame, zh.Undo, {enabled: true, timeout: 5000});
  assert.deepEqual((await inspect(frame)).clipboard_image_size, [220, 120]);
  assert.equal((await inspect(frame)).windows.filter(window => window.title.startsWith('pin-')).length, 2);

  const closePins = (await inspect(frame)).controls.find(control => control.label === zh.ClosePins);
  assert.ok(closePins && !closePins.disabled);
  const [closeLeft, closeTop, closeRight, closeBottom] = closePins.bounds;
  const closePoint = [x + (closeLeft + closeRight) / 2, y + (closeTop + closeBottom) / 2];
  await page.mouse.click(x + pastedRight - 30, y + pastedTop + 35, {button: 'right'});
  await waitForControl(frame, zh.MoreActions, {timeout: 5000});
  await page.mouse.click(...closePoint);
  await settle(frame);
  assert.ok(!(await menuVisible()), 'clicking outside dismisses the context menu');
  assert.equal((await inspect(frame)).windows.filter(window => window.title.startsWith('pin-')).length, 2,
    'the dismissal click cannot close the pins underneath the menu');
  assert.ok((await inspect(frame)).controls.some(control => control.label === zh.DoneEditing),
    'dismissing the menu preserves the editor');
  await page.mouse.click(...closePoint);
  await frame.waitForFunction(() => !window.idea2crateVirtualDesktop.snapshot().windows.some(window => window.title.startsWith('pin-')));
  await page.keyboard.press('ControlOrMeta+v');
  await waitForPin(frame, 3);

  await click(preview, zh.Lock);
  await click(preview, zh.ChangeShortcut, 'Link');
  await page.keyboard.press('ControlOrMeta+Alt+Shift+KeyL');
  await waitForControl(frame, zh.ReservedUnlockShortcut);
  await settle(frame);
  assert.ok((await inspect(frame)).controls.some(control => control.label === zh.Unlock && control.role === 'Button'),
    'rejecting the reserved recording chord leaves the pin locked');
  await page.keyboard.press('Escape');
  await waitForControl(frame, zh.ChangeShortcut);
  assert.ok((await inspect(frame)).controls.some(control => control.label === zh.Unlock && control.role === 'Button'));
  await page.keyboard.press('ControlOrMeta+Alt+Shift+KeyL');
  await waitForControl(frame, zh.Lock, {role: 'Button'});

  await resetDemo(preview);
  const reset = await inspect(frame);
  assert.ok(!reset.windows.some(window => window.title.startsWith('pin-')));
  assert.equal(reset.clipboard_image_size, null);
  console.log('PASS: crop history, flipped editable copies, click-away menu dismissal and reset');

  const other = await openObservedDemo(await browser.newPage({viewport, locale: 'zh-CN'}));
  await startCapture(preview, zh.Capture);
  await drag(page, [x + 700, y + 220], [x + 1150, y + 450]);
  await waitForPin(frame, 1);
  assert.equal((await inspect(other.frame)).clipboard_image_size, null,
    'the screenshot stays in its browser session');
  await settle(frame);
  const textPin = await pinBounds(frame, 1);
  await click(preview, withValue(zh.LocatePin, 1));
  await page.keyboard.press('e');
  await settle(frame);
  await click(preview, zh.TextTool);
  await page.mouse.click(x + textPin[2] - 8, y + textPin[3] - 8);
  await settle(frame);
  const {bounds: edge, focused} = await annotation(frame);
  assert.ok(edge[0] >= textPin[0] && edge[1] >= textPin[1] && edge[2] <= textPin[2] && edge[3] <= textPin[3],
    `new inline text box must fit inside the pin: ${edge} vs. ${textPin}`);
  assert.ok(edge[2] - edge[0] >= 120 && edge[3] - edge[1] >= 24, 'the placeholder needs room for a full line');
  assert.equal(focused, true, 'clicking creates a focused text box');
  await pressAndRepeat(preview, 'Escape');
  assert.equal(await annotation(frame), undefined, 'Escape closes the text box');
  assert.ok((await inspect(frame)).controls.some(control => control.label === zh.DoneEditing), 'holding Escape keeps the pin editor open');

  await page.mouse.click(x + 740, y + 260);
  await settle(frame);
  assert.equal((await annotation(frame))?.focused, true, 'a second click opens a fresh text box');
  const note = '季度复盘和下周计划';
  const ime = await page.context().newCDPSession(page);
  await ime.send('Input.imeSetComposition', {text: 'jidu', selectionStart: 4, selectionEnd: 4});
  await frame.waitForFunction(() => window.idea2crateVirtualDesktop.snapshot().controls.some(control =>
    control.role === 'MultilineTextInput' && control.value === 'jidu' && control.focused));
  await page.keyboard.press('Enter');
  await settle(frame);
  assert.equal((await annotation(frame))?.focused, true, 'IME Enter keeps the annotation editor focused');
  await ime.send('Input.insertText', {text: note});
  await frame.waitForFunction(text => window.idea2crateVirtualDesktop.snapshot().controls.some(control =>
    control.role === 'MultilineTextInput' && control.value === text && control.focused), note);
  await ime.send('Input.imeSetComposition', {text: 'quxiao', selectionStart: 6, selectionEnd: 6});
  await frame.waitForFunction(text => window.idea2crateVirtualDesktop.snapshot().controls.some(control =>
    control.role === 'MultilineTextInput' && control.value === `${text}quxiao` && control.focused), note);
  await page.keyboard.press('Escape');
  await ime.send('Input.imeSetComposition', {text: '', selectionStart: 0, selectionEnd: 0});
  await frame.waitForFunction(text => window.idea2crateVirtualDesktop.snapshot().controls.some(control =>
    control.role === 'MultilineTextInput' && control.value === text && control.focused), note);
  await ime.detach();
  await page.keyboard.press('ControlOrMeta+a');
  await page.keyboard.press('ControlOrMeta+c');
  await frame.waitForFunction(() => window.idea2crateVirtualDesktop.snapshot().clipboard_has_text);
  assert.equal((await annotation(frame))?.value, note, 'copy preserves the draft');
  assert.equal((await inspect(other.frame)).clipboard_has_text, false, 'text stays in its browser session');
  await page.keyboard.press('ControlOrMeta+x');
  await settle(frame);
  assert.equal((await annotation(frame))?.value, '', 'cut removes the selected text');
  await page.keyboard.press('ControlOrMeta+v');
  await settle(frame);
  const singleLine = await annotation(frame);
  assert.equal(singleLine.value, note);
  const midpoint = (singleLine.bounds[1] + singleLine.bounds[3]) / 2;
  await page.mouse.click(x + singleLine.bounds[2], y + midpoint);
  await settle(frame);
  assert.ok((await inspect(frame)).controls.some(control => control.label === zh.Undo && control.disabled),
    'clicking a resize handle without moving must not commit the draft or resize it');
  const afterHandleClick = await annotation(frame);
  assert.deepEqual(afterHandleClick?.bounds, singleLine.bounds);
  assert.equal(afterHandleClick?.value, note);
  assert.equal(afterHandleClick?.focused, true, 'typing can continue after clicking the handle');
  const wrapEdge = singleLine.bounds[0] + 130;
  await page.mouse.move(x + singleLine.bounds[2], y + midpoint);
  await page.mouse.down();
  await page.mouse.move(x + wrapEdge, y + midpoint, {steps: 12});
  await settle(frame);
  const wrapPreview = (await annotation(frame)).bounds;
  await frame.locator('canvas').evaluate((canvas, [edge, midpoint]) => {
    const {left, top} = canvas.getBoundingClientRect();
    const release = {bubbles: true, button: 0, buttons: 0, clientX: left + edge, clientY: top + midpoint};
    canvas.dispatchEvent(new PointerEvent('pointerup', release));
    canvas.dispatchEvent(new MouseEvent('mousemove', {...release, clientX: release.clientX + 50}));
  }, [wrapEdge, midpoint]);
  await settle(frame);
  await page.mouse.up();
  await settle(frame);
  const wrapped = await annotation(frame);
  assert.equal(wrapped.value, note);
  assert.equal(wrapped.focused, true, 'typing resumes in the resized text box');
  assert.deepEqual(wrapped.bounds, wrapPreview, 'movement after release does not resize the text box');
  assert.ok(wrapped.bounds[2] - wrapped.bounds[0] < singleLine.bounds[2] - singleLine.bounds[0]);
  assert.ok(wrapped.bounds[3] - wrapped.bounds[1] > singleLine.bounds[3] - singleLine.bounds[1]);
  const topHandle = [x + (wrapped.bounds[0] + wrapped.bounds[2]) / 2, y + wrapped.bounds[1]];
  await drag(page, topHandle, [topHandle[0], topHandle[1] + 16]);
  await settle(frame);
  assert.deepEqual((await annotation(frame))?.bounds, wrapped.bounds,
    'dragging the top edge past the text minimum keeps the bottom edge fixed');
  await pressAndRepeat(preview, 'Enter');
  assert.equal(await annotation(frame), undefined, 'Enter commits the text');
  assert.ok((await inspect(frame)).controls.some(control => control.label === zh.DoneEditing), 'holding Enter keeps the pin editor open');
  await drag(page, topHandle, [topHandle[0], topHandle[1] + 16]);
  await settle(frame);
  await click(preview, zh.ShapeTool);
  await drag(page, [x + 720, y + 240], [x + 970, y + 395]);
  await settle(frame);
  await click(preview, zh.SelectObject);
  const insideOutline = await openAnnotation(preview, [x + 760, y + 270]);
  assert.equal(insideOutline?.value, note, 'a hollow shape over text must leave the text editable');
  assert.deepEqual(insideOutline.bounds, wrapped.bounds,
    'a selected text box also keeps the bottom edge fixed at its minimum height');
  await page.keyboard.press('Enter');
  await settle(frame);
  await click(preview, zh.DoneEditing);

  await page.mouse.click(x + 850, y + 330);
  await page.keyboard.press('ControlOrMeta+c');
  await waitForClipboardImage(frame, 450, 230);
  await page.keyboard.press('ControlOrMeta+v');
  await waitForPin(frame, 2);
  const textCopy = await pinBounds(frame, 2);
  await click(preview, withValue(zh.LocatePin, 2));
  await page.keyboard.press('e');
  await settle(frame);
  await click(preview, zh.SelectObject);
  const textPoint = [x + textCopy[0] + 50, y + textCopy[1] + 50];
  await page.mouse.click(...textPoint);
  await settle(frame);
  await page.mouse.click(...textPoint);
  await settle(frame);
  const reopened = await annotation(frame);
  assert.equal(reopened?.value, note, 'a pasted pin retains the editable text');
  assert.deepEqual(reopened.bounds, wrapped.bounds.map((edge, index) => edge + textCopy[index] - textPin[index]));
  console.log('PASS: inline text, isolated text clipboard, drag-to-wrap and editable text on the pasted pin');

  const touch = await context.newCDPSession(page);
  const edgeX = x + reopened.bounds[2];
  const edgeY = y + (reopened.bounds[1] + reopened.bounds[3]) / 2;
  await touch.send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: [{x: edgeX, y: edgeY}]});
  await settle(frame);
  await touch.send('Input.dispatchTouchEvent', {type: 'touchMove', touchPoints: [{x: edgeX + 50, y: edgeY}]});
  await settle(frame);
  assert.ok((await annotation(frame)).bounds[2] > reopened.bounds[2], 'the touch drag must show a resize preview');
  await touch.send('Input.dispatchTouchEvent', {type: 'touchCancel', touchPoints: []});
  await page.mouse.move(edgeX + 50, edgeY);
  await settle(frame);
  const restored = await annotation(frame);
  assert.deepEqual(restored?.bounds, reopened.bounds, 'a cancelled touch must restore the text box');
  assert.equal(restored?.value, note, 'cancelling the resize must keep the text');
  await page.mouse.up();
  await settle(frame);
  assert.deepEqual((await annotation(frame))?.bounds, reopened.bounds, 'a late release must not commit the resize');
  assert.ok((await inspect(frame)).controls.some(control => control.label === zh.Undo && control.disabled),
    'a cancelled resize must not add an undo entry');
  console.log('PASS: cancelled touch resizing restores the text box and preserves its text');

  await page.mouse.click(x + textCopy[0] + 12, y + textCopy[1] + 12);
  await settle(frame);
  const center = [x + (reopened.bounds[0] + reopened.bounds[2]) / 2, edgeY];
  const cornerCenter = [center[0] + textCopy[2] - reopened.bounds[2],
    center[1] + textCopy[3] - reopened.bounds[3]];
  await drag(page, center, cornerCenter);
  await settle(frame);
  const corner = await openAnnotation(preview, cornerCenter);
  assert.deepEqual(corner?.bounds.slice(2), textCopy.slice(2), 'the source mark must touch the lower right corner');
  await page.keyboard.press('Enter');
  await settle(frame);
  assert.equal(await annotation(frame), undefined);
  await page.keyboard.press('ControlOrMeta+c');
  await settle(frame);
  await page.keyboard.press('ControlOrMeta+v');
  await settle(frame);
  const duplicate = await openAnnotation(preview, cornerCenter);
  assert.deepEqual(duplicate?.bounds, corner.bounds.map(edge => edge - 16),
    'copying a mark at the corner must offset the duplicate inward');
  assert.equal(duplicate?.value, note);

  await page.keyboard.press('Enter');
  await settle(frame);
  const clippedCenter = [cornerCenter[0] + 40, cornerCenter[1]];
  await drag(page, cornerCenter, clippedCenter);
  await settle(frame);
  const clipped = await openAnnotation(preview, clippedCenter);
  assert.ok(clipped?.bounds[2] > textCopy[2], 'the mark must extend beyond the image before cutting');
  await page.keyboard.press('Enter');
  await settle(frame);
  const beforeMarkCut = await inspect(frame);
  await page.keyboard.press('ControlOrMeta+x');
  await settle(frame);
  await page.keyboard.press('ControlOrMeta+v');
  await settle(frame);
  const returned = await openAnnotation(preview, clippedCenter);
  assert.deepEqual(returned?.bounds, clipped.bounds, 'the first paste after cutting must return to the original position');
  assert.equal(returned?.value, note);
  const afterMarkPaste = await inspect(frame);
  assert.deepEqual(afterMarkPaste.clipboard_image_size, beforeMarkCut.clipboard_image_size,
    'cutting and pasting a mark leaves the image clipboard intact');
  assert.deepEqual(afterMarkPaste.windows, beforeMarkCut.windows,
    'cutting and pasting a mark leaves the pin windows intact');
  console.log('PASS: edge copies paste inward and cut marks return to their exact position');
  await assertClipboardIsolated(frame);
  const index = new URL(frame.url());
  index.hash = '';
  index.search = '';
  await context.close();

  const secondCanvas = await other.frame.locator('canvas').boundingBox();
  const at = (x, y) => [secondCanvas.x + x, secondCanvas.y + y];
  await startCapture(other, zh.Capture);
  await drag(other.page, at(700, 220), at(1150, 450));
  await waitForPin(other.frame, 1);
  await click(other, withValue(zh.LocatePin, 1));
  await other.page.keyboard.press('e');
  await settle(other.frame);
  await click(other, zh.TextTool);
  for (const [x, y, value] of [[740, 260, 'First'], [960, 320, 'Second']]) {
    await other.page.mouse.click(...at(x, y));
    await settle(other.frame);
    await other.page.keyboard.insertText(value);
    await other.page.keyboard.press('Enter');
    await settle(other.frame);
  }
  await click(other, zh.SelectObject);
  assert.equal((await openAnnotation(other, at(750, 270)))?.value, 'First');
  await other.page.keyboard.press('ControlOrMeta+a');
  await other.page.keyboard.press('Backspace');
  await settle(other.frame);
  assert.equal((await annotation(other.frame))?.value, '');
  await drag(other.page, at(980, 330), at(880, 395));
  await settle(other.frame);
  const secondNote = await openAnnotation(other, at(880, 395));
  assert.equal(secondNote?.value, 'Second',
    'dragging a second note still moves it when the first note is deleted on press');
  const [noteLeft, noteTop, noteRight] = secondNote.bounds;
  await drag(other.page, at(noteLeft + (noteRight - noteLeft) / 4, noteTop + 1), at(1250, 540));
  await settle(other.frame);
  const movedNote = await annotation(other.frame);
  const secondPin = await pinBounds(other.frame, 1);
  assert.equal(movedNote?.value, 'Second');
  assert.notDeepEqual(movedNote.bounds, secondNote.bounds, 'dragging the frame must move the text');
  assert.deepEqual(movedNote.bounds.slice(2), secondPin.slice(2),
    'dragging an active text frame beyond the image must stop at the image edge');
  console.log('PASS: moving an active text box keeps it inside the image');

  await other.page.keyboard.press('Enter');
  await settle(other.frame);
  await click(other, zh.Arrow);
  await click(other, zh.MarkStyle);
  await waitForControl(other.frame, zh.LineWidth, {role: 'Slider'});
  const arrowWidthControl = async () => (await inspect(other.frame)).controls.find(
    control => control.role === 'Slider' && control.label === zh.LineWidth);
  const [arrowSliderLeft, arrowSliderTop, arrowSliderRight, arrowSliderBottom] =
    (await arrowWidthControl()).bounds;
  await other.page.mouse.click(...at(
    arrowSliderLeft + (arrowSliderRight - arrowSliderLeft) * 0.92,
    (arrowSliderTop + arrowSliderBottom) / 2));
  await settle(other.frame);
  const arrowWidth = (await arrowWidthControl()).numeric_value;
  assert.ok(arrowWidth >= 22);
  await click(other, `${zh.StartHead} · ${zh.ArrowCircle}`);
  const buttonState = async label => (await inspect(other.frame)).controls.find(
    control => control.role === 'Button' && control.label === label)?.checked;
  assert.equal(await buttonState(`${zh.StartHead} · ${zh.ArrowCircle}`), true);
  assert.equal(await buttonState(`${zh.EndHead} · ${zh.ArrowCircle}`), false);
  assert.equal(await buttonState(zh.DoneEditing), null, 'Done is a momentary action');
  await other.page.keyboard.press('Escape');
  await settle(other.frame);
  await drag(other.page, at(750, 310), at(1060, 310));
  await settle(other.frame);
  await click(other, zh.SelectObject);
  const headLength = Math.min(arrowWidth * 4, 310 * 0.35);
  const dotX = 750;
  const dotY = 310 - headLength * 0.3;
  const wingX = 1060 - headLength * 0.85;
  const wingY = 310 + headLength * 0.425;
  const cursorAt = async (x, y) => {
    await other.page.mouse.move(...at(x, y));
    await settle(other.frame);
    return other.frame.locator('canvas').evaluate(canvas => getComputedStyle(canvas).cursor);
  };
  assert.equal(await cursorAt(dotX, dotY), 'move', 'the round start is selectable off the shaft');
  assert.equal(await cursorAt(wingX, wingY), 'move', 'the open wing is selectable off the shaft');
  const arrowMove = -44;
  await drag(other.page, at(wingX, wingY), at(wingX, wingY + arrowMove));
  await settle(other.frame);
  assert.equal(await cursorAt(wingX, wingY), 'default');
  assert.equal(await cursorAt(dotX, dotY + arrowMove), 'move', 'dragging the wing moves both ends');
  await click(other, zh.MarkStyle);
  await click(other, `${zh.StartHead} · ${zh.ArrowDiamond}`);
  await click(other, `${zh.EndHead} · ${zh.ArrowFilled}`);
  assert.equal(await buttonState(`${zh.StartHead} · ${zh.ArrowDiamond}`), true);
  assert.equal(await buttonState(`${zh.EndHead} · ${zh.ArrowFilled}`), true);
  await other.page.keyboard.press('Escape');
  await settle(other.frame);
  await click(other, zh.SelectObject);
  const filledY = 310 + arrowMove + headLength * 0.25;
  assert.equal(await cursorAt(750 + headLength * 0.5, filledY), 'move', 'the diamond interior is selectable');
  assert.equal(await cursorAt(1060 - headLength * 0.84, filledY), 'move', 'the filled head interior is selectable');
  await assertClipboardIsolated(other.frame);
  assert.deepEqual(errors, []);
  await other.page.close();
  console.log('PASS: both arrowheads are selectable in all four visible styles');

  const mobile = await browser.newPage({viewport: {width: 390, height: 780},
    locale: 'en-US', colorScheme: 'light', isMobile: true, hasTouch: true});
  const phone = {...await openDemo(mobile, index), touch: true};
  const canvasBox = await mobile.locator('canvas').boundingBox();
  await startCapture(phone, en.Capture);
  const mobileTouch = await mobile.context().newCDPSession(mobile);
  const from = {x: canvasBox.x + 30, y: canvasBox.y + canvasBox.height - 210};
  const to = {x: canvasBox.x + canvasBox.width - 30, y: canvasBox.y + canvasBox.height - 50};
  await mobileTouch.send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: [from]});
  await settle(mobile);
  await mobileTouch.send('Input.dispatchTouchEvent', {type: 'touchMove', touchPoints: [to]});
  await settle(mobile);
  await mobileTouch.send('Input.dispatchTouchEvent', {type: 'touchEnd', touchPoints: []});
  await waitForPin(mobile, 1);
  assert.deepEqual((await inspect(mobile)).clipboard_image_size, [canvasBox.width - 60, 160]);
  console.log('PASS: narrow touch viewport can drag to capture a region');

  const downloadFromDemo = mobile.getByRole('link', {name: 'Download Snip2Pin'});
  const linksBox = await mobile.locator('#app-links').boundingBox();
  assert.ok(linksBox.y >= canvasBox.y + canvasBox.height,
    'download and license links must stay outside the capture area on a narrow screen');
  const mobileCapture = await inspect(mobile);
  await startCapture(phone, en.Capture);
  assert.deepEqual(await mobile.locator('canvas').boundingBox(), canvasBox,
    'revealing the cancel button does not resize the active capture');
  await click(phone, en.CancelCapture);
  await waitForControl(mobile, en.Capture, {enabled: true});
  assert.ok(!(await inspect(mobile)).controls.some(control => control.label === en.CancelCapture));
  const afterTouchCancel = await inspect(mobile);
  assert.deepEqual(afterTouchCancel.windows.filter(window => window.title.startsWith('pin-')),
    mobileCapture.windows.filter(window => window.title.startsWith('pin-')));
  assert.deepEqual(afterTouchCancel.clipboard_image_size, mobileCapture.clipboard_image_size);
  console.log('PASS: touch can cancel capture without resizing the canvas or clearing an existing pin');

  const [pinLeft, pinTop] = await pinBounds(mobile, 1);
  const mobileInk = {x: pinLeft + 48, y: pinTop + 48, width: 16, height: 5};
  const unannotated = await mobile.screenshot({clip: mobileInk});
  await click(phone, en.EditImage);
  await waitForControl(mobile, en.DoneEditing);
  const tools = [en.SelectObject, en.Crop, en.Arrow, en.ShapeTool, en.Pen, en.TextTool, en.MarkStyle, en.DoneEditing];
  const controls = (await inspect(mobile)).controls;
  const buttons = tools.map(label => controls.find(control => control.role === 'Button' && control.label === label));
  assert.ok(buttons.every(button => button && button.bounds[0] >= 0 && button.bounds[2] <= canvasBox.width));
  assert.ok(buttons.every(button => button.bounds[1] === buttons[0].bounds[1]), 'all tools remain in one row');
  await click(phone, en.ShapeTool);
  await click(phone, en.MarkStyle);
  await click(phone, '#10B981');
  const styled = (await inspect(mobile)).controls;
  assert.equal(styled.find(control => control.label === en.HexColor)?.value, '#10B981');
  assert.equal(styled.find(control => control.role === 'Button' && control.label === '#10B981')?.checked, true);
  await click(phone, en.MarkStyle);
  await mobileTouch.send('Input.dispatchTouchEvent', {
    type: 'touchStart', touchPoints: [{x: pinLeft + 40, y: pinTop + 50}],
  });
  await settle(mobile);
  await mobileTouch.send('Input.dispatchTouchEvent', {
    type: 'touchMove', touchPoints: [{x: pinLeft + 115, y: pinTop + 105}],
  });
  await settle(mobile);
  await mobileTouch.send('Input.dispatchTouchEvent', {type: 'touchEnd', touchPoints: []});
  await settle(mobile);
  assert.ok((await inspect(mobile)).controls.some(control => control.label === en.Undo && !control.disabled));
  await click(phone, en.DoneEditing);
  assert.ok(!(await mobile.screenshot({clip: mobileInk})).equals(unannotated), 'the saved pin contains the touch annotation');
  console.log('PASS: narrow touch editing exposes every tool and saves a styled shape');

  const releasePage = 'https://github.com/Idea2Crate/Snip2Pin/releases/latest';
  await mobile.context().route(releasePage, route => route.fulfill({body: 'Release page'}));
  const [popup] = await Promise.all([mobile.waitForEvent('popup'), downloadFromDemo.tap()]);
  await popup.waitForURL(releasePage);
  await popup.close();
  assert.ok((await inspect(mobile)).windows.some(window => window.title === 'pin-1'),
    'opening the download page keeps the demo pin');
  console.log('PASS: download opens separately from a running demo');

  await click(phone, en.EditImage);
  await click(phone, en.MarkStyle);
  await waitForControl(mobile, en.HexColor);
  const narrowWidth = 210;
  const editorViewport = mobile.viewportSize();
  await mobile.setViewportSize({...editorViewport, width: narrowWidth});
  await mobile.waitForFunction(({label, width}) => {
    const {bounds, controls} = window.idea2crateVirtualDesktop.snapshot();
    return bounds[2] - bounds[0] <= width && !controls.some(control => control.label === label);
  }, {label: en.DoneEditing, width: narrowWidth});
  await mobile.setViewportSize(editorViewport);
  await waitForControl(mobile, en.DoneEditing);
  assert.ok(!(await inspect(mobile)).controls.some(control => control.label === en.HexColor),
    'a panel that no longer fit stays closed');
  await click(phone, en.MarkStyle);
  await waitForControl(mobile, en.HexColor, {role: 'TextInput'});
  assert.equal((await control(mobile, 'TextInput', en.HexColor).read()).value, '#10B981',
    'the style can reopen with its applied color');
  await mobile.close();
  console.log('PASS: the style panel requires a new click after it stops fitting');

  const captureViewport = {width: 1400, height: 900};
  const changing = await browser.newPage({viewport: captureViewport,
    locale: 'en-US', colorScheme: 'light'});
  const resizing = await openDemo(changing, index);
  const metrics = await changing.context().newCDPSession(changing);
  const setDensity = async (viewport, deviceScaleFactor) => {
    await metrics.send('Emulation.setDeviceMetricsOverride', {...viewport, deviceScaleFactor, mobile: false});
    await changing.waitForFunction(scale => devicePixelRatio === scale, deviceScaleFactor);
    // A DPR-only CDP override can leave the canvas idle. Wake eframe without
    // sending pointer input into the selection being tested.
    await changing.evaluate(() => window.dispatchEvent(new Event('pageshow')));
    await changing.waitForFunction(scale => window.idea2crateVirtualDesktop.snapshot().pixels_per_point === scale, deviceScaleFactor);
    await settle(changing);
  };
  const oldBounds = (await inspect(changing)).bounds;
  await setDensity(captureViewport, 2);
  const densityProbe = (await inspect(changing)).bounds;
  // Chromium emulation can change DPR independently of the observed canvas backing size.
  // Compensate for the canvas only; the footer keeps its CSS height.
  const canvasHeight = oldBounds[3];
  const footerHeight = captureViewport.height - canvasHeight;
  const denserViewport = {
    width: Math.round(captureViewport.width * oldBounds[2] / densityProbe[2]),
    height: Math.round(canvasHeight * canvasHeight / densityProbe[3]) + footerHeight,
  };
  await setDensity(captureViewport, 1);
  await startCapture(resizing, en.Capture);
  await drag(changing, [700, 220], [880, 340]);
  await waitForPin(changing, 1);
  assert.deepEqual((await inspect(changing)).clipboard_image_size, [180, 120]);

  await startCapture(resizing, en.Capture);
  await changing.mouse.move(900, 500);
  await changing.mouse.down();
  await changing.mouse.move(1100, 650, {steps: 12});
  await settle(changing);
  await setDensity(denserViewport, 2);
  assert.deepEqual((await inspect(changing)).bounds, oldBounds, 'this change only affects pixel density');
  await changing.mouse.up();
  await waitForControl(changing, en.Capture, {enabled: true});
  const cancelled = await inspect(changing);
  assert.deepEqual(cancelled.windows.filter(window => window.title.startsWith('pin-')).map(window => window.title), ['pin-1']);
  assert.deepEqual(cancelled.clipboard_image_size, [180, 120], 'a stale selection cannot replace the clipboard');

  await startCapture(resizing, en.Capture);
  await drag(changing, [900, 500], [1100, 650]);
  await waitForPin(changing, 2);
  assert.deepEqual((await inspect(changing)).clipboard_image_size, [400, 300]);
  const highDpiPin = await pinBounds(changing, 2);
  assert.deepEqual(highDpiPin, [900, 500, 1100, 650],
    'a high-DPI capture pins at the selection in screen points');
  await click(resizing, withValue(en.LocatePin, 2));
  await changing.keyboard.down('ArrowRight');
  await settle(changing);
  await changing.keyboard.up('ArrowRight');
  // One key press moves the pin one physical pixel at 2x.
  await waitForPinBounds(changing, 2, [900.5, 500, 1100.5, 650]);
  await changing.keyboard.down('ArrowLeft');
  await settle(changing);
  await changing.keyboard.up('ArrowLeft');
  await waitForPinBounds(changing, 2, highDpiPin);

  // Keep both wheel events within the gesture timeout even on a busy runner.
  await changing.evaluate(() => {
    const now = performance.now.bind(performance);
    const start = now();
    Object.defineProperty(performance, 'now', {value: () => start + (now() - start) / 100});
  });
  const zoomAt = async anchor => {
    const before = await pinBounds(changing, 2);
    await changing.mouse.move(...anchor);
    await settle(changing);
    await changing.locator('canvas').evaluate(canvas => canvas.dispatchEvent(new WheelEvent('wheel', {
      bubbles: true, deltaMode: WheelEvent.DOM_DELTA_LINE, deltaY: -1, shiftKey: true,
    })));
    await (await changing.waitForFunction(({title, right, left}) =>
      window.idea2crateVirtualDesktop.snapshot().windows.some(({title: name, bounds}) =>
        name === title && bounds[2] - bounds[0] > right - left),
    {title: 'pin-2', left: before[0], right: before[2]}, {timeout: 5000})).dispose();
    const after = await pinBounds(changing, 2);
    const pixel = 1 / (await inspect(changing)).pixels_per_point;
    for (const axis of [0, 1]) {
      const from = before[axis + 2] - before[axis];
      const to = after[axis + 2] - after[axis];
      assert.ok(to > from, 'wheel zoom grows the pin under the pointer');
      const fraction = (anchor[axis] - before[axis]) / from;
      assert.ok(Math.abs(after[axis] + to * fraction - anchor[axis]) <= pixel,
        'the image point under the pointer stays within one rendered pixel');
    }
    return after;
  };
  const zoomed = await zoomAt([970, 560]);
  await setDensity(captureViewport, 1);
  const snapped = await pinBounds(changing, 2);
  const halfPixel = 0.5 / (await inspect(changing)).pixels_per_point;
  for (const axis of [0, 1]) {
    assert.equal(snapped[axis + 2] - snapped[axis], zoomed[axis + 2] - zoomed[axis],
      'changing density preserves the window size');
    assert.ok(Math.abs(snapped[axis] - zoomed[axis]) <= halfPixel,
      'the window position is snapped to the nearest pixel at the new density');
  }
  await zoomAt([1000, 580]);
  await changing.close();
  console.log('PASS: changing canvas density cancels old selections and zoom anchors while preserving pin geometry');

  const fractionalScale = 1.25;
  // Scale the actual backing canvas. A CDP DPR override alone can leave its physical size unchanged.
  const fractional = await launchBrowser([`--force-device-scale-factor=${fractionalScale}`, '--window-size=1401,901']);
  try {
    const page = await fractional.newPage({viewport: null, locale: 'en-US'});
    const demo = await openDemo(page, index);
    const {x, y, width, height} = await page.locator('canvas').boundingBox();
    const backing = await page.locator('canvas').evaluate(canvas => [canvas.width, canvas.height]);
    assert.equal((await inspect(page)).pixels_per_point, fractionalScale);
    const span = [width, height];
    const toPixels = span.map((side, axis) => backing[axis] / side);
    assert.ok(toPixels.every(scale => Math.abs(scale - fractionalScale) < 0.002), 'the backing canvas follows the browser scale');

    // These CSS coordinates fall between source-pixel boundaries at 125%.
    const min = [793, 213];
    const max = [1099, 407];
    await startCapture(demo, en.Capture);
    await drag(page, [x + max[0], y + max[1]], [x + min[0], y + min[1]]);
    await waitForPin(page, 1);

    const low = min.map((point, axis) => Math.floor(point * toPixels[axis]));
    const high = max.map((point, axis) => Math.ceil(point * toPixels[axis]));
    assert.deepEqual((await inspect(page)).clipboard_image_size, high.map((edge, axis) => edge - low[axis]));
    const expected = [...low, ...high].map((edge, index) => edge / toPixels[index % 2]);
    const pin = await pinBounds(page, 1);
    assert.ok(pin.every((edge, index) => Math.abs(edge - expected[index]) < 0.05),
      `the pin follows the same source-pixel edges: ${pin} vs ${expected}`);
  } finally {
    await fractional.close();
  }
  console.log('PASS: a backward capture at fractional DPI uses the same pixel edges for placement and clipboard');

  const limited = await browser.newPage({viewport: captureViewport, locale: 'en-US', colorScheme: 'light'});
  await limited.clock.install();
  const textureLimit = 2048;
  await limited.addInitScript(({limit, capturing}) => {
    const prototype = WebGL2RenderingContext.prototype;
    const getParameter = prototype.getParameter;
    const readPixels = prototype.readPixels;
    window.captureReadbacks = 0;
    prototype.getParameter = function (name) {
      const value = getParameter.call(this, name);
      return name === this.MAX_TEXTURE_SIZE ? Math.min(limit, value) : value;
    };
    prototype.readPixels = function (...args) {
      window.captureReadbacks++;
      return readPixels.apply(this, args);
    };
    const schedule = window.requestAnimationFrame.bind(window);
    window.requestAnimationFrame = callback => schedule(time => {
      if (window.holdCaptureFrame && window.idea2crateVirtualDesktop?.snapshot().controls.some(control =>
        control.label === capturing && control.role === 'Button')) {
        window.holdCaptureFrame = false;
        window.releaseCaptureFrame = () => callback(performance.now());
      } else {
        callback(time);
      }
    });
  }, {limit: textureLimit, capturing: en.Capturing});
  const limitedErrors = [];
  limited.on('pageerror', error => limitedErrors.push(String(error)));
  const limitedDemo = await openDemo(limited, index);
  await startCapture(limitedDemo, en.Capture);
  await drag(limited, [700, 220], [880, 340]);
  await waitForPin(limited, 1);
  const limitedPin = await pinBounds(limited, 1);

  await limited.evaluate(() => {
    // WebGL may leave the destination untouched when a read fails.
    const prototype = WebGL2RenderingContext.prototype;
    const readPixels = prototype.readPixels;
    prototype.readPixels = () => {
      prototype.readPixels = readPixels;
    };
  });
  await click(limitedDemo, en.Capture);
  await waitForControl(limited, en.EmptyCapture, {timeout: 5000});
  assert.deepEqual(await pinBounds(limited, 1), limitedPin);
  assert.deepEqual((await inspect(limited)).clipboard_image_size, [180, 120]);

  await limited.locator('canvas').focus();
  await limited.evaluate(() => { window.holdCaptureFrame = true; });
  await limited.keyboard.press('ControlOrMeta+Shift+2');
  await limited.waitForFunction(() => typeof window.releaseCaptureFrame === 'function', null, {polling: 50, timeout: 5000});
  const captureControls = (await inspect(limited)).controls;
  assert.ok(captureControls.some(control => control.label === en.Capturing && !control.disabled));
  for (const label of [en.Close, withValue(en.LocatePin, 1)]) {
    assert.ok(captureControls.some(control => control.label === label && control.disabled),
      `${label} is disabled while waiting for the screenshot`);
  }
  await limited.clock.fastForward(5500);
  await limited.evaluate(() => window.releaseCaptureFrame());
  await waitForControl(limited, en.CaptureReadbackFailed, {timeout: 5000});
  await waitForControl(limited, en.Close, {enabled: true});
  assert.deepEqual(await pinBounds(limited, 1), limitedPin);
  assert.deepEqual((await inspect(limited)).clipboard_image_size, [180, 120]);
  console.log('PASS: expired readbacks release the capture UI and preserve existing pins and clipboard');

  const wide = {width: textureLimit + 152, height: captureViewport.height};
  await limited.setViewportSize(wide);
  await limited.waitForFunction(width => document.querySelector('canvas').width === width, wide.width);
  const readbacksBeforeLimit = await limited.evaluate(() => window.captureReadbacks);
  await click(limitedDemo, en.Capture);
  await waitForControl(limited, withValue(en.TextureLimit, textureLimit), {timeout: 5000});
  assert.deepEqual(await pinBounds(limited, 1), limitedPin);
  assert.deepEqual((await inspect(limited)).clipboard_image_size, [180, 120]);
  assert.equal(await limited.evaluate(() => window.captureReadbacks), readbacksBeforeLimit,
    'the oversized canvas is rejected before reading pixels from WebGL');
  await limited.setViewportSize({...captureViewport, width: textureLimit});
  await limited.waitForFunction(width => document.querySelector('canvas').width === width, textureLimit);
  await startCapture(limitedDemo, en.Capture);
  await drag(limited, [900, 500], [1100, 650]);
  await waitForPin(limited, 2);
  assert.deepEqual((await inspect(limited)).clipboard_image_size, [200, 150]);
  assert.equal(await limited.evaluate(() => window.captureReadbacks), readbacksBeforeLimit + 1);
  assert.deepEqual(limitedErrors, []);
  await limited.close();
  console.log('PASS: oversized capture skips readback, preserves pins and clipboard, and can be retried');

  const touchCapture = await browser.newPage({
    viewport: captureViewport, locale: 'en-US', colorScheme: 'light', hasTouch: true,
  });
  const workersStarted = [];
  touchCapture.on('worker', worker => workersStarted.push(worker.url()));
  const capturePage = await openDemo(touchCapture, index);
  const captureTouch = await touchCapture.context().newCDPSession(touchCapture);
  const contact = (type, ...touchPoints) => captureTouch.send('Input.dispatchTouchEvent', {type, touchPoints});
  const captureOnePixel = async (x, y) => {
    await contact('touchStart', {x, y});
    await settle(touchCapture);
    await contact('touchMove', {x: x + 1, y: y + 1});
    await settle(touchCapture);
    await contact('touchEnd');
  };
  await startCapture(capturePage, en.Capture);
  await captureOnePixel(980, 650);
  await waitForPin(touchCapture, 1);
  const previousPin = await pinBounds(touchCapture, 1);
  const previousClipboard = (await inspect(touchCapture)).clipboard_image_size;
  assert.deepEqual(previousClipboard, [1, 1]);
  await startCapture(capturePage, en.Capture);
  await contact('touchStart', {x: 900, y: 430});
  await settle(touchCapture);
  await contact('touchCancel');
  await touchCapture.mouse.move(901, 431);
  await settle(touchCapture);
  await touchCapture.mouse.move(1080, 612, {steps: 5});
  await settle(touchCapture);
  await touchCapture.mouse.up();
  await settle(touchCapture);
  assert.deepEqual((await inspect(touchCapture)).clipboard_image_size, previousClipboard);
  assert.equal(await touchCapture.locator('canvas').evaluate(canvas => getComputedStyle(canvas).cursor), 'crosshair');

  const canvasEvents = events => touchCapture.locator('canvas').evaluate((canvas, events) => {
    for (const [type, clientX, clientY, buttons] of events) {
      const EventType = type === 'mousemove' ? MouseEvent : PointerEvent;
      canvas.dispatchEvent(new EventType(type, {bubbles: true, clientX, clientY, button: 0, buttons}));
    }
  }, events);
  await canvasEvents([['pointerup', 900, 430, 0], ['pointerdown', 982, 650, 1]]);
  await settle(touchCapture);
  assert.ok(!(await inspect(touchCapture)).windows.some(window => window.title === 'pin-2'),
    'an older release cannot complete a new press delivered in the same frame');
  assert.deepEqual((await inspect(touchCapture)).clipboard_image_size, previousClipboard);
  await canvasEvents([['mousemove', 983, 651, 1], ['pointerup', 983, 651, 0]]);
  await waitForPin(touchCapture, 2);
  await settle(touchCapture);
  assert.deepEqual((await inspect(touchCapture)).clipboard_image_size, [1, 1]);
  assert.deepEqual(await pinBounds(touchCapture, 1), previousPin);
  const tinyBounds = await pinBounds(touchCapture, 2);
  await touchCapture.mouse.click((tinyBounds[0] + tinyBounds[2]) / 2,
    (tinyBounds[1] + tinyBounds[3]) / 2, {button: 'right'});
  await settle(touchCapture);
  await click(capturePage, en.MoreActions);
  assert.ok((await inspect(touchCapture)).controls.some(control =>
    control.label === en.NoImageText && control.disabled));
  assert.deepEqual(workersStarted, [], 'one-pixel pins must not start the OCR worker');
  await touchCapture.close();
  console.log('PASS: touch cancellation preserves the clipboard and single-pixel captures skip OCR startup');

  const edgePage = await browser.newPage({
    viewport: captureViewport, locale: 'en-US', colorScheme: 'light', hasTouch: true,
  });
  const edgeDemo = await openDemo(edgePage, index);
  await startCapture(edgeDemo, en.Capture);
  const [, , captureRight, captureBottom] = (await inspect(edgePage)).bounds;
  const selectionBottom = captureBottom - 7;
  await drag(edgePage, [900, selectionBottom - 470], [1380, selectionBottom]);
  await waitForPin(edgePage, 1);
  await settle(edgePage);
  const source = await pinBounds(edgePage, 1);
  await edgePage.mouse.click(1100, 550);
  await edgePage.keyboard.press('ControlOrMeta+x');
  await waitForPin(edgePage, 1, {present: false});
  await edgePage.keyboard.press('ControlOrMeta+v');
  await waitForPin(edgePage, 2, {focused: true});
  assert.deepEqual(await pinBounds(edgePage, 2), source, 'the first paste after cutting is in place');
  await edgePage.keyboard.press('ControlOrMeta+c');
  await settle(edgePage);
  await edgePage.keyboard.press('Shift+ArrowLeft');
  await (await edgePage.waitForFunction(left => window.idea2crateVirtualDesktop.snapshot().windows.some(window =>
    window.title === 'pin-2' && window.bounds[0] < left), source[0], {timeout: 5000})).dispose();
  const movedAfterCopy = await pinBounds(edgePage, 2);
  const positions = new Set([JSON.stringify(movedAfterCopy)]);
  await edgePage.mouse.click((movedAfterCopy[0] + movedAfterCopy[2]) / 2,
    (movedAfterCopy[1] + movedAfterCopy[3]) / 2, {button: 'right'});
  await click(edgeDemo, en.MoreActions);
  const pasteMenu = await edgePage.waitForFunction(label => window.idea2crateVirtualDesktop.snapshot().controls.find(control =>
    control.label === label || control.label.startsWith(`${label} `))?.label, en.Paste);
  await click(edgeDemo, await pasteMenu.jsonValue());
  await pasteMenu.dispose();
  for (let id = 3; id <= 6; id++) {
    if (id > 3) await edgePage.keyboard.press('ControlOrMeta+v');
    await waitForPin(edgePage, id, {focused: true});
    const bounds = await pinBounds(edgePage, id);
    assert.deepEqual([bounds[2] - bounds[0], bounds[3] - bounds[1]], [480, 470]);
    assert.ok(bounds[0] >= 0 && bounds[1] >= 0 && bounds[2] <= captureRight && bounds[3] <= captureBottom);
    if (id === 3) {
      assert.ok(Math.abs(bounds[0] - source[0]) < Math.abs(bounds[0] - movedAfterCopy[0]),
        'paste anchors to the position at the time of copying');
    }
    positions.add(JSON.stringify(bounds));
  }
  assert.equal(positions.size, 5, 'copies stay separately visible after reaching the screen edge');
  console.log('PASS: paste in place after cutting and cascade copies past a screen edge');

  for (let id = 7; id <= 9; id++) {
    await edgePage.keyboard.press('ControlOrMeta+v');
    await waitForPin(edgePage, id);
    await settle(edgePage);
  }
  const pinLabels = new Set(Array.from({length: 9}, (_, index) => withValue(en.LocatePin, index + 1)));
  const listRows = async () => (await inspect(edgePage)).controls
    .filter(control => pinLabels.has(control.label))
    .sort((a, b) => a.bounds[1] - b.bounds[1]);
  const currentOrder = async () => (await listRows()).map(row => row.label);
  const initialOrder = await currentOrder();
  const lastLabel = withValue(en.LocatePin, 2);
  assert.equal(initialOrder[0], withValue(en.LocatePin, 9));
  assert.ok(initialOrder.length >= 3 && initialOrder.length < 8, 'the list only lays out rows near its viewport');
  assert.ok(!initialOrder.includes(lastLabel), 'the last pin starts outside the list viewport');
  const [firstRow, secondRow] = await listRows();
  const handleControl = (await inspect(edgePage)).controls.find(control =>
    control.label === en.DragToReorder && control.bounds[1] === firstRow.bounds[1]);
  const [handleLeft, handleTop, handleRight, handleBottom] = handleControl.bounds;
  const fromHandle = [(handleLeft + handleRight) / 2, (handleTop + handleBottom) / 2];
  const visibleDrop = [fromHandle[0], secondRow.bounds[3] - 8];
  const startListDrag = async (target, button = 'left') => {
    await edgePage.mouse.move(...fromHandle);
    await edgePage.mouse.down({button});
    await settle(edgePage);
    await edgePage.mouse.move(...target, {steps: 8});
    await settle(edgePage);
  };
  await startListDrag(visibleDrop, 'right');
  await edgePage.mouse.up({button: 'right'});
  await settle(edgePage);
  assert.deepEqual(await currentOrder(), initialOrder, 'right-button dragging does not reorder');

  const listTouch = await edgePage.context().newCDPSession(edgePage);
  const listContact = (type, point) => listTouch.send('Input.dispatchTouchEvent', {
    type, touchPoints: point ? [{x: point[0], y: point[1]}] : [],
  });
  await listContact('touchStart', fromHandle);
  await settle(edgePage);
  await listContact('touchMove', visibleDrop);
  await settle(edgePage);
  await listContact('touchCancel');
  await edgePage.mouse.move(...visibleDrop);
  await settle(edgePage);
  await edgePage.mouse.up();
  await settle(edgePage);
  assert.deepEqual(await currentOrder(), initialOrder, 'a late release does not finish a cancelled touch drag');

  await startListDrag(visibleDrop);
  await edgePage.keyboard.press('Escape');
  await settle(edgePage);
  await edgePage.mouse.up();
  await settle(edgePage);
  assert.deepEqual(await currentOrder(), initialOrder, 'Escape cancels a list drag');

  const rowHeight = firstRow.bounds[3] - firstRow.bounds[1];
  const edgeDrop = [fromHandle[0], firstRow.bounds[1] + rowHeight * 3.5 - 4];
  const outsideList = [480, fromHandle[1]];
  const cardSample = {x: 500, y: Math.round(fromHandle[1]), width: 40, height: 8};
  const background = await edgePage.screenshot({clip: cardSample});
  await startListDrag(outsideList);
  assert.ok(!(await edgePage.screenshot({clip: cardSample})).equals(background),
    'the lifted card is painted outside the list on drag start');
  await edgePage.mouse.move(...edgeDrop);
  await edgePage.waitForFunction(({label, y}) => window.idea2crateVirtualDesktop.snapshot().controls.some(row =>
    row.label === label && (row.bounds[1] + row.bounds[3]) / 2 < y && row.bounds[3] >= y),
  {label: lastLabel, y: edgeDrop[1]}, {timeout: 8000});
  await edgePage.mouse.move(...outsideList);
  await settle(edgePage);
  assert.ok(!(await edgePage.screenshot({clip: cardSample})).equals(background),
    'the card still follows the pointer after its source row scrolls out of view');
  await edgePage.mouse.move(...edgeDrop);
  await settle(edgePage);
  await edgePage.mouse.up();
  await settle(edgePage);
  assert.deepEqual((await currentOrder()).slice(-2), [lastLabel, initialOrder[0]]);
  await edgePage.mouse.wheel(0, -1000);
  await edgePage.waitForFunction(label => window.idea2crateVirtualDesktop.snapshot().controls.some(
    row => row.label === label), initialOrder[1]);
  assert.equal((await currentOrder())[0], initialOrder[1]);
  await assertClipboardIsolated(edgePage);
  await edgePage.close();
  console.log('PASS: the pin list cancels interrupted drags and can reorder through edge scrolling');

  const capture4k = {width: 3840, height: 2160};
  const large = await browser.newPage({viewport: capture4k,
    locale: 'en-US', colorScheme: 'light'});
  await large.addInitScript(({width, height}) => {
    const stats = window.fullSizeTextures = {uploads: 0, live: 0};
    const textures = new WeakSet();
    for (const {prototype} of [WebGLRenderingContext, WebGL2RenderingContext]) {
      for (const [method, sizeOffset] of [['texImage2D', 3], ['texSubImage2D', 4]]) {
        const upload = prototype[method];
        prototype[method] = function (...args) {
          const result = upload.apply(this, args);
          if (args[sizeOffset] === width && args[sizeOffset + 1] === height) {
            stats.uploads++;
            const texture = this.getParameter(this.TEXTURE_BINDING_2D);
            if (texture && !textures.has(texture)) {
              textures.add(texture);
              stats.live++;
            }
          }
          return result;
        };
      }
      const remove = prototype.deleteTexture;
      prototype.deleteTexture = function (texture) {
        if (textures.delete(texture)) stats.live--;
        return remove.call(this, texture);
      };
    }
  }, capture4k);
  const textureStats = () => large.evaluate(() => window.fullSizeTextures);
  const largeDemo = await openDemo(large, index);
  const largeCanvas = large.locator('canvas');
  const footerSpace = capture4k.height - (await largeCanvas.boundingBox()).height;
  await large.setViewportSize({width: capture4k.width, height: capture4k.height + Math.ceil(footerSpace)});
  await large.waitForFunction(({width, height}) => {
    const canvas = document.querySelector('canvas');
    return canvas.width === width && canvas.height === height;
  }, capture4k);
  await startCapture(largeDemo, en.Capture);
  await large.mouse.click(20, 2140);
  await waitForPinBounds(large, 1, [0, 0, capture4k.width, capture4k.height]);
  assert.deepEqual((await inspect(large)).clipboard_image_size, [3840, 2160],
    'a full-screen capture keeps the original 4K resolution');
  await settle(large);
  const finishLargeEdit = async () => {
    await click(largeDemo, en.DoneEditing);
    await large.waitForFunction(label => !window.idea2crateVirtualDesktop.snapshot().controls.some(control => control.label === label), en.DoneEditing);
    await settle(large);
  };
  const initialTextures = await textureStats();
  assert.ok(initialTextures.live > 0, 'the WebGL probe sees the captured pin texture');
  await large.mouse.click(320, 900);
  await large.keyboard.press('e');
  await waitForControl(large, en.DoneEditing);
  await finishLargeEdit();
  assert.deepEqual(await textureStats(), initialTextures,
    'opening and finishing an unchanged pin reuses its full-size texture');

  const inkSample = {x: 1908, y: 1123, width: 6, height: 6};
  const unmarked = await large.screenshot({clip: inkSample});
  await large.mouse.click(320, 900);
  await large.keyboard.press('e');
  await waitForControl(large, en.DoneEditing);
  await click(largeDemo, en.Arrow);
  await drag(large, [220, 300], [3600, 1950]);
  await settle(large);
  const fullScreenPin = await pinBounds(large, 1);
  await click(largeDemo, en.MarkStyle, 'Button', fullScreenPin);
  await waitForControl(large, en.HexColor);
  assert.deepEqual(await pinBounds(large, 1), fullScreenPin,
    'opening styles keeps the full-screen pin geometry');
  await click(largeDemo, en.MarkStyle, 'Button', fullScreenPin);
  await finishLargeEdit();
  const marked = await large.screenshot({clip: inkSample});
  assert.ok(!marked.equals(unmarked), 'the committed bitmap contains the diagonal mark');
  const beforePaste = await textureStats();
  await large.mouse.click(320, 900);
  await settle(large);
  await large.keyboard.press('ControlOrMeta+c');
  await settle(large);
  await large.keyboard.press('ControlOrMeta+v');
  try {
    await waitForPin(large, 2);
  } catch (cause) {
    const details = await large.evaluate(() => {
      const {focused_window, clipboard_image_size, windows} = window.idea2crateVirtualDesktop.snapshot();
      return {
        activeElement: document.activeElement?.id,
        focused: document.hasFocus(),
        focusedWindow: focused_window,
        clipboardImageSize: clipboard_image_size,
        clipboardAttempts: window.clipboardAttempts,
        lastShortcut: window.lastClipboardShortcut,
        windows: windows.map(window => window.title),
      };
    }).catch(() => null);
    throw new Error(`4K paste did not create a pin: ${JSON.stringify(details)}`, {cause});
  }
  await settle(large);
  await assertClipboardIsolated(large);
  assert.deepEqual(await textureStats(), beforePaste, 'pasting reuses the existing full-size texture');
  assert.deepEqual(await pinBounds(large, 2), await pinBounds(large, 1),
    'pasting a full-screen capture creates a second full-size pin');
  assert.deepEqual((await inspect(large)).clipboard_image_size, [3840, 2160]);
  assert.ok((await large.screenshot({clip: inkSample})).equals(marked),
    'the pasted bitmap contains the same rendered pixels');
  const pasted = await inspect(large);
  assert.equal(pasted.focused_window, pasted.windows.find(window => window.title === 'pin-2').id);
  await large.keyboard.press('e');
  await waitForControl(large, en.DoneEditing);
  await click(largeDemo, en.SelectObject);
  await large.mouse.move(1910, 1125);
  await large.waitForFunction(() => getComputedStyle(document.querySelector('canvas')).cursor === 'move');

  await click(largeDemo, en.Pen);
  // Deliver a closed gesture within one frame. Sampling only its final
  // position would leave a dot at the start and lose the three corners.
  await large.locator('canvas').evaluate(canvas => {
    const dispatch = (type, x, y, down) => {
      const EventType = type === 'mousemove' ? MouseEvent : PointerEvent;
      canvas.dispatchEvent(new EventType(type, {
        bubbles: true, clientX: x, clientY: y, button: 0, buttons: down ? 1 : 0,
      }));
    };
    dispatch('pointerup', 240, 450, false);
    dispatch('pointerdown', 300, 500, true);
    dispatch('mousemove', 420, 500, true);
    dispatch('mousemove', 420, 600, true);
    dispatch('mousemove', 300, 600, true);
    dispatch('pointerup', 300, 500, false);
    dispatch('mousemove', 600, 500, false);
  });
  await settle(large);
  await click(largeDemo, en.SelectObject);
  await large.mouse.move(420, 550);
  await settle(large);
  assert.equal(await large.locator('canvas').evaluate(canvas => getComputedStyle(canvas).cursor),
    'move', 'the fast stroke retains its far edge');
  await large.mouse.move(560, 500);
  await settle(large);
  assert.equal(await large.locator('canvas').evaluate(canvas => getComputedStyle(canvas).cursor),
    'default', 'movement after release does not extend the stroke');
  await large.keyboard.press('ControlOrMeta+z');
  await settle(large);
  await large.mouse.move(420, 551);
  await settle(large);
  assert.equal(await large.locator('canvas').evaluate(canvas => getComputedStyle(canvas).cursor),
    'default', 'one undo removes the entire stroke');
  await finishLargeEdit();
  for (const id of [2, 1]) {
    await large.mouse.click(320, 900);
    await large.keyboard.press('Escape');
    await waitForPin(large, id, {present: false});
    await settle(large);
  }
  assert.equal((await textureStats()).live, 0, 'closing both pins releases their full-size textures');
  assert.deepEqual((await inspect(large)).clipboard_image_size, [3840, 2160],
    'releasing a texture leaves copied pixels available');
  await large.close();
  console.log('PASS: 4K pins reuse and release textures, retain editable annotations and undo fast strokes');

  const slow = await browser.newPage({
    viewport: {width: 320, height: 140}, locale: 'en-US', colorScheme: 'dark',
  });
  await slow.clock.install();
  const delayedAssets = Promise.withResolvers();
  await slow.context().route('**/pkg/snip2pin.js', async route => {
    await delayedAssets.promise;
    await route.continue();
  });
  try {
    await Promise.all([
      slow.context().waitForEvent('request', {
        predicate: request => new URL(request.url()).pathname.endsWith('/pkg/snip2pin.js'),
        timeout: 10000,
      }),
      slow.waitForEvent('requestfinished', {
        predicate: request => new URL(request.url()).pathname.endsWith('/pkg/snip2pin_bg.wasm'),
        timeout: 10000,
      }),
      slow.goto(index.href, {waitUntil: 'commit'}),
    ]);
    await slow.clock.fastForward(5000);
    assert.equal(await slow.locator('#status').getAttribute('data-startup-error'), null);
    assert.ok(await slow.getByRole('status').filter({hasText: 'still loading'}).isVisible());
    assert.equal(await slow.locator('html').getAttribute('lang'), 'en');
    await slow.mouse.move(160, 72);
    await slow.mouse.wheel(0, 240);
    await slow.waitForFunction(() => {
      const panel = document.querySelector('#status').getBoundingClientRect();
      return [...document.querySelector('#status-actions').children].every(action => {
        const rect = action.getBoundingClientRect();
        return rect.height > 0 && rect.top >= panel.top && rect.bottom <= panel.bottom
          && rect.left >= 0 && rect.right <= innerWidth && rect.bottom <= innerHeight;
      });
    });
    await slow.getByRole('button', {name: 'Reload demo'}).focus();
    await slow.keyboard.press('Tab');
    assert.ok(await slow.getByRole('link', {name: 'Download Snip2Pin'}).evaluate(link =>
      link === document.activeElement));
  } finally {
    delayedAssets.resolve();
  }
  await waitForDemo(slow);
  assert.ok(await slow.getByRole('link', {name: 'Download Snip2Pin'}).evaluate(link =>
    link === document.activeElement), 'finishing startup must keep the download link focused');
  await slow.keyboard.press('Tab');
  assert.ok(await slow.getByRole('link', {name: 'MIT', exact: true}).evaluate(link =>
    link === document.activeElement), 'Tab continues to the license after startup');
  await slow.close();
  console.log('PASS: WASM downloads alongside the bindings, and keyboard users keep their place while the demo loads');

  const firstFrame = await browser.newPage({locale: 'en-US'});
  await firstFrame.clock.install();
  await firstFrame.addInitScript(() => {
    const native = window.ResizeObserver;
    const firstCanvasSize = new Promise(resolve => { window.releaseCanvasSize = resolve; });
    window.ResizeObserver = class extends native {
      constructor(callback) {
        super((entries, observer) => {
          if (entries.some(entry => entry.target.id === 'canvas')) {
            window.canvasSizePending = true;
            firstCanvasSize.then(() => callback(entries, observer));
          } else {
            callback(entries, observer);
          }
        });
      }
    };
  });
  await firstFrame.goto(index.href);
  await firstFrame.waitForFunction(() => window.canvasSizePending);
  await firstFrame.clock.fastForward(5000);
  assert.ok(await firstFrame.getByRole('status').filter({hasText: 'still loading'}).isVisible(),
    'keep a visible loading state after renderer setup until the canvas draws');
  assert.ok(await firstFrame.getByRole('button', {name: 'Reload demo'}).isVisible());
  assert.ok(await firstFrame.getByRole('link', {name: 'Download Snip2Pin'}).isVisible());
  await firstFrame.evaluate(() => window.releaseCanvasSize());
  await waitForDemo(firstFrame);
  assert.ok(await firstFrame.getByRole('link', {name: 'Download Snip2Pin'}).isVisible());
  await firstFrame.reload();
  await firstFrame.waitForFunction(() => window.canvasSizePending);
  await firstFrame.locator('#canvas').evaluate(loseWebGl);
  const interruptedStartup = firstFrame.getByRole('status').filter({hasText: 'stopped rendering'});
  await interruptedStartup.waitFor({timeout: 5000});
  await assert.rejects(waitForDemo(firstFrame), /Virtual Desktop startup failed: WebGL context lost/);
  await firstFrame.clock.fastForward(5000);
  await firstFrame.evaluate(() => window.releaseCanvasSize());
  await settle(firstFrame);
  assert.ok(await interruptedStartup.isVisible(), 'a late first frame cannot dismiss the graphics error');
  assert.ok(await firstFrame.getByRole('button', {name: 'Reload demo'}).isVisible());
  assert.ok(await firstFrame.getByRole('link', {name: 'Download Snip2Pin'}).isVisible());
  await firstFrame.close();
  console.log('PASS: recovery actions stay available when the first canvas frame is delayed or loses WebGL');

  const unavailable = await browser.newPage({locale: 'zh-CN'});
  const entry = new URL((await unavailable.request.get(index.href)).url());
  await unavailable.context().route(entry.href, async route => {
    const response = await route.fetch();
    const html = await response.text();
    assert.match(html, /data-bindings="\.\/app-[a-f0-9]{64}\/pkg\/snip2pin\.js"/,
      'the entry page points to versioned bindings');
    await route.fulfill({response, body: html.replace(/data-bindings="[^"]+"/,
      'data-bindings="./old-deployment/snip2pin.js"')});
  });
  await assert.rejects(openDemo(unavailable, entry), /Virtual Desktop startup failed:/);
  await unavailable.getByRole('status').filter({hasText: '演示加载失败'}).waitFor({timeout: 5000});
  assert.equal(await unavailable.locator('html').getAttribute('lang'), 'zh-CN');
  const download = unavailable.getByRole('link', {name: '下载 Snip2Pin'});
  assert.equal(await download.getAttribute('href'), 'https://github.com/Idea2Crate/Snip2Pin/releases/latest');
  await unavailable.getByRole('button', {name: '重新加载'}).click();
  await waitForDemo(unavailable);
  await waitForControl(unavailable, zh.Capture);
  console.log('PASS: retry loads the current demo after a stale entry page loses its assets');

  const noGraphics = await browser.newPage({locale: 'en-US'});
  await noGraphics.addInitScript(() => {
    const getContext = HTMLCanvasElement.prototype.getContext;
    HTMLCanvasElement.prototype.getContext = function (kind, ...options) {
      if (this.id === 'canvas' && (kind === 'webgl' || kind === 'webgl2')) return null;
      return getContext.call(this, kind, ...options);
    };
  });
  await assert.rejects(openDemo(noGraphics, index), /renderer initialization/);
  await noGraphics.getByRole('status').filter({hasText: 'WebGL'}).waitFor({timeout: 5000});
  assert.ok(await noGraphics.getByRole('link', {name: 'Download Snip2Pin'}).isVisible());
  assert.ok(await noGraphics.getByRole('button', {name: 'Reload demo'}).isVisible());
  await noGraphics.close();
  console.log('PASS: browsers without WebGL explain the graphics requirement and offer the desktop download');

  const interrupted = await browser.newPage({viewport, locale: 'zh-CN'});
  const graphics = await openDemo(interrupted, index);
  await click(graphics, zh.Language, 'ComboBox');
  await click(graphics, 'English');
  await startCapture(graphics, en.Capture);
  const canvas = graphics.frame.locator('#canvas');
  const origin = await canvas.boundingBox();
  await drag(interrupted, [origin.x + 700, origin.y + 220], [origin.x + 880, origin.y + 340]);
  await waitForPin(graphics.frame, 1);
  await canvas.focus();
  await canvas.evaluate(loseWebGl);
  const recovery = interrupted.locator('#status');
  await recovery.waitFor({timeout: 5000});
  assert.ok(await canvas.evaluate(element => element.inert));
  assert.equal(await interrupted.locator('html').getAttribute('lang'), 'zh-CN');
  const reload = recovery.locator('#retry');
  assert.ok(await reload.evaluate(button => button === document.activeElement));
  const downloadAfterLoss = recovery.locator('#download');
  assert.ok(await downloadAfterLoss.isVisible());
  assert.ok((await inspect(graphics.frame)).windows.some(window => window.title === 'pin-1'),
    'a graphics error must not clear the demo session before the user reloads');
  await interrupted.setViewportSize({width: 320, height: 140});
  await downloadAfterLoss.click({trial: true, timeout: 5000});
  await interrupted.setViewportSize(viewport);
  await interrupted.keyboard.press('Enter');
  await waitForDemo(interrupted);
  assert.ok(!(await inspect(interrupted)).windows.some(window => window.title === 'pin-1'));
  await interrupted.close();
  console.log('PASS: WebGL loss keeps the download and offers keyboard recovery without automatically clearing the demo');

  const disabled = await browser.newPage({javaScriptEnabled: false});
  await disabled.goto(url.href);
  const help = disabled.frameLocator('iframe[title="Application help"]');
  const fallback = help.locator('noscript p');
  assert.ok(await fallback.isVisible());
  assert.match(await fallback.textContent(), /Enable JavaScript to use the interactive demo/);
  assert.ok(await help.getByRole('link', {name: 'Download Snip2Pin'}).isVisible());
  console.log('PASS: the download link remains available with JavaScript disabled');
} finally {
  await browser.close();
}
