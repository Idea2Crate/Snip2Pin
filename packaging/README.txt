Snip2Pin · 截图置顶
简体中文 / English below

安装与授权

macOS 用户请先退出旧版，将 Snip2Pin.app 拖入「应用程序」，从那里打开。
1. 若系统无法验证开发者，先核对来源和 SHA-256。确认可信后，在「系统设置」
   →「隐私与安全性」的 Snip2Pin 提示旁选择「仍要打开」。
2. 首次截图时点「打开授权设置」，允许 Snip2Pin 录屏，再点「重试截图」。
3. 更新后若已允许但重开仍无效，请退出应用，在录屏列表里只移除旧的 Snip2Pin，
   再点「+」添加「应用程序」中的 Snip2Pin，允许录屏并重新打开。
Apple 指引见 https://support.apple.com/zh-cn/102445

Windows 用户可运行 Setup.exe 按当前用户安装，或解压 ZIP 后运行 snip2pin.exe。
文件名带 -unverified 的包在 macOS 上未经公证，在 Windows 上未签名。
系统或组织策略可能禁止打开。

Linux 用户可安装 .deb 或解压 tar.gz 后运行 ./snip2pin。建议使用 Ubuntu 24.04
或兼容系统及 X11 会话。Wayland 下的行为取决于桌面环境。中文界面需要 Noto CJK
或文泉驿微米黑等中文字体。

使用

点击「截图并置顶」或用快捷键，拖动框选，松手后置顶并复制。
macOS 默认按 Command+Shift+2，Windows 和 Linux X11 默认按 Ctrl+Shift+2。
拖动贴图移动，拖动边缘缩放。右键菜单可复制、编辑、锁定和关闭。
聚焦贴图按 Esc 可关闭。主页点击缩略图定位贴图，点 × 关闭。
锁定后须先解锁才能移动、缩放或关闭。快捷键、语言、主题和图标可在主页修改。
开机自启默认关闭。此版本使用指南见
{{GUIDE_URL}}

Snip2Pin · Capture and pin

Installation and permissions

On macOS, quit the old version. Drag Snip2Pin.app to Applications and open it there.
1. If macOS cannot verify the developer, check the source and SHA-256. Only if
   you trust the app, go to System Settings → Privacy & Security and choose
   Open Anyway next to the Snip2Pin warning.
2. On first capture, click Open permission settings, allow screen recording
   for Snip2Pin and click Retry capture.
3. If access is enabled but reopening after an update does not help, quit
   the app. Remove only the old Snip2Pin entry from the recording list.
   Click + to add Snip2Pin from Applications, allow recording and reopen it.
See https://support.apple.com/102445 for Apple's instructions.

On Windows, run Setup.exe for a per-user installation or extract the ZIP and
run snip2pin.exe. Packages marked -unverified lack Apple notarization on macOS
and a signature on Windows. Your OS or device policy may block them.

On Linux, install the .deb or run ./snip2pin from the extracted tar.gz directory.
Use Ubuntu 24.04 or a compatible system with the required desktop libraries.
X11 is recommended. Wayland behavior depends on the compositor. Chinese labels
need a system CJK font such as Noto CJK or WenQuanYi Micro Hei.

Using Snip2Pin

Click Capture & pin or press Command+Shift+2 on macOS or Ctrl+Shift+2 on Windows
and Linux X11. Drag to select and release to pin and copy. Drag the image to
move it or its edges to resize it. Right-click to copy, edit, lock or close.
Press Esc to close a focused pin. On Home, click a thumbnail to locate the pin
or × to close it. Unlock it before moving, resizing or closing it.
Choose the shortcut, language, theme and icon on Home. Login startup is off
by default. Read the guide for this build at
{{GUIDE_URL_EN}}

MIT · LICENSE · THIRD_PARTY_NOTICES.txt
