# AGENTS.md — rs-explorer 开源协作与工程规范

[English](../../AGENTS.md) · **简体中文**

本文件面向所有人类贡献者与 AI 编程助手，是 `rs-explorer` 仓库的最高工程约束与协作入口。改动特定子目录前，请同时阅读该目录的专项说明：

- [`.github/AGENTS.md`](GITHUB_AGENTS.md)：CI/CD 工作流触发方式、固定 Action SHA、缓存策略、发布与代码签名守则
- [`ARCHITECTURE.md`](ARCHITECTURE.md)：Workspace 分层架构与零阻塞数据流
- [`ROADMAP.md`](ROADMAP.md)：Windows 11 原生文件资源管理器全量功能核对清单
- [`BUILD.md`](BUILD.md) / [`THEMING.md`](THEMING.md) / [`CODE_SIGNING.md`](CODE_SIGNING.md) / [`guide/settings/updates.md`](guide/settings/updates.md)：构建加速、皮肤、代码签名与更新规范

> **自由软件许可证（`AGPL-3.0-or-later`）**：本仓库是自由软件，依据 [GNU Affero General Public License v3.0 or later](../../LICENSE) 发布。欢迎社区自由使用、审计、修改与提交 Pull Request 共同提升，任何修改与衍生作品须保持同等自由开源授权。

---

## 1. 唯一项目目标

用 **纯 Rust + GPUI + 微软官方 `windows-rs`** 从底层重造**原汁原味、最强性能、最强反应、最丝滑、永不卡死、最低资源占用**的 Windows 文件资源管理器。

- **只做 Windows 文件资源管理器**：专注 Windows 10 22H2 / Windows 11 原生体验（x64 / ARM64），不跨平台妥协，不劫持任务栏，不捆绑无关全家桶。
- **原汁原味 Windows 肌肉记忆**：熟悉的多标签、面包屑地址栏、左侧快速访问/图库/OneDrive/此电脑/网络/Linux (WSL)、自然排序、中文拼音首字母快速定位、全自绘零跳动双层原生右键菜单、系统剪贴板互通、真实回收站与 `Ctrl+Z` 还原、属性弹窗、F2 仅选主文件名与新建后自动重命名。
- **性能回退按缺陷处理**：任何引入主线程阻塞、滚动掉帧、列表白屏或内存异常上涨的改动均视作缺陷。

## 2. 不可违背的工程铁律

1. **UI 主线程零阻塞（Never Freeze）**
   - 严禁在 GPUI 渲染或主事件线程中执行目录枚举、磁盘容量查询、文件读写、COM/Shell 调用、缩略图/图标解码、子进程启动或网络路径探测。
   - 所有目录加载、树展开、缩略图与深度搜索必须携带单调递增的**代际号（Generation Token）**并支持分批流式取消；慢盘、离线网络盘与异常第三方 Shell 扩展必须被隔离且绝不拖垮主窗口。
2. **严禁全局 `panic = "abort"`**
   - Release 构建保留 `panic = "unwind"`，确保单个后台工作线程异常只失败该任务并可观测，绝不闪退整个进程。
3. **无侵入窗口材质与原子配置**
   - 仅使用 Windows 原生 DWM（`Mica` / `MicaAlt`）官方接口，禁止劫持屏幕捕获管线（避免破坏远程桌面与录屏）。
   - 配置文件必须先写 `.tmp` 并 `sync_all()`、保留 `.bak` 备份后再原子替换（`MoveFileExW`），杜绝断电/蓝屏清空配置。
   - **向后兼容约束**：新增配置项一律带 `#[serde(default)]`；默认保持旧版 `config.json` 与自定义皮肤可读。任何破坏性格式变更或移除既有用户功能前必须先征得维护者同意并说明迁移方案。
4. **零玩具代码与伪数据**
   - 严禁在正式代码路径留置 `todo!()`、`unimplemented!()`、`dbg!()`、空错误处理或硬编码假数据；所有错误须显式传播或记录日志并向用户可见反馈。
5. **文档、代码、测试必须完全同步（Docs = Code = Tests + 中英双语同步铁律）**
   - 任何架构调整、功能增删、性能跑分更新、配置字段/皮肤 Schema 变更、快捷键、多语言键或搜索行为变化，**每次提交前必须逐一核查并同步更新英文主版文档及 `docs/zh-CN/` 对应简体中文版**（`README.md`、`docs/i18n/README.*.md`、`ARCHITECTURE.md`、`ROADMAP.md`、`CHANGELOG.md`、`AGENTS.md` 及其 `docs/zh-CN/` 镜像）与自动化测试，严禁只改代码不更新文档。
   - 增删或升级 Cargo 依赖后，必须运行 `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/notices.ps1` 并同步提交 `THIRD-PARTY-NOTICES.txt`。
