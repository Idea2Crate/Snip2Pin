# Snip2Pin · 截图置顶

[English](README.en.md) · [下载稳定版](https://github.com/Idea2Crate/Snip2Pin/releases/latest) · [全部版本与预发布](https://github.com/Idea2Crate/Snip2Pin/releases) · [在线体验](https://idea2crate.github.io/Snip2Pin/)

[![CI](https://img.shields.io/github/actions/workflow/status/Idea2Crate/Snip2Pin/ci.yml?branch=main&label=CI)](https://github.com/Idea2Crate/Snip2Pin/actions/workflows/ci.yml) [![License: MIT](https://img.shields.io/github/license/Idea2Crate/Snip2Pin)](LICENSE) [![Rust 1.95+](https://img.shields.io/badge/Rust-1.95%2B-b7410e?logo=rust)](Cargo.toml) [![Platforms](https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-2563eb)](#安装)

<p>
  <img src="assets/icons/line.svg" width="64" alt="极简线条图标" />
  <img src="assets/icons/metal.svg" width="64" alt="深色金属图标" />
</p>

**截图，原位置顶。** 框选屏幕上的一块内容，Snip2Pin 会自动复制并将它钉在原处。支持 macOS、Windows 和 Linux。

打开[在线演示](https://idea2crate.github.io/Snip2Pin/)，从顶部 Dock 启动记事本，写几行字。再打开 Snip2Pin，点击「截图并置顶」，允许它截取虚拟桌面。框选刚写的文字，把贴图拖到一旁，右键试试复制文字。演示只截取网页内的虚拟桌面，刷新后清空本次更改。

下图来自实际运行的 Rust/WASM 界面，内容为虚构样例。左右滚动查看更多，点击图片放大。

<table>
<tr>
<td nowrap="nowrap" valign="top" width="720">
<a href="assets/readme/data-comparison.webp"><img src="assets/readme/data-comparison.webp" width="720" alt="钉住上周指标，对照本周报表" /></a><br />
<strong>数据对比</strong><br />
<sub>左侧钉住上周指标，右侧查看本周报表。</sub>
</td>
<td nowrap="nowrap" valign="top" width="720">
<a href="assets/readme/code-reference.webp"><img src="assets/readme/code-reference.webp" width="720" alt="代码定义与调用处对照" /></a><br />
<strong>代码阅读</strong><br />
<sub>左侧保留函数定义，右侧继续阅读调用代码。</sub>
</td>
<td nowrap="nowrap" valign="top" width="720">
<a href="assets/readme/task-reference.webp"><img src="assets/readme/task-reference.webp" width="720" alt="聊天要求与待办核对" /></a><br />
<strong>待办与沟通</strong><br />
<sub>左侧钉住聊天要求，右侧逐项完成待办。</sub>
</td>
</tr>
</table>

## 安装

在所选版本的 Assets 中下载与系统匹配的安装包。稳定版与预发布版分别列出，安装前请核对版本号。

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

桌面版启动时后台预热 OCR，识别在设备上完成，只使用原图。添加标注后继续沿用原图的文字，裁剪后只保留可见的识别结果。macOS 使用系统识别。Windows 和 Linux 的安装包附带中英文模型，首次识别即可离线使用。网页演示首次识别时加载模型，使用演示剪贴板。
识别失败时，可在同一张贴图的「其他操作」中选择「重试文字识别」。

## 快捷键

| 操作 | macOS | Windows / Linux X11 |
| --- | --- | --- |
| 截图，可修改 | ⌘⇧2 | Ctrl+Shift+2 |
| 解锁全部贴图 | ⌘⌥⇧L | Ctrl+Alt+Shift+L |
| 复制／剪切当前贴图 | ⌘C／⌘X | Ctrl+C／Ctrl+X |
| 粘贴图片 | ⌘V | Ctrl+V |

贴图获得焦点后，方向键微调位置，长按逐步加速。Shift＋方向键快速移动。`+`／`-` 缩放，`0` 恢复原始尺寸。

语言、主题和图标默认跟随系统，可在主页手动选择。开机自启默认关闭。菜单栏／托盘与 macOS Dock 也提供截图和主页入口。

截图和贴图保存在内存中，不上传，也不保留历史记录。剪贴板由系统管理。Linux 部分截图后端会使用临时文件，读取后清理。

<details>
<summary>使用须知与平台差异</summary>

- 窗口截图与预览一致，只截当前显示器内的可见画面，包括遮挡物。未识别到窗口时默认选中整屏，仍可拖动框选。在窗口内框选极小区域时，先长按再拖动。
- 图形驱动需要支持 OpenGL 2.0 或更高版本的驱动。部分虚拟机或远程桌面的基础显示驱动可能不满足要求。
- 在 **Linux** 上，建议使用 X11 会话以支持全局快捷键、原位置顶和跨窗口提示。Wayland 会话需要 XWayland 来识别显示器，请从应用内截图。能否截图、置顶和定位取决于桌面环境。托盘需要桌面支持 StatusNotifier。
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

提交前运行 `cargo xtask check`。参见[贡献指南](CONTRIBUTING.md)、[运行演示](docs/workflow.md#github-pages-交互演示)、[开发与发版流程](docs/workflow.md)或[反馈问题](https://github.com/Idea2Crate/Snip2Pin/issues/new/choose)。

## 许可证

[MIT](LICENSE) © Snip2Pin 贡献者。依赖和字体保留各自许可，安装包附带 `THIRD_PARTY_NOTICES.txt`。
