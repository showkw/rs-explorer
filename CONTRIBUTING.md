# Contributing to rs-explorer

感谢你对 `rs-explorer` 的关注与贡献！为保持代码库的高性能、零卡死和许可证清晰，请遵循以下规范。

## 1. 许可证与 Clean-Room 红线（重要）

- 本项目采用 **MIT + NO CLAUDE License (MITNC-1.0)**（见 [LICENSE](LICENSE)）。
- 提交的任何代码必须为**原创实现**，或来自与本协议兼容的宽松许可证（如 MIT / Apache-2.0 / BSD）并保留完整归属声明。
- **严禁直接拷贝、翻译或移植来自 AGPL / GPL 等强传染性协议开源项目的源码**。可以学习公开的架构思路与 Windows API 文档，但代码必须 Clean-Room 独立编写。

## 2. 开发与工程纪律

- **主线程零阻塞**：任何磁盘 I/O、目录枚举、COM/Shell 调用、缩略图解码禁止放在 GPUI 渲染或事件主线程。
- **先写状态机单测**：新增导航、排序、过滤、选中、路径解析逻辑应先落入 `rs-explorer-core` 或 `rs-explorer-view` 并附带单元测试。
- **代码体量与清晰度**：保持模块单一职责，Rust 单文件不超过 600 行，避免无关重构。
- **零假实现**：不提交 `todo!()`、`unimplemented!()`、吞错空 `catch` 或伪造数据。

## 3. 提交前自检

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## 4. Pull Request 零信任安全审查策略（重要）

鉴于当前开源软件供应链投毒事件频发，而 `rs-explorer` 直接访问用户本地全盘文件，本项目对外部 PR 采取**极度审慎的零信任政策**：

1. **先 Issue、后 PR**：提交非拼写类 PR 前必须先创建 Issue 讨论设计；未经讨论的大型突击 PR 可能被直接关闭。必要时维护者有权随时暂停接收外部 PR，仅保留 Issue 渠道。
2. **禁止随意新增依赖**：严禁在 PR 中擅自引入新的第三方 crate（尤其是 proc-macro、含 `build.rs` 的包或非官方 `crates.io` 源）。
3. **高危区域强人工逐行审计**：凡触及 `build.rs`、`unsafe` 代码、Win32 Shell/注册表/网络调用、`.github/workflows/` 或依赖锁文件（`Cargo.lock`）的变更均按高危审查处理，**永不自动合并**。
4. **合规与质量门禁**：从 `master` 切出分支，确保 CI 全部通过（含格式化、Clippy 零警告、单元测试、单文件 ≤600 行、Trojan Source 隐形字符扫描与依赖源校验），并在 PR 描述中附带测试及 `bench-probe` 实测数据。