6. **Codex + 自动化红队双路漏洞评审与 3 轮终审收敛铁律**
   - 每完成一个独立功能或阶段性里程碑，必须**并行启动两路审计**：一路提交 **Codex** 进行深度防御性代码评审（并发安全、内存/句柄泄漏、Win32/COM 边界与正确性），**同时并行启动一路自动化红队漏洞审查**（对抗性攻击面验证：命令/参数注入、Unicode 绕过、路径/重解析点逃逸、多用户 ACL/Named Pipe 隔离、CWD/PATH 二进制劫持、IPC/协议边界 DoS）。
   - **独立思考与反驳义务**：禁止盲从评审报告。对每条上报必须结合真实代码与运行边界独立核实；对过度防御、脱离实际攻击面或纯理论臆想的无用告警，有理有据直接反驳，只修复真正成立的缺陷。
   - **严格轮次上限**：每个功能的「双路评审 -> 修复/反驳 -> 复审」循环**最多仅允许 3 轮**；**第 3 轮即为终审，必须彻底收敛落地**。
7. **原样保留用户原生 Windows 配置、痕迹与外部 JSON 多语言**
   - 所有界面文案与文件夹内提示必须全部存放在 `crates/rs-explorer-core/locales/*.json`（7 种语言外置 JSON 词典），**严禁在 Rust 源码中写死双语或硬编码 UI 文案**，并按 `GetUserDefaultUILanguage` / `RS_EXPLORER_LANG` 自动匹配。
   - 必须原样继承、只读呈现并完整保留用户原本在 Windows 文件资源管理器中的全部配置（`HKCU\...\Explorer\Advanced`）、快速访问、收藏夹、最近使用的文件、原生库、WSL 发行版、ShellBags 与 `desktop.ini` 自定义痕迹，严禁覆盖、清空或破坏系统原生用户数据。
8. **不打扰正在使用的桌面与隐私红线**
   - **桌面礼仪**：自动化测试不得篡改机器真实系统设置、不得残留临时文件或无主窗口；测试实例应通过 `WM_CLOSE` 优雅退出并清理临时目录。
   - **隐私与日志脱敏**：提交进仓库的代码、测试、文档与诊断日志中**严禁包含开发者本机用户名、个人目录名、私密装机软件列表、真实序列号、MAC/IP 或凭据**；测试与示例统一使用虚构占位符（如 `Contoso`、`tempdir()`）。
   - **不私自提权**：不在开发机自动触发 UAC 提权；新增需要管理员权限或特权服务的能力前必须先征得维护者/用户明确同意。
9. **CodeGraph 优先探索与源码原创合规**
   - 本地开发仓维护 `.codegraph/` 索引（已忽略不入库）；检索调用链与跨文件符号前优先使用 `codegraph explore` / `codegraph sync`。
   - 所有提交代码必须原创或遵循兼容许可证并完整保留上游版权与 `THIRD-PARTY-NOTICES.txt` 声明。
10. **历史缺陷与红队漏洞永久防回归门禁铁律（Bug/Vuln-to-Gate）**
    - 任何用户反馈的真实缺陷以及每轮 Codex 与红队审查确认成立的安全/并发缺陷，**在修复的同时必须沉淀为永久自动化验证门禁**：
      - 功能与平台防回归：`crates/rs-explorer-e2e/tests/e2e_regression_gates.rs` 与 `e2e_platform_gates.rs`；
      - 红队安全防回归：`crates/rs-explorer-e2e/tests/e2e_redteam_gates.rs` + `e2e_redteam_corpus.rs` + `.semgrep/rs-explorer-security.yml` + `scripts/check-redteam-rules.ps1` + `.github/workflows/security-sast.yml`。

## 3. Workspace 分层与依赖边界

