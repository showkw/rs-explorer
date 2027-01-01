<div align="center">

# rs-explorer

**原汁原味、極致效能、永不卡死的 Windows 檔案總管（Rust + GPUI）**

[![License: MITNC-1.0](https://img.shields.io/badge/License-MITNC--1.0-blue.svg)](../../LICENSE)
[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)

[English](../../README.md) | [简体中文](README.zh-CN.md) | **繁體中文** | [日本語](README.ja.md) | [한국어](README.ko.md) | [Deutsch](README.de.md) | [Русский](README.ru.md)

</div>

---

## 為什麼打造 rs-explorer？

Windows 內建檔案總管長期受限於歷史 COM/Shell 耦合與 WinUI 疊加開銷：切換分頁白屏、右鍵選單延遲、慢速網路磁碟或隨身碟拖垮整個桌面，搜尋速度緩慢。多數第三方替代方案不是採用高記憶體佔用的 WebView/Electron，就是過度侵入工作列與系統外殼。

`rs-explorer` 專注於唯一目標：**以純 Rust + GPUI（Direct3D 11 / DirectWrite / DirectComposition）從底層重寫原汁原味、零學習成本、極速反應、永不卡死、最低資源佔用的 Windows 檔案總管。**

## 核心工程特性

- **永不卡死（UI 主執行緒零阻塞）**：目錄列舉、磁碟查詢、即時監聽、設定寫入、佈景掃描與 COM/Shell 操作全部移至背景執行緒；依分頁獨立代際權杖（Generation Token）即時取消過期任務，並以 `crossbeam_channel::Select::ready` 達成閒置 0% CPU 零輪詢喚醒。
- **極致效能與低記憶體**：直呼 Win32 `FindFirstFileExW`（`FindExInfoBasic` + `FIND_FIRST_EX_LARGE_FETCH`）串流分批載入，結合 GPUI `uniform_list` 虛擬化渲染，十萬級檔案目錄依舊高幀率流暢捲動。
- **原汁原味 Windows 11 23H2 介面 + 可替換皮膚**：預設忠實還原 Windows 11 原生 `MicaAlt` 材質（不干擾遠端桌面與錄影）、`Segoe Fluent Icons` 向量圖示、Win32 真實系統檔案／磁碟圖示、一體化多分頁列、可編輯麵包屑位址列、磁碟容量條及深淺色自動跟隨；並可將自訂 JSON 皮膚放入 `%APPDATA%\rs-explorer\themes\` 即時切換（詳見 [docs/THEMING.md](../THEMING.md)）。
- **融入 Everything 核心做法的雙引擎極速搜尋**：目前目錄 0ms 即時篩選，按 `Enter` 啟動深度搜尋——具備磁碟區讀取權限時透過 NTFS `$MFT`（`FSCTL_QUERY_USN_JOURNAL` + `FSCTL_ENUM_USN_DATA` + `FSCTL_READ_USN_JOURNAL` 增量同步）建立緊湊平坦 FRN 記憶體索引毫秒檢索；無提權或非 NTFS 磁碟自動無縫回退至串流遞迴搜尋。支援多關鍵字、`ext:pdf` / `*.rs` 與拼音首字母匹配。
- **克制且容災**：不劫持工作列、不竄改預設關聯；設定採用 `.tmp` + `sync_all` + `.bak` 原子替換防止異常斷電遺失設定；Release 建置保留 `panic = "unwind"`，單一背景工作異常不會導致主視窗閃退。

## Workspace 分層架構

完整架構與協作規範請參閱 [ARCHITECTURE.md](../../ARCHITECTURE.md) 與 [AGENTS.md](../../AGENTS.md)。

| Crate | 職責 |
| :--- | :--- |
| `crates/rs-explorer-core` | Win32 串流列舉、分頁代際載入器、尾防抖監聽、自然排序、拼音首字母、原子設定、可替換皮膚引擎、NTFS `$MFT` + 串流雙引擎搜尋 |
| `crates/rs-explorer-view` | 零 GPUI 依賴純狀態機（多分頁、歷史導覽、麵包屑、排序篩選、多選），毫秒級單元測試 |
| `crates/rs-explorer-shell` | 專用 COM STA 執行緒：原生 `IContextMenu` 右鍵選單、`CF_HDROP` 系統剪貼簿互通、資源回收筒／永久刪除、內容視窗、終端機啟動與真實圖示擷取 |
| `crates/rs-explorer-app` | 極薄 GPUI D3D11 + DirectComposition 原生 Windows 桌面端 |
| `crates/rs-explorer-e2e` | 自動化全量 E2E 驗證工程（涵蓋全模組、COM STA 剪貼簿／刪除／圖示與真實桌面視窗啟動、記憶體與優雅關閉） |
| `tools/bench-probe` | 量化效能探針（真實目錄列舉吞吐與 10 萬項目排序／篩選延遲基準） |

## 快速開始

- 系統需求：Windows 10 22H2 / Windows 11 (x64)、Rust `1.100+`（MSVC）與 Windows SDK（詳見 [docs/BUILD.md](../BUILD.md)）。

```powershell
cargo run -p rs-explorer-app
cargo t
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --profile quick -p rs-explorer-app -p bench-probe
cargo e2e
cargo probe -- --dir C:\Windows\System32 --synthetic 100000
cargo build --release -p rs-explorer-app
```

## 常用快捷鍵

| 快捷鍵 | 功能 |
| :--- | :--- |
| `Ctrl+T` / `Ctrl+W` / `Ctrl+Tab` | 新增分頁 / 關閉分頁 / 切換分頁 |
| `Alt+Left` / `Alt+Right` / `Alt+Up` / `Backspace` | 上一頁 / 下一頁 / 返回上層目錄 |
| `Ctrl+L` / `Alt+D` / `Ctrl+F` | 編輯位址列 / 聚焦即時篩選與深度搜尋 |
| `F5` / `Ctrl+Shift+N` / `F2` / `Enter` | 重新整理 / 新增資料夾 / 重新命名（僅選取主檔名） / 開啟 |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` / `Ctrl+A` | 複製 / 剪下 / 貼上（原生 `CF_HDROP`）/ 全選 |
| `Delete` / `Shift+Delete` / `Alt+Enter` | 移至資源回收筒 / 永久刪除 / 原生內容視窗 |
| `Ctrl+H` / `Ctrl+Shift+T` | 切換顯示隱藏項目 / 於此目錄開啟終端機 |

## 路線圖、貢獻與授權

- 開發里程碑：[ROADMAP.md](../../ROADMAP.md) · 貢獻指南：[CONTRIBUTING.md](../../CONTRIBUTING.md)
- 本專案採用 **MIT + NO CLAUDE License (MITNC-1.0)** 授權，詳見 [LICENSE](../../LICENSE)。
