# Changelog

All notable changes to `rs-explorer` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- Clean-Room multi-crate Rust Workspace (`rs-explorer-core`, `rs-explorer-view`, `rs-explorer-shell`, `rs-explorer-app`, `bench-probe`) under **MITNC-1.0 (MIT + No Claude)**.
- Win32 `FindFirstFileExW(FIND_FIRST_EX_LARGE_FETCH)` streaming directory enumeration with atomic generation-token instant cancellation and `ReadDirectoryChangesW` debounced live watching.
- Windows-accurate natural sorting (folders always pinned on top, dotted folder names preserved) and Chinese Pinyin initial quick jump & filtering.
- Everything-inspired dual-engine search: compact NTFS `$MFT` (`FSCTL_QUERY_USN_JOURNAL` + `FSCTL_ENUM_USN_DATA`) flat FRN index with lazy path resolution, seamlessly falling back to zero-elevation streaming recursive search (`ext:` / `*.ext` / multi-term AND / Pinyin).
- Faithful Windows 11 23H2 GPUI interface (`MicaAltBackdrop`, `Segoe Fluent Icons`, 100% off-UI-thread COM STA `IconWorker` extracting authentic Win32 icons & localized `SHGFI_TYPENAME` descriptions, native Home & This PC views, drive-labeled tabs & breadcrumbs, integrated `uniform_list` details view with KB rounding & localized `desktop.ini` folder names, zero-polling disconnect-safe `Select::ready` event loop).
- Full OS display-language localization (`GetUserDefaultUILanguage` + `RS_EXPLORER_LANG` across `zh-CN`, `zh-TW`, `en-US`, `ja-JP`, `ko-KR`, `de-DE`, `ru-RU`) and read-only inheritance of native Windows Explorer settings (`HKCU\...\Explorer\Advanced`), authentic pinned/frequent Quick Access folders (`System.Home.IsPinned`), and Recent files without modifying Windows traces.
- Replaceable JSON theme skin system (`%APPDATA%\rs-explorer\themes\*.json`) defaulting to `windows11-native`, plus atomic `.tmp` + `sync_all` + `.bak` configuration persistence.
- Dedicated COM STA Shell worker thread powering fully GPUI-rendered dual-layer Windows 11 Fluent context menus (including GPUI-themed "Show more options" with parsed `IContextMenu` third-party extensions, icons, and cascading submenus), `CF_HDROP` system clipboard Copy/Cut/Paste, Recycle Bin / permanent delete, Properties dialog, new-window launch, and Windows Terminal launch.
- Full automated end-to-end verification suite (`crates/rs-explorer-e2e`, run via `cargo e2e`) covering large-dir streaming, >260-char long paths, Win32 attributes, trailing-edge watching, natural sort & Pinyin jump, multi-tab workspace, dual-engine `$MFT`/recursive search, COM STA `CF_HDROP` clipboard Copy/Cut/Paste & Win32 delete/icons, atomic config `.bak` recovery, replaceable skins, live compiled `rs-explorer.exe` window/memory/fallback/`WM_CLOSE` lifecycle, and `bench-probe` CLI.
- Full open-source governance (`AGENTS.md`, `CONTRIBUTING.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md`, Issue/PR templates, GitHub Actions parallel CI & tagged Release pipeline).
