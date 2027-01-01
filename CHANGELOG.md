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
- Faithful Windows 11 23H2 GPUI interface (`MicaAltBackdrop`, `Segoe Fluent Icons`, cached real Win32 Shell icons via `SHGetFileInfoW`, integrated tab bar, editable breadcrumb address bar, drive usage bars, `uniform_list` virtualized details view, zero-polling `Select::ready` event loop).
- Replaceable JSON theme skin system (`%APPDATA%\rs-explorer\themes\*.json`) defaulting to `windows11-native`, plus atomic `.tmp` + `sync_all` + `.bak` configuration persistence.
- Dedicated COM STA Shell worker thread for native `IContextMenu`, `CF_HDROP` system clipboard Copy/Cut/Paste, Recycle Bin / permanent delete, Properties dialog, and Windows Terminal launch.
- Full open-source governance (`AGENTS.md`, `CONTRIBUTING.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md`, Issue/PR templates, GitHub Actions parallel CI & tagged Release pipeline).
