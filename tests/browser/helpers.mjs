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

const clientFor = frame => new VirtualDesktopPage(frame.page?.() ?? frame, {frame});
export const control = (frame, role, label, options) => clientFor(frame).control(role, label, options);
export const inspect = frame => clientFor(frame).snapshot();
export const settle = frame => clientFor(frame).settle();
export const resetDemo = ({frame}) => clientFor(frame).reset();

export async function waitForControl(frame, label, {role, enabled = false, timeout} = {}) {
  assert.equal(typeof label, 'string', 'Expected a control label from the translation catalogue');
  const handle = await frame.waitForFunction(
    ({label, role, enabled}) => window.idea2crateVirtualDesktop?.snapshot().controls.some(control =>
      control.label === label && (!role || control.role === role) && (!enabled || !control.disabled)),
    {label, role, enabled}, {timeout},
  );
  await handle.dispose();
}

export async function waitForPin(frame, id, {present = true, focused = false} = {}) {
  const handle = await frame.waitForFunction(
    ({title, present, focused}) => {
      const state = window.idea2crateVirtualDesktop.snapshot();
      const pin = state.windows.find(window => window.title === title);
      return present ? pin && (!focused || pin.id === state.focused_window) : !pin;
    },
    {title: `pin-${id}`, present, focused},
  );
  await handle.dispose();
}

export async function assertClipboardIsolated(frame) {
  assert.deepEqual(await frame.evaluate(() => window.clipboardAttempts), [],
    'the demo must intercept clipboard shortcuts without using the browser clipboard');
}

export async function waitForDemo(page, frame) {
  const app = new VirtualDesktopPage(page, {frame});
  await app.ready();
  await app.settle();
  return app.frame;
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
  const box = await frame.locator('canvas').boundingBox();
  const [left, top, right, bottom] = controls[0].bounds;
  const x = box.x + (left + right) / 2 * snapshot.zoom_factor;
  const y = box.y + (top + bottom) / 2 * snapshot.zoom_factor;
  if (touch) await page.touchscreen.tap(x, y);
  else await page.mouse.click(x, y);
  await settle(frame);
}

export async function startCapture(target, label, {grantDesktop = false} = {}) {
  await click(target, label);
  if (grantDesktop) {
    await target.page.locator('#capture-permission button[value="allow"]').click();
  }
  await target.frame.waitForFunction(() => getComputedStyle(document.querySelector('canvas')).cursor === 'crosshair');
}

export async function drag(page, from, to) {
  await page.mouse.move(...from);
  await page.mouse.down();
  await page.mouse.move(...to, {steps: 12});
  await page.mouse.up();
}
