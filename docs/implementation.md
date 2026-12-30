# Snip2Pin 实现与结构

先写清用户要完成的操作与可观察结果。需求、评审意见或方案互相冲突时，说明依据并确认后再改有争议的部分，其余工作继续。优先复用系统和框架能力，共同规则只实现一次，平台差异留在适配层。

## 从入口到平台

原生与网页使用同一个 [snip2pin 入口](../src/main.rs) 和 [create_app 工厂](../src/platform/mod.rs)。原生启动器提供重启通道，Virtual Desktop 的宏导出 WASM 入口。`src/platform/library.rs` 组合库接口及原生扩展。共享业务代码不按操作系统分支。

| 位置 | 职责 |
| --- | --- |
| [app](../src/app/) | `session.rs` 路由贴图命令并管理当前编辑。`capture.rs` 处理截图与选区，`pins.rs` 管理贴图和剪贴板，`editor.rs` 展示工具条与样式面板，`ocr.rs` 调度识别。 |
| [home](../src/home/)、[capture](../src/capture/)、[pin](../src/pin/)、[editor](../src/editor/)、[ocr](../src/ocr/) | 各功能的视图和规则。[ui](../src/ui/) 提供共用样式、图标和输入辅助。 |
| [platform/desktop](../src/platform/desktop/) | `app.rs` 协调事件，`home.rs`、`pin_actions.rs`、`pin_views.rs` 分别处理主页、贴图操作与窗口。`integration.rs` 选择原生服务。 |
| [macos](../src/platform/macos/)、[windows](../src/platform/windows/)、[linux](../src/platform/linux/) | 封装各系统的窗口、显示器、指针、采集、提示、退出确认及其他系统接口。 |
| [platform/browser](../src/platform/browser/) | 接入 Virtual Desktop 的虚拟窗口、输入、实例剪贴板与合成截图。eframe 负责浏览器的系统字体回退。 |
| [xtask](../xtask/)、[packaging](../packaging/)、[工作流](../.github/workflows/) | Rust 开发与打包命令、各平台资源与脚本、自动检查和手动发布。分支与标签保护定义在 [.github/rulesets](../.github/rulesets/)。 |

## 截图和窗口

- 用事件驱动状态变化，避免空闲轮询。只由界面线程创建或改变窗口。[工作线程](../src/capture/worker.rs)通过有界队列处理采集和像素转换。取消立即恢复界面、丢弃晚到结果，阻止尚未开始的后续采集。已经进入系统调用的任务可能继续执行。多屏并行时不跨线程传递非 `Send` 句柄，Linux Portal 请求串行执行。
- `desktop/capture_session.rs` 管理采集和显示配置，`layers.rs` 只接收本轮的测量、可见帧和错误。采集与上传共用不可变图像，上传前检查 GPU 纹理边长，取消和关闭时释放图像与纹理。
- [框选层](../src/platform/desktop/layer_window.rs)按实际缩放恢复窗口位置和内容区大小。Windows 的隐藏窗口可能收不到重绘事件，主窗口用 egui 同步视口完成隐藏测量和显示校准。各屏就绪后，框选层同时显示并独立重绘。解锁提示只显示测得的区域。Linux 每次框选新建窗口。空层透明且鼠标穿透。
- [CaptureSurface](../src/capture/windows.rs) 将选区映射到原图。底图用 egui 的 `round_to_pixels` 对齐屏幕像素，拖选时消除界面坐标的浮点误差，预览、裁剪与贴图初始位置共用同一像素范围。拖选和原生窗口按宿主网格向外取整，虚拟窗口按合成图像的像素边界就近取整。截图与粘贴共用工作区等比缩小和边界约束。原生首帧确认后复制截图，网页写入实例剪贴板。
- Windows 的[框选层和贴图](../src/platform/windows/pin_window.rs)在 `WM_NCCALCSIZE` 中保留整个无边框窗口作为客户区，避免 winit 为阴影下移内容。最大化仍交给系统和框架处理。只有贴图需要排在任务栏下方。
- 原生窗口决定当前几何。Rust 保存原图、方向和初始放置。主体拖动和边缘缩放交给窗口系统。键盘、滚轮和触摸板操作用实际几何换算一次，裁剪一次提交边界。`pin_window.rs` 和 `pin_zoom.rs` 提供共用入口，各系统实现进程内焦点和窗口调整。`pin/ui/session.rs` 管理输入归属和固定缩放锚点，`keyboard.rs` 按系统重复事件增长步长并设上限。
- [Linux](../src/platform/linux/home_window.rs) 用 xcap 取原图，按屏幕物理边界匹配 winit 显示器。唯一匹配时，框选层和粘贴都采用 winit 的尺寸与缩放。否则沿用采集后端的数据。
- Linux 多屏框选层和 XWayland 贴图先由 eframe 注册窗口，再用 egui 的同步视口随父窗口绘制，避免延迟重绘超时时丢失按下或松开事件。其他贴图仍独立重绘。XWayland 激活贴图时，鼠标按下事件可能早于修饰键更新。若事件缺少 Alt 且主键仍按下，仅对这次按下向 X 服务器核对一次组合键。
- 定位异常先查坐标单位、DPI、界面缩放、边框、系统约束与窗口生命周期。覆盖不同屏幕布局、图片尺寸和屏幕边缘。样式参数与阈值要有明确含义。禁止用预测位置、硬编码偏移、反复定位或缩放、轮询、巨大透明窗口和手动更新 GL 上下文补偿。确认查询本身是否改变窗口。图片绘制不能改变主窗口几何，也不能靠可能被 egui 丢弃的绘制轮次修正渲染表面。

