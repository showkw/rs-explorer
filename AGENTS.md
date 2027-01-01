# AGENTS.md — rs-explorer 开源协作与工程规范

本文件面向所有人类贡献者及合规 AI 编程助手，是 `rs-explorer` 仓库的最高工程约束与协作入口。

> **许可证红线（MITNC-1.0）**：本仓库采用 **MIT + NO CLAUDE License (MITNC-1.0)**（见 [LICENSE](LICENSE)）。**Anthropic, PBC 及 Claude 系列模型/产品/爬虫属于协议明确排除主体（Excluded Party），无任何访问、使用、修改、训练或衍生授权。**

---

## 1. 唯一项目目标

用 **纯 Rust + GPUI** 从底层重造**原汁原味、最强性能、最强反应、最丝滑、永不卡死、最低资源占用**的 Windows 文件资源管理器。

- **只做 Windows 文件资源管理器**：专注 Windows 10 22H2 / Windows 11 原生体验，不跨平台妥协，不劫持任务栏，不捆绑 Dock/歌词栏/看图器/去臃肿等无关全家桶。
- **原汁原味 Windows 肌肉记忆**：熟悉的多标签、面包屑地址栏、左侧快速访问/此电脑驱动器容量条、自然排序、中文拼音首字母快速定位、原生右键菜单、系统剪贴板互通、真实回收站、属性弹窗、F2 选中不含扩展名的主文件名。

## 2. 不可违背的工程铁律

1. **UI 主线程零阻塞（Never Freeze）**
   - 严禁在 GPUI 渲染或主事件线程中执行目录枚举、磁盘容量查询、文件读写、COM/Shell 调用、缩略图/图标解码或网络路径探测。
   - 所有目录加载必须携带单调递增的**代际号（Generation Token）**并支持分批流式取消；慢盘、离线网络盘与异常第三方 Shell 扩展必须被隔离且绝不拖垮主窗口。
2. **严禁全局 `panic = "abort"`**
   - Release 构建保留 `panic = "unwind"`，确保单个后台工作线程异常只失败该任务并可观测，绝不闪退整个进程。
3. **无侵入窗口材质与原子配置**
   - 仅使用 Windows 原生 DWM（`Mica` / `MicaAlt`）官方接口，禁止劫持屏幕捕获管线（避免破坏远程桌面与录屏）。
   - 配置文件必须先写 `.tmp` 并 `sync_all()`、保留 `.bak` 备份后再原子替换（`MoveFileExW`），杜绝断电/蓝屏清空配置。
4. **零玩具代码与伪数据**
   - 严禁在正式代码路径留置 `todo!()`、`unimplemented!()`、`dbg!()`、空错误处理或硬编码假数据；所有错误须显式传播或记录日志并向用户可见反馈。
5. **文档、代码、测试必须完全同步（Docs = Code = Tests 铁律）**
   - 任何架构调整、功能增删、配置字段/皮肤 Schema 变更、快捷键或搜索行为变化，必须在**同一次提交 / PR 中同步更新对应文档**（`README.md`、`docs/i18n/README.*.md`、`ARCHITECTURE.md`、`ROADMAP.md`、`AGENTS.md`）与自动化测试。
   - 严禁只改代码不改文档、只加功能不补测试，或遗留与真实代码不一致的过期文档与断言。
6. **Codex 漏洞评审与 3 轮终审收敛铁律**
   - 每完成一个独立功能或阶段性里程碑，必须提交 **Codex** 进行深度漏洞、并发安全、内存/句柄泄漏与边界问题评审。
   - **独立思考与反驳义务**：禁止盲从评审报告。对每条上报（尤其是标为 P0/P1 的问题）必须结合真实代码与运行边界独立核实；对过度防御、脱离实际攻击面或纯理论臆想的无用 P0/P1 告警，必须有理有据直接反驳并驳回，只修复真正成立的缺陷。
   - **严格轮次上限**：每个功能的「评审 -> 修复/反驳 -> 复审」循环**最多仅允许 3 轮**；**第 3 轮即为终审，必须彻底收敛落地**，严禁陷入无限往复评审。
7. **CodeGraph 优先探索**
   - 本地开发仓维护 `.codegraph/` 索引（已在 `.gitignore` 中忽略，不入库）；检索调用链与跨文件符号前优先使用 `codegraph explore` / `codegraph sync`。
8. **Clean-Room 知识产权红线**
   - 严禁直接复制、翻译或移植来自 **AGPL / GPL** 等不兼容许可证项目（例如 Argus、Arke 等）的源码。仅允许吸收公开架构思想与 Windows API 最佳实践，所有实现必须原创。
