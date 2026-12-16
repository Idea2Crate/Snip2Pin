# 开发与发版流程

Snip2Pin 使用短分支、PR 和三平台检查，只有用户明确要求时才进入发版流程。
开发构建、未签名候选包和最终安装包分开管理。目前只计划通过 GitHub 分发安装包，
不上 App Store，暂不开通付费签名服务。默认 `unverified` 使用独立的 macOS 自签名证书。
取得 Developer ID、公证凭据和 Authenticode 证书后可显式选择 `signed`。本地开发身份只留在本机。
项目采用 MIT 许可证。贡献规范见 [AGENTS.md](../AGENTS.md)，产品范围和实现约束见 [项目说明](project.md)。

## 日常开发

1. 明确用户要完成的操作及验收标准。较大功能先开 Issue，小修复直接在 PR 描述。
2. 从最新 `main` 建立短分支，一次处理一个问题，不设长期 `develop` 分支。
3. 用可复现的测试定位根因，验证外部行为；不要用重试、轮询或硬编码偏移掩盖问题。
4. 运行 `cargo xtask check`，提交有意义的 Git 历史，创建 PR。
5. 按原始复现场景验收，确认问题真正消失，记录自动检查和真实交互的不同覆盖范围；满足下述合并门槛并解决审阅讨论后 squash 合并。

### 修复验收与合并门槛

修复必须验证用户最初遇到的现象已消失，不能用 CI 通过、几何数值正确、网页测试
或隐藏窗口缓冲区读回通过，代替可见原生窗口的交互结果。涉及闪烁、跳动、瞬时偏移
或窗口生命周期时，验收须覆盖连续操作的中间帧，不能只看操作结束后的静态画面。

涉及输入到窗口命令的改动，自动回归须经过生产贴图回调、Action/Event 分派及根逻辑，
覆盖过期的根窗口几何、DPI/界面缩放、跨 viewport 续传及消费时锁定检查；保留底层原生隔离测试，
不能只用各模块分别通过的测试代替实际调用链。

证据不足或原始场景尚未验收时，PR 保持 Draft，评论注明待验证场景，不合并、
不启用自动合并、不宣称修复完成。先提供本地验证构建；用户不允许操控屏幕时，
由用户验证并明确确认原问题消失，不能以无法自行操作为理由降低验收要求。
用户仍能复现时继续在该 PR 排查，保留失败证据，不先合入再处理。
验收结论对应具体提交；后续改动影响已验收行为时重新验证。完整记录放 PR 评论。

PR 标题保持简短，正文和进度评论只列出问题列表、修复列表，不展开调试过程。
技术评审发现放在对应 PR 评论；不得公开聊天内容、个人信息、偏好与授权经过、
本地操作记录或内部协作与模型配置，也不直接粘贴内部评审报告。验收仅记录提交、
平台、场景和技术结论；仓库只保留当前使用、开发、架构和维护文档。
新方案与先前确认的需求冲突时，先说明原因和取舍并询问用户，
确认前继续其他独立工作，不擅自更改或默认否决方案。

`main` 禁止直接推送、强推和删除，要求四个原生目标及依赖检查通过，且分支包含
最新主分支。单人维护不要求另一人审批；增加协作者后再启用至少一人审阅。
规则定义保存在 `.github/rulesets/`；修改文件后仍需通过 GitHub API 应用并读回核对。
仓库只允许 squash 合并，合并后删除远端功能分支。

PR 标题及分支内每个 commit 的标题使用 Conventional Commits：
`type(scope)!: description`，scope 和 `!` 可省略。type 只允许 `feat`、`fix`、
`docs`、`refactor`、`perf`、`test`、`build`、`ci`、`chore`、`revert`；scope
使用小写字母、数字和连字符。描述可用中文或英文，整行不超过 100 字符且不能空白。
例如 `fix(pin): 修复边缘翻转`、`ci: automate signing`。正文按需解释原因；
不兼容变更使用 `!` 并在正文注明 `BREAKING CHANGE:`。PR 正文只列问题与修复，必要时
关联 Issue。独立 `messages.yml` 在开放 PR 更新和标题修改时检查，失败阻止合并；
已关闭或合入的 PR 不再检查，避免删分支后修改说明触发无效的源码范围检查。
修改不合规提交后使用安全的分支更新，不强推 main。squash commit 沿用 PR 标题和正文。

## 统一验证

