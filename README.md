<div align="center">

<img src="assets/rs-explorer.png" width="112" height="112" alt="rs-explorer logo">

# rs-explorer

**A faithful, ultra-fast, never-freezing Windows File Explorer rewritten from scratch in Rust with GPUI.**

**English** · [简体中文](docs/i18n/README.zh-CN.md) · [繁體中文](docs/i18n/README.zh-TW.md) · [日本語](docs/i18n/README.ja.md) · [한국어](docs/i18n/README.ko.md) · [Deutsch](docs/i18n/README.de.md) · [Русский](docs/i18n/README.ru.md)

[![Release](https://img.shields.io/github/v/release/showkw/rs-explorer?include_prereleases&sort=semver&label=Release&color=2f80ed)](https://github.com/showkw/rs-explorer/releases)
[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20(x64%20%C2%B7%20ARM64)-0078D4)](#-system-requirements)
[![License](https://img.shields.io/badge/License-AGPL--3.0--or--later-A42E2B?logo=gnu&logoColor=white)](LICENSE)

[Performance](#-performance--smoothness) · [Features](#-features) · [Download](#-download) · [Shortcuts](#-keyboard-shortcuts) · [Docs](#-documentation) · [Contributing](#-contributing)

</div>

---

`rs-explorer` calls native Windows APIs directly via Microsoft's official [`windows-rs`](https://github.com/microsoft/windows-rs) and renders its interface with [GPUI](https://www.gpui.rs/) (Direct3D 11 / DirectWrite / DirectComposition). It has one singular goal: **deliver a 1:1 faithful Windows 11 File Explorer experience that starts fast, scrolls at full display refresh rate, uses minimal memory, preserves every native Windows preference and trace read-only, and never freezes.**

## ⚡ Performance & Smoothness

Measured with the reproducible [`bench-probe`](tools/bench-probe) release binary (`opt-level = 3`, `lto = "thin"`) and our automated GUI E2E suite on Windows 11 (x64):

| Metric | rs-explorer | Stock Windows File Explorer |
| --- | --- | --- |
| Real `C:\Windows\System32` streaming load (4,730 entries) | **11.55 ms** (median of 3 runs, 10 batches) | Progressive UI stall & delayed column population |
| 10,000-entry natural sort / Chinese Pinyin filter | **13.0 ms** / **3.1 ms** | Noticeable pause; no native Pinyin initials jump |
| 100,000-entry natural sort / Chinese Pinyin filter | **200.4 ms** / **36.0 ms** | Multi-second freeze or unresponsive list |
| UI main-thread blocking (I/O, COM, icons, slow SMB/USB) | **0 ms** (strictly off-UI-thread + generation cancel) | Coupled STA shell calls can stall the entire window |
| Idle CPU usage | **0%** (`crossbeam_channel::Select::ready` event-driven) | Background shell & WinUI overhead |
| Live desktop RAM footprint (E2E working set) | **~62.6 MB** (pure native D3D11, zero Electron/WebView) | Multi-process `explorer.exe` + WinUI/XAML islands |
| Instant search | Dual engine: NTFS `$MFT` flat FRN index + zero-elevation streaming fallback | Slow Windows Search indexer or sluggish recursive crawl |

Reproduce these numbers on your own machine anytime:

```powershell
cargo run --release -p bench-probe -- --dir C:\Windows\System32 --synthetic 100000
```

## ✨ Features

<table>
<tr>
<td width="50%" valign="top"><b>Never Freeze Architecture</b><br>Directory enumeration (<code>FindFirstFileExW</code> with <code>FIND_FIRST_EX_LARGE_FETCH</code>), directory watching (<code>ReadDirectoryChangesW</code>), drive stats, icon extraction, text preview, config writes, and Windows COM/Shell calls all execute off the GPUI render thread. Per-tab atomic generation tokens cancel stale loads instantaneously.</td>
<td width="50%" valign="top"><b>1:1 Windows 11 Fidelity &amp; Native Trace Preservation</b><br>Reads your existing Windows Explorer settings (<code>Hidden</code>, <code>ShowSuperHidden</code>, <code>HideFileExt</code>, <code>UseCompactMode</code>, <code>LaunchTo</code>), Quick Access pinned &amp; frequent folders, Recent files, localized <code>desktop.ini</code> names, OneDrive, and WSL Linux distributions read-only — without altering or wiping native Windows data.</td>
</tr>
<tr>
<td width="50%" valign="top"><b>Custom Dual-Layer Win11 Fluent Context Menu</b><br>0ms Layer-1 Fluent menu with quick icon bar, Open / Open With / Run as Admin / Pin to Quick Access / Compress to ZIP / Extract All / Copy Path / Properties, plus promoted Windows &amp; third-party app extensions. "Show more options" renders full Win32 <code>IContextMenu</code> trees, real icons, and cascading submenus cleanly inside GPUI.</td>
<td width="50%" valign="top"><b>Everything-Class Dual-Engine Search</b><br>Zero-latency live filtering in regular folders, Home, and This PC; press <kbd>Enter</kbd> for deep search via compact NTFS <code>$MFT</code> (<code>FSCTL_ENUM_USN_DATA</code> + incremental <code>FSCTL_READ_USN_JOURNAL</code>) or zero-elevation streaming recursion. Supports multi-term AND, <code>ext:</code>, <code>kind:</code>, <code>size:&gt;10MB</code>, wildcards, and Chinese Pinyin initials.</td>
</tr>
<tr>
<td width="50%" valign="top"><b>Full Navigation, Multi-View &amp; Side Panes</b><br>Multi-tab strip with tab context menu, editable breadcrumbs with <code>%ENV%</code> expansion &amp; direct command launch (<code>cmd</code> / <code>wt</code> / <code>pwsh</code>), expandable sidebar tree (Home / Gallery / OneDrive / Quick Access / This PC / Network / Linux WSL), all 8 Windows view modes, item checkboxes, draggable column widths, Preview Pane (<kbd>Alt+P</kbd>), and Details Pane (<kbd>Alt+Shift+P</kbd>).</td>
<td width="50%" valign="top"><b>Replaceable Skins &amp; 7-Language External JSON i18n</b><br>Ships with native Windows 11 <code>MicaAlt</code> DWM backdrop (screen-capture &amp; RDP friendly) and automatic Light/Dark theme sync. Drop custom JSON skins into <code>%APPDATA%\rs-explorer\themes\</code> to restyle live. UI text automatically follows Windows OS display language via 7 external JSON dictionaries (<code>en-US</code>, <code>zh-CN</code>, <code>zh-TW</code>, <code>ja-JP</code>, <code>ko-KR</code>, <code>de-DE</code>, <code>ru-RU</code>).</td>
</tr>
<tr>
<td width="50%" valign="top"><b>Complete Native File Workflows</b><br>Native <code>CF_HDROP</code> system clipboard Copy/Cut/Paste, real Recycle Bin &amp; permanent delete, 5-item New menu (Folder, Shortcut, BMP, Text, ZIP) with automatic inline rename on creation, smart <kbd>F2</kbd> stem selection + <kbd>Tab</kbd>/<kbd>Shift+Tab</kbd> continuous rename, and local Undo/Redo (<kbd>Ctrl+Z</kbd>/<kbd>Ctrl+Y</kbd>).</td>
<td width="50%" valign="top"><b>Crash-Safe, Restrained &amp; Privacy-First</b><br>Never hijacks the Windows taskbar or file associations. Config saves atomically (<code>.tmp</code> + <code>sync_all</code> + <code>.bak</code> recovery), Release retains <code>panic = "unwind"</code> so worker errors never crash the window, and zero telemetry is ever collected (<a href="PRIVACY.md">Privacy Policy</a>).</td>
</tr>
</table>

## 📦 Download

Download official portable Windows archives (`x64` & `ARM64`) and `SHA256SUMS.txt` from [GitHub Releases](https://github.com/showkw/rs-explorer/releases).

- Official verification & Authenticode roadmap: [Code Signing Policy](docs/CODE_SIGNING.md)
- Update channels, integrity rules & config safety: [Updates Guide](docs/guide/settings/updates.md)

## 🔒 Privacy Policy

`rs-explorer` processes all directory browsing, search indexing, previews, and settings strictly on your local machine. It contains **no telemetry, no advertising trackers, and no automatic crash reporting**. See [PRIVACY.md](PRIVACY.md) for full details.

## 💻 System Requirements

- **OS**: Windows 10 22H2 (build 19045) or Windows 11 (`x64` & `ARM64`)
- **Graphics**: DirectX 11 capable GPU / driver (Direct3D 11 + DirectComposition)

## 🔑 Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| <kbd>Ctrl</kbd>+<kbd>T</kbd> / <kbd>Ctrl</kbd>+<kbd>W</kbd> | New tab / Close active tab |
| <kbd>Ctrl</kbd>+<kbd>Tab</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Tab</kbd> | Next / Previous tab |
| <kbd>Alt</kbd>+<kbd>Left</kbd> / <kbd>Alt</kbd>+<kbd>Right</kbd> / <kbd>Alt</kbd>+<kbd>Up</kbd> / <kbd>Backspace</kbd> | Back / Forward / Up one level |
| <kbd>Ctrl</kbd>+<kbd>L</kbd> / <kbd>Alt</kbd>+<kbd>D</kbd> | Edit address bar (supports `%ENV%` expansion & `cmd`/`wt`/`pwsh`) |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> | Focus live filter & deep search (`Enter` for `$MFT`/recursive search, `Esc` to exit) |
| <kbd>F5</kbd> / <kbd>Ctrl</kbd>+<kbd>R</kbd> | Refresh active view, sidebar, and skins |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>N</kbd> / <kbd>F2</kbd> | New folder (auto inline rename) / Inline rename (`Tab`/`Shift+Tab` continuous rename) |
| <kbd>Enter</kbd> | Open folder or launch file with default system handler |
| <kbd>Ctrl</kbd>+<kbd>C</kbd> / <kbd>Ctrl</kbd>+<kbd>X</kbd> / <kbd>Ctrl</kbd>+<kbd>V</kbd> | Native Windows clipboard Copy / Cut / Paste (`CF_HDROP`) |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> / <kbd>Ctrl</kbd>+<kbd>Y</kbd> | Undo / Redo file operation |
| <kbd>Ctrl</kbd>+<kbd>A</kbd> | Select all visible items |
| <kbd>Delete</kbd> / <kbd>Shift</kbd>+<kbd>Delete</kbd> | Move to Recycle Bin / Permanent delete |
| <kbd>Alt</kbd>+<kbd>Enter</kbd> | Open native Windows Properties dialog |
| <kbd>Alt</kbd>+<kbd>P</kbd> / <kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> | Toggle Preview Pane / Toggle Details Pane |
| <kbd>Ctrl</kbd>+<kbd>H</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> | Toggle hidden items / Open Windows Terminal here |

## 📚 Documentation

| Document | Overview |
| --- | --- |
| [ARCHITECTURE.md](ARCHITECTURE.md) | Multi-crate workspace layering, Never-Freeze mechanisms & rendering pipeline |
| [ROADMAP.md](ROADMAP.md) | Item-by-item Windows 11 native File Explorer parity checklist |
| [AGENTS.md](AGENTS.md) | Engineering iron laws, verification matrix & AI/human contributor rules |
| [docs/BUILD.md](docs/BUILD.md) | Fast inner-loop compilation (`cargo t`, `quick` profile, `sccache`) |
| [docs/THEMING.md](docs/THEMING.md) | Replaceable JSON skin schema and live hot-reload guide |
| [docs/guide/settings/updates.md](docs/guide/settings/updates.md) | Release channels, download routes, verification & config backup |
| [docs/CODE_SIGNING.md](docs/CODE_SIGNING.md) | Reproducible CI builds, team roles & SignPath Foundation signing policy |
| [PRIVACY.md](PRIVACY.md) | Local-only data processing & zero-telemetry guarantee |
| [CHANGELOG.md](CHANGELOG.md) | Detailed history of changes |

## 🔧 Build from Source

### Prerequisites

- Windows 10 22H2 / Windows 11 (`x64` or `ARM64`)
- Rust `1.100+` (MSVC toolchain, pinned in [`.rust-version`](.rust-version)) & Windows SDK (`rc.exe` embeds the native app icon)

```powershell
# Run desktop app (dependencies use opt-level=2 for smooth interaction)
cargo run -p rs-explorer-app

# Sub-2s headless unit tests (core / view / shell, no GPUI link)
cargo t

# Full workspace formatting, zero-warning Clippy & unit tests
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --exclude rs-explorer-e2e

# Validate external 7-language JSON dictionaries & third-party notices
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-locales.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/notices.ps1 -Check

# Run full automated E2E suite (real filesystem, COM STA Shell, live GUI window)
cargo build --profile quick -p rs-explorer-app -p bench-probe
cargo e2e

# Run quantitative performance probe
cargo run --release -p bench-probe -- --dir C:\Windows\System32 --synthetic 100000

# Build optimized release binary
cargo build --release -p rs-explorer-app
```

## 🤝 Contributing

Community Issues, Discussions, and Pull Requests are warmly welcomed! Please read [CONTRIBUTING.md](CONTRIBUTING.md) and [AGENTS.md](AGENTS.md) before opening a PR. Security vulnerabilities should be reported privately via [SECURITY.md](SECURITY.md).

## 🙏 Acknowledgements

`rs-explorer` is built on top of outstanding open-source software:

| Project | Purpose |
| --- | --- |
| [GPUI](https://www.gpui.rs/) | GPU-accelerated native desktop UI framework (D3D11 / DirectWrite) |
| [windows-rs](https://github.com/microsoft/windows-rs) | Official Microsoft Rust bindings for Win32 & COM APIs |
| [notify](https://github.com/notify-rs/notify) | Native `ReadDirectoryChangesW` directory watching |
| [serde](https://serde.rs/) / [serde_json](https://github.com/serde-rs/json) | Zero-boilerplate config, skin & external locale JSON parsing |
| [crossbeam-channel](https://github.com/crossbeam-rs/crossbeam) | Zero-polling `Select::ready` event-driven worker wakeups |
| [pinyin](https://github.com/mozillazg/rust-pinyin) | Fast Chinese Pinyin initial extraction for instant jump & search |

Full third-party component attributions and deduplicated license texts are documented in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).

## ⭐ Star History

If `rs-explorer` makes your Windows file management faster and smoother, consider giving it a Star on GitHub!

<a href="https://www.star-history.com/#showkw/rs-explorer&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=showkw/rs-explorer&type=Date&theme=dark">
    <img src="https://api.star-history.com/svg?repos=showkw/rs-explorer&type=Date" alt="Star History Chart">
  </picture>
</a>

## 📄 License

`rs-explorer` is free software licensed under the [GNU Affero General Public License](LICENSE) version 3 or any later version (`AGPL-3.0-or-later`).

<div align="center">
<br>
<sub>rs-explorer · Faithful High-Performance Windows File Explorer · AGPL-3.0-or-later</sub>
</div>
