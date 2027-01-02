<div align="center">

<img src="assets/rs-explorer.png" width="112" height="112" alt="rs-explorer logo">

# rs-explorer

**A 1:1 native, ultra-fast, never-freezing Windows 11 File Explorer rewritten from scratch in pure Rust + GPUI.**

**English** · [简体中文](docs/i18n/README.zh-CN.md) · [繁體中文](docs/i18n/README.zh-TW.md) · [日本語](docs/i18n/README.ja.md) · [한국어](docs/i18n/README.ko.md) · [Deutsch](docs/i18n/README.de.md) · [Русский](docs/i18n/README.ru.md)

[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20(x64%20%C2%B7%20ARM64)-0078D4)](#-system-requirements)
[![License](https://img.shields.io/badge/License-AGPL--3.0--or--later-A42E2B?logo=gnu&logoColor=white)](LICENSE)
[![Follow @ishowkw](https://img.shields.io/badge/Build%20in%20Public-%40ishowkw-000000?logo=x&logoColor=white)](https://x.com/ishowkw)

[Performance](#-performance--smoothness) · [Features](#-features) · [Download](#-download) · [Shortcuts](#-keyboard-shortcuts) · [Docs](#-documentation) · [Contributing](#-contributing)

<br><br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero-dark.png">
  <img src="docs/images/hero-light.png" width="820" alt="rs-explorer live Windows 11 interface with native Fluent layout, high-DPI icons, and Preview Pane">
</picture>

</div>

---

`rs-explorer` calls native Windows APIs directly through Microsoft's official [`windows-rs`](https://github.com/microsoft/windows-rs) and renders with [GPUI](https://www.gpui.rs/) (Direct3D 11 / DirectWrite / DirectComposition).

**Why `rs-explorer`?**
- **Zero learning curve, zero system disruption**: Inherits your existing Windows Explorer preferences, Quick Access, Libraries, Favorites, Recent files, OneDrive sync badges, ShellBags, and WSL distros strictly read-only.
- **Bare-metal speed without WinUI/WebView bloat**: `9.80 ms` `System32` load, `0.35 ms` built-in 3-Gram search (zero UAC, no Everything required), `~65 MB` RAM, `0 ms` UI-thread freeze, and `0px` right-click menu jump.
- **100% Free Software (`AGPL-3.0-or-later`) & Zero Telemetry**: Fully open source, strictly local execution, and backed by 4-layer automated security verification (Kani, Miri, LibAFL, Semgrep, CodeQL & Red-Team gates).

## ⚡ Performance & Smoothness

<div align="center">
  <img src="docs/assets/benchmark-card.jpg" width="820" alt="rs-explorer Windows 11 Benchmarks">
</div>

Measured with the reproducible [`bench-probe`](tools/bench-probe) release binary (`opt-level = 3`, `lto = "thin"`) and our automated GUI E2E suite on Windows 11 (x64):

| Metric | rs-explorer | Stock Windows File Explorer |
| --- | --- | --- |
| Real `C:\Windows\System32` streaming load (4,726 entries) | **9.80 ms** (median of 3 runs, 10 batches) | Progressive UI stall & delayed column population |
| 10,000-entry natural sort / Chinese Pinyin filter | **11.57 ms** / **1.02 ms** | Noticeable pause; no native Pinyin initials jump |
| 100,000-entry natural sort / Chinese Pinyin filter | **156.8 ms** / **19.5 ms** (SIMD fast path) | Multi-second freeze or unresponsive list |
| UI main-thread blocking (I/O, COM, icons, slow SMB/USB) | **0 ms** (strictly off-UI-thread + generation cancel) | Coupled STA shell calls can stall the entire window |
| Idle CPU usage | **0%** (`crossbeam_channel::Select::ready` event-driven) | Background shell & WinUI overhead |
| Live desktop RAM footprint (working set) | **~62–73 MB** (pure native D3D11, zero Electron/WebView) | Multi-process `explorer.exe` + WinUI/XAML islands |
| Instant full-drive search (`C:\`, zero UAC, no Everything installed) | Cold first-hit **4.00 ms**; 3-Gram `InstantIndex` warm query **0.35 ms** (250k items, **10.99 MB** disk snapshot) | Slow Windows Search indexer or sluggish crawl |
| Everything compound / Flow fuzzy query (250k items) | `ext:rs !node_modules` **49.37 ms** / `wprof` **45.56 ms** | No compound exclusion, range, or fuzzy acronym rank |

Reproduce these numbers on your own machine anytime:

```powershell
cargo run --release -p bench-probe -- --dir C:\Windows\System32 --synthetic 100000
cargo run --release -p bench-probe -- --search C:\ .codex
```

## ✨ Features

<table>
<tr>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/demos/stream-scroll.gif"><img src="docs/images/demos/stream-scroll-light.gif" width="380" alt="9.8ms System32 load and zero-freeze streaming scroll"></picture><br><b>⚡ Never Freeze (9.80 ms System32)</b><br>Directory listing, thumbnails, previews, and Shell extensions all run off the UI thread with generation-tagged instant cancel — 4,726 entries stream smoothly with 0ms UI stall.</td>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/demos/search-studio.gif"><img src="docs/images/demos/search-studio-light.gif" width="380" alt="0.35ms 4-tier search and Search Studio panel"></picture><br><b>🔍 0.35 ms Full-Drive Search Studio</b><br>Zero UAC, no Everything required — built-in 3-Gram index hits in 0.35 ms with Everything syntax, Flow fuzzy acronyms, Pinyin initials, and one-click beginner Search Tips.</td>
</tr>
<tr>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/demos/quicklook.gif"><img src="docs/images/demos/quicklook-light.gif" width="380" alt="Spacebar Quick Look for Markdown, code, and images"></picture><br><b>👁️ Space Quick Look &amp; Rich Previews</b><br>Press <kbd>Space</kbd> for instant Markdown tables, 20+ language syntax highlighting, live sandboxed grid thumbnails, EXIF/media metadata, and <kbd>↑</kbd>/<kbd>↓</kbd> cycling.</td>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/demos/archive-browse.gif"><img src="docs/images/demos/archive-browse-light.gif" width="380" alt="Zero-extraction archive browsing"></picture><br><b>📦 Zero-Extract Multi-Format Archives</b><br>Double-click to browse <code>.zip</code> / <code>.tar</code> / <code>.7z</code> / <code>.rar</code> like native folders with Zip-Slip defense, safe single-file launch, and contextual top-bar <b>Extract all</b>.</td>
</tr>
<tr>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/demos/context-menu.gif"><img src="docs/images/demos/context-menu-light.gif" width="380" alt="Zero-shift dual-layer Fluent context menu and 8 view modes"></picture><br><b>🖱️ Zero-Shift Fluent Menu &amp; 8 Native Views</b><br>0ms Layer-1 context menu with anchor-locked 0px zero-jump extensions (BitLocker, 7-Zip, Git, VS, Zed), Group By, column-major List, rubber-band marquee select, and live 128px icons/thumbnails.</td>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/demos/undo-transfer.gif"><img src="docs/images/demos/undo-transfer-light.gif" width="380" alt="Real Recycle Bin Ctrl+Z undo and auto inline rename"></picture><br><b>♻️ Real Recycle Bin <code>Ctrl+Z</code> &amp; Async Transfers</b><br>Atomically restores deleted files from the Windows Recycle Bin, auto-renames on create, and copies/moves off-thread with pause/resume, conflict resolution, and live MB/s graph.</td>
</tr>
<tr>
<td colspan="2" align="center" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/demos/settings-themes.gif"><img src="docs/images/demos/settings-themes-light.gif" width="780" alt="Dual-pane Settings, live skin switching, and 7-language no-restart switching"></picture><br><b>🎨 Dual-Pane Settings, Replaceable Skins &amp; Live 7-Language Switching</b><br>One-click titlebar Light/Dark &amp; JSON skin switcher with automatic High-Contrast adaptation; Argus-style Settings tab switches 7 languages (397 external JSON keys) live with zero restart.</td>
</tr>
</table>

<table>
<tr>
<td width="50%" valign="top"><b>🪟 1:1 Native Windows 11 Read-Only Inheritance</b><br>Reads your existing Explorer preferences, Quick Access, Libraries, Favorites, OneDrive sync badges, ShellBags, and WSL distros strictly read-only without ever overwriting native Windows data.</td>
<td width="50%" valign="top"><b>🚀 Single-Process Multi-Window, Tray &amp; Auto-Start</b><br>Opens independent OS windows in &lt; 15 ms sharing RAM search indexes, minimizes to a native Win32 System Tray icon to free VRAM, and supports zero-UAC per-user login auto-start (<code>--background</code>).</td>
</tr>
<tr>
<td width="50%" valign="top"><b>🧲 Full Native COM OLE &amp; Cross-Window Drag-and-Drop</b><br>6px-threshold multi-select drag-out across Details/List/Icon views targeting subfolders, sidebar Quick Access/Drives/Tree, breadcrumbs, open tabs, sibling windows, and external apps with cyclic self-drop defense.</td>
<td width="50%" valign="top"><b>🛡️ Crash-Safe <code>--shellguard</code> Sandbox &amp; Zero Telemetry</b><br>~65 MB memory footprint, Job-Object-bound thumbnail sandbox isolating buggy codecs, atomic crash-safe config writes, 4-layer CI security gates (Kani/Miri/LibAFL/SAST), and 100% local execution (<a href="PRIVACY.md">Privacy Policy</a>).</td>
</tr>
</table>

> For full technical details on the 4-tier search engine, async transfer engine, archive hardening, and 4-layer security defense, see [ARCHITECTURE.md](ARCHITECTURE.md) ([简体中文](docs/zh-CN/ARCHITECTURE.md)) and [ROADMAP.md](ROADMAP.md) ([简体中文](docs/zh-CN/ROADMAP.md)).

## 📦 Download

Download official Windows builds (`x64` & `ARM64`) and `SHA256SUMS.txt` from [GitHub Releases](https://github.com/showkw/rs-explorer/releases):

| Package Format | File Pattern | Best For |
| --- | --- | --- |
| **Windows Installer (`.msi`)** | `rs-explorer-vX.Y.Z-{x64,arm64}.msi` | Native WiX v5 per-user MSI install, clean upgrades & enterprise deployment |
| **Setup Wizard (`-setup.exe`)** | `rs-explorer-vX.Y.Z-{x64,arm64}-setup.exe` | Classic guided Inno Setup installer with Start Menu & optional Desktop shortcut |
| **Standalone Portable (`.exe`)** | `rs-explorer-vX.Y.Z-{x64,arm64}-portable.exe` | Zero-install single binary — drop anywhere and run immediately |
| **Portable Archive (`.zip`)** | `rs-explorer-vX.Y.Z-{x64,arm64}-portable.zip` | Complete portable folder with `bench-probe.exe`, docs & license notices |

- **Built-In SHA-256 Remote OTA Updater**: Automatically detects your install mode (`.msi`, `-setup.exe`, or portable), verifies every download against `SHA256SUMS.txt` in pure Rust, and upgrades cleanly with one click (configurable in `Settings -> General`).
- Official build provenance & Authenticode signing roadmap: [Code Signing Policy](docs/CODE_SIGNING.md) ([简体中文](docs/zh-CN/CODE_SIGNING.md))
- SemVer policy, OTA verification & config safety: [Updates Guide](docs/guide/settings/updates.md) ([简体中文](docs/zh-CN/guide/settings/updates.md))

## 🔒 Privacy Policy

`rs-explorer` performs all directory browsing, search indexing, previews, and settings strictly on your local machine. It contains **no telemetry, no advertising trackers, and no automatic crash reporting**. See [PRIVACY.md](PRIVACY.md) ([简体中文](docs/zh-CN/PRIVACY.md)).

## 💻 System Requirements

- **OS**: Windows 10 22H2 (build 19045) or Windows 11 (`x64` & `ARM64`)
- **Graphics**: DirectX 11 capable GPU / driver (Direct3D 11 + DirectComposition)

## 🔑 Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| <kbd>Ctrl</kbd>+<kbd>T</kbd> / <kbd>Ctrl</kbd>+<kbd>W</kbd> / <kbd>Ctrl</kbd>+<kbd>N</kbd> | New tab / Close tab (`Ctrl+F4`) / Open new independent window |
| <kbd>Ctrl</kbd>+<kbd>Tab</kbd> / <kbd>Ctrl</kbd>+<kbd>1..9</kbd> / <kbd>F11</kbd> | Cycle tabs / Jump to tab 1–8 or last / Toggle fullscreen |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>1..8</kbd> | Switch all 8 views (also `Ctrl+Alt+1..8`); `Ctrl+=` / `Ctrl+Numpad+` auto-fit columns |
| <kbd>↑↓←→</kbd> / <kbd>Ctrl</kbd>+<kbd>Space</kbd> / <kbd>Home</kbd>/<kbd>End</kbd>/<kbd>PgUp</kbd>/<kbd>PgDn</kbd> | 2D navigation, `Shift` range select, `Ctrl+Arrows`+`Ctrl+Space` disconnected select & Group-By jumps |
| <kbd>Alt</kbd>+<kbd>Left</kbd> / <kbd>Alt</kbd>+<kbd>Right</kbd> / <kbd>Alt</kbd>+<kbd>Up</kbd> / <kbd>Backspace</kbd> | Back / Forward / Up one level |
| <kbd>Ctrl</kbd>+<kbd>L</kbd> / <kbd>Alt</kbd>+<kbd>D</kbd> / <kbd>F4</kbd> / <kbd>F6</kbd> | Edit address bar / Cycle pane focus (`Ctrl+Shift+E` expands sidebar tree) |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> / <kbd>F3</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd> / <kbd>Ctrl</kbd>+<kbd>K</kbd> | Focus search / Toggle Everything + Flow Search Studio (`Esc` to exit) |
| <kbd>Ctrl</kbd>+<kbd>Enter</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Enter</kbd> | Open result's containing folder / Run selected executable as Administrator |
| <kbd>F5</kbd> / <kbd>Ctrl</kbd>+<kbd>R</kbd> | Refresh active folder, sidebar, and skins |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>N</kbd> / <kbd>F2</kbd> | New folder (auto inline rename) / Inline rename (`Tab`/`Shift+Tab` continuous rename) |
| <kbd>Enter</kbd> / <kbd>Shift</kbd>+<kbd>F10</kbd> | Open item / Open Fluent context menu via keyboard (or Menu key) |
| <kbd>Ctrl</kbd>+<kbd>C</kbd> / <kbd>Ctrl</kbd>+<kbd>X</kbd> / <kbd>Ctrl</kbd>+<kbd>V</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd> | System clipboard Copy / Cut / Paste (`CF_HDROP`) / Copy file paths |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> / <kbd>Ctrl</kbd>+<kbd>Y</kbd> | Identity-verified Undo / Redo (Rename, Create, Copy, Move & real Recycle Bin restore) |
| <kbd>Ctrl</kbd>+<kbd>A</kbd> | Select all visible items |
| <kbd>Delete</kbd> / <kbd>Ctrl</kbd>+<kbd>D</kbd> / <kbd>Shift</kbd>+<kbd>Delete</kbd> | Move to Recycle Bin / Permanent delete |
| <kbd>Alt</kbd>+<kbd>Enter</kbd> / <kbd>Alt</kbd>+Double-click | Open native Windows Properties dialog |
| <kbd>Alt</kbd>+<kbd>P</kbd> / <kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> / <kbd>Space</kbd> | Toggle Preview Pane / Details Pane / Centered Quick Look (`Up`/`Down` to cycle) |
| <kbd>Ctrl</kbd>+<kbd>H</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> | Toggle hidden files / Open Windows Terminal here |
| <kbd>Ctrl</kbd>+<kbd>,</kbd> / <kbd>Ctrl</kbd>+Wheel | Open Settings tab / Smooth icon-view zoom |

## 📚 Documentation

Every core document is maintained in both **English (primary)** and **Simplified Chinese (`docs/zh-CN/`)**:

| English (Primary) | 简体中文 | Overview |
| --- | --- | --- |
| [ARCHITECTURE.md](ARCHITECTURE.md) | [中文版](docs/zh-CN/ARCHITECTURE.md) | Multi-crate workspace layering, Never-Freeze pillars & 4-layer security |
| [ROADMAP.md](ROADMAP.md) | [中文版](docs/zh-CN/ROADMAP.md) | Item-by-item Windows 11 native File Explorer parity checklist |
| [CHANGELOG.md](CHANGELOG.md) | [中文版](docs/zh-CN/CHANGELOG.md) | Complete history of notable changes |
| [AGENTS.md](AGENTS.md) | [中文版](docs/zh-CN/AGENTS.md) | Engineering iron laws, verification matrix & AI/human contributor contract |
| [.github/AGENTS.md](.github/AGENTS.md) | [中文版](docs/zh-CN/GITHUB_AGENTS.md) | CI/CD workflows, SHA pinning, release & signing governance |
| [docs/BUILD.md](docs/BUILD.md) | [中文版](docs/zh-CN/BUILD.md) | Fast inner-loop compilation (`cargo t`, `quick` profile, `sccache`) |
| [docs/THEMING.md](docs/THEMING.md) | [中文版](docs/zh-CN/THEMING.md) | Replaceable JSON skin schema and live hot-reload guide |
| [docs/guide/settings/updates.md](docs/guide/settings/updates.md) | [中文版](docs/zh-CN/guide/settings/updates.md) | Release channels, integrity verification & config safety |
| [docs/CODE_SIGNING.md](docs/CODE_SIGNING.md) | [中文版](docs/zh-CN/CODE_SIGNING.md) | Reproducible CI builds, team roles & SignPath Foundation signing policy |
| [PRIVACY.md](PRIVACY.md) | [中文版](docs/zh-CN/PRIVACY.md) | Local-only data processing & zero-telemetry guarantee |
| [SECURITY.md](SECURITY.md) | [中文版](docs/zh-CN/SECURITY.md) | Supply-chain defenses & private vulnerability disclosure |
| [CONTRIBUTING.md](CONTRIBUTING.md) | [中文版](docs/zh-CN/CONTRIBUTING.md) | Pull Request guide, local checks & AGPL compliance |
| [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) | [中文版](docs/zh-CN/CODE_OF_CONDUCT.md) | Community standards |
| [scripts/procmon/README.md](scripts/procmon/README.md) | [中文版](docs/zh-CN/PROCMON.md) | Sysinternals Procmon red-team DLL & registry trace audit guide |

## 🔧 Build from Source

### Prerequisites

- Windows 10 22H2 / Windows 11 (`x64` or `ARM64`)
- Rust `1.100+` MSVC toolchain (pinned in [`.rust-version`](.rust-version)) & Windows SDK (`rc.exe` for native icons & 7-language `VERSIONINFO`)

```powershell
# Interactive development build (dependencies run at opt-level=2 for smooth scrolling)
cargo run -p rs-explorer-app

# Fast headless unit tests (skips GPUI linking)
cargo t

# Full formatting, zero-warning Clippy & workspace unit tests
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --exclude rs-explorer-e2e

# Verify 7-language JSON parity & third-party license notices
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-locales.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/notices.ps1 -Check

# Run full automated desktop & security E2E verification suite
cargo build --profile quick -p rs-explorer-app -p bench-probe
cargo e2e

# Run reproducible performance benchmarks
cargo run --release -p bench-probe -- --dir C:\Windows\System32 --synthetic 100000

# Build release binary
cargo build --release -p rs-explorer-app
```

## 🤝 Contributing

Community Issues, [GitHub Discussions](https://github.com/showkw/rs-explorer/discussions), and Pull Requests are warmly welcomed! Please read [CONTRIBUTING.md](CONTRIBUTING.md) and [AGENTS.md](AGENTS.md) before opening a PR. Report security vulnerabilities privately via [SECURITY.md](SECURITY.md).

## 🙏 Acknowledgements

`rs-explorer` is built on top of [GPUI](https://www.gpui.rs/), Microsoft [`windows-rs`](https://github.com/microsoft/windows-rs), [`notify`](https://github.com/notify-rs/notify), [`serde`](https://serde.rs/), [`crossbeam-channel`](https://github.com/crossbeam-rs/crossbeam), [`pinyin`](https://github.com/mozillazg/rust-pinyin), and 240 open-source Rust crates documented in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).

## ⭐ Star History

If `rs-explorer` makes your Windows workflow faster and smoother, consider starring the repository!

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
<sub>rs-explorer · 1:1 Native High-Performance Windows File Explorer · AGPL-3.0-or-later</sub>
</div>
