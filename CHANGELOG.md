# Changelog

All notable changes to `rs-explorer` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Changed
- **License**: Switched project license to **GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)** as Free Software, reopened community Pull Requests and GitHub Discussions, and generated automated `THIRD-PARTY-NOTICES.txt` (`scripts/notices.ps1`).
- **CI/CD & Open-Source Governance**: Added full SHA-pinned GitHub Actions workflow suite (`Check`, `Package` x64 & ARM64, `Release`, `Code Signing` via SignPath.io, `Nightly`, `Comment Guard`, `Issue & PR Triage`), `deny.toml` (`cargo-deny`), `.rust-version`, `PRIVACY.md`, `docs/CODE_SIGNING.md`, `docs/guide/settings/updates.md`, `.github/AGENTS.md`, and upgraded `README.md` + 7-language i18n documentation with real `bench-probe` release benchmarks.
- **Externalized 7-Language JSON Dictionaries**: Moved all UI strings out of Rust source into standalone `crates/rs-explorer-core/locales/{en-US,zh-CN,zh-TW,ja-JP,ko-KR,de-DE,ru-RU}.json` files validated in CI by `scripts/check-locales.ps1`.

### Added
- **Independent Argus-Style Settings & About Tab, Topbar Skin/Theme Quick Controls & Promoted Options Menu**:
  - Promoted `Options ⌄` (`选项`) side-by-side next to `Sort ⌄` and `View ⌄` on the Command Bar with click-aligned dropdown (`Undo`, `Pin to Quick access`, `Select all/none/invert`, `Properties`, `Open in Terminal`, `Windows Folder Options`, `About rs-explorer`), and added a dedicated top-right `Settings` (`设置`, `Ctrl+,`) button opening a full-canvas Argus-inspired dual-pane Settings & About tab (`Language & appearance` with instant 7-language runtime switching, `General & startup`, `Files & view` with Windows registry read-only re-sync, `Search & index` displaying real non-C index cache path & rebuild trigger, `Shortcuts`, `Data & reset`, and Argus-style `About` page with sanitized diagnostics copy, links, and `AGPL-3.0-or-later` / `THIRD-PARTY-NOTICES` viewers).
  - Placed quick **Skin picker (`🎨`)** and **Theme mode (`☀/🌙/◐`)** buttons in the top-right titlebar immediately to the left of window caption controls (`[-]` `[□]` `[×]`).
