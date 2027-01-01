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

## 4. Pull Request 流程

1. 从 `master` 分支切出特性分支（如 `feat/icon-cache` 或 `fix/rename-ext`）。
2. 确保所有 CI 检查通过，并在 PR 描述中附带变更说明与测试/性能实测结果。
3. 涉及性能优化的 PR 请附带 `bench-probe` 优化前后的对比数据。
