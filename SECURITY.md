# Security Policy

## Supported Versions

目前 `rs-explorer` 处于早期活跃迭代阶段，仅对最新 `master` 分支与最新 GitHub Release 提供安全修复。

## Supply-Chain & PR Security Policy

`rs-explorer` is a high-trust desktop utility with local filesystem access. To protect end users from open-source supply-chain poisoning:

- **Zero-trust PR review**: External PRs are never auto-merged; maintainers reserve the right to reject unsolicited PRs or temporarily restrict repository PR intake when security posture requires it.
- **Dependency lockdown**: All Cargo dependencies must resolve strictly from official `crates.io` registries (verified automatically in CI). Unjustified new crates, opaque proc-macros, and unreviewed `build.rs` scripts are rejected.
- **Trojan Source & CI hardening**: CI enforces least-privilege `GITHUB_TOKEN` (`contents: read`), forbids `pull_request_target`, and scans all source files for hidden bidirectional Unicode control characters (`U+202A`–`U+202E`, `U+2066`–`U+2069`, `U+200E`–`U+200F`, `U+061C`).
- **Release integrity**: Official releases are built solely by GitHub Actions from tagged `master` commits and published with `SHA256SUMS.txt`.

## Reporting a Vulnerability

如果你发现了安全漏洞（例如路径穿越、命令注入、提权助手越权、恶意文件名/压缩包解析导致崩溃或任意代码执行等），请**不要**直接在公开 Issue 中披露利用细节。

请通过以下方式私密上报：
- 在 GitHub 仓库的 **Security -> Advisories -> Report a vulnerability** 提交私密安全报告。

我们会在确认问题后尽快评估影响、修复并协调披露。
