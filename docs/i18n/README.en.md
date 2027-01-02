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
<td width="50%" valign="top"><b>Never Freeze Architecture</b><br>Directory enumeration (<code>FindFirstFileExW</code> with <code>FIND_FIRST_EX_LARGE_FETCH</code>), directory watching (<code>ReadDirectoryChangesW</code>), drive stats, icon extraction, text preview, config writes, and Windows COM/Shell calls all execute off the GPUI render thread. Per-tab atomic generation tokens cancel stale loads instantaneously.</td>
<td width="50%" valign="top"><b>1:1 Windows 11 Fidelity &amp; Native Trace Preservation</b><br>Reads your existing Windows Explorer settings (<code>Hidden</code>, <code>ShowSuperHidden</code>, <code>HideFileExt</code>, <code>UseCompactMode</code>, <code>LaunchTo</code>, <code>NavPaneExpandToCurrentFolder</code>, <code>Show Libraries</code>), Quick Access pinned &amp; frequent folders, native Windows Libraries (<code>*.library-ms</code>), <code>Links\*.lnk</code> Favorites, Recent files, localized <code>desktop.ini</code> names &amp; custom folder icons, zero-I/O OneDrive cloud sync badges, per-directory view/sort/group memory, and WSL Linux distributions read-only — without altering or wiping native Windows data.</td>
</tr>
<tr>
<td width="50%" valign="top"><b>Custom Dual-Layer Win11 Fluent Context Menu &amp; Native <code>.lnk</code> Navigation</b><br>Covers files/folders, directory background, <b>This PC</b> (Map/Disconnect network drive), and <b>Drives</b>; 0ms Layer-1 Fluent menu surfaces promoted extensions while "Show more options" renders full Win32 <code>IContextMenu</code> trees (BitLocker, Defender, 7-Zip, Format, Git) cleanly inside GPUI. Natively resolves folder and virtual-namespace (such as This PC) <code>.lnk</code> shortcuts via COM for seamless in-app navigation.</td>
<td width="50%" valign="top"><b>4-Tier Everything + Flow Launcher Search Engine</b><br>Zero-UAC, zero-dependency cascade: (1) NTFS <code>$MFT</code> + USN Journal; (2) optional zero-UAC Everything IPC; (3) <b>built-in pure-Rust Flat-Arena + 3-Gram InstantIndex</b> (lean ≤250k user/app cap, ~10 MB snapshot stored on a non-<code>C:</code> fixed drive when available, <b>&lt; 1 ms</b> warm lookup with friendly first-time indexing notice); (4) 2–4 thread below-normal zero-alloc priority walker (<b>4 ms</b> cold first hit). Collapsible <b>Advanced Query Panel</b> (<kbd>Ctrl+Shift+F</kbd>/<kbd>Ctrl+K</kbd>) with scope pills, one-click type/size/date chips, full Everything syntax (<code>ext:rs;md</code>, <code>!not</code>, <code>a|b</code>, <code>size:1mb..50mb</code>, <code>dm:today</code>, <code>path:</code>, <code>regex:</code>), Flow fuzzy acronym scoring, inline parent paths, and <kbd>Ctrl+Enter</kbd> jump to folder.</td>
</tr>
<tr>
<td width="50%" valign="top"><b>Full Navigation, Multi-Format Archives, OLE DnD, Media Metadata, ShellGuard &amp; High Contrast</b><br>Multi-tab strip (drag reordering + vertical tab detach + SID-isolated Named Pipe single-instance + zero-UAC reversible HKCU folder handler), native COM OLE Drag-and-Drop (<code>Ctrl</code>/<code>Shift</code>/<code>Alt</code> Copy/Move/Link + UTF-16 <code>CF_HDROP</code>), read-only Windows ShellBags import, zero-decompression browsing for <code>.zip</code>/<code>.tar</code>/<code>.7z</code>/<code>.tar.gz</code>/<code>.tar.xz</code>/<code>.tar.zst</code>/<code>.rar</code> (Zip-Slip/Tar-Slip guarded), Layer-1 Win11 modern <code>IExplorerCommand</code> verbs, out-of-process <code>--shellguard</code> thumbnail crash isolation, 100% Windows 11 native keyboard shortcuts, 20+ language syntax highlighting, JPEG EXIF + WAV/FLAC/MP3/MP4 media metadata, system High-Contrast WCAG ≥ 4.5:1 skin auto-detection &amp; <kbd>Space</kbd> Quick Look.</td>
<td width="50%" valign="top"><b>Argus-Style Settings &amp; About Tab, Manual Zero-Telemetry Updater &amp; Live 7-Language Switch</b><br>Quick skin picker and Light/Dark/System buttons sit directly beside window caption controls; side-by-side <i>Options ⌄</i> and independent <i>Settings</i> (<kbd>Ctrl+,</kbd>) open a full dual-pane Settings &amp; About tab featuring instant 7-language switching (336 verified keys), ShellBags import, single-instance/HKCU toggles, categorized shortcuts, strictly opt-in GitHub Releases update checker (SemVer anti-rollback + official URL verification), and sanitized diagnostics copy.</td>
</tr>
<tr>
<td width="50%" valign="top"><b>Built-In Async File Transfer Engine &amp; Native Workflows</b><br>Dedicated background copy/move engine (O(1) same-volume atomic <code>MoveFileExW</code>, Win32 <code>CopyFileExW</code> atomic sibling-staging preserving NTFS ADS/attributes/timestamps, iterative stack traversal, source/destination <code>FileIdentity</code> verification, bottom-right Fluent progress card with live MB/s sparkline, Pause/Resume, zero-orphan Cancel, and Replace/Skip/Keep Both conflict resolution), native <code>CF_HDROP</code> system clipboard Copy/Cut/Paste, real Recycle Bin &amp; permanent delete, built-in 5-item + dynamic Windows <code>ShellNew</code> registry New menu with automatic inline rename on creation, smart <kbd>F2</kbd> stem selection + <kbd>Tab</kbd>/<kbd>Shift+Tab</kbd> continuous rename, and confirmed local Undo/Redo (<kbd>Ctrl+Z</kbd>/<kbd>Ctrl+Y</kbd>).</td>
<td width="50%" valign="top"><b>Crash-Safe, Restrained &amp; Privacy-First</b><br>Never hijacks the Windows taskbar or file associations. Config saves atomically (<code>.tmp</code> + <code>sync_all</code> + <code>.bak</code> recovery), Release retains <code>panic = "unwind"</code> so worker errors never crash the window, and zero telemetry is ever collected (<a href="../../PRIVACY.md">Privacy Policy</a>).</td>
</tr>
</table>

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
