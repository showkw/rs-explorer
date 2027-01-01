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
- **Custom Windows 11 Application Icon**: Designed and embedded multi-resolution `assets/rs-explorer.ico` (`16..256px`) & `assets/rs-explorer.png` via zero-dependency `build.rs` + `rc.exe` resource compilation and runtime `WM_SETICON` (`ICON_BIG`/`ICON_SMALL`).
- **Native Windows 11 Parity**:
  - Full sidebar with Gallery, OneDrive, Quick Access (solid pin glyphs), collapsible This PC, async multi-level expandable folder tree, Network, Linux (WSL via read-only `Lxss` registry), and draggable sidebar resizer.
  - All 8 Windows view modes (ExtraLarge/Large/Medium/Small Icons, List, Details, Tiles, Content), Item Checkboxes, Show/Hide Extensions, Preview Pane (`Alt+P`), Details Pane (`Alt+Shift+P`), and Home segmented tabs (Recent / Favorites / Shared).
  - Native 5-item New menu (Folder, Shortcut wizard, BMP, Text, ZIP) with automatic select + scroll + inline rename on creation, `Tab`/`Shift+Tab` continuous rename, local Undo/Redo (`Ctrl+Z`/`Ctrl+Y`), tab context menu, Back/Forward history dropdowns, contextual `Extract all` toolbar button on archive selection, and address bar direct command launch (`cmd`/`wt`/`powershell`/`pwsh`).
  - Resizable right Preview/Details pane (`preview_pane_width` persisted) with async `IShellItemImageFactory` native image/video/PDF thumbnail preview and rich pure-Rust Markdown rendering (headings, GFM tables, fenced code blocks, lists, quotes, inline bold/code), plus native bottom-right Details / Large Icons statusbar switcher.
  - Layer-1 context menu with Open With (`SHOpenWithDialog`), Run as Admin, Pin/Unpin Quick Access, Favorites, ZIP Compress/Extract (`tar.exe`), and up to 7 promoted third-party Windows Shell extensions.
  - Extended search filters (`ext:`, `kind:`, `size:`) across regular directories, Home, and This PC.

### Fixed
- Fixed 64-bit GDI `HBITMAP` sign-extension check in `menu_bitmap.rs` (plus `MIIM_CHECKMARKS` & `HBMMENU_CALLBACK` DIB rendering) that previously dropped ~50% of real Windows context menu icons.
- Fixed extended context menu bottom clipping and cascading submenu misalignment via single-source-of-truth `menu_geom.rs` + `.flex_none()` + `ScrollHandle` offset tracking.
- Fixed non-full-width details rows (`file_list.rs`) so right-clicking empty space to the right of columns opens the directory background menu and left-clicking clears selection.
- Fixed search input keyboard hijacking by scoping list shortcuts to `Explorer && !TextField`.
- Fixed `ShowSuperHidden` inheritance and `SortColumn::Name` display-label sorting so `$`-prefixed folders sort first and protected OS items follow native Windows Explorer visibility.
- Fixed `build_win32_wildcard` in `fs_win.rs` to normalize forward slashes `/` before prepending `\\?\` extended path prefixes.
- Core workspace foundation: Win32 `FindFirstFileExW(LARGE_FETCH)` streaming loader, `ReadDirectoryChangesW` watcher, natural sort & Pinyin jump, dual-engine NTFS `$MFT`/streaming search, COM STA Shell worker, replaceable JSON skins, atomic `.tmp`/`.bak` config, and full automated `cargo e2e` verification suite.
