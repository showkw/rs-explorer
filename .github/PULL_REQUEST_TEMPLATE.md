## 变更摘要 / Summary

<!-- 请简述本次 PR 解决的问题、设计思路或新增的功能 -->

## 关联 Issue / Related Issues

Closes #

## 验证与性能数据 / Verification

- [ ] `cargo fmt --all -- --check` 通过
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` 零警告通过
- [ ] `cargo t` / `cargo test --workspace --exclude rs-explorer-e2e` 全绿通过
- [ ] 若改动了 `crates/rs-explorer-core/locales/*.json`，已运行 `scripts/check-locales.ps1`
- [ ] 若改动了 `Cargo.toml` / `Cargo.lock`，已运行 `scripts/notices.ps1` 更新 `THIRD-PARTY-NOTICES.txt`
- [ ] 若涉及 UI / Shell / 路径或性能改动，已运行 `cargo e2e` 并附带 `bench-probe` 对比数据

```text
# 如适用，粘贴 bench-probe 对比输出或附界面前后截图
```

## 工程与开源合规自检 / Checklist

- [ ] **文档、代码、测试完全同步 / Docs = Code = Tests**：同步更新英文主版与 `docs/zh-CN/` 简体中文文档（`README.md` / `docs/i18n/README.*.md` / `ARCHITECTURE.md` / `ROADMAP.md` / `CHANGELOG.md`）与单元测试
- [ ] **主线程零阻塞**：未在 GPUI 渲染或事件主线程引入磁盘 I/O、COM/Shell 调用或子进程
- [ ] **外置多语言 & 代码体量**：无硬编码 UI 翻译；Rust 单文件 ≤ 600 行，同目录 ≤ 10 个 `.rs` 文件
- [ ] **隐私脱敏**：改动、测试与截图不含本机用户名、私人目录或敏感凭据
- [ ] **AGPL-3.0-or-later 许可合规**：同意本次贡献依据本项目 `AGPL-3.0-or-later` 许可证发布
- [ ] **AI 辅助声明（如适用）**：如使用了 AI 工具辅助编写，已在上方摘要中注明并已人工审阅验证全部改动
