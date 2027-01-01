## 变更摘要 / Summary

<!-- 请简述本次 PR 解决的问题或新增的能力 -->

## 关联 Issue / Related Issues

Closes #

## 验证与性能数据 / Verification

- [ ] `cargo fmt --all -- --check` 通过
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` 零警告通过
- [ ] `cargo test --workspace` 全绿通过
- [ ] 涉及性能/枚举/排序/搜索改动已附带 `bench-probe` 实测结果

```text
# 如适用，粘贴 bench-probe 对比输出
```

## 铁律自检清单 / Mandatory Checklist

- [ ] **文档、代码、测试完全同步**：同步更新了相关文档（`README.md` / `docs/i18n/README.*.md` / `ARCHITECTURE.md` / `ROADMAP.md` / `AGENTS.md`）与单元测试
- [ ] **主线程零阻塞**：未在 GPUI 渲染或事件主线程引入磁盘 I/O 或阻塞 COM/Shell 调用
- [ ] **代码体量合规**：单文件物理行数 ≤ 600 行，同目录手写源码 ≤ 10 个
- [ ] **供应链防投毒自检**：未新增未经讨论的第三方 crate，未修改 `Cargo.lock` 指向非 `crates.io` 源，未引入 `build.rs` 外部下载或可疑 `unsafe` / 隐形 Unicode 字符
- [ ] **Clean-Room & MITNC-1.0 合规**：全部代码为原创或来自兼容宽松协议，未拷贝任何 AGPL/GPL 项目源码
