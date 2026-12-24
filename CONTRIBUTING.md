# 参与 Snip2Pin 开发

Snip2Pin 专注截图和贴图。贡献采用 [MIT 许可证](LICENSE)，无需签署 CLA。请先阅读[仓库约定](AGENTS.md)和[项目指南](docs/project.md)。

1. 写清问题和可观察的验收标准。大改动先[开 Issue](https://github.com/Idea2Crate/Snip2Pin/issues/new/choose)，从最新 `main` 建立 `feat/…`、`fix/…` 或 `chore/…` 等短分支。
2. 一个 PR 解决一个问题。复现后再修复，清理失效代码，补充必要的回归验证，行为变化时同步文档。
3. 配置[提交检查](#提交检查)，提交前运行 `cargo xtask check`。公开验证只用合成数据，省略私人桌面、剪贴板、个人信息、对话和内部协作细节。
4. 按[合并门槛](docs/workflow.md#修复验收与合并门槛)确认原问题消失。可见的原生交互要实际操作验收。结果待定、仍可复现或缺少证据时保持草稿，禁用自动合并。通过必需检查并解决讨论后 squash 合并，禁止直推 `main`。

## 本地构建

准备 [Rust](https://rustup.rs/) 和 [Git LFS](https://git-lfs.com/)，在仓库根目录运行 `git lfs pull`。`rust-toolchain.toml` 固定开发工具链，`Cargo.toml` 声明最低 Rust 版本。安装工具或组件前先检查当前版本，代为安装时先征得同意。

- **macOS** 运行 `xcode-select -p` 确认当前开发工具目录。编译可用 [Xcode 命令行工具](https://developer.apple.com/documentation/xcode/installing-the-command-line-tools)，打包应用还需要[完整 Xcode 和 ibtool](docs/workflow.md#本地-macos-菜单资源)。
- **Windows x64** 使用 `x86_64-pc-windows-msvc` 工具链。按[微软的 Rust 环境设置指南](https://learn.microsoft.com/zh-cn/windows/dev-environment/rust/setup)在 Visual Studio 安装程序中选择“使用 C++ 的桌面开发”，确认包含 MSVC 和 Windows SDK。
- **Ubuntu / Debian** 安装以下开发库和中文字体。

```sh
sudo apt-get install pkg-config libclang-dev libxcb1-dev libxrandr-dev libdbus-1-dev libpipewire-0.3-dev libwayland-dev libegl-dev libgbm-dev libxkbcommon-dev libfontconfig1-dev fonts-noto-cjk
```

只编译应用时，在仓库根目录运行 `cargo build --locked`。提交前运行工作区检查，另行验证最低支持版本。`--demo` 使用合成图像，无需读取真实桌面。

```sh
cargo xtask check
cargo xtask check-msrv
cargo run --locked -- --demo
```

浏览器验证见[本地浏览器回归](docs/workflow.md#本地浏览器回归)。原生与网页共用交互规则和控件。涉及两端的改动既要检查共享行为，也要验证各宿主接入后的结果。

## 提交检查

确保 Rust 和 Git LFS 在 `PATH` 上。使用 uv 管理 pre-commit 时可按下列命令首次配置。若其他工具管理 `core.hooksPath`，通过该工具接入，保留已有安全检查和 LFS 钩子。

```sh
uv tool install pre-commit==4.7.0
cargo install cargo-deny --version 0.20.2 --locked
pre-commit install
pre-commit run --all-files
```

本地钩子检查 YAML、TOML、合并冲突、凭据特征和大文件。超过 500 KiB 的文件须由 LFS 管理。自动修正行尾空白或文件结尾后，检查差异并重新暂存。Rust 检查与 CI 共用 `cargo xtask lint`，依赖审计运行 `cargo deny --workspace --locked check`，更新安全公告需要联网。完整测试、构建和原生验收在 PR 阶段完成。

PR 标题和每个提交主题均使用 Conventional Commits，最长 100 个字符。例如 `fix(pin): 保持贴图工具可见`。类型和破坏性变更说明见[开发规则](docs/development-rules.md)，由 `messages` 工作流检查。

## 协作署名

PR 先说问题，再写改动后的行为。验收评论先写结论，再给复现步骤、证据链接和未覆盖项。更新同一结论时编辑原评论，保留仍有用的失败记录。

提交和 PR 正文末尾空一行再写署名。按实际参与情况填写，普通协作者的署名照常保留。

- 有 AI 参与时写工具、模型和署名邮箱。多组工具和模型各占一行，PR 汇总分支的全部署名。
- 纯人工提交和 PR 写 `AI-Assisted: no`。
- 仅 Dependabot 自动更新使用[标题前缀](.github/dependabot.yml)声明无 AI 参与，例如 `ci(deps): [AI-Assisted: no] bump actions/setup-node`。提交和 PR 都要明确声明，机器人签字不能代替声明。若有 AI 参与后续修订，移除 PR 标题中的无 AI 声明，按实际情况在修订提交和 PR 末尾署名。
- PR 评论末尾可省略邮箱，如 `Co-authored-by: Codex (GPT-6)`。没有 AI 参与时仍写 `AI-Assisted: no`。

```text
Co-authored-by: Codex (GPT-6) <noreply@openai.com>
```

CI 检查每个分支提交和 PR。squash 时用 PR 标题和正文，保留完整声明。合并后 CI 复核 `main` 的实际提交。

## 打包工具

生成应用包、安装包和检查完整分发体积时使用固定版本的许可收集器。更新依赖时核对[许可来源](packaging/licenses/README.md)。

```sh
cargo install cargo-about --version 0.9.2 --locked --features cli
```

Linux 制作 deb 还要安装 `dpkg-dev`，Windows 使用仓库固定的 NSIS。各平台操作见[发版流程](docs/workflow.md#支持的发行包)。提交、合并和推送标签都不会自动发版。

## 在 macOS 安装开发版

首次安装前先确认是否已有可用的开发证书。缺少时才创建，并按系统提示确认。只在当前用户下授予代码签名信任，私钥和口令保存在仓库外。

```sh
bash packaging/macos/signing.sh --setup
security add-trusted-cert -r trustRoot -p codeSign \
  -k "$HOME/Library/Application Support/Snip2Pin/signing/identity.keychain-db" \
  "$HOME/Library/Application Support/Snip2Pin/signing/certificate.pem"
bash packaging/macos/test-signing.sh
```

保存贴图并从菜单栏退出开发版。每次安装或更新执行 `bash packaging/macos/build.sh --install`。脚本不代为退出或启动应用。打开 `/Applications/Snip2Pin Dev.app` 验收，测试前退出正式版以免快捷键冲突。需要时在系统设置授予开发版录屏权限。后续更新沿用证书和路径，系统仍可能要求重新授权。

- 不带 `--install` 时只生成 `.build/macos/Snip2Pin Dev.app`。脚本用 `local-dev` 功能构建开发版，保留图标偏好。只有明确要求迁移开发版标识时才加 `--migrate-identity`。
- 开发版使用 `io.github.Snip2Pin.Snip2Pin.dev`，偏好保存在 `~/Library/Application Support/Snip2Pin/dev`，登录项独立且默认关闭。正式包禁用 `local-dev`，打包前核对 `--version --app-id`。开发签名不用于发行。
- 正式版标识保持 `io.github.Snip2Pin.Snip2Pin`。偏好目录分别为 macOS 的 `~/Library/Application Support/Snip2Pin`、Windows 的 `%APPDATA%\Snip2Pin` 和 Linux 的 `$XDG_CONFIG_HOME/Snip2Pin`（默认 `~/.config/Snip2Pin`）。

## 更新图标

修改 SVG 源文件后运行 `cargo xtask icons`，通过 Git LFS 提交二进制资源。应用运行时读取 PNG 和内嵌 ICO。Windows 托盘图标由 `status.svg` 套用固定绿色描边生成，单独嵌入多尺寸 `status-windows.ico`，应用图标使用 `line.ico`。macOS 保留原有模板图形。
