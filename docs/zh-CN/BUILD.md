# 构建加速与日常开发指南

[English](../BUILD.md) · **简体中文**

`rs-explorer` 从架构层面针对日常迭代做了编译优化，让核心逻辑改动在几秒内即可完成编译与测试。

## 1. 架构优先提速：零 GPUI 核心内循环

全部业务逻辑——Win32 流式目录枚举、自然排序、中文拼音匹配、NTFS `$MFT` 与 3-Gram 索引、多标签状态机、面包屑解析、原子配置、皮肤加载以及 Windows Shell 操作——均沉淀在三个无 UI Crate（`rs-explorer-core`、`rs-explorer-view`、`rs-explorer-shell`）中。

使用内置别名跳过 GPUI 链接，秒级运行全部核心单元测试：

```powershell
cargo t
```

## 2. Profile 选择矩阵

| Profile | 命令 | 适用场景 |
| :--- | :--- | :--- |
| `dev` | `cargo run -p rs-explorer-app` | 交互式 UI 开发。依赖与 `core`/`view` 开启 `opt-level = 2` 与 `line-tables-only` 调试信息（避免 300MB+ PDB 链接瓶颈，同时保持满帧滚动）。 |
| `test` | `cargo t` / `cargo test --workspace` | `core` 与 `view` 以 `opt-level = 0` 编译，获得最快增量重编译速度。 |
| `quick` | `cargo quick-app` | 接近 Release 的运行速度且跳过 LTO（`codegen-units = 16`，保留增量），适合本地快速验证。 |
| `release` | `cargo build --release -p rs-explorer-app` | 正式分发与量化基准测试（`opt-level = 3`、thin LTO、`panic = "unwind"`）。 |

## 3. 可选本机加速工具（`sccache` 与 `lld-link`）

若本机已安装 [`sccache`](https://github.com/mozilla/sccache) 或 LLVM `lld-link`，可通过环境变量启用而无需修改仓库内受跟踪配置：

```powershell
# 在多分支与多 worktree 间复用编译缓存
$env:RUSTC_WRAPPER = "sccache"

# 可选：在 Windows MSVC 上使用 LLVM lld-link
$env:RUSTFLAGS = "-C link-arg=-fuse-ld=lld"
```

## 4. 全量 E2E 验证与性能探针

```powershell
# 构建本地优化二进制并运行全量真实 E2E 验证套件
cargo build --profile quick -p rs-explorer-app -p bench-probe
cargo e2e

# 运行量化性能探针
cargo probe -- --dir C:\Windows\System32 --synthetic 100000
```
