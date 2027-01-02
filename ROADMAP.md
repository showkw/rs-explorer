# Roadmap — Full Windows 11 Native File Explorer Parity Checklist

**English** · [简体中文](docs/zh-CN/ROADMAP.md)

The singular goal of `rs-explorer` is to rebuild a **1:1 faithful, ultra-fast, silky-smooth, never-freezing, ultra-low-footprint Windows File Explorer** in **pure Rust + GPUI + Microsoft `windows-rs`** under Free Software licensing (`AGPL-3.0-or-later`).

This document tracks an **item-by-item parity checklist against Windows 11 23H2 File Explorer**. Every `[x]` item must simultaneously satisfy **implementation + documentation sync + real unit / E2E automated verification**.

> **Core Promise (Read-Only Preservation of Native Windows Traces)**: `rs-explorer` inherits, renders, and preserves all of your existing Windows Explorer settings, manually pinned Quick Access items, Favorites, Recent files, per-folder view/sort settings (ShellBags), and `desktop.ini` custom names/icons strictly in read-only mode — never overwriting, clearing, or corrupting native Windows user data.

---

## 0. Read-Only Inheritance of Native Windows Preferences & Traces (Top Priority)
- [x] Read-only inheritance of `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced` (`Hidden`, `ShowSuperHidden`, `HideFileExt`, `UseCompactMode`, `LaunchTo`)
- [x] Read-only enumeration of native Windows Quick Access pinned & frequent folders (`shell:::{679f85cb-0220-4080-b29b-5540cc05aab6}`) preserving solid pin icons and parent path subtitles
- [x] Read-only enumeration of native Windows Recent files (`shell:::{22877a6d-37a1-461a-91b0-dbda5aaebc99}`) sorted by recency in Home
- [x] Read-only detection of local OneDrive folders and installed WSL Linux distros (`HKCU\Software\Microsoft\Windows\CurrentVersion\Lxss`, direct `\\wsl.localhost\<Distro>` without spawning processes)
- [x] Per-directory `desktop.ini` localized display names (`LocalizedResourceName` / `SHGFI_DISPLAYNAME`, e.g., `C:\Users` -> localized name) and drive volume labels
- [x] Custom `desktop.ini` folder icons (zero extra I/O on normal folders, gated on `READONLY`/`SYSTEM`) and bounded 128-folder per-directory view/sort/group memory
- [x] Zero-syscall Windows Cloud Files / OneDrive sync status badges (`CloudOnly`, `LocallyAvailable`, `AlwaysPinned`) decoded directly from `FindFirstFileExW` attributes
- [x] Read-only inheritance of native Windows Libraries (`%APPDATA%\Microsoft\Windows\Libraries\*.library-ms` + `System.IsPinnedToNameSpaceTree`) and `%USERPROFILE%\Links\*.lnk` Favorites
- [x] Read-only binary Windows ShellBags import (`BagMRU`/`Bags\*\Shell` with `0xBEEF0004` Unicode long-name parsing) via one-click Settings import without overwriting existing local overrides

## 1. Window, Titlebar & Multi-Tabs
- [x] Native Windows 11 DWM backdrop (`MicaAlt` / `Mica` / `Opaque`), Light/Dark/System theme switching, and zero-dependency embedded multi-resolution `.ico` + `WM_SETICON` window/taskbar icons
- [x] Integrated multi-tab titlebar: New tab (`Ctrl+T` / `+`), cycle (`Ctrl+Tab` / `Ctrl+Shift+Tab`), middle-click & `×` close, closing last tab exits (or minimizes to tray when enabled)
- [x] Native window caption controls (Minimize/Maximize/Restore/Close), frameless titlebar drag area, and quick Skin & Theme switcher buttons immediately left of window controls
- [x] Tab context menu (Duplicate, Close others, Close to right, Close), drag-to-reorder tabs, and optional "Restore open tabs on startup" session persistence
- [x] Window position, size, and maximized state persistence with multi-monitor visibility clamping
- [x] Vertical tab tear-off into independent windows & "Move tab to new window"
- [ ] Dragging tabs across separate windows to merge
- [x] Single-process multi-window host (1:1 native `explorer.exe` model: SID+Session Named Pipe primary election, `< 15 ms` independent cascaded `+28px` OS windows sharing RAM search indexes across taskbar middle-click/`Shift+click`/`Ctrl+N`/context menu/tab tear-off, plus `--separate-process` opt-in) & zero-UAC reversible HKCU default folder handler toggle
- [x] Native Windows 11 Taskbar Jump List (`Pinned` + `Frequent` via isolated `AppUserModelID` + COM `ICustomDestinationList` with real icons & arg-injection escaping), 7-language embedded PE `VERSIONINFO`, and async `SHGetPropertyStoreForWindow` 7-language taskbar display name (`RS File Explorer` / `RS 文件资源管理器`)
- [x] Native System Tray residency (`Shell_NotifyIconW`, `TaskbarCreated` Explorer-restart recovery, localized Win32 right-click menu, frees VRAM on close for `< 15 ms` reopen) & zero-UAC `HKCU\...\Run` login auto-start with `--background` silent tray boot
- [x] Full native Windows COM OLE file/folder & cross-window drag-and-drop: 6px-threshold outgoing `DoDragDrop` preserving multi-selection across Details/List/Icon views, precision drop targeting onto subfolders, sidebar Quick Access/Drives/Tree, breadcrumbs, open tabs, sibling windows, and external apps (same-volume Move / cross-volume Copy / `Ctrl`/`Shift`/`Alt` modifiers & fail-closed cyclic self-drop protection)