```text
crates/rs-explorer-core   → Win32 流式枚举 / 代际加载 / 监听 / 自然排序 / 拼音 / 7 语 JSON i18n / 原生 Windows 配置·快速访问·最近文件·库·ShellBags·WSL 只读继承 / 原子配置 / 可替换皮肤 / 四层极速搜索 / 异步文件传输 / 零解压归档 / 语法高亮与 EXIF·媒体解析（零 UI 依赖）
crates/rs-explorer-view   → 纯 Rust 无 UI 状态机：多标签 / 主文件夹·此电脑·网络·Linux 虚拟位置 / 导航历史 / 面包屑 / 过滤排序分组 / 多选 / 8 视图（零 GPUI 依赖）
crates/rs-explorer-shell  → 专用 COM STA 线程 + --shellguard 沙箱：原生右键解析与 64 位图标 / 异步 IconWorker 与 ThumbWorker / 回收站 Ctrl+Z / 剪贴板 / OLE 拖放 / Jump List / 任务栏身份 / 系统托盘常驻
crates/rs-explorer-app    → 极薄 GPUI D3D11 + DirectComposition 前端渲染壳（嵌入 .ico/.rc、零跳动双层右键、8 视图、预览/详情/Quick Look、设置/关于）
crates/rs-explorer-e2e    → 自动化全量 E2E 验证工程（覆盖全模块、COM STA 操作、真实桌面窗与回归/红队门禁）
tools/bench-probe         → 量化性能探针（目录枚举、10 万条自然排序与拼音过滤、全盘搜索基准）
```

**依赖方向铁律**：`app -> {view, shell, core}`，`view -> core`，`shell -> core`，严禁反向依赖或把纯业务逻辑堆进 `app` 层。

## 4. 代码质量与体量上限

- **单文件上限**：Rust 手写源码单文件物理行数 **≤ 600 行**（按语义拆模块，禁止靠压行或删注释规避）。
- **单目录上限**：同目录手写源码文件 **≤ 10 个**，超限时按功能划分子目录。
- **Unsafe 规范**：`unsafe_op_in_unsafe_fn = "deny"` 且 `undocumented_unsafe_blocks = "deny"`；每个 `unsafe` 块必须配 `// SAFETY:` 说明并优先用 RAII Guard；`app`/`view`/`bench-probe` 与全部纯解析模块必须保持 **0 `unsafe`**。
- **中文与高 DPI 一等公民**：正确处理中文拼音、UTF-16 路径及超过 260 字符的长路径（规范化 `/`）；图标与缩略图按物理像素精确提取。
- **Windows 工具链与脚本细节**：锁定 `.rust-version`；`.ps1` 脚本优先保持纯 ASCII UTF-8（无 BOM）以确保 Windows PowerShell 5.1 与 `pwsh` 零乱码执行（若含中文则保存为 UTF-8 with BOM）。

## 5. 按改动范围的最小充分验证矩阵

| 改动类型 | 最小充分验证 |
| --- | --- |
| 文档 / `AGENTS.md` / 注释 | 核对 diff、事实与相对链接，无需编译 Rust |
| `crates/rs-explorer-core/locales/*.json` | `scripts/check-locales.ps1` + 受影响界面核对 |
| `Cargo.toml` / `Cargo.lock` | `scripts/notices.ps1` 更新 `THIRD-PARTY-NOTICES.txt` + `cargo-deny` + Clippy + 单元测试 |
| 局部 `core` / `view` / `shell` 逻辑 | `cargo fmt --all -- --check` + `cargo clippy` + `cargo t` |
| `rs-explorer-app` 界面与交互改动 | `cargo fmt` + `cargo clippy --workspace --all-targets -- -D warnings` + `cargo build --profile quick -p rs-explorer-app -p bench-probe` + `cargo e2e` |
| 性能/枚举/排序/搜索改动 | 上述测试 + `bench-probe --dir C:\Windows\System32 --synthetic 100000` 前后对比 |

## 6. 开放开源协作、分支提交与供应链安全

- **欢迎社区 PR**：提交前请先阅读 [贡献指南](CONTRIBUTING.md)。
- **分支与提交**：主分支为 `master`；使用 Conventional Commits（`feat(ui): ...`、`fix(shell): ...`、`perf(core): ...`、`docs: ...`）。仅提交本任务改动，推送与打发布标签（`v*`）由维护者确认执行。
- **语义化版本发布规则（`v1.0.0+`）**：严格遵守 SemVer 2.0.0——Bug 修复合并发布累加第三位修订号（`1.0.x`），大功能更新累加第二位次版本号（`1.x.0`），架构重构或破坏性更新累加第一位主版本号（`x.0.0`）。每个正式版本同时为 `x64` 与 `ARM64` 产出 4 种 Windows 分发包（`-setup.exe`、`.msi`、`-portable.exe`、`-portable.zip`）与统一 `SHA256SUMS.txt`。
- **高信任供应链防线**：CI 自动运行最小权限 SHA 固定检查、`cargo-deny`、Trojan Source 拦截、600 行/10 文件治理、`THIRD-PARTY-NOTICES.txt` 校验、四层安全防线与全量 E2E。
