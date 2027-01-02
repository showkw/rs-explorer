# `.github/AGENTS.md` — CI/CD 工作流与发布代理须知

[English](../../.github/AGENTS.md) · **简体中文**

沿用根目录 [AGENTS.md](AGENTS.md) 全部工程规范；修改 `.github/workflows/` 或打包/签名流程前请先阅读本文件。

## 1. 工作流清单与职责

| 工作流 | 触发方式 | 职责 |
| --- | --- | --- |
| `ci.yml` (`Check`) | `push` (`master`)、`pull_request`、`workflow_dispatch`、`workflow_call` | 变更范围判断（`scope`）、`cargo-deny` + Trojan Source + `Cargo.lock` + 离线红队 SAST 与 `unsafe` 热点盘点审计（`audit`）、`rustfmt` + 600 行/10 文件 + 7 语 JSON + `THIRD-PARTY-NOTICES.txt` 校验（`lint`）、Clippy `-D warnings`（`clippy`）、全量单元测试 + `quick` 构建 + `cargo e2e`（含红队对抗样本与 DLL 劫持检测）+ `bench-probe`（`test`） |
| `security-sast.yml` (`Security SAST`) | `push` (`master`)、`pull_request`、每周定时、`workflow_dispatch` | 四层全自动安全防线：离线红队规则/`unsafe` 零边界门禁/Procmon 分析器自检、Semgrep 自定义规则集（SARIF 上报）、Windows CodeQL Rust (`build-mode: none`)、Miri 纯 Rust UB 验证、Kani 形式化边界证明、Windows 原生 LibAFL 覆盖引导 Fuzz（PR 30s / 定时 300s + 崩溃产物上传） |
| `package.yml` (`Package`) | `workflow_dispatch`、`workflow_call` | 通过 `scripts/install-packaging-tools.ps1` 安装固定版本且经 SHA-256 + Authenticode 校验的 WiX `5.0.2` 与 Inno Setup `6.7.4`，经 `scripts/package-windows.ps1` 为 `x64`（`windows-latest`）与/或 `arm64`（`windows-11-arm`）构建全 4 种 Windows 分发包（`-setup.exe`、`.msi`、`-portable.exe`、`-portable.zip`）与 `SHA256SUMS-{arch}.txt` 并上传制品 |
| `release.yml` (`Release`) | `push` 标签 `v*` | 校验标签与 `Cargo.toml` 版本及 `origin/master` 祖先关系 -> 调用 `ci.yml` 全检 -> 构建全部 8 个 x64 + ARM64 Windows 分发包（配置签名凭据时走 `signing.yml`） -> 逐文件交叉核验 `SHA256SUMS-{arch}.txt` -> 创建 GitHub Release 并附统一 `SHA256SUMS.txt` |
| `signing.yml` (`Code Signing`) | `workflow_call`、`workflow_dispatch` | 两阶段 SignPath.io HSM Authenticode 代码签名（第一阶段签内层 `rs-explorer.exe` / `bench-probe.exe`，第二阶段签外层 `-setup.exe` / `.msi`），对全部产物验证公开信任链与 RFC 3161 时间戳后再生成最终 `SHA256SUMS-{arch}.txt` |
| `nightly.yml` (`Nightly`) | 每日 `cron: "23 18 * * *"`（UTC+8 02:23）与 `workflow_dispatch` | 无论 `master` 是否有变动都运行每日安全审计；有新提交或强制触发时完整运行 `ci.yml`、`package.yml`（x64）与 `bench-probe` 性能汇总报告 |
| `comment-guard.yml` (`Comment Guard`) | `issue_comment`、`discussion_comment` | 自动折叠外部恶意机器人发布的“下载并执行任意脚本”诱导评论；仅签出 `master` 上的脚本，`persist-credentials: false`，绝不将评论文本拼入 shell |
| `issue-triage.yml` (`Issue & PR Triage`) | `issues`、`issue_comment`、`pull_request_target` | 自动为新 Issue/PR 打 `needs-triage` 标签、在作者回复后更新 `needs-info` 状态；仅稀疏签出 `master` 的纯元数据脚本，绝不检出或执行任何 PR 代码 |

## 2. 不可违背的 CI/CD 规则

1. **Action 固定到提交 SHA**：所有第三方 GitHub Actions 一律固定到完整 40 位 Commit SHA，并在行尾注释版本号（如 `# v4`），禁止只写浮动 tag。
2. **最小权限（Least Privilege）**：工作流顶层声明 `permissions: contents: read` 或 `permissions: {}`，仅在具体需要的 job 上授予最小写权限；`actions/checkout` 一律带 `persist-credentials: false`。
3. **Rust 版本与缓存纪律**：工具链版本统一读取根目录 `.rust-version`；`Swatinem/rust-cache` 指定 `shared-key` 与 `save-if: ${{ github.ref == 'refs/heads/master' }}`，在依赖编译完成后写入 `CACHE_ON_FAILURE=true` 到 `GITHUB_ENV`。
4. **`--no-fail-fast` 与运行器环境差异**：CI 中的 `cargo test` 附带 `--locked --no-fail-fast`；GitHub Windows 运行器默认为英文系统（`en-US`）与软件渲染（WARP），Rust 单元测试与 E2E 断言不得写死单一中文文案。
5. **发布标签安全与语义化版本策略**：严格遵守 SemVer 2.0.0（Bug 修复合并累加第三位 `PATCH`、大功能更新累加第二位 `MINOR`、重构破坏性更新累加第一位 `MAJOR`）。推送 `v*` 标签前须同步更新 `Cargo.toml`、`Cargo.lock`、`THIRD-PARTY-NOTICES.txt`、`CHANGELOG.md` 与 `docs/zh-CN/CHANGELOG.md`，并经 `git push --atomic origin master vX.Y.Z` 原子推送；已发布标签严禁移动、删除或强推覆盖。