### macOS 窗口约束

- 框选窗口加入各桌面空间，覆盖菜单栏，禁止进入原生全屏空间。提高窗口层级后用 `NSScreen.frame` 恢复全屏范围，包含未激活层的预热。等视口报告完整尺寸再画图，禁止把截屏拉伸到工作区。结束后释放键盘焦点。贴图浮于普通窗口之上，低于程序坞和菜单栏。
- 贴图在隐藏状态初始化后端再显示，不能假定隐藏时会绘制首帧。AppKit 管理 KVO 子类和观察者，禁止替换窗口运行时类。几何回归使用禁止激活的不可见真实 winit 窗口，覆盖创建、移动、外观切换和销毁。单独验证窗口排序时只用小型、全透明、鼠标穿透的窗口，退出前释放。
- `macos/drag.rs` 仅在应用内保留所属窗口的一次原始按下事件。延迟请求必须匹配窗口、按下点和同一轮按下，松开或消费后释放。禁止使用重绘时的 `NSApplication.currentEvent` 代替原事件、安装全局监听、吞掉事件或自行计算拖动位置。

## 悬停提示

主页、贴图、识别结果和编辑器只在 egui 响应上调用 [`.hint(text)`](../src/ui/tooltip.rs)。宿主负责注册、更新和撤销。开始采集前先收起提示。框选层退出时，系统可能向原窗口重发相同位置的鼠标事件。共享入口比较 egui 事件中的位置，指针实际移开后才恢复提示。提示不获取焦点、不接收点击，也不采集屏幕像素或监听全局鼠标移动。

- macOS 和 Windows 通过 [desktop/tooltip.rs](../src/platform/desktop/tooltip.rs) 绑定当前控件。eframe 的延迟视口不提供原生句柄，适配层核对事件位置最上方的窗口和客户区坐标，允许未激活但露出的贴图显示提示。系统决定时机、位置和外观。
- [AppKit](../src/platform/macos/tooltip.rs) 在 `NSView` 注册区域，保留提示字符串，撤销时调用 `removeToolTip`。[Windows](../src/platform/windows/tooltip.rs) 使用 Common Controls 的 Tooltip 控件和系统命中测试，让指针下的实际控件收到首次点击。
- [Linux](../src/platform/linux/tooltip.rs) 在 X11 会话中使用 egui 的 Tooltip 窗口类型。显示前按进程和窗口类型找到尚未映射的提示窗，通过 `WM_HINTS` 声明不接收焦点。设置失败时改用窗口内提示。
- X11 截图线程在提示窗退出客户列表后等待[合成器重绘](../src/platform/linux/tooltip/repaint.rs)。托盘菜单可能没有独立窗口，收到菜单动作时画面也可能尚未更新，因此直接等重绘。两者都跳过订阅时的初始通知，收到实际重绘就继续。合成器未报告重绘时最多等 3 秒。
- Wayland 会话用 egui 在所属窗口内换行，极小贴图可能裁切提示。XWayland 无法可靠判断原生窗口遮挡，甚至可能一直报告旧坐标。失焦时收起提示，实际移动后允许再次显示。若没有移出或失焦事件，按最近一次移动时间安排一次到期重绘。
- 网页交给 Virtual Desktop 的 `desktop::tooltip` 绘制，越过子窗口裁剪范围。层级、遮挡和鼠标穿透由宿主统一处理。

## 贴图、编辑和识别

