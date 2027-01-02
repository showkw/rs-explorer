# 参与贡献（Contributing to rs-explorer）

[English](../../CONTRIBUTING.md) · **简体中文**

欢迎为 `rs-explorer` 贡献代码、文档、翻译、皮肤或测试！我们致力于用纯 Rust + GPUI 打造最强性能、原汁原味、永不卡死的自由开源 Windows 文件资源管理器。

## 1. 许可证（`AGPL-3.0-or-later`）

- 本项目是自由软件，依据 **GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)** 发布（见 [LICENSE](../../LICENSE)）。
- 提交到本仓库的所有贡献将按同等 `AGPL-3.0-or-later` 许可证发布。请确保你的代码为原创或来自兼容许可证并保留完整版权声明。

## 2. 报告问题与功能建议

- **Bug 报告 / 功能建议**：请使用对应的 [GitHub Issue 模板](https://github.com/showkw/rs-explorer/issues/new/choose)，尽量附带 Windows 版本号、复现步骤、截图或脱敏诊断信息。
- **使用交流与讨论**：欢迎在 [GitHub Discussions](https://github.com/showkw/rs-explorer/discussions) 提问与交流。
- **安全漏洞**：请勿在公开 Issue 披露利用细节，请通过 [GitHub Security Advisories](https://github.com/showkw/rs-explorer/security/advisories/new) 私密上报。

## 3. 提交 Pull Request

我们热烈欢迎社区提交 Pull Request！

1. **先沟通大改动**：修复 Bug、改进 UI 细节、补充翻译或测试可直接提 PR；涉及新架构、新权限需求或新增第三方依赖的较大改动，建议先开 Issue 或 Discussion 讨论设计。
2. **遵循工程铁律**（详见 [AGENTS.md](AGENTS.md)）：
   - **主线程零阻塞**：任何磁盘 I/O、目录枚举、COM/Shell 调用、图标解码或子进程启动禁止放在 GPUI 主渲染/事件线程。
   - **Docs = Code = Tests**：行为、架构、快捷键或功能清单变更须在同一个 PR 中同步更新英文主版与 `docs/zh-CN/` 简体中文文档（含 [ROADMAP.md](ROADMAP.md)、[CHANGELOG.md](CHANGELOG.md)）与自动化测试。
   - **外置 JSON 多语言**：界面文案一律写入 `crates/rs-explorer-core/locales/*.json`（同步全部 7 种语言），禁止在 Rust 代码中硬编码翻译。
   - **代码体量与安全**：Rust 单文件 ≤ 600 行、单目录 ≤ 10 个 `.rs` 文件；每个 `unsafe` 块须附 `// SAFETY:` 注释；禁止 `todo!()` / `unimplemented!()` / `dbg!()`。
   - **第三方依赖声明**：若改动了 `Cargo.toml` / `Cargo.lock`，请运行 `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/notices.ps1` 并一并提交更新后的 `THIRD-PARTY-NOTICES.txt`。
3. **提交信息规范**：推荐使用 Conventional Commits，例如 `feat(ui): ...`、`fix(shell): ...`、`perf(core): ...`、`docs: ...`。
4. **AI 辅助贡献说明**：若 PR 或 Issue 使用了 AI 辅助编写，请在正文中诚实注明所用工具，并确保自己已通读、理解并亲自验证全部改动与测试结果。

## 4. 提交前本地自检

```powershell
# 格式化与静态检查
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings

# 单元测试（秒级核心单测 / 全量工作区单测）
cargo t
cargo test --workspace --exclude rs-explorer-e2e

# 多语言词典与第三方许可声明校验
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-locales.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/notices.ps1 -Check

# 涉及 UI / Shell / 路径 / 性能改动时运行全量 E2E 与性能探针
cargo build --profile quick -p rs-explorer-app -p bench-probe
cargo e2e
cargo probe -- --dir C:\Windows\System32 --synthetic 100000
```

## 5. 供应链与安全审查说明

由于文件资源管理器直接操作用户本地文件，所有 PR（无论来自维护者还是社区）都会经过自动 CI 安全门禁（`cargo-deny` 漏洞审计、官方 `crates.io` 依赖源校验、Trojan Source 隐形 Unicode 扫描、红队 SAST 与 `unsafe` 边界盘点）以及人工审查；触及 `Cargo.lock`、`build.rs`、`unsafe`、Win32/COM 调用与 `.github/workflows/` 的改动会进行逐行安全核验后合入。
