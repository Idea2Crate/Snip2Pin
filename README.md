# Snip2Pin · 截图置顶

[![CI](https://img.shields.io/github/actions/workflow/status/Idea2Crate/Snip2Pin/ci.yml?branch=main&label=CI)](https://github.com/Idea2Crate/Snip2Pin/actions/workflows/ci.yml) [![License: MIT](https://img.shields.io/github/license/Idea2Crate/Snip2Pin)](LICENSE) [![Rust 1.95+](https://img.shields.io/badge/Rust-1.95%2B-b7410e?logo=rust)](Cargo.toml) [![Platforms](https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-2563eb)](#安装)

<p>
  <img src="assets/icons/line.svg" width="64" alt="极简线条图标 / Line icon" />
  <img src="assets/icons/metal.svg" width="64" alt="深色金属图标 / Metal icon" />
</p>

**截图，原位置顶。 / Snip a region. Pin it in place.**

用 Rust 编写的轻量截图置顶工具，支持 Windows、macOS 和 Linux。

A small Rust app that keeps screenshots above other windows.

[下载桌面版 / Download](https://github.com/Idea2Crate/Snip2Pin/releases/latest) · [在线体验 / Try the demo](https://idea2crate.github.io/Snip2Pin/) · [简体中文](#简体中文) · [English](#english)

在演示中点击「截图并置顶」，从示例报表拖动框选。演示使用模拟桌面，不读取真实屏幕。

In the demo, click **Capture & pin** and drag over part of the sample report. The demo uses a simulated desktop without reading your screen.

左右滚动查看场景，点击图片可放大。 / Scroll sideways for more scenes; click an image to enlarge.

<table>
<tr>
<td nowrap="nowrap" valign="top" width="720">
<a href="assets/readme/data-comparison.webp"><img src="assets/readme/data-comparison.webp" width="720" alt="钉住上周指标，对照本周报表 / Last week's metrics pinned beside this week's report" /></a><br />
<strong>数据对比 / Compare data</strong><br />
<sub>左侧钉住上周指标，右侧查看本周报表。 / Pin last week's metrics on the left; read this week's report on the right.</sub>
</td>
<td nowrap="nowrap" valign="top" width="720">
<a href="assets/readme/code-reference.webp"><img src="assets/readme/code-reference.webp" width="720" alt="代码定义与调用处对照 / A function definition pinned beside its caller" /></a><br />
<strong>代码阅读 / Read code</strong><br />
<sub>左侧保留函数定义，右侧继续阅读调用代码。 / Keep the definition on the left while reading its caller on the right.</sub>
</td>
<td nowrap="nowrap" valign="top" width="720">
<a href="assets/readme/task-reference.webp"><img src="assets/readme/task-reference.webp" width="720" alt="聊天要求与待办核对 / Chat requirements pinned beside a checklist" /></a><br />
<strong>待办与沟通 / Follow up</strong><br />
<sub>左侧钉住聊天要求，右侧逐项完成待办。 / Pin chat requirements on the left; work through the checklist on the right.</sub>
</td>
</tr>
</table>

<sub>Rust/WASM 界面实际运行截图，仅用虚构内容；图中标注用于说明。 / Actual Rust/WASM UI screenshots with fictional content and explanatory labels.</sub>

[本地运行演示 / Run the demo locally](docs/workflow.md#github-pages-交互演示)

## 简体中文

### 安装

打开 [最新版本](https://github.com/Idea2Crate/Snip2Pin/releases/latest)，在 Assets 下选择对应系统的安装包。

| 系统 | 文件名标识 | 安装方式 |
| --- | --- | --- |
| macOS 13+，Apple 芯片 | `aarch64-apple-darwin` · DMG | 打开 DMG，将应用拖入「应用程序」 |
| macOS 13+，Intel 芯片 | `x86_64-apple-darwin` · DMG | 打开 DMG，将应用拖入「应用程序」 |
| Windows 10/11，x64 | `x86_64-pc-windows-msvc` · Setup.exe 或 ZIP | 运行安装程序，或解压便携 ZIP 后运行 `snip2pin.exe` |
| Linux，x64 | `x86_64-unknown-linux-gnu` · tar.gz 或 .deb | 解压后运行 `./snip2pin`，或在 Ubuntu 24.04 上安装 .deb |

macOS 可在「关于本机」查看芯片或处理器类型。Windows 安装版提供开始菜单入口，可选择创建桌面快捷方式，并可从系统设置卸载。

文件名带 `-unverified` 的包在 macOS 上未经公证，在 Windows 上未签名，系统或组织策略可能阻止打开。请从「应用程序」打开 Snip2Pin。若 macOS 无法验证开发者，请先核对来源和下载校验值。确认可信后，可按 [Apple 指引](https://support.apple.com/zh-cn/102445)在「系统设置」→「隐私与安全性」中为 Snip2Pin 选择「仍要打开」。

<details>
<summary>校验下载（可选）</summary>

在下载目录运行对应的命令，将 `PACKAGE` 换成完整文件名。将输出的哈希与同一版本的 Assets 中同名文件旁的 `sha256:` 值比较，字母大小写可忽略。

| 系统 | 命令 |
| --- | --- |
| macOS | `shasum -a 256 "PACKAGE"` |
| Windows PowerShell | `Get-FileHash -Algorithm SHA256 -LiteralPath "PACKAGE"` |
| Linux | `sha256sum "PACKAGE"` |

</details>

### 使用

使用说明随源码更新。已安装的版本可在 Release 页面点击该版本标签，查看对应的 README。

1. 打开 Snip2Pin，点击「截图并置顶」或按截图快捷键。
2. 拖动框选区域，或悬停到窗口后单击截取。按 Esc 取消。
3. 截图会自动复制到剪贴板，并在原位置顶。拖动图片即可移动。

macOS 首次截图时，按提示点击「打开授权设置」，允许 Snip2Pin 录制屏幕，再返回应用点击「重试截图」。若已授权但仍无法截图，重新打开应用。

若更新后授权列表里已勾选 Snip2Pin，重开后仍无法截图，请退出应用。在[录屏权限列表](https://support.apple.com/zh-cn/guide/mac-help/mchld6aa7d23/mac)中只移除旧的 Snip2Pin 条目，再点「+」添加「应用程序」中的 Snip2Pin，允许录屏并重新打开。

| 操作 | 方式 |
| --- | --- |
| 缩放 | 使用系统原生边缘缩放，也可用滚轮、触摸板捏合缩放 |
| 翻转 | 右键菜单「其他操作」中水平／垂直翻转 |
| 复制、剪切、粘贴 | 用右键菜单或快捷键操作整图。复制后在原位附近粘贴，剪切后首次粘贴回原位 |
| 复制图中文字 | 在右键菜单「其他操作」中选择「复制图中文字」，可复制全部识别文字。按住 Option／Alt 可按字符拖选、双击选词或三击选中一行，再按 Command+C／Ctrl+C 复制。锁定贴图后可直接选字 |
| 裁剪、标记 | 聚焦贴图按 E，或从右键菜单、主页列表进入 |
| 锁定 | 右键菜单或主页列表锁定，锁定后无法移动、缩放、剪切或关闭 |
| 定位、命名与排序 | 在主页列表中定位贴图，双击名称编辑，拖动左侧手柄排序 |
| 关闭 | 主页列表点击 ×、右键菜单关闭，或聚焦贴图后按 Esc |

编辑工具条提供裁剪、箭头、形状、画笔和文字。按 V 切换到选择工具，再拖动标记或用方向键微调。
编辑时，复制、剪切和粘贴作用于选中的标记或文本。文字框内用 Enter 确认文字、Shift+Enter 换行、Esc 取消当前输入。
退出文字输入后，按 Enter 完成本次贴图编辑，按 Esc 取消。
在同一次运行中复制、粘贴整张贴图，标记仍可编辑。

OCR 在设备上运行，只识别原图。添加标注后继续沿用原图的文字，裁剪后只保留可见的识别结果。macOS 使用系统识别。Windows 和 Linux 的安装包附带中英文模型，首次识别即可离线使用。网页演示在浏览器内识别，复制使用演示剪贴板。
识别失败时，可在同一张贴图的「其他操作」中选择「重试文字识别」。

#### 快捷键

| 操作 | macOS | Windows / Linux X11 |
| --- | --- | --- |
| 截图，可修改 | ⌘⇧2 | Ctrl+Shift+2 |
| 解锁全部贴图 | ⌘⌥⇧L | Ctrl+Alt+Shift+L |
| 复制／剪切当前贴图 | ⌘C／⌘X | Ctrl+C／Ctrl+X |
| 粘贴图片 | ⌘V | Ctrl+V |

贴图获得焦点后，方向键微调位置，长按逐步加速；Shift＋方向键快速移动。`+`／`-` 缩放，`0` 恢复原始尺寸。

语言、主题和图标默认跟随系统，可在主页手动选择；开机自启默认关闭。菜单栏／托盘与 macOS Dock 也提供截图和主页入口。

截图和贴图保存在内存中，不上传，也不保留历史记录。剪贴板由系统管理。Linux 部分截图后端会使用临时文件，读取后清理。

<details>
<summary>使用须知与平台差异</summary>

- **截图范围**：窗口截图与预览一致，只截当前显示器内的可见画面，包括遮挡物。未识别到窗口时默认选中整屏，仍可拖动框选。在窗口内框选极小区域时，先长按再拖动。
- **图形驱动**：需要支持 OpenGL 2.0 或更高版本的驱动；部分虚拟机或远程桌面的基础显示驱动可能不满足要求。
- **Linux 桌面**：有 X11（包括 XWayland）时使用 X11 窗口后端，支持置顶和全局快捷键。纯 Wayland 的置顶、全局快捷键和绝对定位由合成器决定，不能保证原位置顶；可使用合成器窗口规则或 X11 会话。截图取决于桌面的截图／Portal 支持，托盘需要兼容 StatusNotifier 的桌面。
- **Linux 安装与字体**：发行包基于 Ubuntu 24.04 / glibc 2.39，不保证旧版发行版兼容。中文界面需要系统中文字体；.deb 推荐安装文泉驿微米黑，已有 Noto CJK 也可使用。tar.gz／Arch 用户可安装 `wqy-microhei` 对应的发行版字体包。
- **macOS 图标**：Dock 图标即时更新；Finder／启动台图标在本地更新安装时应用保存的选择。

</details>

## English

### Install

Open the [latest release](https://github.com/Idea2Crate/Snip2Pin/releases/latest) and choose the package for your system under Assets.

| System | Look for in the filename | Installation |
| --- | --- | --- |
| macOS 13+, Apple silicon | `aarch64-apple-darwin` · DMG | Open the DMG and drag the app to Applications |
| macOS 13+, Intel | `x86_64-apple-darwin` · DMG | Open the DMG and drag the app to Applications |
| Windows 10/11, x64 | `x86_64-pc-windows-msvc` · Setup.exe or ZIP | Run the installer or extract the portable ZIP and run `snip2pin.exe` |
| Linux, x64 | `x86_64-unknown-linux-gnu` · tar.gz or .deb | Extract and run `./snip2pin`, or install the .deb on Ubuntu 24.04 |

On macOS, check About This Mac for your chip or processor type. The Windows installer adds a Start menu entry and offers a desktop shortcut. Use Windows Settings to uninstall it.

Packages marked `-unverified` are not notarized on macOS or signed on Windows. The OS or device policy may block them. Open Snip2Pin from Applications. If macOS cannot verify the developer, check the source and download checksum. Only if you trust the app, follow [Apple's instructions](https://support.apple.com/en-us/102445) to choose **Open Anyway** for Snip2Pin in **System Settings → Privacy & Security**.

<details>
<summary>Verify the download (optional)</summary>

In your downloads folder, run the command for your system with the full filename in place of `PACKAGE`. Compare the hash with the `sha256:` value shown for the same filename under Assets on that release, ignoring letter case.

| System | Command |
| --- | --- |
| macOS | `shasum -a 256 "PACKAGE"` |
| Windows PowerShell | `Get-FileHash -Algorithm SHA256 -LiteralPath "PACKAGE"` |
| Linux | `sha256sum "PACKAGE"` |

</details>

### Usage

This guide follows the source code. For an installed release, open its version tag to read the matching README.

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
| Copy text from an image | Choose **Copy Text from Image** under **Other actions** to copy all recognized text. Hold Option or Alt to drag across characters, double-click a word, or triple-click a line, then press Command+C or Ctrl+C. Locked pins support direct selection |
| Crop and annotate | Focus a pin and press E, or use Edit in the context menu or Home list |
| Lock | Use the context menu or home list to prevent moving, resizing, cutting and closing |
| Locate, rename and reorder | Locate a pin in the Home list; double-click its name to edit; drag the left handle to reorder |
| Close | Click × in the home list, use the context menu, or focus the pin and press Esc |

The editing toolbar includes crop, arrow, shape, pen and text tools. Press V to switch to the selection tool, then drag a mark or adjust it with the arrow keys.
While editing, copy, cut and paste act on selected marks or text. In a text box, press Enter to confirm the text, Shift+Enter for a new line, or Esc to cancel the text input.
After leaving the text box, press Enter to finish editing the pin or Esc to cancel the edit.
When you copy and paste an entire pin within the same session, its marks stay editable.

OCR runs on-device against the original image. Annotations reuse its text, and cropping keeps the visible recognized text. macOS uses system recognition. Windows and Linux packages ship Chinese and English model files and work offline from the first use. The web demo runs OCR in the browser and copies to its own clipboard.
If recognition fails, choose **Retry Text Recognition** under **Other actions** on the same pin.

#### Shortcuts

| Action | macOS | Windows / Linux X11 |
| --- | --- | --- |
| Capture, customizable | Command+Shift+2 | Ctrl+Shift+2 |
| Unlock all pins | Command+Option+Shift+L | Ctrl+Alt+Shift+L |
| Copy / cut focused pin | Command+C / Command+X | Ctrl+C / Ctrl+X |
| Paste image | Command+V | Ctrl+V |

With a pin focused, use arrows for fine movement. Holding an arrow key gradually increases its step size; Shift+arrows moves quickly. Use `+` / `-` to zoom and `0` to restore the original size.

Language, theme and icon follow the system with manual overrides on Home. Login startup is off by default. The menu bar / tray and macOS Dock also offer Capture and Home.

Images stay in memory; there is no upload or capture history. The OS manages the clipboard. Some Linux capture backends use temporary files, removed after reading.

<details>
<summary>Usage notes and platform differences</summary>

- **Capture area:** Window capture matches the visible preview, including overlaps, and is clipped to the current monitor. Unrecognized areas select the whole display; dragging still selects a region. Hold before dragging a tiny region inside a window.
- **Graphics driver:** OpenGL 2.0 or newer is required. Basic display drivers in some virtual machines or remote desktop sessions may not provide it.
- **Linux desktops:** With X11/XWayland available, the app uses X11 for floating pins and global shortcuts. Pure Wayland controls pinning, global shortcuts and absolute placement; original-position pinning is not guaranteed. Use compositor rules or X11 when needed. Capture depends on desktop screenshot/Portal support, and the tray needs a StatusNotifier host.
- **Linux packages and fonts:** Packages target Ubuntu 24.04 / glibc 2.39; older distributions are not guaranteed. Chinese UI needs a system CJK font. The .deb recommends WenQuanYi Micro Hei; existing Noto CJK works too. For tar.gz / Arch, install the distribution's Micro Hei font package if needed.
- **macOS icons:** Dock icons update immediately. Local update installs apply the saved icon to Finder and Launchpad.

</details>

## 开发 / Development

准备好 [Rust](https://rustup.rs/) 和 [Git LFS](https://git-lfs.com/)，并按 [贡献指南](CONTRIBUTING.md#local-builds)安装平台构建依赖。开发工具链由 `rust-toolchain.toml` 固定。

Install Rust, Git LFS and the [native build dependencies](CONTRIBUTING.md#local-builds) first. The development toolchain is pinned in `rust-toolchain.toml`.

```sh
git clone https://github.com/Idea2Crate/Snip2Pin.git
cd Snip2Pin
git lfs install --local
git lfs pull
cargo run --locked
```

提交 PR 前运行 `cargo xtask check`。

Run `cargo xtask check` before opening a pull request.

提交规范和本地安装见 [贡献指南](CONTRIBUTING.md)，打包、许可与手动发版见 [开发与发版流程](docs/workflow.md)。

See [Contributing](CONTRIBUTING.md) for contribution rules and local installation, and [Workflow](docs/workflow.md) for packaging, licensing and manual releases.

[问题反馈和功能建议 / Report a bug or suggest an idea](https://github.com/Idea2Crate/Snip2Pin/issues/new/choose)

原生界面使用 egui/eframe，无 WebView；浏览器演示用于验证共享界面。

The app uses egui/eframe native windows, without a WebView. The browser demo tests the shared UI.

## 许可证 / License

[MIT](LICENSE) © Snip2Pin contributors。依赖与字体保留各自许可证，安装包附带 `THIRD_PARTY_NOTICES.txt`。

Dependencies and fonts retain their own licenses; packages include `THIRD_PARTY_NOTICES.txt`.