首次开发按[贡献指南](../CONTRIBUTING.md#checks-and-contributions)安装并运行提交钩子。
`.pre-commit-config.yaml` 固定外部钩子版本，Rust 钩子调用 `cargo xtask lint` 复用 CI 检查。
首次实际提交时确认钩子触发。缺少工具或依赖检查失败会阻止提交。
本地钩子属于提前反馈，不能替代 CI 和原生交互验收，也不启用发布操作。

```sh
cargo xtask lint
cargo xtask check
cargo xtask check-msrv
cargo deny --workspace --locked check
```

`lint` 运行格式、Clippy、diff 与 macOS 脚本/模板静态检查；`check` 复用 `lint`，
再运行工作区测试、开发构建和 LFS 检查。工具自身的回归测试也属于工作区测试。
`cargo xtask` 统一使用 release 配置编译开发工具。工具先定位 Snip2Pin 工作区，再运行构建和读取仓库资源。
原生包和网页演示都从 Cargo 元数据读取产物目录。
用 `cargo xtask binary-path TARGET PROFILE` 查询 Cargo 产物路径。原生配置使用 `debug` 或 `release`，WASM 使用 `wasm32-unknown-unknown web`。
CI 同时检查 pre-commit 配置并全量运行官方通用钩子，避免本地钩子漏装或跳过时遗漏。
`check-msrv` 从 `Cargo.toml` 读取最低 Rust 版本，使用已安装的工具链检查当前平台的全部 Cargo 目标。
`cargo xtask check-msrv --web` 使用同一最低版本检查 WASM 构建。CI 显式传入
`--install`，在运行器上补齐所需工具链和目标。开发工具链在 `rust-toolchain.toml` 固定。
WASM 最低版本检查与 Linux 原生检查共用已安装的最低版本工具链，并随该必需检查一同运行。

隔离环境需要原生交互验证包时，可手动运行 `Cross-platform CI`，选择待验收分支并开启
`validation_artifacts`。仅保留带源提交清单的未签名测试包一天；普通 PR 和 push 不上传。
`validation_profile` 默认是 `release`，排查故障时可显式选 `debug`。
四个平台复用同一套打包和完整性检查，产物名称包含编译配置和源提交；
普通 PR 和 push 验证 release 优化的测试包，正式候选和发布工作流仍单独触发。
这类构建没有发版权限，不使用签名凭据，不创建标签或 Release，也不能作为正式候选包发布。

CI 对 PR、`main` 推送和手动验证运行，取消同一分支的过期检查。所有 Actions 固定
完整提交 SHA，普通任务只读仓库，不运行真实截图、不申请权限、不安装应用、不使用证书签名、
不上传安装包。缓存按平台、架构、工具链和锁文件隔离，不能依赖缓存正确性。
CI 在四种原生 runner 上用 `cargo xtask check-unverified` 验证包结构、完整性和 `--version`。
macOS 日常检查使用 ad-hoc 签名，清单标为 `adhoc`，只能用于验证，不能用于发版。

WASM 检查编译共享 UI 和网页入口。`cargo test --workspace` 直接驱动网页宿主的 Rust 界面，
验证焦点、菜单、快捷键录制、晚到截图结果、锁定与主题变化。跨端改动还需验证各宿主的实际事件流。
通用观察与内存测试环境由 [Idea2Crate Virtual Desktop](https://github.com/Idea2Crate/Idea2Crate)
提供。本地与 CI 都按 `Cargo.toml` 的 `rev` 和 `Cargo.lock` 固定 Rust 依赖。联调时可用
`VIRTUAL_DESKTOP_CLI` 指定同一提交构建的 `i2app`，默认从 `PATH` 查找。
切换 CLI 不会更换 crate。升级依赖时同时更新清单和锁文件，再从 Snip2Pin 仓库单独验证 WASM 构建。
两个平台均构建 `snip2pin` 二进制目标，并使用 [`src/platform/mod.rs`](../src/platform/mod.rs) 中的 `create_app`。
原生启动器在创建应用时提供重启通道。Virtual Desktop 的宏为同一个工厂导出 WASM 入口。
浏览器宿主与原生共用主页会话、界面组件和数据模型。网页端通过 egui 的窗口命令和剪贴板事件管理窗口、
复制与粘贴。Virtual Desktop 提供窗口装饰、跨窗口文本提示、实例内剪贴板、整屏截图和测试会话重置。

| 目录 | 职责 |
| --- | --- |
| [`src/app/`](../src/app/) | 管理截图、贴图、编辑和 OCR 会话。原生与浏览器共用输入归属检查和窗口生命周期。 |
| [`src/platform/`](../src/platform/) | `mod.rs` 选择可执行程序的宿主。`library.rs` 组合共享库接口和原生扩展。 |
| [`src/home/`](../src/home/)、[`src/capture/`](../src/capture/)、[`src/pin/`](../src/pin/)、[`src/editor/`](../src/editor/)、[`src/ocr/`](../src/ocr/) | 按功能放置共享状态、规则和界面。通用样式、图标和输入辅助代码放在 `src/ui/`。 |
| [`src/platform/desktop/`](../src/platform/desktop/) | 原生宿主和共用适配。`capture_session.rs` 管理采集和显示配置，`layers.rs` 管理框选和解锁提示，`tooltip.rs` 管理系统悬停提示的注册与撤销。 |
| [`src/platform/macos/`](../src/platform/macos/)、[`src/platform/windows/`](../src/platform/windows/)、[`src/platform/linux/`](../src/platform/linux/) | 各操作系统的窗口、采集和其他系统接口。新增系统能力时在这里放置专属实现。 |
| [`src/platform/browser/`](../src/platform/browser/) | Web 宿主接线。窗口和编辑工具条沿用 egui viewport，窗口装饰和层级由 Virtual Desktop 管理。 |

[`src/app/session.rs`](../src/app/session.rs) 管理当前编辑会话。关闭贴图前先结束编辑，使旧工具条回调失效。
剪切成功后沿用同一关闭流程。编辑中锁定会先还原裁剪，再把缩放约束交给锁定状态。
宿主负责焦点、窗口约束和裁剪后的几何更新。原生贴图定位和缩放从 `src/platform/desktop/` 进入，
具体的 AppKit、Win32 和 X11 实现放在对应的系统目录。

**当前适配项。** [`capture.rs`](../src/platform/browser/capture.rs) 从 Virtual Desktop 请求合成画面及窗口边界，
可按授权包含其他应用和壁纸。egui 的截图命令只读取应用画布。通用采集接口能返回同样的数据后，
在原生和浏览器中验证框选及窗口截图，再移除这处接线。

模型打包和后台执行见 [OCR 模型](#ocr-模型)。
独立工作台和通用桌面测试由共享库维护。Snip2Pin 的测试见[本地浏览器回归](#本地浏览器回归)。
原生和网页共用 `CaptureSurface` 换算选区，预览、裁剪和初始贴图定位沿用同一个像素范围。
拖选和原生窗口目标按宿主的像素网格向外取整，虚拟窗口目标按合成画面的像素边界就近取整。
截图和粘贴生成贴图时共用工作区的等比缩小与边界约束。原生版在贴图首帧确认后复制截图，网页写入实例内剪贴板。
workspace 子项目共用根 AGENTS、pre-commit 和 CI；拆分后的仓库自行维护规范，
可由人按需调用共享 skill 更新，不能依赖兄弟目录或本机全局配置才能工作。
原位编辑的源像素、裁剪和标记历史位于 `src/editor.rs`，标记局部变换位于
`src/editor/transform.rs`，文字排版位于 `src/editor/text.rs`。编辑开始时固定贴图方向，
新标记直接保存创建时的画布变换。
裁剪和撤销只传递源像素范围变化，由宿主读取实际内容区并调整窗口。
原生和 Web 都由 `PinContent` 持有位图、方向、锁定和编辑会话。界面上下文只保留当前编辑贴图的弱引用，供绘制和输入路由使用。
`src/pin/clipboard.rs` 统一管理整图剪贴板的图片指纹、位置和编辑快照。
`src/editor/placement.rs` 的 `EditorPlacement` 按图片位置选择工作区，统一为 UI 点数。
工具条、样式面板和拖动复用这次选中的工作区。
编辑工具与贴图粘贴共用 `geometry::best_work_area`。原生端以 macOS 系统点或 Windows／Linux
桌面像素保存工作区，显示菜单和工具条时按实际窗口的缩放换算。
工具条在图片所在工作区优先使用标准单行布局，空间不足时尝试保留全部工具的紧凑布局。
两种布局都放不下时隐藏工具条并提示快捷键。
`src/editor/selection.rs` 管理拖动事务，`Document` 过滤无变化的历史提交。
[浏览器回归](#本地浏览器回归)覆盖裁剪、标记、文字和剪贴板，并通过 WebGL 检查 4K 贴图的纹理复用与释放。
原生跨屏、DPI 和连续拖动仍需在实际窗口中[验收](#安装与交互验收)。
本地 `packaging/macos/build.sh --install` 使用优化构建，固定安装到
`/Applications/Snip2Pin Dev.app`，应用标识为 `io.github.Snip2Pin.Snip2Pin.dev`。
开发版启用 `local-dev` Cargo feature，使用 Cargo 默认的 `target/` 目录构建，
应用包生成到 `.build/macos/`。新包组装、签名和验证通过后才替换上一份构建产物，
打包或签名失败时可继续使用上一次生成的包。设置独立放在 `~/Library/Application Support/Snip2Pin/dev`，
自启入口使用开发标识且默认关闭。
正式版仍为 `/Applications/Snip2Pin.app`，使用原有标识、设置和分发签名。
两者分别申请截屏授权；测试时退出另一份，避免占用相同全局快捷键。
后续修改继续运行同一安装命令，复用固定路径和本机证书，再打开开发版验证；
不保证 macOS 永远不再询问权限，不清理或迁移正式版授权。这属于开发安装，不是发版。
正式打包不启用 `local-dev`；macOS 打包工具核对可执行文件的 `--version --app-id`，拒绝混用身份。

### 本地 macOS 菜单资源

Dock 菜单使用 `packaging/macos/DockMenu.xib`，打包时由 Xcode 的 `ibtool` 编译，
通过 NSApplication 的官方 `dockMenu` outlet 连接，不替换窗口后端的 delegate。
macOS 打包需要安装完整 Xcode，Command Line Tools 本身不包含 `ibtool`。
完成 Xcode 的首次初始化后确认工具可用，再构建：

```sh
xcrun --find ibtool
bash packaging/macos/build.sh --install
```

打包时从 XIB 源码编译菜单，不提交二进制 NIB，不需要额外的资源下载流程。

### GitHub Pages 交互演示

网页按浏览器首选语言启动，中文缺字由 eframe 使用浏览器提供的系统字体回退。
宿主未报告系统主题时，Snip2Pin 界面和自动图标使用浅色。
从 Snip2Pin 根目录执行 `git lfs pull` 获取构建资源。
首次构建需要 WASM 目标、与 `Cargo.lock` 一致的 `wasm-bindgen-cli` 和 `cargo-about 0.9.2`。
如果缺少前两项，在仓库根目录运行以下命令。 [许可收集工具的安装方式](../CONTRIBUTING.md#packaging-tools)

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version "$(cargo xtask wasm-bindgen-version)" --locked
```

在画布内可用 Tab 选中「网页链接」，按 Enter 前往下载和许可。焦点位于下载链接时，按 Shift+Tab 返回画布。
发布页的标题、下载和许可跟随浏览器语言；Snip2Pin 的语言设置立即应用于应用界面。
演示快捷键跟随浏览器所在平台，例如 macOS 使用 Command+Shift+2。
读取截图时可再次点击截图按钮取消，贴图列表暂时不可操作。框选时可点击「取消截图」。
画布尺寸或像素密度变化、读取失败或超时都会结束本次截图，保留已有贴图和剪贴板，并丢弃迟到的画面。

原生版与网页演示使用同一个 Cargo 二进制目标 `snip2pin`，入口在 `src/main.rs`。
两个宿主共用贴图会话、OCR 调度及 egui 界面。原生宿主调用系统窗口和截屏接口，网页宿主接入 Virtual Desktop 的虚拟窗口和合成截图。

`cargo xtask preview-site` 加载 `i2app cargo-config` 生成的 Cargo 配置，用 `web` 优化配置编译
`snip2pin.wasm`，再由 `i2app export-site` 导出网页、模型和许可证。`VIRTUAL_DESKTOP_CLI` 可指定 CLI 路径。
GitHub Pages 部署 `.build/site/`，入口页默认打开 Snip2Pin。保留整个目录，确保入口页能找到应用资源和许可证。
新站点生成并通过源码路径检查后才替换旧产物。构建中断后的下次构建会先恢复可用的旧站点。
公开演示与原生 release 均会重映射编译器记录的工作区及 Cargo 依赖路径，避免在产物中保留本机路径。

### OCR 模型

网页与 Windows、Linux 共用 `assets/ocr/` 中由 Git LFS 管理的模型，以及同一套推理代码。
打包时按 `assets/ocr-model.toml` 核对文件大小和 SHA-256，并附上 PaddleOCR 许可证。
Windows 和 Linux 打包时附带 `ocr/` 模型目录。便携包和 Windows 安装版将它放在可执行文件旁，
Linux 系统包安装到 `/usr/share/snip2pin/ocr/`。桌面应用启动后在独立线程预加载模型。
macOS 用内置中英文样图预热系统 Vision，不读取屏幕或剪贴板。首次识别可能触发设备端模型编译。
如果预热尚未完成，首张贴图的识别会在后台等待。预热失败后仍可发起识别。模型缓存由系统管理。
网页导出把同一套模型放在 `files/ocr/`。Virtual Desktop 挂载到应用的文件系统，后台线程首次识别时通过 `std::fs` 读取模型。
原生和网页共用 `std::thread` 调度和结果处理。启动识别后，界面在等待结果期间安排重绘，线程本身只发送结果。
关闭贴图后，识别任务不会延长位图生命周期，旧结果也不会写入替代的位图。网页、Windows 和 Linux 会跳过检测器无法处理的极小贴图。
即使发起识别的贴图已经关闭，队列仍会把已收到的共享模型错误交给受影响的贴图。
用户可从「其他操作」手动重试，截图与整图复制照常可用。
失败恢复由 [浏览器回归](#本地浏览器回归) 和 [原生 OCR 冒烟测试](#安装与交互验收) 覆盖。

### 用 Virtual Desktop CLI 启动演示

从 Idea2Crate 根目录构建 CLI。按 Virtual Desktop 快速入门的标准库构建步骤，准备匹配当前 Rust 的线程版标准库。

```sh
cargo build --release --locked -p idea2crate-virtual-desktop --features cli --bin i2app
```

从 Snip2Pin 根目录执行。`preview-package` 构建优化后的 WASM，
在同一 Cargo 产物目录生成 `snip2pin.i2app`，包内含 OCR 模型、图标和许可证。

```sh
desktop_cli=${VIRTUAL_DESKTOP_CLI:-../Idea2Crate/target/release/i2app}
VIRTUAL_DESKTOP_CLI="$desktop_cli" cargo xtask preview-package
"$desktop_cli" run target/wasm32-unknown-unknown/web/snip2pin.i2app -p 0
```

打开打印的地址，从桌面或 Dock 启动 Snip2Pin。包声明了桌面截图权限，OCR 使用包里的模型，
启动时无需传挂载参数。选用空闲端口可以同时运行多份构建。
这个包也可以拖入已经打开的虚拟桌面。运行后，Snip2Pin 的图标设置通过 egui 窗口命令更新桌面和 Dock 图标。
有独立的 Notes 包时，可把它和 Snip2Pin 一起传给 `run`，再从桌面或 Dock 打开作为截图目标。

### 本地浏览器回归

从仓库根目录使用 Node.js 24。先准备锁定的测试依赖和 Playwright 对应的无头 Chromium：

```sh
npm ci --ignore-scripts --prefix tests/browser
npm exec --offline --prefix tests/browser -- playwright install chromium --only-shell
```

已有兼容的 Chromium 或 Chrome 时，可设置 `CHROMIUM_EXECUTABLE` 为可执行文件的绝对路径，省去浏览器下载。
完整回归会验证发布页的下载和许可链接。运行 `cargo xtask preview-site` 后，在本机提供整个站点目录。

```sh
python3 -m http.server 8767 --bind 127.0.0.1 --directory .build/site
```

在另一终端运行测试。测试使用 `.build/site/client.mjs` 读取界面状态、发送输入和等待重置完成。
测试预构建包时，可用 `VIRTUAL_DESKTOP_CLIENT` 指定同版本的本地客户端文件。

```sh
VIRTUAL_DESKTOP_URL=http://127.0.0.1:8767/ npm test --prefix tests/browser
```

验证跨应用截图和鼠标穿透时，用 `Cargo.toml` 中 Virtual Desktop 的 `rev` 构建 CLI 和 Notes，
再按上一节打包 Snip2Pin。鼠标穿透依赖宿主对不同应用的点击区域进行合成。
停止上面的站点服务，在同一端口启动虚拟桌面。
添加 `--no-system-clipboard` 将复制操作限定在测试页面内。Virtual Desktop 会加载 CLI 同目录下
`apps/` 中的 Notes，也可把 Notes 包作为参数传给 `run`。

```sh
"$desktop_cli" run --no-system-clipboard --bind 127.0.0.1 -p 8767
```

在另一个终端运行多应用回归。脚本会等待授权、截取 Notes 和壁纸、复制识别文字，
并验证小贴图外的完整 OCR 提示不遮挡下方 Notes 的点击和输入。提示显示时用快捷键截图，
分别取消和完成框选。比对选区、贴图和原始像素，检查提示没有进入截图或在原地重现。

```sh
VIRTUAL_DESKTOP_URL=http://127.0.0.1:8767/ SNIP2PIN_BUNDLE=target/wasm32-unknown-unknown/web/snip2pin.i2app \
  node tests/browser/workspace.mjs
```

浏览器测试用 `tests/browser/i18n.mjs` 的 `translations(locale)` 按 `Text` 键读取项目翻译。
截图像素验证使用 Chromium 进程级缩放，并核对画布缓冲区尺寸。只用 CDP 更改页面报告的 DPR 时，画布缓冲区可能不会同比例变化。

`pages.yml` 在 PR 中使用校验过的发布版 Virtual Desktop CLI 和配套标准库构建，在 Pages 仓库子路径验证产物和许可链接。
它先用发布版 CLI 验证 `.i2app` 的随包 OCR 模型，再从 Cargo 锁定的源码构建宿主和 Notes，用同一个包跑多应用回归。
`.i2app` 往返导出由 Virtual Desktop 仓库的测试覆盖。
部署直接使用通过测试的站点产物。
在 `main` 更新或手动运行时部署。仓库 Pages 来源设置为
GitHub Actions，`github-pages` 环境仅允许 `main`；只有部署任务持有 Pages 写权限与
OIDC 权限。它只发布交互演示，与桌面安装包、签名和 GitHub Releases 流程独立。

Dependabot 每周提交 Cargo 和 Actions 更新 PR，不自动合并；Cargo.lock 必须提交。
`deny.toml` 检查 RustSec、依赖许可证及来源，重复版本作为提示；不得为通过检查
整体关闭策略。确需忽略公告时注明公告 ID、影响分析、上游修复和复查日期。
依赖许可证允许列表不改变项目 MIT 许可证，也不免除发行时保留第三方声明的要求。

### 多 Agent 并行测试

同一份 WASM 构建只需启动一个服务。自写脚本时，为每个 Agent 创建独立的 Playwright
`BrowserContext` 和页面。截图、贴图、剪贴板和重置都作用于各自的 Snip2Pin 实例。
`window.idea2crateVirtualDesktop.snapshot()` 提供控件语义和坐标。长列表只报告视口内的行，
先滚动到目标行，再读取坐标并发送鼠标或键盘事件。通过 `VirtualDesktopPage.reset()` 可以等待重置完成。
启动 Virtual Desktop CLI 后，运行 Snip2Pin 的并发隔离测试。

```sh
VIRTUAL_DESKTOP_URL=http://127.0.0.1:8767/ npm run test:desktops --prefix tests/browser
```

该命令并行运行两个独立会话，覆盖 1×、2× 像素密度的贴图边框、框选期间改变视口尺寸，
以及贴图、剪贴板和重置的隔离。要并行验证不同构建，
为每份 `.i2app` 各启动一个服务。端口传 `0` 由系统分配空闲端口，再按 CLI 输出的端口设置
`VIRTUAL_DESKTOP_URL`。真实截图权限、系统剪贴板、快捷键和窗口行为仍需在对应原生系统验收。

## 支持的发行包

| 原生目标 | 包格式 | 共有校验；signed 模式额外校验 |
| --- | --- | --- |
| aarch64-apple-darwin | DMG，含 `.app` 与 Applications 链接 | 只读挂载、完整性、架构、标识、版本；signed 同时校验应用及 DMG 的签名与公证票据 |
| x86_64-apple-darwin | DMG | 同上 |
| x86_64-pc-windows-msvc | 便携 ZIP、NSIS `-Setup.exe` | 结构、版本、安装/卸载；signed 校验应用、嵌入卸载程序及安装程序的 Authenticode 与时间戳 |
| x86_64-unknown-linux-gnu | tar.gz、`.deb` | 动态库依赖、版本、Debian 元数据、命令执行权限及两种格式的有效载荷一致性 |

macOS 最低部署目标为 13.0；最低系统仍须真实机器验收。Linux 构建基线为 Ubuntu
24.04（glibc 2.39），不承诺可在更旧系统直接运行。当前 Linux 截图后端通过 X11 枚举显示器。
Wayland 会话需要 XWayland，使用应用内快捷键，截图、置顶与定位还取决于桌面环境。
`.deb` 在同一 Ubuntu 24.04 runner 上由 `dpkg-shlibdeps` 推导 ELF
依赖，并声明运行时加载的桌面库。不同 Debian 版本的兼容性需分别验收。

`.deb` 的 `/usr/share/doc/snip2pin/copyright` 包含对应源码提交、项目许可证及第三方声明原文。
校验会与同版便携包对照。各平台最终包的许可证和第三方声明均须为非空普通文件。[Debian 版权文件规范](https://www.debian.org/doc/debian-policy/ch-docs.html#copyright-information)

Windows 安装到当前用户目录，无需管理员权限。安装后由用户自行启动和开启自启，便携版移动路径后需重新设置自启。
安装版保留开始菜单入口，组件页可取消桌面快捷方式；卸载清理两处快捷方式、安装文件和
应用登记，以及指向本安装路径的自启入口，保留设置、无关文件和其他便携副本的自启入口。
便携 ZIP 解压后直接运行，不另提供单文件 EXE。
Windows 构建通过构建期资源工具嵌入版本信息和多尺寸 ICO，安装器与卸载器复用同一图标。
ICO 从现有 SVG 生成并使用 Git LFS；修改 SVG 后运行 `cargo xtask icons`，不在签名后改写资源。
快捷方式显式引用 EXE 的图标，并通知 Shell 更新对应项目，不清空全局图标缓存。
CI 用系统接口确认实际 EXE 含图标与版本资源，并校验安装快捷方式的真实目标及图标位置。
手动 CI 的隔离验收包及保留期限见[统一验证](#统一验证)；普通 PR 不上传，
不能作为发行候选或正式发布文件。
Windows MSVC 目标静态链接 C 运行库；CI 读取优化 EXE 的真实 PE 导入表，拒绝依赖
需另装的 Visual C++ 运行库 DLL，避免开发机自带的运行库掩盖安装依赖。该部分计入体积预算。
NSIS 3.13 从官方归档按固定 SHA-256 安装，编译器版本也会检查。日常 CI 检验临时
安装、卸载及无关文件保留，不显示安装界面；Windows 安装验收仅在 GitHub 托管 runner
执行，本机打包不自动安装。Linux 另在固定 digest 的干净 Ubuntu 24.04 容器中解析
依赖，验证 `.deb` 的全新安装、重装、从已发布的 0.9.0 升级和卸载。旧包从固定
Release 下载并校验 SHA-256，每次安装后检查可执行文件的版本，只运行 `--version`。
暂不增加 MSI、AppImage 或自动更新。

`unverified` 是明确选择的分发方式，文件名保留 `-unverified`，清单记录相同模式。
两个 macOS 架构使用同一张固定的发行自签名证书，没有受信任的发布者身份，未经
Apple 公证。Windows 必须确认为未签名。发布说明自动加入中英文信任及权限说明，
发布前检查该说明未被移除。不清除 quarantine、不禁用系统保护或自动信任自签证书。
macOS 首次打开被阻止时由用户按[Apple 官方指引](https://support.apple.com/102445)
在系统设置里确认，设备管理策略可能禁止放行。未公证包更新可能需要重新授权截屏；
本地固定证书的开发更新不受此流程影响。`signed` 失败必须停止，不自动降级。

版本唯一来源为 Cargo.toml，macOS 模板版本在打包时生成，构建号为完整 Git 历史中
该提交的计数。发版入口接受正式版和预发布版，输入版本号时省略 `v` 和构建元数据。
Git 标签在完整版本号前加 `v`。不在普通提交中自动升级版本，也不发布 crate。
安装包内的「帮助」和随包 README 指向打包清单记录的源码提交，方便查阅对应版本的用法。
最终包验证会同时核对这两处链接。

### 体积检查

CI 在四个原生目标上用 `cargo xtask package TARGET release` 一次完成测试打包和发行体积检查。
手动保留 debug 包时，另运行 `cargo xtask check-release-size TARGET` 验证发行体积预算。
完整 payload 递归统计普通文件，跳过符号链接。打包时分别记录可执行文件、解包内容、
候选归档及各最终安装包的字节数，结果写入日志和 GitHub job summary。
最终包验证另记录 DMG、便携 ZIP、tar.gz 和 .deb 解包后的可执行文件与 payload 大小，
分别核对压缩下载和解包内容。

预算以 `xtask/src/sizes.rs` 为准，根据四个原生 runner 的发行构建实测设置，
不以调试包推算。系统提供的动态库和字体不属于 payload，包管理器的额外下载与
占用仍需在安装验收中核对。

以 [0.9.1 发行包](https://github.com/Idea2Crate/Snip2Pin/releases/tag/v0.9.1) 为对照，
体积基线来自实际解包文件，单位是字节。macOS 取 DMG 内的应用，Windows 取便携 ZIP，
Linux 取 tar.gz。

| 目标 | 0.9.1 可执行文件 | 0.9.1 解包内容 | 可执行文件上限 | payload 上限 |
| --- | ---: | ---: | ---: | ---: |
| macOS ARM | 8,325,264 | 9,130,119 | 10 MiB | 12 MiB |
| macOS Intel | 9,281,184 | 10,086,039 | 12 MiB | 14 MiB |
| Windows x64 | 9,758,720 | 10,121,919 | 12 MiB | 14 MiB + 模型 |
| Linux x64 | 17,278,936 | 17,679,487 | 20 MiB | 22 MiB + 模型 |

Windows 和 Linux 的 payload 上限各增加 3,208,688 字节，用于随包 OCR 模型文件。压缩包实际增量在候选包构建时单独测量。

新增依赖、内嵌资源或预算调整须说明体积变化和理由，不使用
UPX 等压缩壳掩盖体积，也不牺牲启动速度、可访问性或必要的平台支持。

## 发版前准备

仅在用户明确要求发版后执行本节及后续步骤。以下命令是操作手册，不是授权。

1. 建立版本 PR，更新 Cargo.toml、Cargo.lock 及简短中英文发布说明，记录破坏性变化。
2. 合并 PR，等待该 main 提交的全部 CI 通过（自动 push 或 main 上手动触发的 CI 均可，
   PR 检查不能代替），记下完整 SHA。发布说明放在已提交的
   文件中，例如本次发版专用 `docs/releases/VERSION.md`；不保留空白模板或虚构版本。
3. 按许可证核查依赖和字体/图标的第三方声明，确保发行物包含所需许可文本。
4. 默认选择 `unverified`。只在本仓库的 `release` 环境配置下节的两项 macOS 发行凭据。
   凭据缺失或证书不符时停止，不能退回 ad-hoc。选择 `signed` 还需 Apple Developer Program
   会员和对应的正式凭据。

## macOS 固定签名与覆盖安装实验

预发布和正式版的 `unverified` 包与升级实验共用 `packaging/macos/self-sign.sh`。
构建任务不接触凭据。核对提交和工作流后审批 `release` 环境，只有签名步骤读取
`MACOS_SELF_SIGNED_P12_BASE64` 和 `MACOS_SELF_SIGNED_P12_PASSWORD`。
脚本核对证书的 SHA-256 后签名。打包和发布复验都要求签名匹配同一证书及应用标识。
不得使用 Dev 身份或在测试机导入、信任该证书。首次打开仍可能需要手动允许。

仅在明确请求验证升级权限时，从 main 手动运行 `macos-signing-test.yml`。
该实验不创建标签或 Release。

在隔离的 Apple 芯片 Mac 上校验产物 SHA256SUMS，解压 A（已发布 alpha.1 重新签名），
安装到 /Applications，允许录屏并确认能截图。完全退出后将 B（本次 main 构建）覆盖到同一路径，
再次启动并截图。记录是否提示重新授权、实际截图是否成功，以及是否需要再次允许打开。
证书要求双向匹配只是预检，不能替代实际截图。测试包仅保留一天，不用于发布。

## 可选：配置 signed 模式的发行凭据

在仓库 Settings → Environments → `release` 配置下列 Secrets 和 Variables。
该环境只允许 main，要求维护者批准且管理员也不能跳过；单人维护允许本人审批。
Secrets 加密存储但获准运行的代码能够读取明文，因此审批时应核对工作流及所选源码。
不使用仓库级或组织级共享签名 Secrets，不将秘密写入 Issue、PR、聊天、日志或文件附件。

| 类型 | 名称 | 内容 |
| --- | --- | --- |
| Secret | `MACOS_CERTIFICATE_P12_BASE64` | 含私钥和证书链的正式 Developer ID Application `.p12` 的 Base64 |
| Secret | `MACOS_CERTIFICATE_PASSWORD` | 上述加密 P12 的密码 |
| Secret | `MACOS_NOTARY_KEY_P8` | App Store Connect 团队 API Key 的 P8 原文 |
| Secret | `MACOS_NOTARY_KEY_ID` | API Key ID |
| Secret | `MACOS_NOTARY_ISSUER_ID` | 团队 Issuer ID |
| Variable | `MACOS_CERTIFICATE_SHA1` | 所选正式证书的 40 位 SHA-1 指纹 |
| Secret | `WINDOWS_CERTIFICATE_PFX_BASE64` | 证书提供方允许导出的正式代码签名 PFX 的 Base64 |
| Secret | `WINDOWS_CERTIFICATE_PASSWORD` | PFX 密码 |
| Variable | `WINDOWS_CERTIFICATE_SHA1` | 所选正式代码签名证书的 40 位 SHA-1 指纹 |
| Variable | `WINDOWS_TIMESTAMP_URL` | 提供方的 HTTPS RFC 3161 时间戳服务 URL |

使用 GitHub 环境设置或 `gh secret set NAME --env release` 从安全输入配置，禁止把
秘密作为命令行字面值。Base64 只是编码，不能代替 Secrets 加密。API Key 权限仅满足
公证；证书轮换时同步更新密码和指纹，验证成功后撤销旧凭据。不得在仓库内暂存导出文件。

本机现有自签证书不能用于 Apple 正式公证，也不应上传；Developer ID 需另行取得。
Windows 此入口仅支持合法可导出的代码签名证书。硬件/HSM 或云端不可导出证书不能
转换成 PFX；使用这类服务时需接入对应签名 API（优先 OIDC），当前入口不会冒充支持。
未配置齐两端凭据前不能使用 `signed`；不影响显式选择 `unverified` 分发。

参考：[GitHub 证书导入](https://docs.github.com/en/actions/how-tos/deploy/deploy-to-third-party-platforms/sign-xcode-applications)、
[环境审批和秘密保护](https://docs.github.com/en/actions/reference/security/secure-use)、
[Apple Developer ID](https://developer.apple.com/developer-id/)。

## 构建候选包

在 GitHub Actions 手动运行 **Build release candidates (manual)**，选择 `main`，
填写版本和已包含在 `main` 中的完整源提交 SHA。工作流检查版本、干净检出、项目许可证、来源
及这个提交的成功 CI，并重新拉取公告库审计依赖；允许 `main` 已经前进，构建始终检出指定提交。四个原生 runner
运行相同的 Rust 打包工具：

```sh
cargo xtask package TARGET release
```

版本使用 SemVer，填写时省略 `v` 和构建元数据。带 `-alpha.1` 等后缀的版本会标记为
GitHub 预发布，正式版继续保留 latest。归档文件名、应用界面和发布标签保留完整版本。
macOS 和 Windows 的数字版本字段使用主版本号、次版本号和修订号，Debian 包用
`~` 引入预发布后缀，使正式版可正常升级覆盖。

CI 来源校验分页读取工作流的普通运行历史，逐条精确匹配完整 SHA、主分支、工作流、触发方式和成功状态，
避免依赖可能漏检的 SHA 搜索索引。扫描以首次响应的记录总数为边界；API 错误、无效响应或缺少成功记录时停止发版。

候选包在 Actions artifacts 保留 14 天，不创建 tag 或 Release。文件名标明
`-unsigned`，旁边的目标 JSON 记录版本、提交、目标和 SHA-256。过期后重新手动构建，
不要改用不同提交的包。日常 CI 用 `debug` 检验同一条打包路径，并且不上传这些包。
候选包的归档、体积检查和 SHA-256 校验都通过后，才替换同一目标的上一次输出。

开始生成候选包后，尽量保持主分支不变，直到发布完成。若期间必须合入工作流修复，
等新主分支 CI 通过，再以该提交重新生成候选包；不要扩大令牌权限来为旧提交创建 Release。
GitHub 对相较默认分支存在工作流差异的目标提交有[额外权限要求](https://docs.github.com/en/rest/releases/releases#create-a-release)，Actions 自带令牌无法满足。

## Actions 准备安装包与草稿

手动运行已有的 **Manage release packages (manual)**（`publish.yml`），选择 `main`，
`operation` 选择 `prepare`（默认），填写版本、完整源 SHA、
上一节成功的候选构建 run ID 和 `distribution`（默认 `unverified`）。所选源提交必须已包含本流程及对应的
`docs/releases/VERSION.md` 发布说明。校验任务不读取签名秘密，先检查来源、确切提交
的成功 CI、四个原始候选包的版本和哈希，并重新审计依赖。

准备和公开时，指定的源提交须与手动运行工作流时的 main 提交一致。
维护者在 `release` 环境批准四个平台任务后，`unverified` 模式的 macOS 任务解压已验证的候选包，
用固定证书签名应用，清理临时钥匙串后创建 DMG。Windows 和 Linux 从原候选生成安装包，
不读取签名凭据。所有目标都保留 `-unverified` 文件名、SHA-256 及来源清单。
打包失败后可用相同参数重试。目标目录若已有同名文件，请换用新的输出目录。

只有 `signed` 模式中，macOS 使用 Developer ID 和临时 API Key 文件，
完成受信任签名、时间戳、公证和票据附加。
Windows 临时导入 PFX，按指定指纹用 SDK SignTool 签名应用、NSIS 嵌入卸载程序和最终安装程序，验证时间戳；Linux 只生成
最终包和清单。不会重新编译应用。秘密仅传给各自的签名步骤，不传给下载/上传步骤。
无论成功或失败都清理临时钥匙串、导入的证书私钥和凭据文件；任务取消/强制结束时
依赖 GitHub 托管临时虚拟机销毁兜底，不在日常电脑部署自托管 runner。

四个平台按所选模式完成原生校验后，上传仅含安装包和 JSON 的 `final-*` artifacts
（保留 14 天），随后自动创建 Draft Release。任一平台失败均不创建草稿，也不发布。
草稿从已校验的清单生成按平台排列的下载链接，使用指南指向该版本标签的 README。
包清单保留原候选哈希，正式发布时再次和原候选 run 比对。现有草稿/标签不会被覆盖。
签名任务可读取秘密，因此批准前应检查所选源码和工作流，不能批准不可信改动。
此入口只创建草稿，不能代替后续实际安装验收和手动发布确认。JSON 使用 schema 3，
每目标清单包含共享版本、源 SHA、目标、分发模式、原候选哈希及 `artifacts` 列表。
每个 artifact 包含类型、固定文件名及 SHA-256；候选仅一个归档，最终严格要求表中全部
格式，拒绝重复、缺失、混合模式、路径穿越及符号链接。四目标共六个最终文件、四个清单。
候选清单的 distribution 为 null，最终清单为 signed 或 unverified；旧清单需重新构建。

## 可选：本机 signed 签名备用入口

将四个 artifact 分别解压到不同目录。使用同一提交的干净源码运行下面的工具。
本机使用的凭据保存在仓库之外的钥匙串、证书存储或硬件中，不传入命令行密码，
不在公共 PR runner 或你的日常电脑上安装自托管 runner。

macOS 在本机钥匙串中配置 Developer ID 与 notarytool profile，然后对两个架构分别执行：

```sh
# 环境变量只包含身份名/profile 名，不是密码。
bash packaging/macos/distribute.sh CANDIDATE_DIR dist/final
```

设置 `SNIP2PIN_SIGN_IDENTITY`、`SNIP2PIN_NOTARY_PROFILE`；脚本检查候选哈希，
先完成应用签名、公证及票据，再生成 DMG，对外层 DMG 签名、公证及附加票据后生成清单；此后不再修改内容。
公证将已签名应用交给 Apple 检查，不上传私钥或钥匙串。当前开发自签身份继续用于
本地更新；第一次切换正式发行身份可能需要重新授权，不能承诺无感保留 TCC 权限。

Windows 在有 Windows SDK SignTool 的本机 PowerShell 7 中执行：

```powershell
./packaging/windows/distribute.ps1 -Candidate CANDIDATE_DIR -OutputDirectory dist/final -CertificateThumbprint THUMBPRINT -TimestampUrl RFC3161_URL
```

私钥留在当前用户证书存储或硬件提供方，工具不接收 PFX 或密码。签名和时间戳验证
失败会停止。打包时校验三个可执行文件的签名，不自动安装；`verify-native` 的 Windows
安装/卸载冒烟检查只在 GitHub 托管 runner 上执行。有效签名不代表已建立 SmartScreen 信誉。

Linux 候选包无需平台证书；在安装好 `dpkg-dev` 的 Ubuntu 24.04 上生成 tar.gz 与 `.deb`：

```sh
cargo xtask prepare-linux CANDIDATE_DIR dist/final signed
```

签名完成后不得改动应用内容；修改需回到构建步骤。最终清单与安装包一起保留，
包含原候选包的 SHA-256；正式发布时还会对照候选构建 run 的原始 artifact 核对来源。
第三方声明使用固定版本 cargo-about 按应用的四平台普通依赖生成，排除开发／构建工具。
Cargo 先补齐锁定的依赖源码，许可证收集随后离线运行。
`about.toml` 校验依赖源码中的文本。注册表包缺少许可证时，按审核记录校验版本、源码提交、
manifest 和已收录文本的哈希，再保留原始声明并标注标准 SPDX 参考文本。未知回退会阻止打包。
内置字体的四份声明及 Windows 安装器 NSIS 运行时声明单独保留；来源和更新方法见
[许可收集说明](../packaging/licenses/README.md)。自动收集不能代替发版前的许可核对。

## 可选：公开发版后的 AUR 配方

在已安装 `makepkg`、`gh` 和本项目 Rust 工具链的 Arch Linux 环境中，手动执行：

```sh
cargo xtask aur-package VERIFIED_FINAL_DIR NEW_AUR_DIR
```

命令先校验本地 schema 3 Linux 最终清单和全部文件，再检查同版本 GitHub Release
已公开、非草稿且非预发布，下载确切名称和 URL 的 tar.gz 并比较 SHA-256。随后生成
`snip2pin-bin` 的 `PKGBUILD`，由 `makepkg --printsrcinfo` 生成 `.SRCINFO`。配方固定
源 URL 和真实校验和，不使用 `SKIP`，保留 MIT 许可及第三方声明。该命令需要网络，
只写新目录，不上传 AUR、不推送仓库、不新增自动化。维护者须在 Arch 上检查依赖并
实际 `makepkg` 安装、升级和卸载后自行提交 AUR；生成配方不代表已完成兼容性验收。

格式依据：[Apple 分发打包](https://developer.apple.com/documentation/xcode/packaging-mac-software-for-distribution)、
[NSIS 文档](https://nsis.sourceforge.io/Docs/Chapter5.html)、
[dpkg-deb](https://manpages.debian.org/bookworm/dpkg/dpkg-deb.1.en.html)、
[dpkg-shlibdeps](https://manpages.debian.org/bookworm/dpkg-dev/dpkg-shlibdeps.1.en.html)、
[Arch PKGBUILD](https://wiki.archlinux.org/title/PKGBUILD)。

## 安装与交互验收

在各原生平台可单独运行 OCR 冒烟测试：

```sh
# macOS
cargo test --release --locked -p snip2pin --bin snip2pin vision_recognizes_selectable_text -- --ignored
# Windows / Linux
cargo test --release --locked -p snip2pin --bin snip2pin portable_ocr_recognizes_selectable_text
```

测试使用同一张中英混排合成截图，检查整图识别顺序，以及按图中位置单独选取英文单词和中文词组的结果。macOS 需能访问系统
Vision。Windows 和 Linux 从源码工作区读取打包使用的同一组模型文件。测试不操作桌面、系统剪贴板或用户缓存。

在各平台从实际包安装或解压运行，记录系统版本、架构、包哈希和结果：

- 首次安装、覆盖上一发行版、退出后重开；配置、主题、快捷键和自启选择保留。
- 首次截图、拒绝后再次授权、撤销权限后的恢复；普通更新不反复丢失授权。
- 在主页、贴图文字和编辑器显示提示。保持指针静止，分别遮住整个窗口和指针下的控件，检查提示收起。露出的未激活贴图仍要能显示提示，点击提示下的控件应一次生效。移出、隐藏、关闭或切换应用后检查有无残留。
- 在小贴图和屏幕边缘检查提示换行。让提示覆盖一块已知图案，分别用快捷键和主页按钮截图。取消后检查屏幕无残留，再框选提示原先覆盖的区域，将贴图和剪贴板图像与原图逐像素比对。指针再次进入控件后提示恢复。
- 多显示器和不同 DPI 下框选、初始放置、原始分辨率复制、系统主体拖动与原生边缘缩放；Shift 约束遵循平台惯例，水平／垂直翻转由菜单执行。核对键盘和右键菜单的复制、粘贴、剪切；写入失败与锁定时不得剪切关闭。
- 新建贴图后的首次拖动、应用失焦后的首次点击拖动和后续拖动都应保持鼠标抓取点，不能把图片左上角跳到鼠标处；快速按下松开不启动过期拖动。顶部框选须验证首次显示时的位置，不能以手动移到菜单栏后的结果代替初始放置验收。
- 使用带文字或网格的生成图片验证普通、窄、极小和极端长宽比选区：小图不得放大，文字密度和初始尺寸须与框选一致；超出可用区时仅等比缩小。贴图内没有操作按钮；右键菜单和主页列表的关闭、锁定及 Esc 保持可用，复制采用翻转后的原始分辨率。
- GUI 依赖升级后确认原生剪贴板功能仍启用；实际验证自动复制和手动复制得到的图片保持原始像素。输出命令的单元测试不能证明平台剪贴板后端可用，自动检查不得读取或覆盖真实剪贴板。
- 使用合成中英文截图，验证普通贴图按 Option／Alt 拖选、锁定贴图直接拖选、翻转缩放后仍能命中文字及复制整段。Windows 和 Linux 在断网的干净环境中验证首次识别。
- Retina 奇数像素边界、反向框选、不同界面缩放：拖动预览、松手裁剪和初始原生内容区应使用相同边界。记录原生后端的坐标精度及尚未验证的平台差异，不能用隐藏窗口结果宣称合成器视觉验收通过。
- macOS 菜单栏/Dock 不被普通贴图遮挡，图标更新符合已说明的安装行为。
- 托盘、全局快捷键、取消、关闭全部贴图和退出；自启默认关闭。
- Windows 托盘按任务栏所在显示器的 DPI 读取系统小图标尺寸，从 EXE 的多尺寸 ICO
  加载。分别在 100%、125%、150%、200% 缩放启动，检查浅色／深色任务栏及展开区
  与相邻图标的可见占比和清晰度；另验收运行时更改缩放及 Explorer 重启后的图标。
  原生 HICON 位图尺寸检查只证明资源加载契约，不能代替视觉或动态 DPI 验收。
- Linux 分别记录 X11 与实际验证的 Wayland 桌面，明确限制，不笼统宣称兼容。

CI 的隐藏窗口和包检查不能替代这些交互。测试记录不包含真实桌面截图或剪贴板内容。

## 草稿与正式发布

准备工作流已创建草稿时直接进行实际安装验收，然后运行下述发布工作流。
收集四个原生目标的最终安装文件及各自的 JSON 清单后，可离线核对版本、源码提交、分发模式及文件 SHA-256。
用实际选择的模式替换下例的 `signed`，未签名分发使用 `unverified`。

```sh
cargo xtask verify-release VERSION FULL_SHA dist/final signed
```

单个平台归档可用 `cargo xtask verify DIR` 校验目录中已有清单对应的文件。使用本机备用签名入口且已完成安装验收时，才运行：

```sh
cargo xtask stage VERSION FULL_SHA dist/final docs/releases/VERSION.md signed --confirm
```

只有这个显式命令才创建 Draft Release；它要求四个目标齐全、版本和提交一致、哈希
正确、CI 通过且版本未使用。不存在完整产物或真实验收结果时，不运行它。

再次手动运行 **Manage release packages (manual)**，`operation` 选择 `publish`，填写版本、完整 SHA、成功候选构建
run ID、与草稿一致的 `distribution`，以及 `publish VERSION` 验收确认。工作流先对源提交重新审计依赖，
再按明确选择的模式重验原生完整性、版本、架构、依赖及签名状态；signed 还须验证
时间戳和公证，模式不一致或混用即失败。随后冻结通过验证的文件。`release` Environment
等待维护者批准。草稿上传和发布前复核共用同一份附件清单。发布任务用 GitHub 返回的 SHA-256 对照已通过原生校验的文件，
全部一致后按已核对的草稿 ID 发布。资产缺失、重复、未上传完毕或哈希不符时停止。
草稿须保留从同一份清单生成的下载链接及版本指南。
本次通过后不重新构建；tag 指向同一个源提交，发布后不能重写或删除版本 tag。

`release` Environment 只允许 main 手动任务，要求维护者批准；单人维护允许本人批准
自己触发的任务，但不能省略这一步。普通任务只读；读取 Draft 的签名校验任务因
GitHub 的草稿访问要求使用写 token，仅在下载步骤传入，其他步骤不持有该环境变量。
不储存长期 PAT；正式签名 Secrets 仅在签名工作流的原生签名步骤显式注入。

## 失败与恢复

任何平台失败则不发布，已成功的平台包仍是候选产物。验收未通过时删除本机临时产物
并修复，不能把 signed 任务临时改成 unverified 来忽略失败，也不能替换已发布文件。
版本已发布后发现问题，保留原 tag/安装包与问题说明，另发修复版本；必要时把旧的
可用版本重新标为 latest。旧版本运行前先核对配置兼容性，不清理用户配置或权限。

## 自动化边界

仅运行 `xtask` 的发版预检、草稿创建和发布任务复用轻量环境（`desktop: 'false'`），不安装桌面开发依赖。
原生构建、安装包准备及原生验证保留所需平台工具；来源、校验和、依赖审计和环境审批仍完整执行。

- `ci.yml`：日常开发检查和开发包结构测试；手动选择时限时保留隔离验收包，无公开分发。
- `messages.yml`：开放 PR 的标题和分支提交格式，标题编辑也会重查，无秘密和写权限。
- `candidates.yml`：仅手动生成指定提交的未签名候选包，无发布权限。
- `publish.yml`：已有的手动发行入口，prepare 操作校验来源并在审批后准备安装包和草稿；
  publish 操作另行验收并发布已有草稿，再经过 Environment 批准。两项操作不能在一次运行中连发。
- `xtask/`：共用检查、版本元数据、包结构、校验清单和发行输入验证。
- `packaging/`：各平台必须原生执行的签名/公证接口；不得复制业务逻辑。

流程文件可以实现并测试，但创建版本、构建正式候选、签名公证、创建草稿和发布
始终需要用户的明确发版要求。实现流程本身不构成发版授权。