- **Native Windows 11 High-DPI Icons, View Modes, Checkboxes & Context Menus**:
  - Upgraded large icons (`ExtraLarge` / `Large` / `Medium` / `Tiles`) to Windows `SHGetImageList(SHIL_JUMBO)` 256×256 alpha-weighted 2×2 downsampled 128×128 icons (auto-falling back to `SHIL_EXTRALARGE` for legacy icons) with a 1px transparent perimeter border eliminating bilinear edge wrap artifacts.
  - Implemented true Windows 11 vertical column-major multi-column flow for `List` view (distinct from horizontal `Small Icons` grid), distinct Fluent view icons for all 8 view modes, and authentic WinUI 3 Item Checkboxes (master Select-All/Indeterminate header checkbox + hover/selected per-row independent toggle checkboxes).
  - Added dedicated Windows 11 right-click context menus for **This PC** (`Collapse/Expand`, `Open in new tab/window`, `Map/Disconnect network drive...`, `Properties` -> `ms-settings:about`, plus full native Shell `IContextMenu`) and **Drives (`C:\`, `D:\`, ...)** in both Sidebar and This PC (`Expand/Collapse`, `Open`, `Pin`, `Terminal`, `Copy path`, `Properties`, plus full native `Show more options` BitLocker / Defender / 7-Zip / Format / Git extensions).
  - Added clickable breadcrumb `>` chevron sibling/child directory dropdown menus, `Ctrl+X` cut item visual dimming (`0.46` opacity), `Ctrl+ScrollWheel` view zoom stepping, zero-polling `WM_DEVICECHANGE` USB/network drive hot-plug auto-refresh (`device_watch.rs`), and persisted window width/height.
- **4-Tier Everything + Flow Launcher Search Engine & Query Studio Panel** (zero UAC, zero third-party dependency):
  - Tier 1: Direct NTFS `$MFT` + USN Journal (extended to support subdirectories under the volume).
  - Tier 2: Optional zero-elevation Everything IPC (`EVERYTHING_IPC_QUERY2`, 0.01 ms no-op when not installed).
  - Tier 3: Built-in lean pure-Rust single-arena UTF-8 + 3-Gram `InstantIndex` (capped at 250k user/app items & 2 LRU drives in RAM, ~10.99 MB atomic disk snapshot stored preferentially on a non-`C:` fixed drive at `<Drive>:\.rs-explorer-cache\indexes\`, **0.48 ms** warm `C:\` `.codex` query) with Flow Launcher fuzzy acronym relevance scoring.
  - Tier 4: 2–4 thread `THREAD_PRIORITY_BELOW_NORMAL` zero-allocation priority `FindFirstFileExW` walker (**4.00 ms** cold first-hit streaming on `C:\`, zero `desktop.ini` reads, simultaneously builds L3 snapshot with friendly localized first-time indexing progress notices).
  - Collapsible zero-VRAM Advanced Search Panel (`Ctrl+Shift+F` / `Ctrl+K`) with scope pills (`This folder` / `This drive` / `All drives`), mode toggles (`Smart fuzzy` / `Full path` / `Match case` / `Regex`), one-click type/size/date chips, full Everything syntax (`ext:rs;md`, `!not`, `a|b`, `"phrase"`, `size:1mb..50mb`, `dm:today|thisweek|thismonth`, `file:`, `folder:`, `path:`, `regex:`), inline parent-path subtitles in search results, `Ctrl+Enter` open containing folder, and `--search` mode in `bench-probe`.
- **Native Input, Address Bar & Quick Access Polish**:
  - Full `TextField` mouse drag-selection, Shift+click range extension, double-click word select, triple-click select all, `Ctrl+Left/Right` word jump, `Ctrl+Backspace`, bidirectional `Shift+arrows`, and `on_blur` auto-commit for inline rename (reverting to default name when cleared or stem-only `.txt`) & breadcrumb exit for address bar.
  - Full native Windows Explorer address-bar routing: direct web URLs (`https://`, `www.*`, bare domains), `shell:` / `ms-settings:` URIs, `file:///` & `~` expansion, system applets (`control`, `taskmgr`, `regedit`, `notepad`, `calc`, `*.msc`, `*.cpl`), and background `LoadEvent::OpenFileInstead` detection so entering/clicking a file path opens it with the default app instead of erroring.
- **Custom Windows 11 Application Icon**: Designed and embedded multi-resolution `assets/rs-explorer.ico` (`16..256px`) & `assets/rs-explorer.png` via zero-dependency `build.rs` + `rc.exe` resource compilation and runtime `WM_SETICON` (`ICON_BIG`/`ICON_SMALL`).
- **Native Windows 11 Parity**:
  - Full sidebar with Gallery, OneDrive, Quick Access (solid pin glyphs), collapsible This PC, async multi-level expandable folder tree, Network, Linux (WSL via read-only `Lxss` registry), and draggable sidebar resizer.
  - All 8 Windows view modes (ExtraLarge/Large/Medium/Small Icons, List, Details, Tiles, Content), Item Checkboxes, Show/Hide Extensions, Preview Pane (`Alt+P`), Details Pane (`Alt+Shift+P`), and Home segmented tabs (Recent / Favorites / Shared).
  - Native 5-item New menu (Folder, Shortcut wizard, BMP, Text, ZIP) with automatic select + scroll + inline rename on creation, `Tab`/`Shift+Tab` continuous rename, local Undo/Redo (`Ctrl+Z`/`Ctrl+Y`), tab context menu, Back/Forward history dropdowns, contextual `Extract all` toolbar button on archive selection, and address bar direct command launch (`cmd`/`wt`/`powershell`/`pwsh`).
  - Resizable right Preview/Details pane (`preview_pane_width` persisted) with async `IShellItemImageFactory` native image/video/PDF thumbnail preview and rich pure-Rust Markdown rendering (headings, GFM tables, fenced code blocks, lists, quotes, inline bold/code), plus native bottom-right Details / Large Icons statusbar switcher.
  - Layer-1 context menu with Open With (`SHOpenWithDialog`), Run as Admin, Pin/Unpin Quick Access, Favorites, ZIP Compress/Extract (`tar.exe`), and up to 7 promoted third-party Windows Shell extensions.
  - Extended search filters (`ext:`, `kind:`, `size:`) across regular directories, Home, and This PC.

### Fixed
- Fixed clicking `.lnk` folder shortcuts launching native Windows `explorer.exe`: `ShellWorker` now resolves `.lnk` targets via COM `IShellLinkW` off the UI thread and navigates directory targets directly inside `rs-explorer`.
- Fixed 1px dark horizontal line above folder icons in Extra Large Icons view via `pad_transparent_border` + `SHIL_JUMBO` high-DPI extraction, fixed `List` view rendering identically to `Small Icons`, and fixed `fluent_icons::CHECKBOX` glyph (`\u{E739}`).
- Fixed Quick Access sidebar listing `.zip` compressed archives by filtering out `SFGAO_STREAM` items in `win_profile/mod.rs`, fixed inline-rename row icon/input vertical & horizontal alignment in `file_list.rs`, and fixed the broken relative link (`../CODE_SIGNING.md` -> `../../CODE_SIGNING.md`) in `docs/guide/settings/updates.md`.
- Fixed 64-bit GDI `HBITMAP` sign-extension check in `menu_bitmap.rs` (plus `MIIM_CHECKMARKS` & `HBMMENU_CALLBACK` DIB rendering) that previously dropped ~50% of real Windows context menu icons.
- Fixed extended context menu bottom clipping and cascading submenu misalignment via single-source-of-truth `menu_geom.rs` + `.flex_none()` + `ScrollHandle` offset tracking.
- Fixed non-full-width details rows (`file_list.rs`) so right-clicking empty space to the right of columns opens the directory background menu and left-clicking clears selection.
- Fixed search input keyboard hijacking by scoping list shortcuts to `Explorer && !TextField`.
- Fixed `ShowSuperHidden` inheritance and `SortColumn::Name` display-label sorting so `$`-prefixed folders sort first and protected OS items follow native Windows Explorer visibility.
- Fixed `build_win32_wildcard` in `fs_win.rs` to normalize forward slashes `/` before prepending `\\?\` extended path prefixes.
- Core workspace foundation: Win32 `FindFirstFileExW(LARGE_FETCH)` streaming loader, `ReadDirectoryChangesW` watcher, natural sort & Pinyin jump, dual-engine NTFS `$MFT`/streaming search, COM STA Shell worker, replaceable JSON skins, atomic `.tmp`/`.bak` config, and full automated `cargo e2e` verification suite.