## 2. Navigation, Breadcrumb Address Bar & Path Resolution
- [x] Back / Forward / Up (`Subdir -> Parent -> This PC -> Home`) / Refresh (`F5`) and mouse XButton 1/2 navigation
- [x] Clickable breadcrumb segments and instant address-bar editing (`Ctrl+L` / `Alt+D`)
- [x] Environment variables (`%USERPROFILE%`, `%APPDATA%`), `~` & `file:///` decoding, drive-letter normalization, `/` -> `\` normalization, relative/quoted/UNC paths, drag-select/double-click word/triple-click all, and blur-to-breadcrumb exit
- [x] Back / Forward history dropdowns (right-click Back/Forward buttons)
- [x] Native address-bar URL & command routing (`https://`, `www.*`, domains, `shell:`, `ms-settings:`, `cmd`/`wt`/`powershell`/`control`/`taskmgr`/`regedit`/`*.msc`/`*.cpl`, and direct file-path launch)
- [x] Clickable breadcrumb `>` chevron dropdowns listing sibling/child directories and drives asynchronously
- [x] Real-time background address-bar path auto-complete dropdown with `Up`/`Down`/`Enter` keyboard navigation

## 3. Left Navigation Pane (Sidebar)
- [x] Home, Gallery, OneDrive, and native Windows Quick Access pinned/frequent items with solid pin icons
- [x] Collapsible This PC, compact single-line drive list, Network, and Linux (WSL distros)
- [x] Multi-level asynchronous folder tree expansion for OneDrive, drives, and subfolders
- [x] In-app Quick Access pin/unpin with persistent preferences & draggable sidebar resizer
- [x] Zero-polling `WM_DEVICECHANGE` hot-plug auto-refresh for USB and network drives
- [x] "Expand to open folder" (inherited read-only from `NavPaneExpandToCurrentFolder`, async background ancestor expansion)
- [ ] Write-back synchronization of custom Windows Quick Access sort order metadata

## 4. Home, This PC & View Modes
- [x] Home view: Quick Access 32×32 icon cards, native Recent files, Favorites/Shared tabs, and live filter
- [x] This PC drive tiles with real large icons and classic blue/red usage capacity bars
- [x] Details view: non-full-width 4-column hit area with right-side whitespace menu, natural sort (`$`-first, strict descending date, localized names), persisted resizable columns, narrow-window layout protection
- [x] All 8 Windows 11 view modes: Extra Large / Large / Medium / Small Icons, vertical column-major List, Details, Tiles, and Content (each with distinct Fluent icons & `SHIL_JUMBO` 128px icons)
- [x] Compact View, WinUI 3 Item Checkboxes (master Select-All/Indeterminate header + hover/selected row checkboxes), and Show/Hide File Extensions
- [x] Native Windows 11 **Group By** (`Name` with CJK Pinyin initials / `Date modified` DST-safe local calendar buckets / `Type` / `Size` 7 native tiers) with collapsible headers in virtualized lists
- [x] Right-click Details column header Column Picker (`Date created` via zero-extra-syscall `ftCreationTime` + sorting, `Attributes` `R H S L`)
- [x] High-DPI `SHGetImageList(SHIL_JUMBO)` 128×128 icons (1px transparent border + legacy fallback) & async `IShellItemImageFactory` image/video/PDF thumbnails

