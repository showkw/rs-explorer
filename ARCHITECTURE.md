# Architecture

**English** · [简体中文](docs/zh-CN/ARCHITECTURE.md)

The core architectural goals of `rs-explorer` are: **zero UI main-thread blocking, full display refresh-rate smoothness, minimal memory footprint, 1:1 native Windows 11 fidelity, and Free Software licensing (`AGPL-3.0-or-later`)**.

## 1. Crate Layering & Dependency Boundaries

```text
┌──────────────────────────────────────────────────────────────┐
│                   rs-explorer-app (GPUI)                     │
│  Thin rendering shell: MicaAlt window / embedded app icon /  │
│  virtualized list & 8 views / dual-layer Fluent menus /      │
│  Preview & Details panes / Search Studio / input isolation   │
└───────────────┬──────────────────────────────┬───────────────┘
                │                              │
                ▼                              ▼
┌──────────────────────────────┐  ┌────────────────────────────┐
│       rs-explorer-view       │  │     rs-explorer-shell      │
│  Pure-Rust headless state    │  │  Dedicated COM STA worker: │
│  machine: tabs / Home, This  │  │  IContextMenu + 64-bit     │
│  PC, Network, Linux / nav    │  │  icons / async IconWorker /│
│  history / 8 views / sort /  │  │  Recycle Bin / Clipboard / │
│  filter / multi-select       │  │  OLE DnD / Jump List / Tray│
└───────────────┬──────────────┘  └────────────────────────────┘
                │
                ▼
┌──────────────────────────────────────────────────────────────┐
│                      rs-explorer-core                        │
│  FindFirstFileExW(LARGE_FETCH) streaming / gen-tagged loader │
│  7-lang external JSON i18n / read-only Win11 prefs, Quick    │
│  Access, Libraries, ShellBags & WSL / async transfer engine  │
│  Zero-extract ZIP·TAR·7Z·RAR / syntax highlight & EXIF/media │
│  ReadDirectoryChangesW watcher / natural sort & Pinyin /     │
│  atomic config & skins / 4-tier instant search engine        │
└──────────────────────────────────────────────────────────────┘
```

### Why keep `rs-explorer-view` completely decoupled from GPUI?

- All interaction state (multi-tab lifecycle, back/forward history, virtual locations `Home`/`ThisPc`/`Network`/`Linux`, natural sorting, Pinyin initials & `ext:`/`kind:`/`size:` filtering, `Shift` range & `Ctrl` toggle selection, rename validation, breadcrumb parsing, and grouping) lives in a pure synchronous state machine.
- The entire core/view/shell unit test suite compiles and executes via `cargo t` in ~2 seconds with zero GPU or window initialization, drastically accelerating iteration and preventing regressions.

## 2. Four Pillars of "Never Freeze"

