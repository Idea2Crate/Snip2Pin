# Snip2Pin 项目指南

[Snip2Pin](https://github.com/Idea2Crate/Snip2Pin) 用 Rust 实现 macOS、Windows 和 Linux 的截图与贴图。应用标识和用户配置目录独立于 GitHub 组织名，迁移仓库时保持不变。使用方法见[中文指南](../README.md)和 [English guide](../README.en.md)。

| 你要做的事 | 对应说明 |
| --- | --- |
| 改变截图、贴图、输入、权限或可见交互 | [产品与平台规则](product-rules.md) |
| 修改共享界面、平台接口、几何或生命周期 | [实现与结构](implementation.md) |
| 准备工具、构建应用、配置本地钩子 | [贡献指南](../CONTRIBUTING.md) |
| 评审提交、依赖、许可证、打包与验证策略 | [开发与验证规则](development-rules.md) |
| 执行 CI、浏览器回归、原生验收或发版 | [开发与发版流程](workflow.md) |

使用锁定的工具链。未授权操作桌面时，先用合成数据验证 WASM，另行记录待验收的原生行为。只改文档或仓库规则时不安装、不发布应用。

本仓库独立维护 [AGENTS.md](../AGENTS.md)、技能、钩子和 CI，变更经本项目评审。GitHub 的密钥扫描和推送保护补充本地凭据检查。初始化技能只在明确要求时使用，安装或升级技能不会自动改动项目规则。