## 5. Selection, Keyboard Interaction & Drag-and-Drop
- [x] Click, empty-space deselect, `Ctrl` toggle, `Shift` range select, `Ctrl+A`, invert selection, arrow navigation, and focus preservation on sort flip
- [x] Chinese Pinyin initials & English prefix cyclic jump isolated under `Explorer && !TextField`
- [x] 100% Native Windows 11 keyboard shortcut coverage (all 8 views `Ctrl+Shift/Alt+1..8`, 2D arrows + `Ctrl+Arrows`/`Ctrl+Space` disconnected multi-select, `Home`/`End`/`PgUp`/`PgDn`, `Ctrl+1..9`, `Ctrl+PgUp/Dn`, `Ctrl+N`/`F4`/`D`, `Ctrl+Shift+C`/`E`/`Enter`, `Shift+F10`/Menu key, `F3`/`F4`/`F6`/`Shift+F6`/`F11`, `Alt+Double-click`, `Ctrl+=`/`Numpad+` auto-fit, verified by exhaustive 77-action / 102-binding automated test suite)
- [x] Viewport-accurate Rubber-Band Marquee Multi-Select across Details, Grouped, vertical List, and Icon Grid/Tiles/Content views with `Ctrl` additive toggle
- [x] Full native Windows COM OLE Drag-and-Drop receiver (`IDropTarget` with `CF_HDROP` UTF-16, non-blocking `QueryGetData`, Optimized Move, `Ctrl`/`Shift`/`Alt` feedback, virtual/archive rejection) & outgoing 6px-threshold `DoDragDrop` across same-window subfolders, sidebar, breadcrumbs, tabs, sibling windows, and external apps
- [ ] Hover-to-auto-expand collapsed sidebar tree/tabs during drag & 7-Zip virtual-stream drag-out
- [x] `Ctrl+ScrollWheel` view zoom stepping & `Ctrl+X` cut item visual dimming (`0.46` opacity)

## 6. File Operations, Clipboard & Undo Stack
- [x] Native 5-item New menu (Folder, Shortcut wizard, BMP, Text, ZIP) + `Ctrl+Shift+N` with immediate select, scroll, and inline rename
- [x] Inline `F2` rename (stem-only highlight, IME/UTF-8 safe, drag-select, blur auto-save, empty-input default fallback, Win32 illegal/reserved name checks, `Tab`/`Shift+Tab` continuous rename)
- [x] System clipboard `CF_HDROP` Copy/Cut/Paste & Copy path
- [x] Real Windows Recycle Bin delete (`Delete`) & permanent delete (`Shift+Delete`)
- [x] Identity-verified local Undo/Redo stack (`Ctrl+Z`/`Ctrl+Y`: rename, create, copy, move, and **real Recycle Bin restore** via COM `IFileOperationProgressSink` `$R` capture + atomic non-replacing `MoveFileExW(0)` + `$I` cleanup)
- [x] Dynamic background `ShellNew` registry discovery (`PostSetup\ShellNew` + `HKCR\.ext\ShellNew` `TemplateFile`/`Data`/`NullFile`, strictly rejecting `Command` entries)
- [x] `Ctrl+X` cut visual dimming (`0.46` opacity)
- [x] High-speed multi-threaded async File Transfer Engine (same-volume atomic `MoveFileExW`, sibling-staging `CopyFileExW` preserving NTFS ADS/attributes/timestamps, iterative stack immune to deep-tree overflow, live MB/s sparkline, cooperative Pause/Resume, clean cancel, interactive Replace/Skip/Keep-both + Apply-to-all conflict dialog, self-descendant & symlink guards)

## 7. Context Menus & System Integration
- [x] Custom dual-layer Windows 11 Fluent context menu: 0ms Layer-1 (quick action bar + top 7 third-party extensions) & Layer-2 "Show more options" rendering all Win32 `IContextMenu` items with 64-bit GDI/DIB icons and aligned cascading submenus
- [x] Native Command Bar (`New ⌄`, `Sort ⌄`, `View ⌄`, `Options ⌄`, `Preview`, `Settings`) plus dedicated This PC and Drive context menus (Map/Disconnect network drive, BitLocker/Defender/7-Zip/Format/Git extensions)
- [x] Default handler open, in-app COM `.lnk` folder/virtual navigation (including `This PC.lnk`), Open With, Run as Admin, Properties (`Alt+Enter`), Open in Terminal, Open in New Window
- [x] Compress to ZIP / Extract all (`%SystemRoot%\System32\tar.exe` / libarchive with Unicode path support)
- [x] Layer-1 Windows 11 modern MSIX/Appx `IExplorerCommand` integration (`{GUID}`-validated on COM STA)
- [x] Zero-extraction read-only `.zip` browse-inside (pure-Rust ZIP/ZIP64 central directory, Zip-Slip defense, single-member temp launch, contextual `Extract all` button)
- [x] Multi-format archive browse-inside for `.tar`, `.7z`, `.tar.gz`, `.tgz`, `.tar.xz`, `.tar.zst`, and `.rar` (pure-Rust TAR + `bsdtar` with Tar-Slip & fnmatch-escape defenses)
- [x] Out-of-process `shellguard` sandbox (`--shellguard` binary framing, 4s timeout kill, circuit breaker, clean exit) isolating third-party thumbnail codecs
- [ ] Extend `shellguard` process isolation to high-risk third-party `IContextMenu` extensions

