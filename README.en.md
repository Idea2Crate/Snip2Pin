# Snip2Pin

[![CI](https://img.shields.io/github/actions/workflow/status/Idea2Crate/Snip2Pin/ci.yml?branch=main&label=CI)](https://github.com/Idea2Crate/Snip2Pin/actions/workflows/ci.yml) [![License: MIT](https://img.shields.io/github/license/Idea2Crate/Snip2Pin)](LICENSE) [![Rust 1.101.0+](https://img.shields.io/badge/Rust-1.101.0%2B-b7410e?logo=rust)](Cargo.toml) [![Platforms](https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-2563eb)](#install)

[简体中文](README.md) · [Demo](https://idea2crate.github.io/Snip2Pin/) · [Stable](https://github.com/Idea2Crate/Snip2Pin/releases/latest) · [Releases](https://github.com/Idea2Crate/Snip2Pin/releases)

**Drag to capture. Release to pin.** Snip2Pin keeps the image where you captured it and copies it to the clipboard on macOS, Windows and Linux.

| [Check costs](#try-it-in-your-browser) | [Review code](#edit-a-pin) | [Copy tasks](#recognize-text) |
| :---: | :---: | :---: |
| [![The updated budget is ¥680. The pin still shows ¥800.](assets/readme/compare.webp)](assets/readme/compare.webp) | [![A red arrow points to the free shipping condition in the code.](assets/readme/mark-code.webp)](assets/readme/mark-code.webp) | [![Two selected lines from the pin pasted into Notes.](assets/readme/extract-tasks.webp)](assets/readme/extract-tasks.webp) |

[Watch the six-second capture and drag sequence](assets/readme/capture-and-pin.webp). Click a heading for instructions or an image to enlarge it. The demo uses fictional data.

## Try it in your browser

1. [Open the demo](https://idea2crate.github.io/Snip2Pin/). Snip2Pin starts automatically. Open Notes from the Dock and type “Budget 800”.
2. Move the windows apart. In Snip2Pin, choose **Capture & pin**, allow capture of the virtual desktop and drag across the text.
3. Release and drag the pin beside Notes. Change the original to “Budget 680”. The pin keeps the old number.
4. Right-click the pin, choose **Other actions → Copy Text from Image**, then paste into Notes. The first recognition loads the models.

The demo captures only the desktop inside the page and uses its own clipboard. Reloading clears your changes. Switching apps in the demo can cover overlapping pins, so keep the windows side by side.

## Install

Choose the [stable release](https://github.com/Idea2Crate/Snip2Pin/releases/latest) for basic capture. For text recognition and editing, pick a build with those features from [all releases](https://github.com/Idea2Crate/Snip2Pin/releases). Both features debuted in `1.0.0-alpha.1`. Builds marked **Pre-release** are still in testing. Check the version and download your package under Assets.

| System | Look for in the filename | Installation |
| --- | --- | --- |
| macOS 13+, Apple silicon | `aarch64-apple-darwin` · DMG | Open the DMG and drag the app to Applications |
| macOS 13+, Intel | `x86_64-apple-darwin` · DMG | Open the DMG and drag the app to Applications |
| Windows 10/11, x64 | `x86_64-pc-windows-msvc` · Setup.exe or ZIP | Run the installer or extract the portable ZIP and run `snip2pin.exe` |
| Linux, x64 | `x86_64-unknown-linux-gnu` · tar.gz or .deb | Extract and run `./snip2pin`, or install the .deb on Ubuntu 24.04 |

On macOS, check About This Mac for your chip or processor type. The Windows installer adds a Start menu entry and offers a desktop shortcut. Use Windows Settings to uninstall it.

Packages marked `-unverified` lack Apple notarization on macOS and a Windows signature. Starting with 1.0.0-alpha.2, the Mac app uses a dedicated self-signed certificate. Upgrading from an earlier identity may require screen recording access again. The OS or device policy may block them. Open Snip2Pin from Applications. If macOS cannot verify the developer, check the source and download checksum. Only if you trust the app, follow [Apple's instructions](https://support.apple.com/en-us/102445) to choose **Open Anyway** for Snip2Pin in **System Settings → Privacy & Security**.

<details>
<summary>Verify the download (optional)</summary>

In your downloads folder, run the command for your system with the full filename in place of `PACKAGE`. Compare the hash with the `sha256:` value shown for the same filename under Assets on that release, ignoring letter case.

| System | Command |
| --- | --- |
| macOS | `shasum -a 256 "PACKAGE"` |
| Windows PowerShell | `Get-FileHash -Algorithm SHA256 -LiteralPath "PACKAGE"` |
| Linux | `sha256sum "PACKAGE"` |

</details>

## Usage

This guide follows the source code. For your installed version, choose **Help** in the app or open the README for its release tag.

1. Open Snip2Pin and click **Capture & pin** or use the capture shortcut.
2. Drag to select a region, or hover over a window and click to capture it. Press Esc to cancel.
3. Snip2Pin copies the screenshot to the clipboard and pins it in place. Drag the image to move it.

On your first macOS capture, click **Open permission settings** when prompted, allow Snip2Pin to record the screen, then return to the app and click **Retry capture**. If capture still fails after granting access, reopen Snip2Pin.

If Snip2Pin is already allowed but reopening it after an update does not restore capture, quit the app. Remove only the old Snip2Pin entry from the [screen recording list](https://support.apple.com/guide/mac-help/mchld6aa7d23/mac). Click **+**, add Snip2Pin from Applications, allow recording and reopen the app.

| Action | How |
| --- | --- |
| Resize | Use the native window edges, wheel or pinch |
| Flip | Choose horizontal or vertical flip under Other actions in the context menu |
| Copy, cut and paste | Use the context menu or shortcuts on the whole image. Paste lands near the copied pin. The first paste after a cut returns to the original position |
| Copy text from an image | Right-click and choose **Other actions → Copy Text from Image** to copy everything, or [select just a few lines](#recognize-text) |
| Crop and annotate | Focus a pin and press E, or use Edit in the context menu or Home list |
| Lock | Use the context menu or home list to prevent moving, resizing, cutting and closing |
| Locate, rename and reorder | Locate a pin in the Home list. Double-click its name to edit. Drag the left handle to reorder |
| Close | Click × in the home list, use the context menu, or focus the pin and press Esc |

### Edit a pin

Press E to crop, draw arrows and shapes, sketch or add text. Press V to switch to the selection tool, then drag a mark or adjust it with the arrow keys.
While editing, copy, cut and paste act on selected marks or text. In a text box, press Enter to confirm the text, Shift+Enter for a new line, or Esc to cancel the text input.
After leaving the text box, press Enter to finish editing the pin or Esc to cancel the edit.
When you copy and paste an entire pin within the same session, its marks stay editable.

### Recognize text

Hold Option on Mac or Alt on other systems and drag to select text. Double-click for a word or triple-click for a line. Press Command+C or Ctrl+C, then paste into your checklist. On locked pins, select text without holding a key.

Chinese and English text recognition runs locally. Desktop builds preload the bundled models at launch and work offline from the first capture. You can still select the original text after annotating a pin. Cropping limits selection to the visible area. If recognition fails, choose **Retry Text Recognition** under **Other actions** on the same pin.

## Shortcuts

| Action | macOS | Windows / Linux X11 |
| --- | --- | --- |
| Capture, customizable | Command+Shift+2 | Ctrl+Shift+2 |
| Unlock all pins | Command+Option+Shift+L | Ctrl+Alt+Shift+L |
| Copy / cut focused pin | Command+C / Command+X | Ctrl+C / Ctrl+X |
| Paste image | Command+V | Ctrl+V |

With a pin focused, use arrows for fine movement. Holding an arrow key gradually increases its step size. Shift+arrows moves quickly. Use `+` / `-` to zoom and `0` to restore the original size.

## Settings and privacy

Language, theme and icon follow the system with manual overrides on Home. Login startup is off by default. The menu bar / tray and macOS Dock also offer Capture and Home.

Images stay in memory. There is no upload or capture history. The OS manages the clipboard. Some Linux capture backends use temporary files, removed after reading.

<details>
<summary>Usage notes and platform differences</summary>

- Window capture matches the visible preview, including overlaps, and is clipped to the current monitor. Unrecognized areas select the whole display. Dragging still selects a region. Hold before dragging a tiny region inside a window.
- A graphics driver supporting OpenGL 2.0 or newer is required. Basic display drivers in some virtual machines or remote desktop sessions may not provide it.
- On **Linux**, use X11 for global shortcuts, pinning in place and hints that extend beyond the window. On Wayland, Snip2Pin prefers XWayland. The capture shortcut works when the home window or a pin has focus. Screenshot access, pinning and placement depend on the desktop environment. The tray requires a StatusNotifier host.
- On Wayland, hints wrap inside the window and may be clipped on very small pins. XWayland can miss pointer exits, so hints there close after about five seconds without movement.
- Linux packages target Ubuntu 24.04 / glibc 2.39. Older distributions are not guaranteed. Chinese UI needs a system CJK font. The .deb recommends WenQuanYi Micro Hei. Existing Noto CJK works too. For tar.gz / Arch, install the distribution's Micro Hei font package if needed.
- On macOS, Dock icons update immediately. Local update installs apply the saved icon to Finder and Launchpad.

</details>

## Development

The native app uses Rust and egui/eframe. Install [Rust](https://rustup.rs/), [Git LFS](https://git-lfs.com/) and the [platform dependencies](CONTRIBUTING.md#本地构建). The repository pins its toolchain in `rust-toolchain.toml`.

```sh
git clone https://github.com/Idea2Crate/Snip2Pin.git
cd Snip2Pin
git lfs install --local
git lfs pull
cargo run --locked
```

Run `cargo xtask check` before opening a pull request. See the [contribution guide](CONTRIBUTING.md), [local browser demo setup](docs/workflow.md#用-virtual-desktop-cli-启动演示) and [release process](docs/workflow.md). [Report a bug or suggest an idea](https://github.com/Idea2Crate/Snip2Pin/issues/new/choose).

## License

[MIT](LICENSE) © Snip2Pin contributors. Dependencies and fonts retain their own licenses. Packages include `THIRD_PARTY_NOTICES.txt`.