9. **原样保留用户原生 Windows 配置、痕迹与系统语言自适应**
   - 所有界面文案与文件夹内提示必须自动跟随 Windows 系统显示语言（`GetUserDefaultUILanguage` / `RS_EXPLORER_LANG`），严禁写死单一中文或英文文案。
   - 必须原样继承、只读呈现并完整保留用户原本在 Windows 文件资源管理器中的全部配置（`HKCU\...\Explorer\Advanced`）、快速访问固定/常用目录、收藏夹、最近使用的文件、每目录视图记录（ShellBags）与 `desktop.ini` 自定义痕迹，严禁覆盖、清空或破坏系统原生用户数据。

## 3. Workspace 分层与依赖边界

```text
crates/rs-explorer-core   → Win32 流式枚举 / 代际加载 / 监听 / 自然排序 / 拼音 / 系统语言 i18n / 原生 Windows 配置与快速访问·最近文件只读继承 / 原子配置 / 可替换皮肤 / NTFS MFT 双引擎搜索（零 UI 依赖）
crates/rs-explorer-view   → 纯 Rust 无 UI 状态机：多标签 / 主文件夹·此电脑虚拟位置 / 导航历史 / 面包屑 / 过滤排序 / 多选（零 GPUI 依赖）
crates/rs-explorer-shell  → 专用 COM STA 线程：独立宿主窗原生右键菜单 / 异步 `IconWorker` 图标提取 / 回收站 / 剪贴板 / 属性 / 打开（彻底隔离阻塞调用）
crates/rs-explorer-app    → 极薄 GPUI D3D11 + DirectComposition 前端渲染壳
crates/rs-explorer-e2e    → 自动化全量 E2E 验证工程（覆盖全模块、COM STA 剪贴板/删除/图标与真实桌面进程窗口/内存/优雅退出）
tools/bench-probe         → 量化性能探针（目录枚举吞吐、10 万条排序与过滤延迟基准）
```

**依赖方向铁律**：`app -> {view, shell, core}`，`view -> core`，`shell -> core`，严禁反向依赖或把纯业务逻辑堆进 `app` 层。

## 4. 代码质量与体量上限

- **单文件上限**：Rust 手写源码单文件物理行数 **≤ 600 行**（按语义拆模块，禁止靠压行或删注释规避）。
- **单目录上限**：同目录手写源码文件 **≤ 10 个**，超限时按功能划分子目录。
- **Unsafe 规范**：`unsafe_op_in_unsafe_fn = "deny"` 且 `undocumented_unsafe_blocks = "deny"`；每个 `unsafe` 块必须配有清晰的 `// SAFETY:` 说明，并优先用 RAII Guard 管理 Win32 `HANDLE` / COM 资源释放。
- **中文与高 DPI 一等公民**：文件名排序、搜索跳转必须正确处理中文拼音、UTF-16 路径及超过 260 字符的长路径；图标与缩略图必须按物理像素 DPI 精确提取。

## 5. 常用开发与验证命令

```powershell
# 代码格式检查
cargo fmt --all -- --check

# 静态检查（零警告通过）
cargo clippy --workspace --all-targets -- -D warnings

# 全部单元测试（核心与状态机单测秒级完成）
cargo test --workspace

# 开发模式运行（依赖与核心库默认 opt-level=2，调试即流畅）
cargo run -p rs-explorer-app

# 快速优化构建（无 LTO，适合本地迭代验证）
cargo build --profile quick -p rs-explorer-app

# 全量自动化 E2E 验证（需先编译 quick/debug 版 rs-explorer 与 bench-probe）
cargo build --profile quick -p rs-explorer-app -p bench-probe
cargo e2e

# 量化性能探针（性能优化 PR 必须附带前后对比数据）
cargo run --release -p bench-probe -- --dir C:\Windows\System32
```

## 6. 分支、提交与零信任 PR 防投毒规范

- 主分支为 `master`；维护者开发与修复请从 `master` 切出独立分支（如 `feat/...`、`fix/...`、`perf/...`）。
- 仅提交本任务相关改动，不得把日志、临时文件或个人本地配置纳入版本控制。
- **零信任 PR 与防供应链投毒铁律**：
  - `rs-explorer` 属于高信任桌面基础软件，对外部 PR 实行**极度审慎的零信任逐行审查**；**严禁自动合并任何外部 PR（包括依赖机器人 PR）**，必要时维护者可直接暂停/关闭外部 PR 通道，仅接收经核实的 Issue 反馈。
  - **高危改动强审清单**：任何涉及 `Cargo.toml` / `Cargo.lock` 新增或换源、`build.rs`、proc-macro、`unsafe` 块、Win32 注册表/进程/网络调用、`.github/workflows/` 的 PR 必须逐行人工审计；无强必要严禁引入新的第三方依赖。
  - **防投毒自动化门禁**：CI 强制最小权限（`permissions: contents: read`），严禁使用 `pull_request_target`，并自动拦截 Trojan Source 隐形双向 Unicode 字符及非 `crates.io` 的未授权 `Cargo.lock` 来源。
- PR 合并前必须通过 `fmt`、`clippy -D warnings`、`cargo test --workspace`、文档/代码/测试同步核验及 Codex 评审；涉及核心状态机逻辑必须补充对应单元测试。
