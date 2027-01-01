<div align="center">

<img src="../../assets/rs-explorer.png" width="112" height="112" alt="rs-explorer 標誌">

# rs-explorer

**原汁原味、極致效能、最絲滑、永不卡死的 Windows 檔案總管（Rust + GPUI）**

[简体中文](../../README.md) · [English](README.en.md) · **繁體中文** · [日本語](README.ja.md) · [한국어](README.ko.md) · [Deutsch](README.de.md) · [Русский](README.ru.md)

[![Release](https://img.shields.io/github/v/release/showkw/rs-explorer?include_prereleases&sort=semver&label=Release&color=2f80ed)](https://github.com/showkw/rs-explorer/releases)
[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20(x64%20%C2%B7%20ARM64)-0078D4)](README.en.md#-system-requirements)
[![License](https://img.shields.io/badge/License-AGPL--3.0--or--later-A42E2B?logo=gnu&logoColor=white)](../../LICENSE)

</div>

---

`rs-explorer` 使用純 Rust 直接呼叫微軟官方 [`windows-rs`](https://github.com/microsoft/windows-rs) 與 [GPUI](https://www.gpui.rs/)（Direct3D 11 / DirectWrite / DirectComposition）打造，以極低記憶體佔用與零主執行緒阻塞完整重現 Windows 11 原生檔案總管體驗，並唯讀保留使用者既有的 Windows 設定與使用痕跡。

## ⚡ 效能實測（`release` 版 `bench-probe` + 桌面 E2E）

| 指標 | rs-explorer | 系統原生檔案總管 |
| --- | --- | --- |
| `C:\Windows\System32` 串流載入（4,730 項） | **11.55 ms**（3 次中位數） | 漸進卡頓與欄位延遲 |
| 10 萬項自然排序 / 拼音首字母篩選 | **200.4 ms** / **36.0 ms** | 明顯停頓或無回應 |
| UI 主執行緒阻塞（I/O、COM、慢速網路磁碟） | **0 ms**（全背景 + 代際號取消） | COM/Shell 耦合易卡死視窗 |
| 閒置 CPU / 桌面工作集記憶體 | **0%** / **約 62.6 MB** | 多程序與 XAML Islands 開銷 |
| `C:\` 零提權極速搜尋（無需 Everything） | 首次冷搜首條 **4.00 ms** / 3-Gram 熱搜 **0.48 ms**（快照 10.99 MB） | 依賴系統索引或緩慢遍歷 |

## ✨ 核心特色

- **永不卡死**：`FindFirstFileExW(FIND_FIRST_EX_LARGE_FETCH)` 串流列舉、`ReadDirectoryChangesW` 監聽、專用 COM STA 執行緒與按分頁原子代際號瞬間取消。
- **1:1 還原 Windows 11 與唯讀繼承**：完整繼承隱藏檔、受保護系統檔、副檔名顯示、緊湊模式、快速存取、最近檔案、OneDrive 與 Linux (WSL)；支援 8 種檢視模式、預覽/詳細資料窗格、全自繪雙層右鍵選單與外部 7 語 JSON 詞典。
- **超越 Everything + 融合 Flow Launcher 的四層搜尋**：NTFS `$MFT` + 可選 Everything IPC + 內建純 Rust 扁平 3-Gram 索引（熱搜 `< 1 ms`）+ 低優先級併發串流（冷搜首條 4 ms）；附高階查詢面板（`Ctrl+Shift+F`/`Ctrl+K`），完整支援 `ext:`、`!排除`、`a|b`、`size:`、`dm:`、`path:`、`regex:` 與 Flow 模糊首字母排序。
- **可替換 JSON 皮膚與隱私優先**：原生 `MicaAlt` 材質、零遙測（[PRIVACY.md](../../PRIVACY.md)）、[程式碼簽章策略](../../docs/CODE_SIGNING.md)、[更新說明](../../docs/guide/settings/updates.md) 與完整第三方聲明（[THIRD-PARTY-NOTICES.txt](../../THIRD-PARTY-NOTICES.txt)）。

## 🔧 建置與測試

```powershell
cargo run -p rs-explorer-app
cargo t
cargo build --profile quick -p rs-explorer-app -p bench-probe
cargo e2e
cargo run --release -p bench-probe -- --dir C:\Windows\System32 --synthetic 100000
```

## 📄 授權條款

`rs-explorer` 是自由軟體，依據 [GNU Affero General Public License](../../LICENSE) 第 3 版或任何更高版本（`AGPL-3.0-or-later`）釋出。歡迎透過 [CONTRIBUTING.md](../../CONTRIBUTING.md) 提交 Issue 與 Pull Request！
