# 安全策略 / Security Policy

## 支持的版本 / Supported Versions

目前 `rs-explorer` 处于活跃迭代阶段，安全修复将优先合入最新 `master` 分支并随最新 GitHub Release 发布。

## 供应链与构建安全措施 / Supply-Chain & Build Security

`rs-explorer` 是具备本地文件系统访问权限的桌面基础工具。在开放欢迎社区自由贡献的同时，我们通过自动化门禁与人工复审保护每位用户的安全：

- **依赖漏洞与来源审计**：CI 每次提交及每日 Nightly 均运行 `cargo-deny`（见 [deny.toml](deny.toml)）检查安全公告与撤回版本，并强制要求 `Cargo.lock` 全部外部依赖均来自官方 `crates.io` 注册表。
- **第三方许可透明度**：每次依赖变动均由 `scripts/notices.ps1` 自动更新并校验 [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt)。
- **Trojan Source 与工作流最小权限加固**：所有 CI 工作流将第三方 Action 固定至完整 Commit SHA，遵循最小权限原则（`permissions: contents: read`），并自动扫描源码中的隐形双向 Unicode 控制字符（`U+202A`–`U+202E`、`U+2066`–`U+2069`、`U+200E`–`U+200F`、`U+061C`）。
- **人工审查高危变更**：涉及 `Cargo.lock`、`build.rs`、`unsafe` 块、Win32 注册表/进程/COM 调用及 `.github/workflows/` 的 PR 均需维护者逐行审阅后合入。
- **可追溯发布与代码签名**：官方发布包仅由 GitHub Actions 从 `master` 上的已校验 `v*` 标签干净构建，提供 `SHA256SUMS.txt` 校验文件，并按 [docs/CODE_SIGNING.md](docs/CODE_SIGNING.md) 规划接入公开可信的开源 Authenticode 代码签名。

## 报告安全漏洞 / Reporting a Vulnerability

如果你发现了安全漏洞（例如路径穿越、命令注入、恶意文件名或压缩包解析崩溃、越权操作等），请**不要**在公开 Issue 或讨论区披露利用细节。

请通过以下私密渠道上报：
- 访问 GitHub 仓库的 **[Security -> Advisories -> Report a vulnerability](https://github.com/showkw/rs-explorer/security/advisories/new)** 提交私密安全报告。

我们会在确认问题后尽快评估影响、修复并协调负责任的披露。