## 8. Sub-Millisecond Search & Filtering (Everything + Flow Launcher)
- [x] Live filtering across regular directories, Home, and This PC (Pinyin initials + quick clear/deep-search)
- [x] 4-Tier auto-cascading Search Engine (zero UAC, zero third-party deps): NTFS `$MFT`+USN / optional Everything IPC / pure-Rust 3-Gram `InstantIndex` (`< 1 ms` warm hits, ~10 MB non-`C:` snapshot, shared multi-window 8-drive / 600k-entry LRU, per-drive hybrid All-Drives search) / 2–4 thread low-priority zero-alloc walker (`4 ms` cold first-hit, live count, human-readable latency, clickable Stop)
- [x] Everything + Flow Launcher Advanced Search Studio (`Ctrl+Shift+F` / `Ctrl+K`): scope pills, type/size/date chips, full Everything syntax (`ext:`, `!`, `|`, `size:`, `dm:`, `file:`, `folder:`, `path:`, `regex:`), Flow fuzzy acronym ranking, collapsible plain-language one-click **Search Tips**, inline parent paths, and `Ctrl+Enter` open containing folder
- [x] Persisted recent search history chips (last 12 deduplicated queries with one-click re-run & Clear)
- [ ] Optional elevated NTFS USN Journal companion service

## 9. Preview Pane, Details Pane & Status Bar
- [x] Native-style bottom status bar: item count, selection count & total bytes, and native Details / Large Icons quick view switcher
- [x] Resizable Preview Pane (`Alt+P`): async `IShellItemImageFactory` thumbnails (images/videos/PDF), pure-Rust image pixel dimensions, rich Markdown rendering, and line-numbered code preview
- [x] Details Pane (`Alt+Shift+P`): thumbnail, image dimensions, file type, size, timestamps, path, and attribute summary
- [x] Centered **`Space` Quick Look** overlay reusing async `PreviewState` with `Up`/`Down` cycling
- [x] Pure-Rust 20+ language syntax highlighting (Light/Dark adaptive), JPEG EXIF camera metadata, and bounded (≤256 KiB) WAV/FLAC/MP3/MP4 media metadata; ongoing expansion for multi-page PDF & inline media playback

## 10. i18n, Skins, Open-Source Governance, Performance & Release
- [x] All 397 UI strings externalized to 7 JSON dictionaries (`crates/rs-explorer-core/locales/*.json`), auto-matching Windows UI language (`GetUserDefaultUILanguage` / `RS_EXPLORER_LANG`) with live no-restart switching in Settings and CI key-parity validation
- [x] Argus-inspired dual-pane Settings & About tab (Language & appearance, General & startup, Files & view, Search & index, Shortcuts, Data & reset, About with sanitized diagnostics & AGPL/Notices viewers)
- [x] Replaceable JSON skin engine (`%APPDATA%\rs-explorer\themes\*.json` hot-reload)
- [x] Crash-safe atomic config persistence (`.tmp` + `sync_all` + `.bak` + `MoveFileExW`)
- [x] Automated E2E verification suite (`crates/rs-explorer-e2e` / `cargo e2e`) & `bench-probe` benchmark tool
- [x] `AGPL-3.0-or-later` Free Software license, automated `THIRD-PARTY-NOTICES.txt`, `PRIVACY.md`, `docs/CODE_SIGNING.md`, `docs/guide/settings/updates.md`, complete bilingual English + Simplified Chinese documentation, and SHA-pinned CI/CD workflows
- [x] Built-in zero-dependency SHA-256 remote OTA updater (WinHTTP TLS 1.2+ allowlisted redirects, SemVer 2.0.0 anti-rollback, handle-locked zero-TOCTOU verification, `.msi`/`-setup.exe`/atomic NTFS portable swap) & non-intrusive GitHub Star prompt
- [x] Multi-format Windows releases (`x64` & `ARM64`: `.msi`, `-setup.exe`, `-portable.exe`, `-portable.zip`, cross-verified `SHA256SUMS.txt`)
- [ ] SignPath Foundation free open-source Authenticode code signing & WinGet / Scoop / MSIX distribution channels
- [x] CI performance/memory, 4-layer SAST/Miri/Kani/LibAFL/Red-Team security & permanent bug-regression gates (`ci-perf-gate.ps1`, `e2e_regression_gates.rs`, `e2e_redteam_gates.rs`, `e2e_redteam_corpus.rs`)
- [x] Automatic Windows High-Contrast accessibility skin detection (`SPI_GETHIGHCONTRAST` + `GetSysColor`, WCAG ≥ 4.5:1)
- [ ] Full Windows UI Automation semantic tree & screen-reader annotations
