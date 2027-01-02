<div align="center">

<img src="../../assets/rs-explorer.png" width="112" height="112" alt="rs-explorer 標誌">

# rs-explorer

**原汁原味、極致效能、最絲滑、永不卡死的 Windows 檔案總管（Rust + GPUI）**

[English](../../README.md) · [简体中文](README.zh-CN.md) · **繁體中文** · [日本語](README.ja.md) · [한국어](README.ko.md) · [Deutsch](README.de.md) · [Русский](README.ru.md)

[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20(x64%20%C2%B7%20ARM64)-0078D4)](../../README.md#-system-requirements)
[![License](https://img.shields.io/badge/License-AGPL--3.0--or--later-A42E2B?logo=gnu&logoColor=white)](../../LICENSE)
[![Follow @ishowkw](https://img.shields.io/badge/Build%20in%20Public-%40ishowkw-000000?logo=x&logoColor=white)](https://x.com/ishowkw)

<br><br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/hero-dark.png">
  <img src="../images/hero-light.png" width="820" alt="rs-explorer 實機介面預覽">
</picture>

</div>

---

`rs-explorer` 使用純 Rust 直接呼叫微軟官方 [`windows-rs`](https://github.com/microsoft/windows-rs) 與 [GPUI](https://www.gpui.rs/)（Direct3D 11 / DirectWrite / DirectComposition）打造，以極低記憶體佔用與零主執行緒阻塞完整重現 Windows 11 原生檔案總管體驗，並唯讀保留使用者既有的 Windows 設定與使用痕跡。

## ⚡ 效能實測（`release` 版 `bench-probe` + 桌面 E2E）

| 指標 | rs-explorer | 系統原生檔案總管 |
| --- | --- | --- |
| `C:\Windows\System32` 串流載入（4,726 項） | **9.80 ms**（3 次中位數） | 漸進卡頓與欄位延遲 |
| 10 萬項自然排序 / 拼音首字母篩選 | **156.8 ms** / **19.5 ms** | 明顯停頓或無回應 |
| UI 主執行緒阻塞（I/O、COM、慢速網路磁碟） | **0 ms**（全背景 + 代際號取消） | COM/Shell 耦合易卡死視窗 |
| 閒置 CPU / 桌面工作集記憶體 | **0%** / **約 62.6 MB** | 多程序與 XAML Islands 開銷 |
| `C:\` 零提權極速搜尋（無需 Everything） | 首次冷搜首條 **4.00 ms** / 3-Gram 熱搜 **0.35 ms**（快照 10.99 MB） | 依賴系統索引或緩慢遍歷 |

## ✨ 核心特色

<table>
<tr>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/stream-scroll.gif"><img src="../images/demos/stream-scroll-light.gif" width="380" alt="9.8ms 瞬開與零卡死捲動"></picture><br><b>⚡ 永不卡死</b><br>目錄載入、縮圖、預覽與 Shell 擴充全背景非同步執行，4,726 項 System32 9.80 ms 瞬開。</td>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/search-studio.gif"><img src="../images/demos/search-studio-light.gif" width="380" alt="0.35ms 全碟搜尋與查詢面板"></picture><br><b>🔍 0.35 ms 全碟搜尋</b><br>免裝 Everything 與管理員權限，內建 3-Gram 索引與一鍵小白搜尋技巧。</td>
</tr>
<tr>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/quicklook.gif"><img src="../images/demos/quicklook-light.gif" width="380" alt="空白鍵 Quick Look 預覽"></picture><br><b>👁️ 空格 Quick Look 與即時縮圖</b><br>支援沙盒隔離圖片/影片/PDF 即時縮圖、20+ 語言高亮、EXIF 與 Markdown 預覽。</td>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/archive-browse.gif"><img src="../images/demos/archive-browse-light.gif" width="380" alt="免解壓穿透瀏覽壓縮檔"></picture><br><b>📦 零解壓直覽多格式歸檔</b><br>雙擊直覽 <code>.zip</code> / <code>.tar</code> / <code>.7z</code> / <code>.rar</code>，頂欄自動浮現「全部解壓縮」。</td>
</tr>
<tr>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/context-menu.gif"><img src="../images/demos/context-menu-light.gif" width="380" alt="零跳動 Fluent 右鍵與 8 檢視"></picture><br><b>🖱️ 零跳動雙層右鍵與 8 檢視</b><br>錨點鎖定 0px 絕不移位，支援跨視窗原生 OLE 拖放、分組依據與拉框多選。</td>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/undo-transfer.gif"><img src="../images/demos/undo-transfer-light.gif" width="380" alt="真實資源回收筒 Ctrl+Z 還原"></picture><br><b>♻️ 回收筒 <code>Ctrl+Z</code> 與非同步傳輸</b><br>原子還原回收筒刪除項、單程序多視窗系統匣常駐與免 UAC 開機自啟。</td>
</tr>
<tr>
<td colspan="2" align="center" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/settings-themes.gif"><img src="../images/demos/settings-themes-light.gif" width="780" alt="獨立設定、換膚與 7 語切換"></picture><br><b>🎨 自由換膚、獨立設定與 7 語免重啟切換</b><br>標題列一鍵換膚與深淺主題，唯讀繼承既有 Windows 設定且純本機零遙測（<a href="../../PRIVACY.md">隱私權政策</a>）。</td>
</tr>
</table>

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
