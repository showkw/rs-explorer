# `.github/AGENTS.md` — CI/CD 工作流与发布代理须知

沿用根目录 [AGENTS.md](../AGENTS.md) 全部工程规范；修改 `.github/workflows/` 或打包/签名流程前请先阅读本文件。

## 1. 工作流清单与职责

| 工作流 | 触发方式 | 职责 |
| --- | --- | --- |
| `ci.yml` (`Check`) | `push` (`master`)、`pull_request`、`workflow_dispatch`、`workflow_call` | 变更范围判断（`scope`）、`cargo-deny` + Trojan Source + `Cargo.lock` + 离线红队 SAST 与 `unsafe` 热点盘点审计（`audit`）、`rustfmt` + 600 行/10 文件 + 7 语 JSON + `THIRD-PARTY-NOTICES.txt` 校验（`lint`）、Clippy `-D warnings`（`clippy`）、全量单元测试 + `quick` 构建 + `cargo e2e`（含红队对抗样本与 DLL 劫持检测）+ `bench-probe`（`test`） |
| `security-sast.yml` (`Security SAST`) | `push` (`master`)、`pull_request`、每周定时、`workflow_dispatch` | 四层全自动安全防线：离线红队规则/`unsafe` 零边界门禁/Procmon 分析器自检、Semgrep 自定义规则集（SARIF 上报）、Windows CodeQL Rust (`build-mode: none`)、Miri 纯 Rust UB 验证、Kani 形式化边界证明、Windows 原生 LibAFL 覆盖引导 Fuzz（PR 30s / 定时 300s + 崩溃产物上传） |
| `package.yml` (`Package`) | `workflow_dispatch`、`workflow_call` | 为 `x64`（`windows-latest`）与/或 `arm64`（`windows-11-arm`）构建无签名便携包（含 `rs-explorer.exe`、`bench-probe.exe`、`LICENSE`、`README.md`、`THIRD-PARTY-NOTICES.txt`、`SHA256SUMS.txt`）并执行冒烟检查与上传制品 |
| `release.yml` (`Release`) | `push` 标签 `v*` | 校验标签与 `Cargo.toml` 版本及 `origin/master` 祖先关系 -> 调用 `ci.yml` 全检 -> 构建发布包（若已配置签名凭据则接入 `signing.yml`） -> 创建 GitHub Release 并附 `SHA256SUMS.txt` |
| `signing.yml` (`Code Signing`) | `workflow_call`、`workflow_dispatch` | 在配置 SignPath.io 凭据后对 `rs-explorer.exe` / `bench-probe.exe` 提交 HSM Authenticode 代码签名并验证公开信任链（未配置凭据时显式提示退出，不伪造签名） |
| `nightly.yml` (`Nightly`) | 每日 `cron: "23 18 * * *"`（UTC+8 02:23）与 `workflow_dispatch` | 无论 `master` 是否有变动都运行每日安全审计；有新提交或强制触发时完整运行 `ci.yml`、`package.yml`（x64）与 `bench-probe` 性能汇总报告 |
| `comment-guard.yml` (`Comment Guard`) | `issue_comment`、`discussion_comment` | 自动折叠外部恶意机器人发布的“下载并执行任意脚本”诱导评论；仅签出 `master` 上的脚本，`persist-credentials: false`，绝不将评论文本拼入 shell |
| `issue-triage.yml` (`Issue & PR Triage`) | `issues`、`issue_comment`、`pull_request_target` | 自动为新 Issue/PR 打 `needs-triage` 标签、在作者回复后更新 `needs-info` 状态；仅稀疏签出 `master` 的纯元数据脚本，绝不检出或执行任何 PR 代码 |

## 2. 不可违背的 CI/CD 规则

1. **Action 固定到提交 SHA**：所有第三方 GitHub Actions 一律固定到完整 40 位 Commit SHA，并在行尾注释版本号（如 `# v4`），禁止只写浮动 tag。升级时先用 `gh api repos/<owner>/<repo>/git/ref/tags/<tag>` 解析真实 Commit SHA（附注标签需再解一层）。
2. **最小权限（Least Privilege）**：工作流顶层声明 `permissions: contents: read` 或 `permissions: {}`，仅在具体需要的 job 上授予最小写权限；`actions/checkout` 一律带 `persist-credentials: false`。
3. **Rust 版本与缓存纪律**：
   - 工具链版本统一读取根目录 `.rust-version`，不写浮动 `stable`。
   - `Swatinem/rust-cache` 必须指定 `shared-key` 与 `save-if: ${{ github.ref == 'refs/heads/master' }}`，不要直接开启 `cache-on-failure: true`，而是在依赖编译完成后写入 `CACHE_ON_FAILURE=true` 到 `GITHUB_ENV`，避免坏缓存污染主干。
4. **`--no-fail-fast` 与运行器环境差异**：
   - CI 中的 `cargo test` 附带 `--locked --no-fail-fast`，一次列出所有失败测试。
   - GitHub Windows 运行器默认为英文系统（`en-US`）与软件渲染（WARP），因此 Rust 单元测试与 E2E 断言**不得写死单一中文界面文案**，也不要假定高分辨率独占屏幕。
5. **发布标签安全**：
   - 推送 `v*` 标签前须先同步更新 `Cargo.toml` 版本号与 `CHANGELOG.md`，并经 `git push --atomic origin master vX.Y.Z` 原子推送。
   - 已发布的正式 Release 标签严禁移动、删除或强推覆盖。