- `PinContent` 保存位图、方向、锁定和编辑会话，界面上下文只保留当前编辑贴图的弱引用。`PinFrame` 确认贴图和位图仍有效再分发输入。关闭或成功剪切时先结束编辑，让旧工具条回调失效，再通过 `ui::pin::forget` 清理关联状态。编辑中锁定先回退未确认的裁剪，再接管缩放约束。
- [editor.rs](../src/editor.rs) 管理原像素、历史与裁剪。编辑开始时固定方向，新标记保存创建时的画布变换。`editor/transform.rs` 和 `text.rs` 分别处理局部变换与文字排版。`selection.rs` 管理拖动事务，`Document` 过滤无变化的提交。裁剪和撤销只传递源像素范围变化，宿主读取实际内容区调整窗口。
- `EditorPlacement` 和粘贴共用 `geometry::best_work_area`，按图片位置选择工作区。macOS 使用系统点，Windows 和 Linux 使用桌面像素，菜单和工具条按实际窗口缩放换算为界面点。工具条、样式面板和拖动沿用同一工作区。优先单行，其次紧凑布局，仍放不下时隐藏工具条并提示快捷键。
- `pin/clipboard.rs` 保存整图指纹、位置和编辑快照。共享编辑会话判断剪贴板命令归属，原生贴图只路由到自己的编辑器。截图准备和框选期间，焦点仍在旧贴图时按 Esc 只取消截图。空闲时 Esc 关闭有焦点的未锁定贴图。菜单、快捷键录制和文字编辑消费自己的事件。
- [platform/ocr](../src/platform/ocr/) 按安装位置读取模型并在线程中复用同一个[本地识别引擎](../src/ocr/)。各平台共用[贴图识别队列](../src/pin/bitmap.rs)、尺寸判断和选字逻辑。详见 [OCR 模型](workflow.md#ocr-模型)。

## 设置、身份和图标

- `settings.rs` 管理快捷键、外观与语言，`i18n.rs` 管理中英文、延迟消息与语言匹配。`platform/keyboard.rs` 采用 egui 报告的平台生成默认快捷键、菜单键和修饰键文字。注册新快捷键失败时保留旧绑定。主题跟随 egui 系统偏好，不轮询。更换主题或图标保留其他设置与已有快捷键文件。
- 原生设置在 `desktop/settings.rs` 原子保存，网页偏好仅留在内存。`desktop/startup.rs` 管理当前用户登录项，macOS 与 Linux 共用原子写入，Windows 使用 Run 注册表项。`permission.rs` 由用户动作推进，`macos/access.rs` 在主线程请求权限并处理设置跳转及安装身份检查。
- `desktop/tray.rs` 分发托盘命令。`macos/dock.rs` 处理程序坞菜单，退出和重新打开独立于可选的 XIB 资源。各平台异步确认退出，必要时回退到应用内界面。
- macOS 在 Rust 中解码程序坞 PNG，使用自有像素内存。启动时显式给 eframe 空图标以保留应用包图标，省略会触发默认图标。自动图标等到系统主题明确后更新，后台启动也不闪现浅色占位图。Finder 与启动台资源在签名前选择。禁止改写已签名包或设置会破坏严格验签的自定义文件图标。
- [开发版与发行版](../CONTRIBUTING.md#在-macos-安装开发版)的运行标识、本地化名称、包元数据、签名要求、系统注册和登录项须各自一致。开发证书位于 `~/Library/Application Support/Snip2Pin/signing`，改名或迁移标识时复用原证书。应用包校验拒绝把开发二进制放入发行包。保留正式安装和授权。

## 宿主边界与验证

浏览器用真实 Rust 界面、几何和输入路由。Virtual Desktop 维护虚拟桌面、版本化观察协议和内存测试环境。egui 的截图命令只返回应用画布，[浏览器采集适配](../src/platform/browser/capture.rs)按授权请求包含壁纸、其他应用及窗口边界的合成画面。通用接口能提供等价数据后，在两个宿主验证框选和窗口截图再移除该适配。

优先采用已发布依赖，不复制第三方源码、改写本地缓存或用构建脚本注入补丁。应用和 SDK 共用 crates.io 的 egui 系列。Windows 验收时保持鼠标连续移动，确认选区、贴图和编辑预览在松开鼠标前持续更新，并检查主页获焦时未激活贴图仍会重绘。

[winit 0.30.13 修复](https://github.com/Idea2Crate/winit/commit/596a50d7f74ae4fa104aa3513a7f710bf5aa00e1) 只改 Windows 后端。指针进入窗口时清除旧坐标，遮挡解除后 egui 就能收到原地点击所需的位置。窗口内仍过滤重复移动。

egui 正式支持 winit 0.31 后，先用上游版本跑[原地点击回归](../src/platform/windows/pointer_test.rs)，再在 Windows 安装包中实测。取消截图、切回主页、关闭贴图菜单后都要能原地单击或右击。通过后移除 winit 和 dpi 覆盖、`deny.toml` 中的来源和 `about.toml` 中的许可配置，更新锁文件。删除 Fork 前确认历史版本仍可从锁定提交构建。

依赖升级均须复核三平台、网页、原图复制、图像和字体接口、许可及体积。

[浏览器回归](workflow.md#本地浏览器回归)用独立无头浏览器上下文和生成数据，显式设置语言，按项目翻译键定位控件。禁止读取系统剪贴板、截取真实桌面、申请系统权限或操作自启和全局快捷键。单元测试不绑定界面翻译字面值。共享回归覆盖生命周期、输入与视图。涉及闪烁、偏移和跳动时，按[合并门槛](workflow.md#修复验收与合并门槛)验证可见原生窗口的连续帧。

公开技术记录遵循[仓库约定](../AGENTS.md#开发和评审)。提交以短 SHA 链接完整 SHA，PR、Issue 用编号链接，CI 和代码位置直接链接。发布前核实目标存在。验收证据只含提交、平台、场景和结论。
