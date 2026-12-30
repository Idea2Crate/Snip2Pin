# Snip2Pin

[![CI](https://img.shields.io/github/actions/workflow/status/Idea2Crate/Snip2Pin/ci.yml?branch=main&label=CI)](https://github.com/Idea2Crate/Snip2Pin/actions/workflows/ci.yml) [![License: MIT](https://img.shields.io/github/license/Idea2Crate/Snip2Pin)](LICENSE) [![Rust 1.101.0+](https://img.shields.io/badge/Rust-1.101.0%2B-b7410e?logo=rust)](Cargo.toml) [![Platforms](https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-2563eb)](#安装)

[English](README.en.md) · [在线演示](https://idea2crate.github.io/Snip2Pin/) · [稳定版](https://github.com/Idea2Crate/Snip2Pin/releases/latest) · [全部版本](https://github.com/Idea2Crate/Snip2Pin/releases)

**框选截图，松手就能在原处置顶。** Snip2Pin 同时把截图复制到剪贴板。支持 macOS、Windows 和 Linux。

| [对照预算](#在浏览器里试一遍) | [标注代码](#编辑贴图) | [提取待办](#识别文字) |
| :---: | :---: | :---: |
| [![左侧预算已改为 680 元，右侧贴图保留原来的 800 元](assets/readme/compare.webp)](assets/readme/compare.webp) | [![编辑器里的红箭头标出了免运费条件](assets/readme/mark-code.webp)](assets/readme/mark-code.webp) | [![贴图中选中的两行待办已粘贴到左侧记事本](assets/readme/extract-tasks.webp)](assets/readme/extract-tasks.webp) |

[看 6 秒动图，了解如何框选和拖动贴图](assets/readme/capture-and-pin.webp) · 点标题看用法，点图放大。图片来自网页演示，使用虚构数据。

## 在浏览器里试一遍

1. [打开演示](https://idea2crate.github.io/Snip2Pin/)。Snip2Pin 会自动启动。从顶部 Dock 打开记事本，写下「预算 800 元」。
2. 把两个窗口错开。回到 Snip2Pin，点「截图并置顶」，允许截取虚拟桌面，拖动框选这行字。
3. 松手，把贴图拖到记事本旁边。把原文改成「预算 680 元」，贴图会保留原来的数字。
4. 右键点击贴图，选「其他操作」→「复制图中文字」，回到记事本粘贴。首次识字需要加载模型。

演示只截取页内桌面，使用独立剪贴板，刷新会清空更改。网页按应用叠放窗口，切回记事本可能盖住重叠的贴图，建议并排放置。

## 安装

日常截图可选[稳定版](https://github.com/Idea2Crate/Snip2Pin/releases/latest)。要使用演示里的识字和编辑，请在[全部版本](https://github.com/Idea2Crate/Snip2Pin/releases)选择包含这些功能的版本（从 `1.0.0-alpha.1` 开始）。标有 **Pre-release** 的版本仍在测试。核对版本号后，从 Assets 下载安装包。

| 系统 | 文件名标识 | 安装方式 |
| --- | --- | --- |
| macOS 13+，Apple 芯片 | `aarch64-apple-darwin` · DMG | 打开 DMG，将应用拖入「应用程序」 |
| macOS 13+，Intel 芯片 | `x86_64-apple-darwin` · DMG | 打开 DMG，将应用拖入「应用程序」 |
| Windows 10/11，x64 | `x86_64-pc-windows-msvc` · Setup.exe 或 ZIP | 运行安装程序，或解压便携 ZIP 后运行 `snip2pin.exe` |
| Linux，x64 | `x86_64-unknown-linux-gnu` · tar.gz 或 .deb | 解压后运行 `./snip2pin`，或在 Ubuntu 24.04 上安装 .deb |

macOS 可在「关于本机」查看芯片或处理器类型。Windows 安装版提供开始菜单入口，可选择创建桌面快捷方式，并可从系统设置卸载。

文件名带 `-unverified` 的包在 macOS 上未经公证，在 Windows 上未签名。系统或组织策略可能阻止打开。自 1.0.0-alpha.2 起，macOS 版使用独立的固定自签名证书。从旧签名升级时可能需要重新授权。请从「应用程序」打开 Snip2Pin。若 macOS 无法验证开发者，请先核对来源和下载校验值。确认可信后，可按 [Apple 指引](https://support.apple.com/zh-cn/102445)在「系统设置」→「隐私与安全性」中为 Snip2Pin 选择「仍要打开」。

<details>
<summary>校验下载（可选）</summary>

在下载目录运行对应的命令，将 `PACKAGE` 换成完整文件名。将输出的哈希与同一版本的 Assets 中同名文件旁的 `sha256:` 值比较，字母大小写可忽略。

| 系统 | 命令 |
| --- | --- |
| macOS | `shasum -a 256 "PACKAGE"` |
| Windows PowerShell | `Get-FileHash -Algorithm SHA256 -LiteralPath "PACKAGE"` |
| Linux | `sha256sum "PACKAGE"` |

</details>

## 使用

本页跟随源码更新。查看已安装版本的用法，可在应用内点「帮助」，或从发布页打开对应版本的 README。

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
| 复制图中文字 | 右键选择「其他操作」→「复制图中文字」复制全文。只要其中几行时可[拖选文字](#识别文字) |
| 裁剪、标记 | 聚焦贴图按 E，或从右键菜单、主页列表进入 |
| 锁定 | 右键菜单或主页列表锁定，锁定后无法移动、缩放、剪切或关闭 |
| 定位、命名与排序 | 在主页列表中定位贴图，双击名称编辑，拖动左侧手柄排序 |
| 关闭 | 主页列表点击 ×、右键菜单关闭，或聚焦贴图后按 Esc |

### 编辑贴图

按 E 打开编辑工具条，可以裁剪、画箭头和形状、涂写或添加文字。按 V 切换到选择工具，再拖动标记或用方向键微调。
编辑时，复制、剪切和粘贴作用于选中的标记或文本。文字框内用 Enter 确认文字、Shift+Enter 换行、Esc 取消当前输入。
退出文字输入后，按 Enter 完成本次贴图编辑，按 Esc 取消。
在同一次运行中复制、粘贴整张贴图，标记仍可编辑。

### 识别文字

按住 Option（Mac）或 Alt 拖选文字，双击选词，三击选中一行。按 ⌘C 或 Ctrl+C 复制，再粘贴到清单里。锁定的贴图可以直接选字。

中英文识别在本机完成。桌面版启动时在后台加载随包模型，首次截图即可离线识别。添加标注后仍可选取原图文字，裁剪后只能选取可见部分。识别失败时，可在原贴图的「其他操作」中选择「重试文字识别」。

## 快捷键

| 操作 | macOS | Windows / Linux X11 |
| --- | --- | --- |
| 截图，可修改 | ⌘⇧2 | Ctrl+Shift+2 |
| 解锁全部贴图 | ⌘⌥⇧L | Ctrl+Alt+Shift+L |
| 复制／剪切当前贴图 | ⌘C／⌘X | Ctrl+C／Ctrl+X |
| 粘贴图片 | ⌘V | Ctrl+V |

贴图获得焦点后，方向键微调位置，长按逐步加速。Shift＋方向键快速移动。`+`／`-` 缩放，`0` 恢复原始尺寸。

## 设置与隐私

语言、主题和图标默认跟随系统，可在主页手动选择。开机自启默认关闭。菜单栏／托盘与 macOS Dock 也提供截图和主页入口。

截图和贴图保存在内存中，不上传，也不保留历史记录。剪贴板由系统管理。Linux 部分截图后端会使用临时文件，读取后清理。

<details>
<summary>使用须知与平台差异</summary>

- 窗口截图与预览一致，只截当前显示器内的可见画面，包括遮挡物。未识别到窗口时默认选中整屏，仍可拖动框选。在窗口内框选极小区域时，先长按再拖动。
- 图形驱动需要支持 OpenGL 2.0 或更高版本。部分虚拟机或远程桌面的基础显示驱动可能不满足要求。
- 在 **Linux** 上，建议使用 X11 会话以支持全局快捷键、原位置顶和跨窗口提示。Wayland 会话优先使用 XWayland，主页或贴图获得焦点后可按应用内快捷键截图。能否截图、置顶和定位取决于桌面环境。托盘需要桌面支持 StatusNotifier。
- Wayland 会话中的提示在窗口内换行，极小贴图上可能显示不全。XWayland 有时收不到鼠标移出事件，提示会在指针停止移动约 5 秒后收起。
- Linux 发行包基于 Ubuntu 24.04 / glibc 2.39，不保证旧版发行版兼容。中文界面需要系统中文字体。.deb 推荐安装文泉驿微米黑，已有 Noto CJK 也可使用。tar.gz／Arch 用户可安装 `wqy-microhei` 对应的发行版字体包。
- macOS 的 Dock 图标即时更新。Finder／启动台图标在本地更新安装时应用保存的选择。

</details>

## 开发

原生窗口使用 Rust 和 egui/eframe，不依赖 WebView。安装 [Rust](https://rustup.rs/)、[Git LFS](https://git-lfs.com/) 及[平台构建依赖](CONTRIBUTING.md#本地构建)后，可从源码启动。工具链由 `rust-toolchain.toml` 固定。

```sh
git clone https://github.com/Idea2Crate/Snip2Pin.git
cd Snip2Pin
git lfs install --local
git lfs pull
cargo run --locked
```

提交前运行 `cargo xtask check`。参见[贡献指南](CONTRIBUTING.md)、[本地构建和运行网页演示](docs/workflow.md#用-virtual-desktop-cli-启动演示)、[开发与发版流程](docs/workflow.md)或[反馈问题](https://github.com/Idea2Crate/Snip2Pin/issues/new/choose)。

## 许可证

[MIT](LICENSE) © Snip2Pin 贡献者。依赖和字体保留各自许可，安装包附带 `THIRD_PARTY_NOTICES.txt`。
