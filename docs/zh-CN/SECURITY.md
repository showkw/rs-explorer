# 安全策略（Security Policy）

[English](../../SECURITY.md) · **简体中文**

## 支持的版本

目前 `rs-explorer` 处于活跃迭代阶段，安全修复将优先合入最新 `master` 分支并随最新 GitHub Release 发布。

## 供应链与构建安全措施

`rs-explorer` 是具备本地文件系统访问权限的桌面基础工具。在开放欢迎社区自由贡献的同时，我们通过四层自动化安全门禁与人工复审保护每位用户的安全：

- **依赖漏洞与来源审计**：CI 每次提交及每日 Nightly 均运行 `cargo-deny`（见 [deny.toml](../../deny.toml)）检查安全公告与撤回版本，并强制要求 `Cargo.lock` 全部外部依赖均来自官方 `crates.io` 注册表。
- **第三方许可透明度**：每次依赖变动均由 `scripts/notices.ps1` 自动更新并校验 [THIRD-PARTY-NOTICES.txt](../../THIRD-PARTY-NOTICES.txt)。
- **四层自动化安全防线**：CI 工作流（`ci.yml`、`security-sast.yml`）与 `scripts/security-suite.ps1` 强制运行：① 40 位 Commit SHA 固定与最小权限 Action、Trojan Source 隐形双向 Unicode 扫描、离线红队规则（`scripts/check-redteam-rules.ps1`）、Semgrep 与 Windows CodeQL Rust；② `unsafe` 边界盘点（锁定 `app`/`view`/`bench-probe` 与全部纯解析模块 0 `unsafe`）、Linux **Miri** UB 验证与 5 项 **Kani** 形式化边界证明；③ Windows 原生 **LibAFL** 覆盖引导模糊测试（`fuzz/`）；④ 隔离红队对抗语料与 `EnumProcessModules` DLL 劫持检测（`e2e_redteam_gates.rs`、`e2e_redteam_corpus.rs`）。
- **人工审查高危变更**：涉及 `Cargo.lock`、`build.rs`、`unsafe` 块、Win32 注册表/进程/COM 调用及 `.github/workflows/` 的 PR 均需维护者逐行审阅后合入。
- **可追溯发布与代码签名**：官方发布包仅由 GitHub Actions 从 `master` 上的已校验 `v*` 标签干净构建，提供 `SHA256SUMS.txt` 校验文件，并按 [代码签名策略](CODE_SIGNING.md) 接入公开可信的开源 Authenticode 代码签名。

## 报告安全漏洞

如果你发现了安全漏洞（例如路径穿越、命令/参数注入、恶意文件名或压缩包解析崩溃、DLL 劫持、越权操作等），请**不要**在公开 Issue 或讨论区披露利用细节。

请通过以下私密渠道上报：
- 访问 GitHub 仓库的 **[Security -> Advisories -> Report a vulnerability](https://github.com/showkw/rs-explorer/security/advisories/new)** 提交私密安全报告。

我们会在确认问题后尽快评估影响、修复并沉淀为永久防回归门禁与 SAST 规则，再协调负责任的披露。
