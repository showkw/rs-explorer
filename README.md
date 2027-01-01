<div align="center">

# rs-explorer

**A faithful, ultra-fast, never-freezing Windows File Explorer rewritten from scratch in Rust with GPUI.**

[![License: MITNC-1.0](https://img.shields.io/badge/License-MITNC--1.0-blue.svg)](LICENSE)
[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)

**English** | [简体中文](docs/i18n/README.zh-CN.md) | [繁體中文](docs/i18n/README.zh-TW.md) | [日本語](docs/i18n/README.ja.md) | [한국어](docs/i18n/README.ko.md) | [Deutsch](docs/i18n/README.de.md) | [Русский](docs/i18n/README.ru.md)

</div>

---

## Why rs-explorer?

Stock Windows File Explorer is held back by decades of COM/Shell coupling and layered WinUI overhead: blank tabs when switching directories, sluggish context menus, stalled windows whenever an SMB share or USB drive slows down, and slow search. Many third-party replacements either ship heavy WebView/Electron runtimes or aggressively hijack the Windows taskbar and shell.

`rs-explorer` has one singular goal: **rebuild a faithful, zero-learning-curve, ultra-responsive, never-freezing, low-footprint Windows File Explorer in pure Rust + GPUI (Direct3D 11 / DirectWrite / DirectComposition).**

## Core Engineering Principles

- **Never Freeze (Zero UI-Thread Blocking)**: Directory enumeration, drive queries, live file watching, config persistence, skin scanning, and Windows COM/Shell calls all execute off the GPUI render thread. Per-tab generation tokens cancel stale loads instantaneously, and background workers wake the UI at 0% idle CPU via `crossbeam_channel::Select::ready`.
- **Extreme Speed & Low Memory**: Streams entries directly via Win32 `FindFirstFileExW` (`FindExInfoBasic` + `FIND_FIRST_EX_LARGE_FETCH`) with `uniform_list` UI virtualization so 100k+ item folders stay silky smooth.
- **Faithful Windows 11 23H2 UI + Replaceable Skins**: Ships with native `MicaAlt` DWM backdrop (screen-capture & remote-desktop friendly), `Segoe Fluent Icons`, real cached Win32 Shell file/drive icons, integrated tab strip, editable breadcrumb bar, drive capacity bars, and automatic Light/Dark mode. Drop custom JSON skins into `%APPDATA%\rs-explorer\themes\` to restyle on the fly (see [docs/THEMING.md](docs/THEMING.md)).
- **Everything-Style Dual-Engine Search**: Instant current-folder filtering plus deep search on `Enter`—uses a compact NTFS `$MFT` (`FSCTL_QUERY_USN_JOURNAL` + `FSCTL_ENUM_USN_DATA` + incremental `FSCTL_READ_USN_JOURNAL`) flat FRN index when volume-read permission is available, seamlessly falling back to zero-elevation streaming recursive search for standard users, exFAT USB drives, and network shares. Supports multi-term AND, `ext:pdf` / `*.rs`, and Chinese Pinyin initials.
- **Restrained & Crash-Safe**: Never hijacks the Windows taskbar or file associations. Config is written atomically (`.tmp` + `sync_all` + `.bak` recovery), and release builds preserve `panic = "unwind"` so a worker error never aborts the main window.

## Workspace Architecture

See [ARCHITECTURE.md](ARCHITECTURE.md) and [AGENTS.md](AGENTS.md) for strict dependency boundaries and engineering rules.

| Crate | Responsibility |
| :--- | :--- |
| `crates/rs-explorer-core` | Win32 streaming enumeration, per-tab generation loader, trailing-edge directory watcher, natural sort, Pinyin initials, atomic config, replaceable skins, NTFS `$MFT` + streaming dual search |
| `crates/rs-explorer-view` | Pure headless state machine (multi-tab, history, breadcrumbs, sorting/filtering, multi-select) with millisecond unit tests |
| `crates/rs-explorer-shell` | Dedicated COM STA thread for native `IContextMenu`, `CF_HDROP` clipboard Copy/Cut/Paste, Recycle Bin / delete, Properties dialog, terminal launch, and Win32 icon extraction |
| `crates/rs-explorer-app` | Thin GPUI D3D11 + DirectComposition native Windows desktop shell |
| `crates/rs-explorer-e2e` | Full automated end-to-end test suite covering all subsystems, real COM STA clipboard/delete/icons, and live `rs-explorer.exe` window/memory/`WM_CLOSE` verification |
| `tools/bench-probe` | Quantitative benchmark probe for real directory enumeration and 100k-entry sort/filter latency |

## Quick Start

### Prerequisites

- Windows 10 22H2 / Windows 11 (x64)
- Rust `1.100+` (MSVC toolchain) & Windows SDK

### Build, Test & Benchmark

See [docs/BUILD.md](docs/BUILD.md) for inner-loop build acceleration (`cargo t`, `quick` profile, `sccache`).

```powershell
# Run the desktop app (dev dependencies use opt-level=2 for smooth interaction)
cargo run -p rs-explorer-app

# Launch directly into a specific directory
cargo run -p rs-explorer-app -- C:\Windows

# Sub-2s headless unit tests (skips linking GPUI)
cargo t

# Full workspace checks & tests
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Run full automated E2E suite (real filesystem, COM STA Shell, skins, live GUI window)
cargo build --profile quick -p rs-explorer-app -p bench-probe
cargo e2e

# Run performance probe (real directory + 100k synthetic sort/filter)
cargo probe -- --dir C:\Windows\System32 --synthetic 100000

# Build optimized release binary
cargo build --release -p rs-explorer-app
```

## Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Ctrl+T` / `Ctrl+W` | New tab / Close active tab |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / Previous tab |
| `Alt+Left` / `Alt+Right` / `Alt+Up` / `Backspace` | Back / Forward / Up one level |
| `Ctrl+L` / `Alt+D` | Edit breadcrumb address bar (supports `%ENV%` expansion) |
| `Ctrl+F` | Focus live filter & deep search (`Enter` for recursive / `$MFT` search, `Esc` to exit) |
| `F5` / `Ctrl+R` | Refresh directory, sidebar, and skins |
| `Ctrl+Shift+N` / `F2` | New folder / Inline rename (auto-selects filename stem without extension) |
| `Enter` | Open folder or launch file with default system handler |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Native Windows clipboard Copy / Cut / Paste (`CF_HDROP`) |
| `Ctrl+A` | Select all visible items |
| `Delete` / `Shift+Delete` | Move to Recycle Bin / Permanent delete |
| `Alt+Enter` | Open native Windows Properties dialog |
| `Ctrl+H` / `Ctrl+Shift+T` | Toggle hidden items / Open Windows Terminal here |

## Roadmap & Contributing

- Check [ROADMAP.md](ROADMAP.md) for upcoming milestones (grid view & thumbnails, OLE drag-and-drop, `shellguard` out-of-process isolation, ARM64 builds).
- Read [AGENTS.md](AGENTS.md) and [CONTRIBUTING.md](CONTRIBUTING.md) before opening a PR. All contributions must follow our **Clean-Room** and **Docs = Code = Tests** policies.

## License

Licensed under the **MIT + NO CLAUDE License (MITNC-1.0)** — see [LICENSE](LICENSE) for full terms.
