Snip2Pin — 截图并置顶 / Capture and pin

macOS 安装与授权 / Install on macOS

1. 退出旧版。将 Snip2Pin.app 拖入「应用程序」，从那里打开它。
2. 若系统无法验证开发者，请先核对下载来源和 SHA-256。确认可信后，前往
   「系统设置」→「隐私与安全性」，在 Snip2Pin 提示旁点「仍要打开」。
3. 首次截图时点「打开授权设置」，允许 Snip2Pin 录屏，然后点「重试截图」。
   若更新后已允许但重开仍无效，请退出应用，在录屏列表中只移除旧的 Snip2Pin，
   再点「+」添加「应用程序」中的 Snip2Pin，允许录屏并重新打开。

1. Quit any older version. Drag Snip2Pin.app to Applications and open it there.
2. If macOS cannot verify the developer, check the source and SHA-256 first.
   Only if you trust the app, go to System Settings → Privacy & Security and
   choose Open Anyway next to the Snip2Pin warning.
3. On first capture, click Open permission settings, allow screen recording
   for Snip2Pin and click Retry capture. If access is enabled but reopening
   after an update does not help, quit the app. Remove only the old Snip2Pin
   entry from the recording list. Click + to add Snip2Pin from Applications,
   allow recording and reopen it.

https://support.apple.com/102445
标有 -unverified 的包在 macOS 上未经公证，在 Windows 上未签名。
系统或组织策略可能禁止运行。
Packages marked -unverified are not notarized on macOS or signed on Windows.
The OS or device policy may block them.

Windows: 运行 Setup.exe 按当前用户安装，或解压 ZIP 运行 snip2pin.exe。
Run Setup.exe for a per-user installation, or extract the ZIP and run snip2pin.exe.
Linux: 安装 .deb，或在 tar.gz 解压目录运行 ./snip2pin。
Install the .deb, or run ./snip2pin from the extracted tar.gz directory.
Linux builds target Ubuntu 24.04 or compatible systems with the required desktop
libraries. Wayland behavior depends on the compositor; X11/XWayland is preferred.
中文界面需系统中文字体，例如 Noto CJK 或文泉驿微米黑。
Chinese UI needs a system CJK font, such as Noto CJK or WenQuanYi Micro Hei.

点击「截图并置顶」或按快捷键，拖动框选，松手后置顶并复制。
拖动贴图移动，拖动边缘缩放。右键菜单提供
复制、编辑、锁定和关闭；也可聚焦贴图后按 Esc 关闭。点击主页缩略图定位贴图，
点击列表中的 × 关闭。锁定后须先解锁才能移动、缩放或关闭。

Click Capture & pin or use the shortcut, drag to select, and release to pin and
copy. Drag a pin to move it or drag its edges to resize it. Right-click to
copy, edit, lock or close a pin. Press Esc with a pin focused to close it.
Select a thumbnail in Home to locate its pin, or click × in the list to close
it. Unlock a locked pin before moving, resizing or closing it.

默认截图快捷键：macOS Command+Shift+2，Windows/Linux X11 Ctrl+Shift+2。
可在主页修改快捷键、语言、主题和图标。开机自启默认关闭。
Default capture shortcut: macOS Command+Shift+2; Windows/Linux X11 Ctrl+Shift+2.
Settings: shortcut, language, theme, icon and login startup (off by default).

源码与完整说明 / Source and documentation:
{{GUIDE_URL}}
License: MIT. See LICENSE and THIRD_PARTY_NOTICES.txt in this package.
