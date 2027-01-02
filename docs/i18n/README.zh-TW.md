<div align="center">

<img src="../../assets/rs-explorer.png" width="112" height="112" alt="rs-explorer 標誌">

# rs-explorer

**原汁原味、極致效能、最絲滑、永不卡死的 Windows 檔案總管（Rust + GPUI）**

[English](../../README.md) · [简体中文](README.zh-CN.md) · **繁體中文** · [日本語](README.ja.md) · [한국어](README.ko.md) · [Deutsch](README.de.md) · [Русский](README.ru.md)

[![Release](https://img.shields.io/github/v/release/showkw/rs-explorer?include_prereleases&sort=semver&label=Release&color=2f80ed)](https://github.com/showkw/rs-explorer/releases)
[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20(x64%20%C2%B7%20ARM64)-0078D4)](../../README.md#-system-requirements)
[![License](https://img.shields.io/badge/License-AGPL--3.0--or--later-A42E2B?logo=gnu&logoColor=white)](../../LICENSE)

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
<td width="50%" valign="top"><b>⚡ 永不卡死</b><br>目錄載入、圖示縮圖、預覽與 Shell 擴充全背景非同步執行，主執行緒零阻塞；切換目錄瞬間取消過期任務，慢碟絕不拖垮視窗。</td>
<td width="50%" valign="top"><b>🪟 1:1 原生習慣，零遷移成本</b><br>唯讀繼承既有 Windows 偏好設定、快速存取、媒體庫、我的最愛、OneDrive 同步狀態與 WSL 發行版，絕不覆蓋系統原生資料。</td>
</tr>
<tr>
<td width="50%" valign="top"><b>🔍 毫秒級全碟搜尋</b><br>免裝第三方軟體、免管理員權限，內建輕量索引熱搜 &lt; 1 ms；支援 Everything 高階語法、中文拼音首字母與模糊比對。</td>
<td width="50%" valign="top"><b>🖱️ 雙層 Fluent 右鍵與原生導覽</b><br>一層常用選單 0ms 瞬開，「顯示更多選項」完整呈現 BitLocker、7-Zip、Git 等系統擴充；多分頁拖曳分離與 <code>.lnk</code> 應用內直達。</td>
</tr>
<tr>
<td width="50%" valign="top"><b>📦 零解壓直覽與高速檔案傳輸</b><br>雙擊直瀏覽 <code>.zip</code> / <code>.tar</code> / <code>.7z</code> / <code>.rar</code> 等多格式歸檔；內建非同步複製/移動引擎，支援暫停續傳、衝突處理與即時速度曲線。</td>
<td width="50%" valign="top"><b>👁️ 8 種原生檢視與全能預覽</b><br>支援多欄清單、分組依據、全檢視拉框多選與 128px 高清圖示；內建圖片/EXIF、影音資訊、20+ 語言程式碼高亮、Markdown 與 <kbd>Space</kbd> 快速預覽。</td>
</tr>
<tr>
<td width="50%" valign="top"><b>🎨 自由換膚、獨立設定與 7 語切換</b><br>標題列一鍵切換淺/深色主題與自訂 JSON 皮膚，自動適配系統高對比；全畫幅設定頁支援 7 語免重啟切換與完整 Win11 快捷鍵。</td>
<td width="50%" valign="top"><b>🛡️ 輕盈抗崩、安全零遙測</b><br>約 65 MB 低記憶體常駐，獨立沙盒隔離第三方縮圖防崩潰；原子寫入設定防遺失，純本機運作、零遙測零追蹤（<a href="../../PRIVACY.md">隱私權政策</a>）。</td>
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