1. **Per-Tab Generation-Tagged Streaming Loader**
   - The directory loader, async sidebar folder-tree expansion (`LoadCommand::LoadTreeChildren`), and deep search engine share a single monotonic process-wide request counter (`next_request_id()`) tracked independently per `tab_id`, eliminating cross-tab cancellation and stale-result collisions.
   - Worker threads stream batches via `FindFirstFileExW` (`FindExInfoBasic` + `FIND_FIRST_EX_LARGE_FETCH`, normalizing `/` before prepending `\\?\` for >260-char paths). Atomic config persistence, skin scanning, preview decoding, and trailing-edge `DirectoryWatcher` debouncing all run strictly off the UI thread.
2. **Isolated COM STA Worker Thread & Process-Level `shellguard` Sandbox**
   - Windows Shell APIs (`IContextMenu`, `IFileOperation` + `IFileOperationProgressSink`, `ICustomDestinationList` Jump Lists, `ShellExecuteExW`, `SHOpenWithDialog`, `CF_HDROP` clipboard) require STA apartments and can be stalled by misbehaving third-party extensions.
   - `rs-explorer-shell` runs all Shell commands asynchronously on a dedicated COM STA thread (including `{GUID}`-validated Win11 modern `IExplorerCommand` verbs, bidirectional & cross-window COM OLE `IDropTarget`/`IDataObject`/`IDropSource` drag-and-drop, `$R` Recycle Bin capture with atomic non-overwriting `MoveFileExW(0)` `Ctrl+Z` restore, isolated `showkw.rs-explorer.Desktop` `AppUserModelID` Jump Lists, async `SHGetPropertyStoreForWindow` 7-language taskbar identity with `on_window_should_close` cleanup, and native `Shell_NotifyIconW` system tray residency). `menu_bitmap.rs` validates 64-bit GDI `HBITMAP` handles via unsigned `usize` and supports `MIIM_CHECKMARKS` / `HBMMENU_CALLBACK` DIB rendering so third-party menu icons never drop.
   - **Out-of-process `shellguard` sandbox**: `crates/rs-explorer-shell/src/shellguard/` spawns `current_exe --shellguard` to isolate third-party Shell thumbnail codecs (8 MiB binary framing, 4s timeout kill, consecutive-crash circuit breaker, and clean exit reclamation).
3. **Zero Global `panic = "abort"`**
   - Release builds preserve `panic = "unwind"` so an unexpected fault in a single background worker thread fails only that task instead of crashing the entire explorer window.
4. **Crash-Safe Atomic Config Persistence**
   - Settings write to a sibling `.tmp` file with `sync_all()`, keep the last known-good snapshot as `.bak`, and atomically swap via `MoveFileExW`. All schema fields carry `#[serde(default)]` for seamless forward/backward compatibility.

## 3. Rendering, i18n, Search, Transfer & Security Baseline

- **Virtualized Views, Marquee Select, Group By, Quick Look & High-DPI Icons**: Details view uses GPUI `uniform_list` (`file_list/{mod.rs, row.rs, quick_look.rs}`) with native Win11 **Group By** (`rs-explorer-view/src/grouping.rs`, DST-safe local calendar buckets), centered **`Space` Quick Look**, viewport-accurate **rubber-band marquee multi-select** (`explorer_ops/marquee_ops.rs`) across all views, WinUI 3 header/row checkboxes, and `Ctrl+X` cut dimming. Hot paths use pre-lowercased ASCII natural sort, zero-`Path::join` path assembly, and `memchr` SIMD matching (`System32` **9.80 ms**, 100k natural sort **156.8 ms**, 100k Pinyin filter **19.5 ms**). `List` renders true vertical column-major flow; `IconWorker` extracts `SHGetImageList(SHIL_JUMBO)` 256->128 alpha-weighted icons with a 1px transparent perimeter; `device_watch.rs` handles zero-polling `WM_DEVICECHANGE` USB/network hot-plug events; `.lnk` targets resolve in COM STA and navigate directly in-app.
- **Dual-Pane Settings/About Tab, Tab Drag/Detach, System Tray & Window Geometry**: Titlebar supports tab drag-reordering, vertical tear-off into independent single-process OS windows (`WindowHostGlobal`, `< 15 ms`), quick Skin/Theme buttons beside caption controls, and multi-monitor-validated geometry persistence. Command Bar presents `New ⌄` (native 5 items + read-only background `ShellNew` discovery rejecting `Command` entries), `Sort ⌄`, `View ⌄`, `Options ⌄`, and `Settings` (`Ctrl+,`) hosting live 7-language switching, System Tray residency, and zero-UAC `HKCU\...\Run` login auto-start.
- **Zero-Extraction Multi-Format Archives, Async File Transfer & Rich Previews**: `archive_fs/` browses `.zip`/`.tar` in pure Rust and `.7z`/`.tar.gz`/`.tgz`/`.tar.xz`/`.tar.zst`/`.rar` via `%SystemRoot%\System32\tar.exe` with Zip-Slip/Tar-Slip & fnmatch defenses. `transfer/` provides a dedicated background async copy/move engine (atomic same-volume `MoveFileExW`, `CopyFileExW` sibling-staging preserving NTFS ADS/attributes/timestamps, iterative stack immune to deep-tree overflow, `FileIdentity` anti-clobber checks, cooperative Pause/Resume, interactive Replace/Skip/Keep-both conflict handling, and a bottom-right Fluent MB/s sparkline card). `preview/` delivers pure-Rust 20+ language syntax highlighting, JPEG EXIF camera metadata, and bounded (≤256 KiB) WAV/FLAC/MP3/MP4 media metadata.
- **Read-Only Windows Trace Inheritance & External 7-Language JSON**: Reads `HKCU\...\Explorer\Advanced`, `Quick Access`, `Recent`, `Libraries` (`*.library-ms`), `Links\*.lnk`, `OneDrive` cloud sync flags (zero extra syscalls), `WSL Lxss`, `desktop.ini` localized names/icons, and `BagMRU` ShellBags strictly read-only. All 375 UI strings live in `crates/rs-explorer-core/locales/*.json` and bind shortcuts under `Explorer && !TextField`.
- **4-Tier Everything + Flow Launcher Search Engine (Zero UAC, Zero External Dependencies)**:

  <img src="docs/assets/search-architecture.jpg" width="840" alt="4-Tier Instant Search Architecture">

  1. **L1 NTFS `$MFT` + USN Journal** (`search_mft.rs`) for whole-volume and subdirectory incremental search when volume read access is present.
  2. **L2 Everything IPC** (`search/everything.rs`) zero-elevation `WM_COPYDATA` bridge (0.01 ms no-op when Everything is not installed).
  3. **L3 Pure-Rust Single-Arena UTF-8 + 3-Gram `InstantIndex`** (`search/instant_index.rs` + `index_io.rs`): capped at 250k items/drive (~10 MB snapshot stored preferentially on a non-`C:` fixed drive at `<Drive>:\.rs-explorer-cache\<sid_hash_16>\indexes\` with per-user SID DACL, falling back to `%LOCALAPPDATA%`), shared process-wide across multi-windows (up to 8 drives / 600k entries LRU) with Flow Launcher fuzzy acronym ranking (**0.35 ms** warm query).
  4. **L4 2–4 Thread `THREAD_PRIORITY_BELOW_NORMAL` Zero-Alloc Walker** (`search/walker.rs` + `walker_scan.rs`): skips deep junk subtrees on cold volume crawls, streams first hit in **4.00 ms**, persists cold snapshots automatically, and pairs with collapsible one-click beginner Search Tips in `search_ui/`.
- **4-Layer Automated Security & Anti-Regression Defense**:

  <img src="docs/assets/security-architecture.jpg" width="840" alt="4-Layer Security Architecture">

  CI (`.github/workflows/{ci.yml, security-sast.yml}`) and `scripts/security-suite.ps1` enforce: (1) Static rules + Semgrep + Windows CodeQL Rust; (2) `scripts/check-unsafe-inventory.ps1` (locking `app`/`view`/`bench-probe` & pure parsers to 0 `unsafe`), Linux **Miri** UB checks, and 5 **Kani** bounded model-checking proofs (`verify/mod.rs`); (3) Windows-native **LibAFL** coverage-guided fuzzer (`fuzz/`); and (4) isolated Windows Red-Team adversarial corpus + `EnumProcessModules` DLL-hijack tests (`e2e_redteam_gates.rs`, `e2e_redteam_corpus.rs`, `scripts/procmon/analyze-procmon-csv.ps1`), alongside `scripts/ci-perf-gate.ps1` and `e2e_regression_gates.rs`.
