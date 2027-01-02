# Build Speed & Inner-Loop Guide

**English** · [简体中文](zh-CN/BUILD.md)

`rs-explorer` is engineered so daily development compiles in seconds rather than minutes.

## 1. Architecture-First Speed: Zero-GPUI Core Inner Loop

All business logic—Win32 directory enumeration, natural sorting, Pinyin matching, NTFS `$MFT` indexing, multi-tab state machine, breadcrumb parsing, atomic config, skin loading, and Windows Shell operations—lives in three headless crates (`rs-explorer-core`, `rs-explorer-view`, `rs-explorer-shell`).

Use the built-in alias to compile and run the entire unit test suite **without linking GPUI**:

```powershell
cargo t
```

## 2. Profile Matrix

| Profile | Command | When to Use |
| :--- | :--- | :--- |
| `dev` | `cargo run -p rs-explorer-app` | Interactive UI work. Dependencies and `core`/`view` use `opt-level = 2` with `line-tables-only` debuginfo (avoids 300MB+ PDB link bottlenecks while keeping 120fps scrolling). |
| `test` | `cargo t` / `cargo test --workspace` | `core` & `view` compile at `opt-level = 0` for fastest incremental rebuilds. |
| `quick` | `cargo quick-app` | Release-like runtime speed without LTO (`codegen-units = 16`, incremental enabled) for quick local verification. |
| `release` | `cargo build --release -p rs-explorer-app` | Official distribution & benchmark measurements (`opt-level = 3`, thin LTO, `panic = "unwind"`). |

## 3. Optional Local Accelerators (`sccache` & `lld-link`)

If you install [`sccache`](https://github.com/mozilla/sccache) or LLVM's `lld-link` locally, enable them via environment variables without modifying tracked files:

```powershell
# Cache compiled crates across branches and worktrees
$env:RUSTC_WRAPPER = "sccache"

# Optional: use LLVM lld-link on Windows MSVC if installed
$env:RUSTFLAGS = "-C link-arg=-fuse-ld=lld"
```

## 4. Full E2E Suite & Performance Probe

```powershell
# Build optimized local binaries and run the complete real E2E test suite
cargo build --profile quick -p rs-explorer-app -p bench-probe
cargo e2e

# Quantitative benchmark probe
cargo probe -- --dir C:\Windows\System32 --synthetic 100000
```
