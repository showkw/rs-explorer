<div align="center">

<img src="../../assets/rs-explorer.png" width="112" height="112" alt="rs-explorer logo">

# rs-explorer

**A faithful, ultra-fast, never-freezing Windows File Explorer rewritten from scratch in Rust with GPUI.**

[简体中文](../../README.md) · **English** · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Deutsch](README.de.md) · [Русский](README.ru.md)

[![Release](https://img.shields.io/github/v/release/showkw/rs-explorer?include_prereleases&sort=semver&label=Release&color=2f80ed)](https://github.com/showkw/rs-explorer/releases)
[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20(x64%20%C2%B7%20ARM64)-0078D4)](#-system-requirements)
[![License](https://img.shields.io/badge/License-AGPL--3.0--or--later-A42E2B?logo=gnu&logoColor=white)](../../LICENSE)

[Performance](#-performance--smoothness) · [Features](#-features) · [Download](#-download) · [Shortcuts](#-keyboard-shortcuts) · [Docs](#-documentation) · [Contributing](#-contributing)

</div>

---

`rs-explorer` calls native Windows APIs directly via Microsoft's official [`windows-rs`](https://github.com/microsoft/windows-rs) and renders its interface with [GPUI](https://www.gpui.rs/) (Direct3D 11 / DirectWrite / DirectComposition). It has one singular goal: **deliver a 1:1 faithful Windows 11 File Explorer experience that starts fast, scrolls at full display refresh rate, uses minimal memory, preserves every native Windows preference and trace read-only, and never freezes.**

## ⚡ Performance & Smoothness

Measured with the reproducible [`bench-probe`](../../tools/bench-probe) release binary (`opt-level = 3`, `lto = "thin"`) and our automated GUI E2E suite on Windows 11 (x64):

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
<td width="50%" valign="top"><b>⚡ Never Freeze</b><br>Directory listing, thumbnails, previews, and Shell extensions all run off the UI thread; stale loads cancel instantaneously so slow drives never stall the window.</td>
<td width="50%" valign="top"><b>🪟 1:1 Windows 11 Fidelity</b><br>Reads your existing Explorer preferences, Quick Access, Libraries, Favorites, OneDrive sync badges, and WSL distros read-only without touching native Windows data.</td>
</tr>
<tr>
<td width="50%" valign="top"><b>🔍 Sub-Millisecond Search</b><br>No third-party tools or admin rights required — built-in lean index hits in &lt; 1 ms with Everything syntax, Pinyin initials, and fuzzy acronym ranking.</td>
<td width="50%" valign="top"><b>🖱️ Dual-Layer Fluent Menu &amp; Tabs</b><br>0ms Layer-1 context menu with full Win32 extensions (BitLocker, 7-Zip, Git) under "Show more options", draggable/detachable tabs, and seamless in-app <code>.lnk</code> navigation.</td>
</tr>
<tr>
<td width="50%" valign="top"><b>📦 Archive Browsing &amp; Fast Transfers</b><br>Double-click to browse <code>.zip</code> / <code>.tar</code> / <code>.7z</code> / <code>.rar</code> without extracting; built-in async copy/move engine with pause/resume, conflict resolution, and live speed graph.</td>
<td width="50%" valign="top"><b>👁️ 8 Native Views &amp; Rich Previews</b><br>Column-major List, Group By, rubber-band marquee select, and 128px icons; built-in EXIF, media metadata, 20+ language syntax highlighting, Markdown, and <kbd>Space</kbd> Quick Look.</td>
</tr>
<tr>
<td width="50%" valign="top"><b>🎨 Skins, Settings &amp; 7 Languages</b><br>One-click titlebar theme/skin switcher with automatic High-Contrast adaptation; dual-pane Settings tab with live 7-language switching and 100% Win11 shortcuts.</td>
<td width="50%" valign="top"><b>🛡️ Lean, Crash-Safe &amp; Zero Telemetry</b><br>~65 MB memory footprint, sandboxed thumbnail worker isolating buggy codecs, atomic crash-safe config writes, and strictly local operation (<a href="../../PRIVACY.md">Privacy Policy</a>).</td>
</tr>
</table>

> For full architecture details on the 4-tier search engine, async transfer engine, archive security, and automated defense gates, see [ARCHITECTURE.md](../../ARCHITECTURE.md) and [ROADMAP.md](../../ROADMAP.md).

## 📦 Download

Download official portable Windows archives (`x64` & `ARM64`) and `SHA256SUMS.txt` from [GitHub Releases](https://github.com/showkw/rs-explorer/releases).

- Official verification & Authenticode roadmap: [Code Signing Policy](../CODE_SIGNING.md)
- Update channels, integrity rules & config safety: [Updates Guide](../guide/settings/updates.md)

## 🔒 Privacy Policy

`rs-explorer` processes all directory browsing, search indexing, previews, and settings strictly on your local machine. It contains **no telemetry, no advertising trackers, and no automatic crash reporting**. See [PRIVACY.md](../../PRIVACY.md) for full details.

## 💻 System Requirements

- **OS**: Windows 10 22H2 (build 19045) or Windows 11 (`x64` & `ARM64`)
- **Graphics**: DirectX 11 capable GPU / driver (Direct3D 11 + DirectComposition)

## 🔑 Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| <kbd>Ctrl</kbd>+<kbd>T</kbd> / <kbd>Ctrl</kbd>+<kbd>W</kbd> | New tab / Close active tab |
| <kbd>Ctrl</kbd>+<kbd>Tab</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Tab</kbd> | Next / Previous tab |
| <kbd>Alt</kbd>+<kbd>Left</kbd> / <kbd>Alt</kbd>+<kbd>Right</kbd> / <kbd>Alt</kbd>+<kbd>Up</kbd> / <kbd>Backspace</kbd> | Back / Forward / Up one level |
| <kbd>Ctrl</kbd>+<kbd>L</kbd> / <kbd>Alt</kbd>+<kbd>D</kbd> | Edit address bar (mouse drag-select, `%ENV%`/`~`/`file:///`, URLs, `shell:`/`ms-settings:`, `cmd`/`wt`/`pwsh`/`control`) |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd> / <kbd>Ctrl</kbd>+<kbd>K</kbd> | Focus search / Toggle Everything + Flow Advanced Search Panel (live as-you-type, `Esc` to exit) |
| <kbd>Ctrl</kbd>+<kbd>Enter</kbd> | Jump directly to the selected search result's containing folder |
| <kbd>F5</kbd> / <kbd>Ctrl</kbd>+<kbd>R</kbd> | Refresh active view, sidebar, and skins |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>N</kbd> / <kbd>F2</kbd> | New folder (auto inline rename) / Inline rename (`Tab`/`Shift+Tab` continuous rename) |
| <kbd>Enter</kbd> | Open folder or launch file with default system handler |
| <kbd>Ctrl</kbd>+<kbd>C</kbd> / <kbd>Ctrl</kbd>+<kbd>X</kbd> / <kbd>Ctrl</kbd>+<kbd>V</kbd> | Native Windows clipboard Copy / Cut / Paste (`CF_HDROP`) |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> / <kbd>Ctrl</kbd>+<kbd>Y</kbd> | Undo / Redo file operation |
| <kbd>Ctrl</kbd>+<kbd>A</kbd> | Select all visible items |
| <kbd>Delete</kbd> / <kbd>Shift</kbd>+<kbd>Delete</kbd> | Move to Recycle Bin / Permanent delete |
| <kbd>Alt</kbd>+<kbd>Enter</kbd> | Open native Windows Properties dialog |
| <kbd>Alt</kbd>+<kbd>P</kbd> / <kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> / <kbd>Space</kbd> | Toggle Preview Pane / Details Pane / Centered Quick Look overlay (`Up`/`Down` to browse) |
| <kbd>Ctrl</kbd>+<kbd>H</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> | Toggle hidden items / Open Windows Terminal here |
| <kbd>Ctrl</kbd>+<kbd>,</kbd> / <kbd>Ctrl</kbd>+Wheel | Open independent Settings tab / Smooth view-mode zoom |

## 📚 Documentation

| Document | Overview |
| --- | --- |
| [ARCHITECTURE.md](../../ARCHITECTURE.md) | Multi-crate workspace layering, Never-Freeze mechanisms & rendering pipeline |
| [ROADMAP.md](../../ROADMAP.md) | Item-by-item Windows 11 native File Explorer parity checklist |
| [AGENTS.md](../../AGENTS.md) | Engineering iron laws, verification matrix & AI/human contributor rules |
| [docs/BUILD.md](../BUILD.md) | Fast inner-loop compilation (`cargo t`, `quick` profile, `sccache`) |
| [docs/THEMING.md](../THEMING.md) | Replaceable JSON skin schema and live hot-reload guide |
| [docs/guide/settings/updates.md](../guide/settings/updates.md) | Release channels, download routes, verification & config backup |
| [docs/CODE_SIGNING.md](../CODE_SIGNING.md) | Reproducible CI builds, team roles & SignPath Foundation signing policy |
| [PRIVACY.md](../../PRIVACY.md) | Local-only data processing & zero-telemetry guarantee |
| [CHANGELOG.md](../../CHANGELOG.md) | Detailed history of changes |

## 🔧 Build from Source

```powershell
cargo run -p rs-explorer-app
cargo t
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --exclude rs-explorer-e2e
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-locales.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/notices.ps1 -Check
cargo build --profile quick -p rs-explorer-app -p bench-probe
cargo e2e
cargo run --release -p bench-probe -- --dir C:\Windows\System32 --synthetic 100000
cargo build --release -p rs-explorer-app
```

## 🤝 Contributing

Community Issues, Discussions, and Pull Requests are warmly welcomed! Please read [CONTRIBUTING.md](../../CONTRIBUTING.md) and [AGENTS.md](../../AGENTS.md) before opening a PR. Security vulnerabilities should be reported privately via [SECURITY.md](../../SECURITY.md).

## 🙏 Acknowledgements

`rs-explorer` is built on top of [GPUI](https://www.gpui.rs/), Microsoft [`windows-rs`](https://github.com/microsoft/windows-rs), `notify`, `serde`, `crossbeam-channel`, `pinyin`, and 240 open-source Rust crates documented in [THIRD-PARTY-NOTICES.txt](../../THIRD-PARTY-NOTICES.txt).

## 📄 License

`rs-explorer` is free software licensed under the [GNU Affero General Public License](../../LICENSE) version 3 or any later version (`AGPL-3.0-or-later`).
