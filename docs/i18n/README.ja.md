<div align="center">

<img src="../../assets/rs-explorer.png" width="112" height="112" alt="rs-explorer ロゴ">

# rs-explorer

**Rust + GPUI でゼロから再構築した、純正の使い心地・超高速・決してフリーズしない Windows エクスプローラー**

[English](../../README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · **日本語** · [한국어](README.ko.md) · [Deutsch](README.de.md) · [Русский](README.ru.md)

[![Release](https://img.shields.io/github/v/release/showkw/rs-explorer?include_prereleases&sort=semver&label=Release&color=2f80ed)](https://github.com/showkw/rs-explorer/releases)
[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20(x64%20%C2%B7%20ARM64)-0078D4)](../../README.md#-system-requirements)
[![License](https://img.shields.io/badge/License-AGPL--3.0--or--later-A42E2B?logo=gnu&logoColor=white)](../../LICENSE)

<br><br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/hero-dark.png">
  <img src="../images/hero-light.png" width="900" alt="rs-explorer 画面プレビュー">
</picture>

</div>

---

`rs-explorer` は Microsoft 公式の [`windows-rs`](https://github.com/microsoft/windows-rs) と [GPUI](https://www.gpui.rs/)（Direct3D 11 / DirectWrite / DirectComposition）を用い、純正 Windows 11 エクスプローラーの操作感・超高速応答・低メモリ・完全ノンブロッキングを両立する自由ソフトウェアです。

## ⚡ パフォーマンス実測（`release` 版 `bench-probe` + E2E）

| 指標 | rs-explorer | 標準 Windows エクスプローラー |
| --- | --- | --- |
| `C:\Windows\System32` ストリーミング読込（4,726 件） | **9.80 ms**（3回中央値） | 段階的な引っかかり・列表示遅延 |
| 10 万件の自然順ソート / 高速フィルタ | **156.8 ms** / **19.5 ms** | 数秒の応答停止 |
| UI メインスレッドのブロック（I/O・COM・低速 SMB/USB） | **0 ms**（完全バックグラウンド＋世代キャンセル） | COM/Shell 結合によるウィンドウ固まり |
| アイドル CPU / デスクトップ実メモリ使用量 | **0%** / **約 62.6 MB** | 複数プロセス＋WinUI オーバーヘッド |
| `C:\` 非管理者高速検索（Everything 不要） | 初回先頭ヒット **4.00 ms** / 3-Gram 再検索 **0.35 ms**（10.99 MB） | 遅いシステム検索・再帰走査 |

## ✨ 主な機能

<table>
<tr>
<td width="50%" valign="top"><img src="../images/demos/stream-scroll.gif" width="420" alt="9.8ms 読み込みとスムーズスクロール"><br><b>⚡ 決してフリーズしない</b><br>一覧取得・サムネイル・Shell 拡張をすべて非同期化し、4,726 件の System32 を 9.80 ms で表示。</td>
<td width="50%" valign="top"><img src="../images/demos/search-studio.gif" width="420" alt="0.35ms 高速検索"><br><b>🔍 0.35 ms 高速全ドライブ検索</b><br>管理者権限・Everything 不要。内蔵 3-Gram 検索、Everything 構文とワンクリック検索ヒントを搭載。</td>
</tr>
<tr>
<td width="50%" valign="top"><img src="../images/demos/quicklook.gif" width="420" alt="Space クイックルック"><br><b>👁️ クイックルックとリアルタイムサムネイル</b><br>サンドボックス分離サムネイル、EXIF・20+ 言語ハイライト・Markdown・<kbd>Space</kbd> プレビューに対応。</td>
<td width="50%" valign="top"><img src="../images/demos/archive-browse.gif" width="420" alt="解凍不要アーカイブ閲覧"><br><b>📦 解凍不要アーカイブ閲覧</b><br><code>.zip</code> / <code>.tar</code> / <code>.7z</code> / <code>.rar</code> をフォルダのように直接参照し、安全に展開・起動。</td>
</tr>
<tr>
<td width="50%" valign="top"><img src="../images/demos/context-menu.gif" width="420" alt="ずれのない 2 層メニュー"><br><b>🖱️ 位置ずれ 0px メニューと OLE ドラッグ＆ドロップ</b><br>アンカー固定の 0ms Fluent メニュー、ウィンドウ間 OLE ドラッグ＆ドロップと 8 種の表示モード。</td>
<td width="50%" valign="top"><img src="../images/demos/undo-transfer.gif" width="420" alt="ごみ箱 Ctrl+Z 復元"><br><b>♻️ ごみ箱 <code>Ctrl+Z</code> 復元とトレイ常駐</b><br>ごみ箱からの原子的復元、高速非同期転送、システムトレイ常駐と UAC 不要の自動起動に対応。</td>
</tr>
<tr>
<td colspan="2" align="center" valign="top"><img src="../images/demos/settings-themes.gif" width="840" alt="設定・スキン・7言語切替"><br><b>🎨 スキン切替・設定タブ・7 言語即時切替・ゼロテレメトリ</b><br>再起動なしで 7 言語と JSON スキンを切替、既存 Windows 設定を読み取り専用で継承（<a href="../../PRIVACY.md">プライバシー</a>）。</td>
</tr>
</table>

## 🔧 ビルドと検証

```powershell
cargo run -p rs-explorer-app
cargo t
cargo build --profile quick -p rs-explorer-app -p bench-probe
cargo e2e
cargo run --release -p bench-probe -- --dir C:\Windows\System32 --synthetic 100000
```

## 📄 ライセンス

`rs-explorer` は [GNU Affero General Public License](../../LICENSE) v3.0 以降（`AGPL-3.0-or-later`）の自由ソフトウェアです。Issue や Pull Request を歓迎します（[CONTRIBUTING.md](../../CONTRIBUTING.md)）。
