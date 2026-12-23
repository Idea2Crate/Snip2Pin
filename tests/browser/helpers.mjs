import assert from 'node:assert/strict';
import {pathToFileURL} from 'node:url';
import {chromium} from 'playwright';

const clientPath = process.env.VIRTUAL_DESKTOP_CLIENT;
const {VirtualDesktopPage} = await import(clientPath
  ? pathToFileURL(clientPath)
  : new URL('../../.build/site/client.mjs', import.meta.url));

export function demoUrl() {
  const address = process.env.VIRTUAL_DESKTOP_URL;
  assert.ok(address, 'Set VIRTUAL_DESKTOP_URL to the demo URL before running browser tests');
  return new URL(address);
}

export function launchBrowser(args = []) {
  return chromium.launch({
    headless: true,
    args,
    ...(process.env.CHROMIUM_EXECUTABLE ? {executablePath: process.env.CHROMIUM_EXECUTABLE} : {}),
  });
}

const clientFor = surface => surface instanceof VirtualDesktopPage ? surface : new VirtualDesktopPage(surface);
export const control = (frame, role, label, options) => clientFor(frame).control(role, label, options);
export const inspect = frame => clientFor(frame).snapshot();
export const settle = frame => clientFor(frame).settle();
export const canvas = frame => clientFor(frame).surface();
export const resetDemo = ({frame}) => clientFor(frame).reset();

export async function waitForKey(frame, key) {
  const app = clientFor(frame);
  await app.waitForSnapshot((state, key) =>
    state.controls.some(control => control.key === key && !control.disabled), key);
  return app.byKey(key);
}

export async function waitForControl(frame, label, {role, enabled = false, timeout} = {}) {
  assert.equal(typeof label, 'string', 'Expected a control label from the translation catalogue');
  await clientFor(frame).waitForSnapshot(
    (state, {label, role, enabled}) => state.controls.some(control =>
      control.label === label && (!role || control.role === role) && (!enabled || !control.disabled)),
    {label, role, enabled}, {timeout},
  );
}

export function waitForPin(frame, id, {present = true, focused = false} = {}) {
  return clientFor(frame).waitForSnapshot(
    (state, {title, present, focused}) => {
      const pin = state.windows.find(window => window.title === title);
      return present ? pin && (!focused || pin.id === state.focused_window) : !pin;
    },
    {title: `pin-${id}`, present, focused},
  );
}

export async function copyPinText(frame) {
  const app = clientFor(frame);
  await (await waitForKey(app, 'MoreActions')).click();
  await (await waitForKey(app, 'pin-copy-text')).click();
  // The menu can close before the app worker delivers the clipboard write.
  await app.waitForSnapshot(state => state.clipboard_has_text, undefined, {timeout: 5000});
}

export async function assertClipboardIsolated(frame) {
  assert.deepEqual(await clientFor(frame).page.evaluate(() => window.clipboardAttempts), [],
    'the demo must intercept clipboard shortcuts without using the browser clipboard');
}

export async function waitForDemo(page) {
  const app = clientFor(page);
  await app.ready();
  await app.settle();
  return page;
}

export async function waitForDesktopApp(page, id) {
  const frame = new VirtualDesktopPage(page, {canvas: `canvas.app-surface[data-app-id="${id}"]`});
  await frame.ready();
  await page.waitForFunction(selector =>
    document.querySelector(selector)?.style.clipPath.startsWith('path'), frame.canvas);
  // The first ready frame can precede the app's window and its controls.
  const {windows: [main]} = await frame.waitForSnapshot(state => state.windows.length === 1);
  return {page, frame, main};
}

export async function openVirtualDesktopPage(page, url) {
  await page.addInitScript(() => {
    const attempts = window.clipboardAttempts = [];
    Object.defineProperty(navigator, 'clipboard', {
      value: Object.fromEntries(['read', 'readText', 'write', 'writeText'].map(name => [
        name, async () => { attempts.push(name); throw new Error('Browser clipboard access'); },
      ])),
    });
    const clipboardShortcut = event => (event.ctrlKey || event.metaKey) &&
      !event.shiftKey && !event.altKey && /^[cxv]$/i.test(event.key);
    window.addEventListener('keydown', event => {
      if (clipboardShortcut(event)) {
        window.lastClipboardShortcut = {key: event.key, target: event.target.id, focused: document.hasFocus()};
      }
    }, true);
    // Keep tests isolated even if the application's shortcut interception regresses.
    window.addEventListener('keydown', event => {
      if (clipboardShortcut(event) && !event.defaultPrevented) {
        attempts.push(event.key);
        event.preventDefault();
      }
    });
    for (const type of ['copy', 'cut', 'paste']) {
      window.addEventListener(type, event => {
        if (!event.isTrusted) return;
        attempts.push(type);
        event.preventDefault();
      }, true);
    }
  });
  const response = await page.goto(url.href);
  assert.ok(response?.ok(), `Demo page returned HTTP ${response?.status() ?? 'unknown'}`);
}

export async function checkLicenseLinks(page) {
  const pageLinks = page.locator('#app-links');
  for (const [href, heading] of [
    ['./links/LICENSE.txt', /^MIT License\b/],
    ['./links/THIRD_PARTY_NOTICES.txt', /^Snip2Pin third-party notices\b/],
  ]) {
    assert.equal(await pageLinks.locator(`a[href="${href}"]`).count(), 1);
    const response = await page.request.get(new URL(href, page.url()).href);
    assert.ok(response.ok(), `${href} returned HTTP ${response.status()}`);
    assert.match(response.headers()['content-type'], /^text\/plain\b/);
    assert.match(await response.text(), heading);
    await response.dispose();
  }
}

export async function openDemo(page, url) {
  await openVirtualDesktopPage(page, url);
  const frame = await waitForDemo(page);
  await assertClipboardIsolated(frame);
  return {page, frame};
}

export async function click({page, frame, touch = false}, label, role = 'Button', within) {
  await waitForControl(frame, label, {role, enabled: true});
  if (!touch && !within) {
    await control(frame, role, label).click();
    return;
  }
  const snapshot = await inspect(frame);
  const controls = snapshot.controls.filter(control => control.label === label && control.role === role && !control.disabled
    && (!within || control.bounds.every((edge, index) => index < 2 ? edge >= within[index] : edge <= within[index])));
  assert.equal(controls.length, 1, `${label}: ${JSON.stringify(snapshot.controls)}`);
  const box = await canvas(frame).boundingBox();
  const [left, top, right, bottom] = controls[0].bounds;
  const x = box.x + (left + right) / 2 * snapshot.zoom_factor;
  const y = box.y + (top + bottom) / 2 * snapshot.zoom_factor;
  if (touch) await page.touchscreen.tap(x, y);
  else await page.mouse.click(x, y);
  await settle(frame);
}

export async function startCapture(target, label) {
  await click(target, label);
  await waitForCapture(target);
}

export async function waitForCapture(target) {
  await target.page.waitForFunction(selector =>
    getComputedStyle(document.querySelector(selector)).cursor === 'crosshair', clientFor(target.frame).canvas);
}

export async function drag(page, from, to, waitForPointer) {
  await page.mouse.move(...from);
  const hover = await waitForPointer?.(from);
  await page.mouse.down();
  try {
    // Give egui a frame for the press before moving away from the drag target.
    await waitForPointer?.(from, hover.frame);
    await page.mouse.move(...to, {steps: 12});
    await waitForPointer?.(to);
  } finally {
    await page.mouse.up();
  }
}
